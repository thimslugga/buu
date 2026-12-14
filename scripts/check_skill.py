#!/usr/bin/env python3
"""Check skill frontmatter, links, eval cases, and plugin manifests.

Usage: check_skill.py [ROOT] [--json]

The checks are in the `skill_check` package next to this file. Python standard
library only. Exit 1 on any error. Warnings do not fail.
"""

import sys

from skill_check.cli import main

if __name__ == "__main__":
    sys.exit(main())
