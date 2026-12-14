"""The command line: `check_skill.py [ROOT] [--json]`."""

import argparse
from collections.abc import Sequence
import json
from pathlib import Path
import sys

from skill_check.checker import check_repo
from skill_check.report import format_problem
from skill_check.report import Problem
from skill_check.report import problems_to_json
from skill_check.report import summary_line


def _print_problems(problems: Sequence[Problem], *, as_json: bool) -> None:
    if as_json:
        json.dump(problems_to_json(problems), sys.stdout, indent=2)
        sys.stdout.write("\n")
        return
    for problem in problems:
        sys.stdout.write(format_problem(problem) + "\n")
    sys.stdout.write(summary_line(problems) + "\n")


def main(argv: Sequence[str] | None = None) -> int:
    """Checks the repository and prints the problems. Returns 1 when there is an error."""
    parser = argparse.ArgumentParser(
        description="Check skill frontmatter, links, eval cases, and plugin manifests."
    )
    parser.add_argument(
        "root", nargs="?", default=".", help="repository root (default: current directory)"
    )
    parser.add_argument(
        "--json", dest="as_json", action="store_true", help="print findings as JSON"
    )
    args = parser.parse_args(argv)
    if Path(args.root).exists():
        problems = check_repo(Path(args.root))
    else:
        problems = [Problem(args.root, 1, "error", "path does not exist")]
    _print_problems(problems, as_json=args.as_json)
    return 1 if any(p.level == "error" for p in problems) else 0
