"""The problems that the checks find, and the helper that collects them."""

from collections.abc import Sequence
from dataclasses import asdict
from dataclasses import dataclass
import json
from pathlib import Path
from typing import Any, NamedTuple

from skill_check.yaml_subset import Locations
from skill_check.yaml_subset import parse_yaml
from skill_check.yaml_subset import split_frontmatter
from skill_check.yaml_subset import YamlError


@dataclass(frozen=True)
class Problem:
    """One finding: a file, a line, a level (`error` or `warning`) and a message."""

    path: str
    line: int
    level: str
    message: str


class Frontmatter(NamedTuple):
    """A Markdown file split into its parsed frontmatter and its body."""

    data: dict[str, Any] | None
    locs: Locations
    body: str
    body_start: int


def rel(root: Path, path: Path) -> str:
    """`path` relative to `root`, or as it is when it lies outside."""
    try:
        return path.resolve().relative_to(root.resolve()).as_posix()
    except ValueError:
        return path.as_posix()


def format_problem(problem: Problem) -> str:
    """The text line for a problem."""
    prefix = "warning: " if problem.level == "warning" else ""
    return f"{problem.path}:{problem.line}: {prefix}{problem.message}"


def _counts(problems: Sequence[Problem]) -> tuple[int, int]:
    errors = sum(1 for p in problems if p.level == "error")
    warnings = sum(1 for p in problems if p.level == "warning")
    return errors, warnings


def summary_line(problems: Sequence[Problem]) -> str:
    """The last line of the text output: the count of errors and warnings."""
    errors, warnings = _counts(problems)
    err_word = "error" if errors == 1 else "errors"
    warn_word = "warning" if warnings == 1 else "warnings"
    return f"{errors} {err_word}, {warnings} {warn_word}"


def problems_to_json(problems: Sequence[Problem]) -> dict[str, Any]:
    """The JSON form of the problems."""
    errors, warnings = _counts(problems)
    return {
        "ok": errors == 0,
        "error_count": errors,
        "warning_count": warnings,
        "summary": summary_line(problems),
        "problems": [asdict(p) for p in problems],
    }


class Report:
    """Collects the problems of one run, and reads the files that the checks need."""

    def __init__(self, root: Path) -> None:
        """Takes the repository root."""
        self.root = root.resolve()
        self.problems: list[Problem] = []

    def add(self, path: Path, line: int, message: str, level: str = "error") -> None:
        """Records a problem. A line below 1 counts as line 1."""
        self.problems.append(Problem(rel(self.root, path), max(1, line), level, message))

    def sorted_problems(self) -> list[Problem]:
        """The problems in the order of the output."""
        return sorted(self.problems, key=lambda p: (p.path, p.line, p.level, p.message))

    def read(self, path: Path) -> str | None:
        """The text of a file, or `None` with a problem when it cannot be read."""
        if not path.is_file():
            self.add(path, 1, "missing file")
            return None
        try:
            text = path.read_text(encoding="utf-8")
        except OSError as exc:
            self.add(path, 1, f"cannot read file: {exc}")
            return None
        return text.removeprefix("\ufeff")

    def load_json(self, path: Path) -> Any:
        """The parsed JSON of a file, or `None` with a problem."""
        text = self.read(path)
        if text is None:
            return None
        try:
            return json.loads(text)
        except json.JSONDecodeError as exc:
            self.add(path, exc.lineno or 1, f"JSON: {exc.msg}")
            return None

    def load_yaml(self, path: Path, text: str) -> tuple[Any, Locations]:
        """The parsed YAML of `text`, or `None` with a problem."""
        try:
            return parse_yaml(text)
        except YamlError as exc:
            self.add(path, exc.line, f"YAML: {exc.message}")
            return None, {}

    def load_frontmatter(self, path: Path, text: str) -> Frontmatter:
        """The frontmatter of a Markdown file, with its lines in the file."""
        fm_text, body, body_start = split_frontmatter(text)
        if fm_text is None:
            self.add(path, 1, "missing YAML frontmatter")
            return Frontmatter(None, {}, body, 1)
        data, locs = self.load_yaml(path, fm_text)
        if data is None:
            return Frontmatter(None, {}, body, body_start)
        if not isinstance(data, dict):
            self.add(path, 1, "frontmatter must be a mapping")
            return Frontmatter(None, {}, body, body_start)
        # The frontmatter starts below the opening `---` line.
        return Frontmatter(data, {key: line + 1 for key, line in locs.items()}, body, body_start)
