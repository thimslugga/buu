# Requests for comments

Use the [RFC template](TEMPLATE.md) to open a design question.
The [contributor workflow](../DEVELOPMENT.md#proposals-and-decisions)
explains how to move a proposal through review.

<!-- rumdl-disable MD060 -->
<!-- BEGIN INDEX: edit by hand -->

## Open

| ID | Title | Status | Updated | Reviewers |
|----|-------|--------|---------|-----------|
| [0017](0017-mcp-command.md) | Add a command to manage the MCP servers | draft | 2026-12-20 | thimslugga |
| [0018](0018-skills-command.md) | Add a /skills command | draft | 2026-12-20 | thimslugga |
| [0021](0021-init-command.md) | Add an /init command | draft | 2026-12-20 | thimslugga |
| [0005](0005-fallback-model.md) | Switch to a fallback model after the main model fails | draft | 2026-12-12 | thimslugga |
| [0013](0013-start-banner.md) | Show a banner at the start of the interactive UI | draft | 2026-12-12 | thimslugga |

## Closed

| ID | Title | Status | Updated | Outcome |
|----|-------|--------|---------|---------|
| [0001](0001-models-picker.md) | List the models and select one with /models | approved | 2026-12-20 | Built as /models and the model picker. |
| [0002](0002-web-fetch-tool.md) | Turn on the web fetch tool | approved | 2026-12-20 | Built as the `web_fetch` tool with a guard for each host. |
| [0003](0003-config-command.md) | Add a command to view and change the configuration | approved | 2026-12-20 | Built as /config. |
| [0004](0004-web-search-tool.md) | Turn on the web search tool | approved | 2026-12-20 | Built as the `web_search` tool, off where buu cannot guard it. |
| [0006](0006-agent-command.md) | Switch the agent profile inside a session | approved | 2026-12-20 | Built as /agent. |
| [0007](0007-export-command.md) | Export a session to a Markdown file | approved | 2026-12-20 | Built as /export. |
| [0008](0008-file-mentions.md) | Complete file paths after an at sign in the input box | approved | 2026-12-20 | Built as @ file completion. |
| [0009](0009-project-commands.md) | Load slash commands from the project and list them | approved | 2026-12-20 | Built as project slash commands with completion. |
| [0010](0010-lsp-diagnostics.md) | Show the model the diagnostics of language servers | approved | 2026-12-20 | Built as LSP diagnostics in the results of write and edit. |
| [0011](0011-goal-command.md) | Work until a goal is met | approved | 2026-12-20 | Built as /goal. |
| [0012](0012-btw-command.md) | Send a note to the agent during a run | approved | 2026-12-20 | Built as /btw. |
| [0014](0014-syntax-tools.md) | Give the model tree-sitter tools and a syntax check | approved | 2026-12-20 | Built as the outline, `find_symbol` and `get_symbol` tools and the syntax check. |
| [0015](0015-ponytail-mode.md) | Add a built-in ponytail mode | approved | 2026-12-20 | Built as /ponytail with a session level and a default level. |
| [0019](0019-effort-command.md) | Add an /effort command | approved | 2026-12-20 | Built as /effort. |
| [0020](0020-side-question.md) | Answer a side question in a separate context with /btw | approved | 2026-12-20 | built: /btw asks a side question, and the note feature is removed |
| [0016](0016-integrated-terminal.md) | Add an integrated terminal to the interactive UI | approved | 2026-12-20 | built, with `Ctrl-T` and `/terminal` for a shell panel, and ADR-0003 for the crates |
| [0022](0022-dogwood-policies.md) | Load Dogwood policies | approved | 2026-12-23 | Built as `.dw` files for `--policy`, with [ADR-0004](../decisions/0004-dogwood-policies.md) for the engine. |

<!-- END INDEX -->
<!-- rumdl-enable MD060 -->
