"""Checks of the links in Markdown files and of the references that no file links to."""

from collections.abc import Iterator, Sequence
from pathlib import Path

from skill_check.constants import IMG_SRC_RE
from skill_check.constants import MD_LINK_RE
from skill_check.constants import REF_DEF_RE
from skill_check.constants import REF_MENTION_RE
from skill_check.files import is_relative
from skill_check.files import line_of
from skill_check.files import normalize_url
from skill_check.report import Report

# Each pattern, and the group that holds the target of the link.
LINK_PATTERNS = ((MD_LINK_RE, 1), (IMG_SRC_RE, 1), (REF_DEF_RE, 2))


def _reference_hit(target: Path, skill_dirs: Sequence[Path]) -> Path | None:
    """`target` resolved, when it lies in the `references` directory of a skill."""
    resolved = target.resolve()
    for skill_dir in skill_dirs:
        if resolved.is_relative_to((skill_dir / "references").resolve()):
            return resolved
    return None


def _relative_links(text: str) -> Iterator[tuple[str, int]]:
    """Each link to a file of the repository, with its line."""
    for pattern, group in LINK_PATTERNS:
        for match in pattern.finditer(text):
            url = normalize_url(match.group(group))
            if url and is_relative(url):
                yield url, line_of(text, match.start())


def _check_link(report: Report, path: Path, url: str, line: int) -> Path | None:
    """Checks one link. Returns the resolved target when the file exists."""
    target = (path.parent / url).resolve()
    if not target.is_file():
        report.add(path, line, f"broken link {url}")
        return None
    return target


def _find_mention(path: Path, mention: str, skill_dirs: Sequence[Path]) -> Path | None:
    candidates = [path.parent / mention, *(skill_dir / mention for skill_dir in skill_dirs)]
    return next((c.resolve() for c in candidates if c.is_file()), None)


def check_doc_links(
    report: Report, path: Path, text: str, skill_dirs: Sequence[Path]
) -> list[Path]:
    """Checks the links of a file. Returns the reference files that it links to."""
    resolved: list[Path] = []
    for url, line in _relative_links(text):
        target = _check_link(report, path, url, line)
        hit = _reference_hit(target, skill_dirs) if target else None
        if hit is not None:
            resolved.append(hit)
    for match in REF_MENTION_RE.finditer(text):
        mention = "references/" + match.group(1)
        found = _find_mention(path, mention, skill_dirs)
        if found is None:
            report.add(path, line_of(text, match.start()), f"broken link {mention}")
        else:
            resolved.append(found)
    return resolved


def check_orphans(report: Report, skill_dir: Path, mentioned: Sequence[Path]) -> None:
    """Checks that each file in `references` is linked from `SKILL.md`."""
    ref_dir = skill_dir / "references"
    if not ref_dir.is_dir():
        return
    linked = {p.resolve() for p in mentioned}
    for child in sorted(ref_dir.rglob("*")):
        if child.is_file() and child.resolve() not in linked:
            name = child.relative_to(skill_dir).as_posix()
            report.add(child, 1, f"orphan reference {name}; not linked from SKILL.md")
