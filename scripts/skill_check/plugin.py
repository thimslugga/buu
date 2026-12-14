"""Checks of the plugin manifests, the changelog and the MCP declaration."""

from pathlib import Path
from typing import Any

from skill_check.constants import AGENT_PLUGINS_SCHEMA
from skill_check.constants import CHANGELOG_LINK_RE
from skill_check.constants import HEADING_RE
from skill_check.constants import MCP_SCHEMA
from skill_check.constants import PORTABLE_KEYS
from skill_check.constants import PORTABLE_NAME_RE
from skill_check.constants import REVIEW_CASE_COUNTS
from skill_check.constants import REVIEW_CASE_FIELDS
from skill_check.constants import SEMVER_RE
from skill_check.files import json_key_line
from skill_check.openai import check_interface
from skill_check.report import Report


def _blank(value: Any) -> bool:
    return not isinstance(value, str) or not value.strip()


def _check_plugin_json(
    report: Report, path: Path, plugin: dict[str, Any]
) -> tuple[str | None, str | None]:
    """The name and the version of `.claude-plugin/plugin.json`, with their problems."""
    name = plugin.get("name")
    if _blank(name):
        report.add(path, 1, "missing name")
        name = None
    version = plugin.get("version")
    if not isinstance(version, str) or not version.strip():
        report.add(path, 1, "missing version")
        version = None
    elif not SEMVER_RE.match(version):
        report.add(path, json_key_line(path, "version"), f"version {version!r} is not semver")
    return name, version


def _check_marketplace(
    report: Report, path: Path, market: dict[str, Any], plugin_name: str
) -> None:
    market_name = market.get("name")
    if market_name != plugin_name:
        report.add(
            path,
            json_key_line(path, "name"),
            f"plugin name {market_name!r} does not match {plugin_name!r} in plugin.json",
        )
    plugins = market.get("plugins")
    if not isinstance(plugins, list) or not plugins:
        report.add(path, 1, "missing plugins list")
        return
    for i, entry in enumerate(plugins):
        if not isinstance(entry, dict):
            report.add(path, 1, f"plugins[{i}] must be a mapping")
        elif entry.get("name") != plugin_name:
            report.add(
                path,
                1,
                f"plugin name {entry.get('name')!r} does not match {plugin_name!r} in plugin.json",
            )


def check_plugin_files(
    report: Report, plugin_path: Path, market_path: Path
) -> tuple[str | None, str | None]:
    """Checks the two manifests of the plugin. Returns its name and version."""
    plugin = report.load_json(plugin_path)
    market = report.load_json(market_path)
    name = version = None
    if isinstance(plugin, dict):
        name, version = _check_plugin_json(report, plugin_path, plugin)
    if isinstance(market, dict) and name:
        _check_marketplace(report, market_path, market, name)
    return name, version if isinstance(version, str) else None


def _changelog_lines(text: str) -> tuple[dict[str, int], dict[str, tuple[str, int]]]:
    """The line of each `## [label]` heading, and the target and line of each `[label]: url`."""
    headings: dict[str, int] = {}
    links: dict[str, tuple[str, int]] = {}
    for i, line in enumerate(text.splitlines(), 1):
        if heading := HEADING_RE.match(line.strip()):
            headings[heading.group(1)] = i
        if link := CHANGELOG_LINK_RE.match(line):
            links[link.group(1)] = (link.group(2), i)
    return headings, links


def check_changelog(report: Report, path: Path, version: str) -> None:
    """Checks that the changelog has the current version and its compare links."""
    text = report.read(path)
    if text is None:
        return
    headings, links = _changelog_lines(text)
    # The heading of the released version, and the one for work that is not released.
    wanted = (("Unreleased", "[Unreleased]"), (version, f"[{version}]"))
    found = [(label, headings[label]) for label, _ in wanted if label in headings]
    if not found:
        report.add(path, 1, f"needs an [Unreleased] section or a [{version}] entry")
    for label, heading_line in found:
        if label not in links:
            what = (
                "[Unreleased] compare link is missing"
                if label == "Unreleased"
                else f"compare link for [{label}] is missing"
            )
            report.add(path, heading_line, what)
        elif version not in links[label][0]:
            report.add(path, links[label][1], f"compare links do not reference version {version}")


