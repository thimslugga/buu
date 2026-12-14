"""Checks of one skill: its frontmatter, its body, its links and its evals."""

from pathlib import Path
from typing import Any

from skill_check.constants import ALLOWED_FRONTMATTER
from skill_check.constants import MAX_BODY_LINES
from skill_check.constants import MAX_COMPAT
from skill_check.constants import MAX_DESC
from skill_check.constants import MAX_NAME
from skill_check.constants import NAME_RE
from skill_check.docs import check_doc_links
from skill_check.docs import check_orphans
from skill_check.evals import check_evals
from skill_check.files import loc
from skill_check.report import Report
from skill_check.yaml_subset import Locations


def _check_name(
    report: Report, skill_md: Path, skill_dir: Path, data: dict[str, Any], locs: Locations
) -> None:
    if "name" not in data:
        report.add(skill_md, 1, "missing name")
        return
    name = data["name"]
    line = loc(locs, "name")
    if not isinstance(name, str) or not name.strip():
        report.add(skill_md, line, "name must be a non-empty string")
        return
    if len(name) > MAX_NAME:
        report.add(skill_md, line, f"name exceeds {MAX_NAME} characters ({len(name)})")
    if not NAME_RE.match(name):
        report.add(skill_md, line, f"name {name!r} must be lowercase letters, digits, and hyphens")
    if name != skill_dir.name:
        report.add(skill_md, line, f"name {name!r} must equal the folder name {skill_dir.name!r}")


def _check_description(
    report: Report, skill_md: Path, data: dict[str, Any], locs: Locations
) -> None:
    if "description" not in data:
        report.add(skill_md, 1, "missing description")
        return
    desc = data["description"]
    line = loc(locs, "description")
    if not isinstance(desc, str) or not desc.strip():
        report.add(skill_md, line, "description must be a non-empty string")
    elif len(desc) > MAX_DESC:
        report.add(skill_md, line, f"description exceeds {MAX_DESC} characters ({len(desc)})")


def _check_compatibility(
    report: Report, skill_md: Path, data: dict[str, Any], locs: Locations
) -> None:
    if "compatibility" not in data:
        return
    compat = data["compatibility"]
    line = loc(locs, "compatibility")
    if not isinstance(compat, str):
        report.add(skill_md, line, "compatibility must be a string")
    elif len(compat) > MAX_COMPAT:
        report.add(skill_md, line, f"compatibility exceeds {MAX_COMPAT} characters ({len(compat)})")


def _check_frontmatter(
    report: Report, skill_md: Path, skill_dir: Path, data: dict[str, Any], locs: Locations
) -> None:
    extra = sorted(set(data) - ALLOWED_FRONTMATTER)
    if extra:
        plural = "s" if len(extra) > 1 else ""
        report.add(
            skill_md, loc(locs, extra[0]), f"unknown frontmatter key{plural}: {', '.join(extra)}"
        )
    _check_name(report, skill_md, skill_dir, data, locs)
    _check_description(report, skill_md, data, locs)
    _check_compatibility(report, skill_md, data, locs)


def check_skill(report: Report, skill_dir: Path) -> None:
    """Checks `SKILL.md` of a skill, the links in it, its references and its evals."""
    skill_md = skill_dir / "SKILL.md"
    text = report.read(skill_md)
    if text is None:
        return
    front = report.load_frontmatter(skill_md, text)
    if front.data is not None:
        _check_frontmatter(report, skill_md, skill_dir, front.data, front.locs)
    body_lines = front.body.splitlines()
    if len(body_lines) > MAX_BODY_LINES:
        report.add(
            skill_md,
            front.body_start,
            f"SKILL.md body has {len(body_lines)} lines (spec guidance is {MAX_BODY_LINES})",
            level="warning",
        )
    mentioned = check_doc_links(report, skill_md, text, [skill_dir])
    check_orphans(report, skill_dir, mentioned)
    check_evals(report, skill_dir)
