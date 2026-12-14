"""The checks of a whole repository."""

from pathlib import Path

from skill_check.docs import check_doc_links
from skill_check.plugin import check_changelog
from skill_check.plugin import check_plugin_files
from skill_check.plugin import check_portable_plugin
from skill_check.report import Problem
from skill_check.report import Report
from skill_check.skill import check_skill


def skill_dirs(root: Path) -> list[Path]:
    """The directories under `skills` that have a `SKILL.md`."""
    base = root / "skills"
    if not base.is_dir():
        return []
    return [
        child
        for child in sorted(base.iterdir())
        if child.is_dir() and (child / "SKILL.md").is_file()
    ]


def check_repo(root: Path) -> list[Problem]:
    """Runs each check on the repository at `root`. Returns the problems, in output order."""
    report = Report(Path(root))
    base = report.root
    name, version = check_plugin_files(
        report,
        base / ".claude-plugin" / "plugin.json",
        base / ".claude-plugin" / "marketplace.json",
    )
    if version:
        check_changelog(report, base / "CHANGELOG.md", version)
    portable = base / "plugin.json"
    if portable.is_file():
        check_portable_plugin(report, portable, name, version)
    skills = skill_dirs(base)
    if not skills:
        report.add(base / "skills", 1, "no SKILL.md found under skills/")
    readme = base / "README.md"
    if readme.is_file():
        text = report.read(readme)
        if text is not None:
            check_doc_links(report, readme, text, skills)
    else:
        report.add(readme, 1, "missing file")
    for skill_dir in skills:
        check_skill(report, skill_dir)
    return report.sorted_problems()
