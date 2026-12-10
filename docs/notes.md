<!-- rumdl-disable -->
<!-- Raw scratch notes, kept as written; the linter is off for this file. -->

## Strands agents and harness (Rust)

https://strandsagents.com/blog/strands-agents-rust-harness-sdk/

https://strandsagents.com/docs/user-guide/harness/

https://github.com/strands-agents/harness-sdk

https://crates.io/crates/strands

https://crates.io/crates/strands-harness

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

## GUI

https://gpui.rs

https://gpui-kit.com

https://pop-os.github.io/libcosmic-book/

https://dioxuslabs.com/

https://github.com/linebender/xilem

## TUI

https://ratatui.rs

https://crates.io/crates/ratatui

ratatui-textarea
ratatui-image
ansi-to-tui

## Keyboard, Mouse and events

crossterm

## Terminal Emulation

vt100

## Characters

unicode-width

## ACP

https://crates.io/crates/agent-client-protocol

## MCP

https://github.com/modelcontextprotocol/rust-sdk

## rig

https://github.com/0xPlaygrounds/rig

## Box

https://github.com/strands-agents/box

## Monty (Python)

https://github.com/pydantic/monty

https://pydantic.dev/docs/monty/quickstart/rust/

## Stash

https://strandsagents.com/blog/introducing-strands-stash/

https://strandsagents.com/docs/user-guide/stash/integrations/strands-agents/

https://github.com/strands-agents/stash

## Shell

https://strandsagents.com/docs/user-guide/shell/

https://github.com/strands-agents/shell

## Agent SOPs

https://github.com/strands-agents/agent-sop

## DevTools

https://github.com/strands-agents/devtools
