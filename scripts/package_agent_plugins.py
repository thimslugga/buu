#!/usr/bin/env python3
"""Build the ZIP uploaded to the ChatGPT / Codex Plugins Directory.

The package holds the portable plugin.json, the MCP server declaration
(mcp.json, when present), the skills and their references, the icon, and the
license. Eval cases stay out: they are test fixtures with planted bugs, not
instructions for the agent. The ZIP is reproducible, so the same commit always
builds the same bytes.

Python standard library only.
"""

import argparse
from collections.abc import Sequence
import json
from pathlib import Path
import sys
from typing import Any
import zipfile

REPO_ROOT = Path(__file__).resolve().parents[1]
TOP_LEVEL = ("plugin.json", "LICENSE", "PRIVACY.md")
# Packaged when present. OpenAI accepts an MCP server only in a plugin's first
# upload, so a package meant for review should include it.
OPTIONAL_TOP_LEVEL = ("mcp.json",)
ICON_KEYS = ("composerIcon", "logo", "composerIconDark", "logoDark")
EXCLUDED_DIRS = {"evals", "__pycache__"}
EXCLUDED_NAMES = {".DS_Store"}
# 1980-01-01, the earliest timestamp a ZIP entry can hold.
FIXED_TIME = (1980, 1, 1, 0, 0, 0)
# `rw-r--r--`, in the upper half of the attribute of a ZIP entry.
FILE_MODE = 0o644 << 16


def _skill_files(root: Path) -> set[Path]:
    """The files under `skills`, without the eval cases and the system files."""
    found = set()
    for path in (root / "skills").rglob("*"):
        relative = path.relative_to(root)
        if path.is_dir() or path.name in EXCLUDED_NAMES:
            continue
        if EXCLUDED_DIRS.intersection(relative.parts):
            continue
        found.add(relative)
    return found


def read_manifest(root: Path) -> dict[str, Any]:
    """The parsed `plugin.json` of the repository at `root`."""
    return json.loads((root / "plugin.json").read_text(encoding="utf-8"))


def package_files(root: Path) -> list[Path]:
    """Files to package, relative to `root`, in a stable order.

    Raises:
        FileNotFoundError: A file that the package needs is missing.
        KeyError: `plugin.json` has no interface block.
    """
    interface = read_manifest(root)["extensions"]["com.openai"]["interface"]
    files = {Path(name) for name in TOP_LEVEL}
    files.update(Path(name) for name in OPTIONAL_TOP_LEVEL if (root / name).is_file())
    files.update(Path(interface[key]) for key in ICON_KEYS if key in interface)
    files |= _skill_files(root)
    missing = sorted(str(f) for f in files if not (root / f).is_file())
    if missing:
        message = f"missing: {', '.join(missing)}"
        raise FileNotFoundError(message)
    return sorted(files, key=lambda f: f.as_posix())


def build(root: Path, out: Path) -> list[Path]:
    """Writes the ZIP to `out` and returns the files in it."""
    files = package_files(root)
    out.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for relative in files:
            info = zipfile.ZipInfo(relative.as_posix(), FIXED_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = FILE_MODE
            archive.writestr(info, (root / relative).read_bytes())
    return files


def main(argv: Sequence[str] | None = None) -> int:
    """Builds the package. Returns 1 when a file is missing."""
    parser = argparse.ArgumentParser(description=(__doc__ or "").splitlines()[0])
    parser.add_argument("--root", type=Path, default=REPO_ROOT, help="repository root")
    parser.add_argument(
        "--out",
        type=Path,
        help="output ZIP (default: dist/<name>-<version>.zip under the root)",
    )
    args = parser.parse_args(argv)
    root = args.root.resolve()
    try:
        manifest = read_manifest(root)
        out = args.out or root / "dist" / f"{manifest['name']}-{manifest['version']}.zip"
        files = build(root, out)
    except (OSError, ValueError, KeyError) as exc:
        sys.stderr.write(f"package-agent-plugins: {exc}\n")
        return 1
    sys.stdout.write(f"Wrote {out} ({len(files)} files)\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
