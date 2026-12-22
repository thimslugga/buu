<!-- rumdl-disable -->
<!-- Raw scratch notes, kept as written; the linter is off for this file. -->

## Strands agents and harness (Rust)

https://strandsagents.com/
https://github.com/strands-agents/harness-sdk
https://github.com/strands-agents/harness-sdk/blob/main/harness-rs/docs/DIVERGENCES.md
https://strandsagents.com/docs/user-guide/harness/versioning/
https://github.com/strands-agents/samples
https://crates.io/crates/strands-harness -  A batteries-included agent, built on the Strands Harness SDK.
https://crates.io/crates/strands - Strands Agents SDK for Rust: a model-driven approach to building AI agents
https://crates.io/crates/strands-macros -  A model-driven approach to building AI agents in Rust.
https://docs.rs/strands-harness
https://strandsagents.com/docs/user-guide/harness/
https://strandsagents.com/blog/strands-agents-rust-harness-sdk/


The built-in tools are shell, read, write, edit, web_fetch, web_search, programmatic_tool_caller, and subagent, all on by default. Pass a subset with the built-in-tools option to narrow the set, or an empty list to disable all built-ins and bring your own:

Add the crates and Tokio:

Terminal window

```bash
cargo add strands-harness strands
cargo add tokio --features macros,rt-multi-thread
```

Then create a harness and give it a task:

```rust
use strands_harness::{HarnessAgentOptions, create_harness};

#[tokio::main]
async fn main() -> strands::Result<()> {
    let mut agent = create_harness(
        HarnessAgentOptions::builder().model("bedrock/global.anthropic.claude-opus-5-5").build(),
    )
    .await?;
    agent
        .invoke("Research the top three vector databases, compare pricing and limits, and write it up in comparison.md")
        .await?;
    agent.shutdown().await
}
```

Run it with cargo run and the reply streams to your terminal.

## Bedrock

https://crates.io/crates/aws-sdk-bedrockruntime

## OpenAI

https://github.com/64bit/async-openai

## Anthropic

## Tokio

https://tokio.rs/

https://docs.rs/tokio/latest/tokio/

https://tokio.rs/tokio/tutorial

## GUI

- gpui: https://gpui.rs
- gpui-kit: https://gpui-kit.com
- libcosmic / iced: https://pop-os.github.io/libcosmic-book/; https://github.com/pop-os/libcosmic; https://pop-os.github.io/libcosmic/cosmic/
- xilem: https://github.com/linebender/xilem
- https://dioxuslabs.com/
- tauri: https://v2.tauri.app/

## TUI

- ratatui: https://ratatui.rs; https://crates.io/crates/ratatui
- https://github.com/ratatui/ratatui/tree/main/ratatui-widgets/examples
- ratatui-textarea
- ratatui-image
- ansi-to-tui

## Keyboard, Mouse and events

- crossterm

## Terminal Emulation

- vt100: https://docs.rs/vt100/latest/vt100/

## Characters

- unicode-width

## HTTP Requests

- reqwest: https://github.com/seanmonstar/reqwest

## llms.txt

- https://llmstxt.org/index.html
- https://llmstxt.org/nbdev.html

## Agent Skills

- https://agentskills.io/

## Agent Plugins

Agent Plugins is an open, vendor-neutral standard for packaging reusable components into portable plugins. Its version 1.0.0 specification defines a shared format for Agent Skills and MCP servers that compatible clients can discover and load consistently.

- https://github.com/agentplugins/agent-plugins-spec

https://agent-plugins.org/

## MCP

- https://github.com/modelcontextprotocol/rust-sdk
- https://modelcontextprotocol.io/docs/2026-07-28/getting-started/intro
- https://modelcontextprotocol.io/specification/2026-07-28/client/elicitation
- https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http
- https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio
- https://modelcontextprotocol.io/specification/2026-07-28/server/tools
- https://modelcontextprotocol.io/specification/2026-07-28/schema
- https://github.com/modelcontextprotocol/modelcontextprotocol/blob/main/schema/2026-07-28/schema.json
- https://github.com/modelcontextprotocol/registry/blob/main/docs/reference/api/openapi.yaml
- https://github.com/anthropics/claude-plugins-official/tree/main/plugins/mcp-server-dev
- https://github.com/anthropics/claude-plugins-official/tree/main/plugins/mcp-server-dev/skills

## OpenAPI

- https://github.com/OAI/OpenAPI-Specification/
- https://spec.openapis.org/oas/v3.2.0.html

## MCP Bundles

MCP Bundles (.mcpb) are zip archives containing a local MCP server and a manifest.json that describes the server and its capabilities. The format is spiritually similar to Chrome extensions (.crx) or VS Code extensions (.vsix), enabling end users to install local MCP servers with a single click.

- https://github.com/modelcontextprotocol/mcpb

## MCP Apps

- https://github.com/modelcontextprotocol/ext-apps/blob/main/specification/2026-01-26/apps.mdx
- https://modelcontextprotocol.io/extensions/apps/overview
- https://apps.extensions.modelcontextprotocol.io/api/

## LSP

- https://microsoft.github.io/language-server-protocol/
- https://microsoft.github.io/language-server-protocol/implementors/servers/
- https://microsoft.github.io/language-server-protocol/implementors/tools/
- https://microsoft.github.io/language-server-protocol/implementors/sdks/
- https://lsp-devtools.readthedocs.io/en/latest/

## ACP

- https://agentclientprotocol.com/
- https://crates.io/crates/agent-client-protocol
- https://github.com/agentclientprotocol/rust-sdk/blob/main/examples/agent.rs
- https://github.com/agentclientprotocol/rust-sdk/blob/main/examples/client.rs
- https://github.com/agentclientprotocol/codex-acp
- https://github.com/agentclientprotocol/claude-agent-acp

## A2A

- https://github.com/a2aproject/A2A
- https://a2a-protocol.org/latest/specification/
- https://a2a-protocol.org/latest/

## AG-UI

- https://github.com/ag-ui-protocol/ag-ui
- https://docs.ag-ui.com/agentic-protocols
- https://docs.ag-ui.com/introduction

## Harbor (Benchmarking)

- https://hub.harborframework.com/

## Monty (Python Runtime)

- https://github.com/pydantic/monty
- https://pydantic.dev/docs/monty/quickstart/rust/

## Strands Box

- https://github.com/strands-agents/box

## Strands Stash

- https://github.com/strands-agents/stash
- https://strandsagents.com/docs/user-guide/stash/integrations/strands-agents/
- https://strandsagents.com/blog/introducing-strands-stash/

## Strands Shell

- https://github.com/strands-agents/shell
- https://strandsagents.com/docs/user-guide/shell/

## Strands Agent SOPs

- https://github.com/strands-agents/agent-sop
-

## Strands DevTools

- https://github.com/strands-agents/devtools

## rig

- https://github.com/0xPlaygrounds/rig
- https://github.com/0xPlaygrounds/rig/blob/HEAD/docs/agent.md#install-and-run
- https://crates.io/crates/rig

## Anthropic SDK (rust)

https://github.com/anthropics/anthropic-sdk-rust
https://crates.io/crates/anthropic
https://docs.rs/anthropic/latest/anthropic/
https://platform.claude.com/docs/en/api/overview

## Utils

Use read-only inspection commands such as find, fd, rg, sed, jq, yq, type, file, delta, and git diff.
