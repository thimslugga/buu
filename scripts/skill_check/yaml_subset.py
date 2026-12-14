"""A small YAML subset: maps, lists, quoted scalars, and `|` and `>` blocks.

The checks need the line of each key, which a full YAML library does not give.
"""

import re
from typing import Any

KeyPath = tuple[str, ...]
Locations = dict[KeyPath, int]

BLOCK_MARKERS = ("|", "|-", "|+", ">", ">-", ">+")
BOOLS = {"true": True, "True": True, "TRUE": True, "false": False, "False": False, "FALSE": False}
NULLS = ("", "~", "null")
INT_RE = re.compile(r"-?(0|[1-9]\d*)")
# The shortest quoted string: the two quote characters.
MIN_QUOTED = 2
# The two `---` lines around the frontmatter.
FRONTMATTER_FENCES = 2
ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "\\": "\\", '"': '"'}


class YamlError(Exception):
    """A line of the text that the parser cannot read."""

    def __init__(self, line: int, message: str) -> None:
        """Keeps the 1-based line and the message."""
        super().__init__(message)
        self.line = line
        self.message = message


def _is_seq_item(content: str) -> bool:
    return content.startswith("- ") or content == "-"


class YamlParser:
    """Parses the subset, and records the line of each key and list item."""

    def __init__(self, text: str) -> None:
        """Splits the text into lines."""
        self.lines = text.splitlines()
        self.i = 0
        self.locs: Locations = {}

    def parse(self) -> tuple[Any, Locations]:
        """Returns the value of the document and the line of each path in it."""
        self._skip_empty()
        if self.i >= len(self.lines):
            return None, self.locs
        value = self._parse_value(self._indent(self.lines[self.i]), ())
        self._skip_empty()
        if self.i < len(self.lines):
            raise YamlError(self.i + 1, "unexpected extra YAML content")
        return value, self.locs

    def _skip_empty(self) -> None:
        while self.i < len(self.lines) and self._is_empty(self.lines[self.i]):
            self.i += 1

    @staticmethod
    def _is_empty(line: str) -> bool:
        stripped = line.strip()
        return stripped == "" or stripped.startswith("#")

    def _indent(self, line: str) -> int:
        n = 0
        for ch in line:
            if ch == " ":
                n += 1
            elif ch == "\t":
                raise YamlError(self.i + 1, "tabs are not allowed in YAML indent")
            else:
                break
        return n

    def _next_content(self, indent: int) -> str | None:
        """The text of the next line at `indent`, or `None` when the block ends."""
        self._skip_empty()
        if self.i >= len(self.lines):
            return None
        line = self.lines[self.i]
        ind = self._indent(line)
        if ind < indent:
            return None
        if ind > indent:
            raise YamlError(self.i + 1, "unexpected indent")
        return line[ind:]

    def _parse_value(self, indent: int, path: KeyPath) -> Any:
        self._skip_empty()
        if self.i >= len(self.lines):
            return None
        line = self.lines[self.i]
        ind = self._indent(line)
        if ind != indent:
            raise YamlError(self.i + 1, "unexpected indent")
        if _is_seq_item(line[ind:]):
            return self._parse_seq(indent, path)
        return self._parse_map(indent, path)

    def _parse_seq(self, indent: int, path: KeyPath) -> list[Any]:
        items: list[Any] = []
        while (content := self._next_content(indent)) is not None and _is_seq_item(content):
            line_no = self.i + 1
            rest = "" if content == "-" else content[2:]
            self.i += 1
            item_path = (*path, str(len(items)))
            self.locs[item_path] = line_no
            items.append(self._parse_seq_item(indent, item_path, rest.strip(), line_no))
        return items

    def _parse_seq_item(self, indent: int, path: KeyPath, rest: str, line_no: int) -> Any:
        if rest:
            return self._parse_scalar(rest, line_no)
        self._skip_empty()
        if self.i < len(self.lines) and self._indent(self.lines[self.i]) > indent:
            return self._parse_value(self._indent(self.lines[self.i]), path)
        return None

    def _parse_map(self, indent: int, path: KeyPath) -> dict[str, Any]:
        result: dict[str, Any] = {}
        while (content := self._next_content(indent)) is not None:
            if _is_seq_item(content):
                raise YamlError(self.i + 1, "expected a mapping key")
            line_no = self.i + 1
            key, rest = self._split_key(content, line_no)
            if key in result:
                raise YamlError(line_no, f"duplicate key {key}")
            self.locs[(*path, key)] = line_no
            self.i += 1
            result[key] = self._parse_map_value(indent, (*path, key), rest.strip(), line_no)
        return result

    def _parse_map_value(self, indent: int, path: KeyPath, rest: str, line_no: int) -> Any:
        if rest in BLOCK_MARKERS:
            return self._parse_block(indent, rest)
        if rest:
            return self._parse_scalar(rest, line_no)
        self._skip_empty()
        if self.i < len(self.lines) and not self._is_empty(self.lines[self.i]):
            next_ind = self._indent(self.lines[self.i])
            if next_ind > indent:
                return self._parse_value(next_ind, path)
        return None

    def _split_key(self, content: str, line_no: int) -> tuple[str, str]:
        in_s = in_d = False
        for i, ch in enumerate(content):
            if ch == "'" and not in_d:
                in_s = not in_s
            elif ch == '"' and not in_s:
                in_d = not in_d
            elif ch == ":" and not in_s and not in_d:
                nxt = content[i + 1 : i + 2]
                if nxt in ("", " ", "\t"):
                    return content[:i].strip(), content[i + 1 :]
        raise YamlError(line_no, "missing ':' in mapping entry")

    def _collect_block(self, key_indent: int) -> list[str]:
        """The lines of a `|` or `>` block, without the indent of its first line."""
        chunks: list[str] = []
        content_indent: int | None = None
        while self.i < len(self.lines):
            line = self.lines[self.i]
            if line.strip() == "":
                chunks.append("")
                self.i += 1
                continue
            if content_indent is None and line.lstrip().startswith("#"):
                break
            ind = self._indent(line)
            if ind <= key_indent:
                break
            if content_indent is None:
                content_indent = ind
            if ind < content_indent:
                break
            chunks.append(line[content_indent:])
            self.i += 1
        while chunks and chunks[-1] == "":
            chunks.pop()
        return chunks

    def _parse_block(self, key_indent: int, marker: str) -> str:
        lines = self._collect_block(key_indent)
        text = _fold_block(lines) if marker[0] == ">" else "\n".join(lines)
        chomp = marker[1:]
        if chomp == "-":
            return text
        if chomp == "+":
            return text + "\n"
        return text + ("\n" if text else "")

    def _parse_scalar(self, raw: str, line_no: int) -> Any:
        raw = _strip_comment(raw)
        if raw in NULLS:
            return None
        if raw in BOOLS:
            return BOOLS[raw]
        flow = self._parse_flow(raw, line_no)
        if flow is not None:
            return flow
        if raw[0] in "'\"":
            return _parse_quoted(raw, line_no)
        if INT_RE.fullmatch(raw):
            return int(raw)
        return raw

    def _parse_flow(self, raw: str, line_no: int) -> list[Any] | dict[str, Any] | None:
        """A `[...]` list or a `{...}` map on one line, or `None` for any other text."""
        if raw.startswith("[") and raw.endswith("]"):
            return self._parse_flow_seq(raw[1:-1], line_no)
        if raw.startswith("{") and raw.endswith("}"):
            return self._parse_flow_map(raw[1:-1], line_no)
        return None

    def _parse_flow_seq(self, inner: str, line_no: int) -> list[Any]:
        if inner.strip() == "":
            return []
        return [self._parse_scalar(part.strip(), line_no) for part in _split_flow(inner)]

    def _parse_flow_map(self, inner: str, line_no: int) -> dict[str, Any]:
        result: dict[str, Any] = {}
        if inner.strip() == "":
            return result
        for part in _split_flow(inner):
            key, rest = self._split_key(part.strip(), line_no)
            result[key] = self._parse_scalar(rest.strip(), line_no)
        return result


