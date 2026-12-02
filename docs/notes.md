<!-- rumdl-disable -->
<!-- Raw scratch notes, kept as written; the linter is off for this file. -->

https://strandsagents.com/blog/strands-agents-rust-harness-sdk/

https://strandsagents.com/docs/user-guide/harness/

https://crates.io/crates/strands

https://crates.io/crates/strands-harness

https://github.com/strands-agents/harness-sdk

https://github.com/strands-agents/box

https://strandsagents.com/docs/user-guide/shell/

https://ratatui.rs


Add the crates and Tokio:

Terminal window
cargo add strands-harness strands
cargo add tokio --features macros,rt-multi-thread

Then create a harness and give it a task:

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

Run it with cargo run and the reply streams to your terminal.