def check_portable_plugin(
    report: Report, path: Path, name: str | None, version: str | None
) -> None:
    """Checks the portable `plugin.json` at the root of the repository."""
    data = report.load_json(path)
    if not isinstance(data, dict):
        if data is not None:
            report.add(path, 1, "must be a JSON object")
        return
    _check_portable_fields(report, path, data, name, version)
    extensions = data.get("extensions")
    openai = extensions.get("com.openai") if isinstance(extensions, dict) else None
    if not isinstance(openai, dict):
        report.add(path, 1, "missing extensions.com.openai")
        return
    interface = openai.get("interface")
    if not isinstance(interface, dict):
        report.add(path, 1, "missing extensions.com.openai.interface")
        return
    check_interface(report, path, interface)
    mcp = path.parent / "mcp.json"
    has_mcp = mcp.is_file()
    if has_mcp:
        check_mcp_declaration(report, mcp)
    review = openai.get("review")
    if review is not None or has_mcp:
        check_review_cases(report, path, review, require_counts=has_mcp)


def _check_portable_fields(
    report: Report, path: Path, data: dict[str, Any], name: str | None, version: str | None
) -> None:
    for key in sorted(set(data) - PORTABLE_KEYS):
        report.add(path, json_key_line(path, key), f"key {key!r} is not in the schema")
    if data.get("$schema") != AGENT_PLUGINS_SCHEMA:
        report.add(path, json_key_line(path, "$schema"), f"$schema must be {AGENT_PLUGINS_SCHEMA}")
    portable_name = data.get("name")
    if not isinstance(portable_name, str) or not PORTABLE_NAME_RE.match(portable_name):
        report.add(path, json_key_line(path, "name"), f"name {portable_name!r} is not valid")
    elif name and portable_name != name:
        report.add(
            path,
            json_key_line(path, "name"),
            f"name {portable_name!r} does not match {name!r} in .claude-plugin/plugin.json",
        )
    if version and data.get("version") != version:
        report.add(
            path,
            json_key_line(path, "version"),
            f"version {data.get('version')!r} does not match {version!r} "
            "in .claude-plugin/plugin.json",
        )


def _check_mcp_server(report: Report, path: Path, name: str, server: Any) -> None:
    line = json_key_line(path, name)
    if not isinstance(server, dict):
        report.add(path, line, f"server {name!r} must be an object")
        return
    extra = sorted(set(server) - {"type", "url", "headers"})
    if extra:
        report.add(path, line, f"server {name!r} has unknown keys: {', '.join(extra)}")
    if server.get("type") != "streamable-http":
        report.add(path, line, f"server {name!r} must have type streamable-http")
    url = server.get("url")
    if not isinstance(url, str) or not url.startswith("https://"):
        report.add(path, line, f"server {name!r} url must be HTTPS")
    if server.get("headers"):
        report.add(
            path, line, f"server {name!r} must not set headers; public submission rejects them"
        )


def check_mcp_declaration(report: Report, path: Path) -> None:
    """Checks `mcp.json`: one remote server, over HTTPS, with no headers."""
    data = report.load_json(path)
    if not isinstance(data, dict):
        if data is not None:
            report.add(path, 1, "must be a JSON object")
        return
    extra = sorted(set(data) - {"$schema", "mcpServers"})
    if extra:
        report.add(path, 1, f"mcp.json has unknown keys: {', '.join(extra)}")
    if data.get("$schema") != MCP_SCHEMA:
        report.add(path, json_key_line(path, "$schema"), f"$schema must be {MCP_SCHEMA}")
    servers = data.get("mcpServers")
    if not isinstance(servers, dict) or len(servers) != 1:
        report.add(
            path, json_key_line(path, "mcpServers"), "mcpServers must declare exactly one server"
        )
        return
    for server_name, server in servers.items():
        _check_mcp_server(report, path, server_name, server)


def _check_review_kind(
    report: Report, path: Path, cases: dict[str, Any], kind: str, *, count: int | None
) -> None:
    """Checks one list of test cases. `count` is the number that the review needs, if any."""
    line = json_key_line(path, "review")
    items = cases.get(kind)
    if not isinstance(items, list):
        report.add(path, line, f"review.test_cases.{kind} must be a list")
        return
    if count is not None and len(items) != count:
        report.add(
            path,
            line,
            f"review.test_cases.{kind} has {len(items)} cases; review needs exactly {count}",
        )
    for index, item in enumerate(items, 1):
        fields = item if isinstance(item, dict) else {}
        missing = [key for key in REVIEW_CASE_FIELDS[kind] if _blank(fields.get(key))]
        if missing:
            report.add(
                path, line, f"review.test_cases.{kind}[{index}] is missing {', '.join(missing)}"
            )


def check_review_cases(report: Report, path: Path, review: Any, *, require_counts: bool) -> None:
    """Checks the review test cases that the first upload needs."""
    line = json_key_line(path, "review")
    cases = review.get("test_cases") if isinstance(review, dict) else None
    if not isinstance(cases, dict):
        report.add(path, line, "extensions.com.openai.review.test_cases is required with mcp.json")
        return
    for kind, count in REVIEW_CASE_COUNTS:
        _check_review_kind(report, path, cases, kind, count=count if require_counts else None)
