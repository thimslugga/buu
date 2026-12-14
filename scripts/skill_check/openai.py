"""Checks of the OpenAI interface block of the portable `plugin.json`."""

from pathlib import Path
from typing import Any

from skill_check.constants import HEX_COLOR_RE
from skill_check.constants import MAX_CAPABILITIES
from skill_check.constants import MAX_CAPABILITY
from skill_check.constants import MAX_PROMPT
from skill_check.constants import MAX_PROMPTS
from skill_check.constants import MIN_ICON_SIDE
from skill_check.constants import OPENAI_ICON_KEYS
from skill_check.constants import OPENAI_IMAGE_SUFFIXES
from skill_check.constants import OPENAI_MAX_IMAGE_BYTES
from skill_check.constants import OPENAI_REQUIRED_ICONS
from skill_check.constants import OPENAI_TEXT_LIMITS
from skill_check.constants import OPENAI_URL_KEYS
from skill_check.files import json_key_line
from skill_check.files import png_size
from skill_check.report import Report


def _check_text_limits(report: Report, path: Path, interface: dict[str, Any]) -> None:
    for key, limit in OPENAI_TEXT_LIMITS:
        value = interface.get(key)
        if not isinstance(value, str) or not value.strip():
            report.add(path, 1, f"interface.{key} is required")
        elif len(value) > limit:
            report.add(
                path,
                json_key_line(path, key),
                f"interface.{key} is {len(value)} characters; the limit is {limit}",
            )


def _check_urls(report: Report, path: Path, interface: dict[str, Any]) -> None:
    for key in OPENAI_URL_KEYS:
        value = interface.get(key)
        if value is None:
            report.add(path, 1, f"interface.{key} is required")
        elif not isinstance(value, str) or not value.startswith("https://"):
            report.add(path, json_key_line(path, key), f"interface.{key} must be an HTTPS URL")


def _check_capabilities(report: Report, path: Path, interface: dict[str, Any]) -> None:
    capabilities = interface.get("capabilities")
    if not isinstance(capabilities, list):
        report.add(path, 1, "interface.capabilities must be a list")
        return
    line = json_key_line(path, "capabilities")
    if len(capabilities) > MAX_CAPABILITIES:
        report.add(
            path,
            line,
            f"interface.capabilities has {len(capabilities)} items; "
            f"the limit is {MAX_CAPABILITIES}",
        )
    for item in capabilities:
        if not isinstance(item, str) or len(item) > MAX_CAPABILITY:
            report.add(
                path,
                line,
                f"each capability must be a string of at most {MAX_CAPABILITY} characters",
            )


def _prompts_ok(prompts: Any) -> bool:
    if not isinstance(prompts, list) or len(prompts) > MAX_PROMPTS:
        return False
    if len(set(map(str, prompts))) != len(prompts):
        return False
    return all(isinstance(p, str) and len(p) <= MAX_PROMPT for p in prompts)


def _check_default_prompts(report: Report, path: Path, interface: dict[str, Any]) -> None:
    prompts = interface.get("defaultPrompt")
    if prompts is None:
        return
    if isinstance(prompts, str):
        prompts = [prompts]
    if not _prompts_ok(prompts):
        report.add(
            path,
            json_key_line(path, "defaultPrompt"),
            f"interface.defaultPrompt must be up to {MAX_PROMPTS} unique strings of at "
            f"most {MAX_PROMPT} characters",
        )


def _check_colors(report: Report, path: Path, interface: dict[str, Any]) -> None:
    for key in ("brandColor", "brandColorDark"):
        value = interface.get(key)
        if value is not None and (not isinstance(value, str) or not HEX_COLOR_RE.match(value)):
            report.add(path, json_key_line(path, key), f"interface.{key} must be #RRGGBB")


def _check_icon(report: Report, path: Path, key: str, value: Any) -> None:
    line = json_key_line(path, key)
    if not isinstance(value, str) or not value.startswith("./"):
        report.add(path, line, f"interface.{key} must be a ./ path in the plugin")
        return
    image = (path.parent / value).resolve()
    if path.parent.resolve() not in image.parents or not image.is_file():
        report.add(path, line, f"interface.{key}: {value} not found")
        return
    if image.suffix.lower() not in OPENAI_IMAGE_SUFFIXES:
        report.add(path, line, f"interface.{key} must be PNG, JPEG, WebP, or SVG")
    if image.stat().st_size > OPENAI_MAX_IMAGE_BYTES:
        report.add(path, line, f"interface.{key} is larger than 5 MiB")
    size = png_size(image)
    if size is not None:
        width, height = size
        if width != height or width < MIN_ICON_SIDE:
            what = f"{width}x{height}; icons must be square and at least {MIN_ICON_SIDE}px"
            report.add(path, line, f"interface.{key} is {what}")


def _check_icons(report: Report, path: Path, interface: dict[str, Any]) -> None:
    for key in OPENAI_ICON_KEYS:
        value = interface.get(key)
        if value is not None:
            _check_icon(report, path, key, value)
        elif key in OPENAI_REQUIRED_ICONS:
            report.add(path, 1, f"interface.{key} is required")


def check_interface(report: Report, path: Path, interface: dict[str, Any]) -> None:
    """Checks the text, the URLs, the capabilities, the prompts, the colors and the icons."""
    _check_text_limits(report, path, interface)
    _check_urls(report, path, interface)
    _check_capabilities(report, path, interface)
    _check_default_prompts(report, path, interface)
    _check_colors(report, path, interface)
    _check_icons(report, path, interface)