def _fold_block(lines: list[str]) -> str:
    paragraphs: list[str] = []
    current: list[str] = []

    def flush() -> None:
        if current:
            paragraphs.append(" ".join(current))
            current.clear()

    for line in lines:
        if line == "":
            if current:
                flush()
            else:
                paragraphs.append("")
        elif line[:1] in " \t":
            flush()
            paragraphs.append(line)
        else:
            current.append(line)
    flush()
    return "\n".join(paragraphs)


def _strip_comment(raw: str) -> str:
    in_s = in_d = False
    for i, ch in enumerate(raw):
        if ch == "'" and not in_d:
            in_s = not in_s
        elif ch == '"' and not in_s:
            in_d = not in_d
        elif ch == "#" and not in_s and not in_d and (i == 0 or raw[i - 1].isspace()):
            return raw[:i].rstrip()
    return raw.rstrip()


def _split_flow(inner: str) -> list[str]:
    parts: list[str] = []
    buf: list[str] = []
    in_s = in_d = False
    depth = 0
    for ch in inner:
        if ch == "'" and not in_d:
            in_s = not in_s
        elif ch == '"' and not in_s:
            in_d = not in_d
        elif ch in "[{" and not in_s and not in_d:
            depth += 1
        elif ch in "]}" and not in_s and not in_d and depth:
            depth -= 1
        if ch == "," and not in_s and not in_d and depth == 0:
            parts.append("".join(buf))
            buf = []
            continue
        buf.append(ch)
    parts.append("".join(buf))
    return parts


def _parse_quoted(raw: str, line_no: int) -> str:
    quote = raw[0]
    if quote not in "'\"" or len(raw) < MIN_QUOTED or raw[-1] != quote:
        raise YamlError(line_no, "unterminated quoted string")
    inner = raw[1:-1]
    if quote == "'":
        return inner.replace("''", "'")
    out: list[str] = []
    i = 0
    while i < len(inner):
        ch = inner[i]
        if ch != "\\":
            out.append(ch)
            i += 1
            continue
        if i + 1 >= len(inner):
            break
        nxt = inner[i + 1]
        out.append(ESCAPES.get(nxt, nxt))
        i += 2
    return "".join(out)


def parse_yaml(text: str) -> tuple[Any, Locations]:
    """Parses `text`. Returns the value and the line of each path in it."""
    return YamlParser(text).parse()


def _drop_newline(text: str) -> str:
    if text.startswith("\r\n"):
        return text[2:]
    if text.startswith("\n"):
        return text[1:]
    return text


def split_frontmatter(text: str) -> tuple[str | None, str, int]:
    """Splits a Markdown file into its frontmatter, its body and the line of the body.

    The frontmatter is `None` when the file has none.
    """
    if not text.startswith("---"):
        return None, text, 1
    rest = text[3:]
    if not rest.startswith(("\r\n", "\n")):
        return None, text, 1
    rest = _drop_newline(rest)
    match = re.search(r"(?m)^---[ \t]*\r?$", rest)
    if not match:
        return None, text, 1
    frontmatter = rest[: match.start()]
    body = _drop_newline(rest[match.end() :])
    return frontmatter, body, len(frontmatter.splitlines()) + FRONTMATTER_FENCES + 1
