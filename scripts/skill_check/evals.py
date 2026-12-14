"""Checks of the eval cases of a skill: the case file, the prompt, the graders and the files."""

from pathlib import Path
from typing import Any

from skill_check.constants import FILES_REF_RE
from skill_check.constants import GRADER_NAME_RE
from skill_check.files import line_of
from skill_check.files import loc
from skill_check.report import Report
from skill_check.yaml_subset import Locations

CASE_KEYS = ("schema_version", "name", "expected_outcome")
PROMPT_KEYS = ("tags", "max_turns", "timeout_seconds")
GRADER_KEYS = ("type", "focus", "weight")
DEFAULT_SCRIPT = "place-files.sh"


def _missing_keys(
    report: Report, path: Path, data: dict[str, Any], locs: Locations, keys: tuple[str, ...]
) -> None:
    for key in keys:
        if key not in data or data[key] in (None, ""):
            report.add(path, loc(locs, key), f"missing {key}")


def check_evals(report: Report, skill_dir: Path) -> None:
    """Checks each case in the `evals` directory of a skill."""
    evals = skill_dir / "evals"
    if not evals.is_dir():
        return
    for case_dir in sorted(p for p in evals.iterdir() if p.is_dir()):
        _check_eval_case(report, case_dir)


def _check_case_yaml(report: Report, case_dir: Path) -> Any:
    """Checks `case.yaml`. Returns the scaffold script that it names, if any."""
    case_yaml = case_dir / "case.yaml"
    text = report.read(case_yaml)
    if text is None:
        return None
    data, locs = report.load_yaml(case_yaml, text)
    if not isinstance(data, dict):
        if data is not None:
            report.add(case_yaml, 1, "case.yaml must be a mapping")
        return None
    _missing_keys(report, case_yaml, data, locs, CASE_KEYS)
    name = data.get("name")
    if isinstance(name, str) and name != case_dir.name:
        report.add(
            case_yaml,
            loc(locs, "name"),
            f"name {name!r} must equal the folder name {case_dir.name!r}",
        )
    context = data.get("context")
    return context.get("scaffold_script") if isinstance(context, dict) else None


def _check_prompt(report: Report, case_dir: Path) -> None:
    prompt = case_dir / "prompt.md"
    text = report.read(prompt)
    if text is None:
        return
    front = report.load_frontmatter(prompt, text)
    if isinstance(front.data, dict):
        _missing_keys(report, prompt, front.data, front.locs, PROMPT_KEYS)


def _check_scaffold(report: Report, case_dir: Path, scaffold: Any) -> None:
    script_name = scaffold if isinstance(scaffold, str) else None
    script_path = case_dir / (script_name or DEFAULT_SCRIPT)
    if script_name and not script_path.is_file():
        report.add(case_dir / script_name, 1, "missing file")
    elif script_path.is_file():
        _check_place_files(report, script_path, case_dir / "files")


def _check_eval_case(report: Report, case_dir: Path) -> None:
    scaffold = _check_case_yaml(report, case_dir)
    _check_prompt(report, case_dir)
    graders_dir = case_dir / "graders"
    if graders_dir.is_dir():
        _check_graders(report, graders_dir)
    else:
        report.add(graders_dir, 1, "missing graders directory")
    _check_scaffold(report, case_dir, scaffold)


def _check_graders(report: Report, graders_dir: Path) -> None:
    files = sorted(p for p in graders_dir.iterdir() if p.is_file())
    if not files:
        report.add(graders_dir, 1, "no grader files")
        return
    numbers: list[int] = []
    for path in files:
        match = GRADER_NAME_RE.match(path.name)
        if not match:
            report.add(path, 1, "grader filename must be NN-slug.md with a leading number")
            continue
        numbers.append(int(match.group(1), 10))
        _check_grader_file(report, path)
    if numbers and sorted(numbers) != list(range(1, max(numbers) + 1)):
        found = ", ".join(f"{n:02d}" for n in sorted(numbers))
        report.add(graders_dir, 1, f"grader numbers are not contiguous (found {found})")


def _check_grader_file(report: Report, path: Path) -> None:
    text = report.read(path)
    if text is None:
        return
    front = report.load_frontmatter(path, text)
    if not isinstance(front.data, dict):
        return
    _missing_keys(report, path, front.data, front.locs, GRADER_KEYS)
    if not front.body.strip():
        report.add(path, 1, "grader body is empty")


def _check_place_files(report: Report, script: Path, files_dir: Path) -> None:
    text = report.read(script)
    if text is None:
        return
    refs = [
        (match.group(1), line_of(text, match.start()))
        for match in FILES_REF_RE.finditer(text)
        if match.group(1) not in (".", "..")
    ]
    if refs and not files_dir.is_dir():
        report.add(files_dir, 1, "missing files/ directory")
        return
    for rel_path, line in refs:
        if not (files_dir / rel_path).is_file():
            report.add(script, line, f"references {rel_path}, which is not under files/")
