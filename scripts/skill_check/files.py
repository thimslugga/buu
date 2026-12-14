"""Small helpers for the paths, the URLs and the files that the checks read."""

from pathlib import Path
import re

from skill_check.constants import PNG_HEADER_LEN
from skill_check.constants import PNG_SIGNATURE
from skill_check.constants import SCHEME_RE
from skill_check.yaml_subset import Locations


def loc(locs: Locations, *keys: str, default: int = 1) -> int:
    """The line of a key path, or `default`."""
    return locs.get(keys, default)


def line_of(text: str, offset: int) -> int:
    """The 1-based line of a character offset."""
    return text[:offset].count("\n") + 1


def normalize_url(raw: str) -> str:
    """The path part of the target of a Markdown link."""
    raw = raw.strip()
    if raw.startswith("<") and ">" in raw:
        raw = raw[1 : raw.index(">")]
    else:
        parts = raw.split()
        raw = parts[0] if parts else raw
        raw = raw.strip("'\"")
    return raw.split("#", 1)[0].split("?", 1)[0]


def is_relative(url: str) -> bool:
    """True for a link to a file in the repository."""
    if not url or url.startswith(("#", "//")):
        return False
    return not SCHEME_RE.match(url)


def json_key_line(path: Path, key: str) -> int:
    """The line where a JSON file has `key`, or 1."""
    try:
        text = path.read_text(encoding="utf-8")
    except OSError:
        return 1
    match = re.search(rf'^\s*"{re.escape(key)}"\s*:', text, re.MULTILINE)
    return line_of(text, match.start()) if match else 1


def png_size(path: Path) -> tuple[int, int] | None:
    """Width and height from the header of a PNG file, or `None` for other formats."""
    try:
        with path.open("rb") as f:
            head = f.read(PNG_HEADER_LEN)
    except OSError:
        return None
    if len(head) < PNG_HEADER_LEN or head[:8] != PNG_SIGNATURE or head[12:16] != b"IHDR":
        return None
    return int.from_bytes(head[16:20], "big"), int.from_bytes(head[20:24], "big")
