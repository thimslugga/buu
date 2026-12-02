# Phase 0 findings (strands-harness 0.1.0, strands 0.1.0)

Source: crate source in the cargo registry (`strands-harness-0.1.0/src/agent.rs`,
`types.rs`, `config.rs`). Build checked with Rust 1.99.1; `buu` compiles with both
crates pinned to `=0.1.0`. Not yet run against a model (no credentials in the
environment).

## Verified

| Question                   | Answer                                                                                                                                                     |
| -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Built-in tools             | `shell`, `read`, `write`, `edit`, `web_fetch`, `web_search`, `programmatic_tool_caller`, `subagent` (`BuiltinToolName`). Pi's four are all present.        |
| Turn built-ins off or trim | `builtin_tools`: a list pins exactly those tools (an empty list disables all), and a `BuiltinToolsConfig` edits the defaults.                              |
| Replace a built-in         | Drop it via `builtin_tools`, then add the replacement with `tools(..)`. A name collision fails at construction.                                            |
| System prompt              | `system_prompt` replaces the harness prompt and `instructions`. `instructions` appends a block after the harness contract.                                 |
| `AGENTS.md`                | Loaded by the default `environment` builtin plugin, which injects platform, date, cwd and the project `AGENTS.md` before each user turn.                   |
| Skills                     | `skills` option. The default is `./.agent/skills` if it exists. A consumer `AgentSkills` plugin overrides it.                                              |
| Sessions                   | On by default, random 8-hex id under `./.agent/sessions`. `session` option or `session_manager` overrides.                                                 |
| Memory                     | On by default under `./.agent/memory`. Call `Agent::shutdown` to persist pending extraction.                                                               |
| MCP                        | `mcp_servers`: path to a JSON file or inline map. Needs the `mcp` feature. Tools are prefixed with the server name.                                        |
| Approval                   | `interventions` accepts the presets `"ask"` and `"smart"`, a natural-language policy, a `.cedar` file, or a handler. Off by default. Subagents inherit it. |
| Model strings              | `"provider/name"` or a bare Bedrock id. The default is Bedrock Opus 5.5. The `effort` option controls reasoning.                                           |
| Extension points           | `plugins(..)` (SDK `Plugin` trait), `tools(..)`, `sandbox`, `storage`, `conversation_manager`, `retry_strategy`, `tool_executor`.                          |

## Still open

- Session branching and tree navigation: no API seen yet. Treat as stretch.
- Exact hook events a plugin can intercept (read the SDK `Plugin` trait).
- Whether the `mcp` feature is on by default.
- Size and tone of the default harness prompt (needs a run, or read `prompt.rs`).

## Effect on the plan

- Decision 1 holds: build on `strands-harness`. No custom read, write, edit or
  bash tools are needed in Phase 1; configure the built-ins instead.
- Use `system_prompt` for a short pi-style prompt, and `builtin_tools` to
  start with `[shell, read, write, edit]` only.
- Approval policy (Phase 6) can use `interventions` rather than custom code.

## Spike result

Ran `buu` (quickstart with `anthropic/claude-opus-5-5`) with `ANTHROPIC_API_KEY`
loaded from `~/.config/buu/env`. It streamed a reply and called the `shell` tool
successfully. Phase 0 exit check met. Creates `.agent/` in the working directory
(sessions, memory). Keep it out of git.
