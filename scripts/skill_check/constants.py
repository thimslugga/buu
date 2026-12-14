"""The limits, the patterns and the schema names that the checks use."""

import re

ALLOWED_FRONTMATTER = {
    "name",
    "description",
    "license",
    "compatibility",
    "metadata",
    "allowed-tools",
}

MAX_NAME = 64
MAX_DESC = 1024
MAX_COMPAT = 500
MAX_BODY_LINES = 500

NAME_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
SEMVER_RE = re.compile(
    r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)"
    r"(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?"
    r"(?:\+([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?$"
)
MD_LINK_RE = re.compile(r"!?\[[^\]]*\]\(([^)]+)\)")
IMG_SRC_RE = re.compile(r"<img\b[^>]*\bsrc=['\"]([^'\"]+)['\"]", re.IGNORECASE)
REF_DEF_RE = re.compile(r"^[ \t]*\[([^\]]+)\]:\s+(\S+)", re.MULTILINE)
REF_MENTION_RE = re.compile(r"(?<![A-Za-z0-9._-])references/([A-Za-z0-9._-]+(?:/[A-Za-z0-9._-]+)*)")
FILES_REF_RE = re.compile(r"files/([A-Za-z0-9._-]+(?:/[A-Za-z0-9._-]+)*)")
GRADER_NAME_RE = re.compile(r"^(\d+)-.+\.md$")
HEADING_RE = re.compile(r"^## \[([^\]]+)\]")
CHANGELOG_LINK_RE = re.compile(r"^\[([^\]]+)\]:\s+(\S+)")
SCHEME_RE = re.compile(r"^[a-zA-Z][a-zA-Z0-9+.-]*:")
PORTABLE_NAME_RE = re.compile(r"^(?!.*(?:--|\.\.))[a-z0-9](?:[a-z0-9.-]*[a-z0-9])?$")
HEX_COLOR_RE = re.compile(r"^#[0-9a-fA-F]{6}$")

# The portable plugin.json read by Kiro, Pi, Codex and the ChatGPT / Codex Plugins
# Directory. Limits are from developers.openai.com/plugins/deploy/submission;
# the four URLs are required by the directory's upload check.
AGENT_PLUGINS_SCHEMA = "https://agent-plugins.org/schemas/1.0.0/plugin.schema.json"

# mcp.json, the plugin's MCP server declaration. A public submission needs one
# remote server with no headers, and its first review needs exactly 5 positive
# and 3 negative test cases in extensions.com.openai.review.test_cases.
MCP_SCHEMA = "https://agent-plugins.org/schemas/1.0.0/mcp.schema.json"

PORTABLE_KEYS = {
    "$schema",
    "name",
    "version",
    "description",
    "author",
    "homepage",
    "repository",
    "license",
    "keywords",
    "extensions",
}

OPENAI_TEXT_LIMITS = (
    ("displayName", 30),
    ("shortDescription", 30),
    ("longDescription", 4000),
    ("developerName", 80),
    ("category", 80),
)
OPENAI_URL_KEYS = ("websiteURL", "supportURL", "privacyPolicyURL", "termsOfServiceURL")
OPENAI_ICON_KEYS = ("composerIcon", "logo", "composerIconDark", "logoDark")
OPENAI_REQUIRED_ICONS = ("composerIcon", "logo")
OPENAI_IMAGE_SUFFIXES = {".png", ".jpg", ".jpeg", ".webp", ".svg"}
OPENAI_MAX_IMAGE_BYTES = 5 * 1024 * 1024

REVIEW_CASE_COUNTS = (("positive", 5), ("negative", 3))
REVIEW_CASE_FIELDS = {
    "positive": ("description", "prompt", "tools_triggered", "expected_behavior"),
    "negative": ("description", "prompt"),
}

MIN_ICON_SIDE = 48
MAX_CAPABILITIES = 20
MAX_CAPABILITY = 120
MAX_PROMPTS = 3
MAX_PROMPT = 128

# The first eight bytes of a PNG file, and the length of the header that has the size.
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
PNG_HEADER_LEN = 24
