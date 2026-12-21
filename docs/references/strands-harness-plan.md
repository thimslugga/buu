Using **Strands Harness as the execution engine** significantly simplifies our architecture. Rather than building an agent runtime from scratch, we can focus on building a sophisticated agent control plane and TUI around Strands.

The distinction between the two crates is important:

| Crate             | Responsibility                                                                       |
| ----------------- | ------------------------------------------------------------------------------------ |
| `strands`         | Composable agent SDK and low-level primitives                                        |
| `strands-harness` | Preassembled agent harness with built-in capabilities                                |
| Our application   | TUI, operator controls, workspace management, execution supervision and integrations |

The Strands project explicitly supports both using its assembled harness and composing a custom harness from lower-level SDK components.

I would use `strands-harness` as the foundation and reach into `strands` when we need to extend or customize its behavior.

## **1. Revised architecture**

```mermaid
flowchart TD
    tui["Ratatui TUI"]
    cli["Headless CLI"]
    api["Remote API"]

    subgraph app["Application Control Plane"]
        bus["Command / Event Bus"]
        supervisor["Session Supervisor"]
        workspace["Workspace Manager"]
    end

    harness["strands-harness"]

    subgraph sdk["strands SDK"]
        agentloop["Agent Loop"]
        context["Context Management"]
        subagents["Subagents"]
        tools["Built-in & Custom Tools"]
    end

    mcp["MCP Servers"]
    models["Model Providers"]
    persistence["Persistence"]
    observability["Observability"]

    tui --> bus
    cli --> bus
    api --> bus
    bus --> supervisor
    supervisor --> workspace
    supervisor --> harness
    harness --> agentloop
    agentloop --> context
    agentloop --> subagents
    agentloop --> tools
    agentloop --> models
    tools --> mcp
    supervisor --> persistence
    supervisor --> observability
```

The application manages the lifecycle of multiple Strands agent instances, while Strands handles individual agent execution. This also allows us to run the same agents through a TUI, headless CLI, or remote API.

## **2. What Strands replaces**

We can eliminate several dependencies and custom implementations from the original proposal.

| Component                   | Revised implementation |
| --------------------------- | ---------------------- |
| Agent execution loop        | Strands                |
| LLM provider abstraction    | Strands                |
| Tool registry               | Strands                |
| Tool schema generation      | Strands                |
| Model streaming             | Strands                |
| Context management          | Strands                |
| Subagent delegation         | Strands                |
| MCP integration             | Strands                |
| Shell and file operations   | Strands built-ins      |
| Web search and retrieval    | Strands built-ins      |
| Structured output           | Strands                |
| Programmatic tool calling   | Strands + Monty        |
| Cross-session orchestration | Our application        |
| Operator interface          | Our application        |

Programmatic tool calling is particularly interesting. Strands uses [Monty](https://github.com/pydantic/monty), a Python interpreter implemented in Rust, allowing agents to programmatically compose tool invocations inside a restricted execution environment. It does not require embedding a conventional Python runtime.

## **3. Complementary Rust libraries**

These are the libraries I would prioritize alongside Strands.

| Library              | Responsibility                        | Priority |
| -------------------- | ------------------------------------- | -------- |
| `strands-harness`    | Agent harness                         | Core     |
| `strands`            | Agent SDK                             | Core     |
| `tokio`              | Async runtime                         | Core     |
| `tokio-util`         | Cancellation and lifecycle            | Core     |
| `futures`            | Stream processing                     | Core     |
| `ratatui`            | Terminal UI                           | Core     |
| `crossterm`          | Terminal events                       | Core     |
| `ratatui-textarea`   | Prompt editor                         | Core     |
| `serde`              | Serialization                         | Core     |
| `serde_json`         | Event and tool payloads               | Core     |
| `schemars`           | Structured output schemas             | Core     |
| `clap`               | CLI                                   | Core     |
| `tracing`            | Instrumentation                       | Core     |
| `tracing-subscriber` | Logging                               | Core     |
| `thiserror`          | Typed errors                          | Core     |
| `anyhow`             | Application errors                    | Core     |
| `sqlx`               | Application persistence               | High     |
| `petgraph`           | Workflow visualization and scheduling | High     |
| `gix`                | Git integration                       | High     |
| `similar`            | Diff rendering                        | High     |
| `syntect`            | Syntax highlighting                   | High     |
| `pulldown-cmark`     | Markdown rendering                    | High     |
| `nucleo`             | Fuzzy command palette                 | High     |
| `notify`             | Filesystem monitoring                 | High     |
| `portable-pty`       | Interactive terminal panel            | High     |
| `vt100`              | Terminal emulation                    | High     |
| `sysinfo`            | Resource monitoring                   | Medium   |
| `ratatui-image`      | Image previews                        | Medium   |
| `tachyonfx`          | UI animations                         | Medium   |
| `axum`               | Remote API                            | Later    |
| `opentelemetry`      | Distributed telemetry                 | Later    |

I would avoid adding separate LLM frameworks such as Rig or GenAI unless Strands lacks a specific provider or capability we require.

## **4. Streaming Strands into Ratatui**

The most important integration point is `AgentStreamEvent`. We should disable Strands' default terminal printer and translate its events into our own application event stream.

The basic integration looks like this:

```text
use futures::StreamExt;
use strands::AgentStreamEvent;
use strands_harness::{HarnessAgentOptions, create_harness};

#[tokio::main]
async fn main() -> strands::Result<()> {
    let mut agent = create_harness(
        HarnessAgentOptions::builder()
            .printer(false)
            .build(),
    )
    .await?;

    {
        let mut stream = agent.stream("Analyze this repository");

        while let Some(event) = stream.next().await {
            match event? {
                AgentStreamEvent::ModelStreamUpdate(update) => {
                    if let Some(text) = update.text_delta() {
                        // Forward text to the TUI.
                        print!("{text}");
                    }
                }

                AgentStreamEvent::BeforeToolCall(call) => {
                    // Update the tool execution panel.
                    println!("Calling {}", call.tool_use.name);
                }

                AgentStreamEvent::AgentResult(result) => {
                    // Update session status.
                    println!("Finished: {}", result.stop_reason());
                }

                _ => {}
            }
        }
    }

    agent.shutdown().await
}
```

This follows the documented Rust streaming API.

In the actual application, the Strands agent would run independently of the render loop, communicating through Tokio channels.

Our application-level event protocol could look like:

```text
pub enum HarnessEvent {
    SessionCreated,
    SessionResumed,
    AgentStarted,
    AgentCompleted,
    AgentFailed,
    TextDelta(String),
    ReasoningDelta(String),
    ToolStarted,
    ToolCompleted,
    ToolFailed,
    ApprovalRequested,
    ApprovalResolved,
    SubagentSpawned,
    SubagentCompleted,
    ContextCompacted,
    UsageUpdated,
    ArtifactCreated,
    FileChanged,
    TaskUpdated,
    CheckpointSaved,
}
```

These are proposed application events, not the exact Strands event variants. Keeping them separate insulates the TUI from SDK changes.

## **5. Additional Strands capabilities to leverage**

The Rust SDK already exposes several primitives that are directly applicable to our interface.

| Strands primitive       | Application feature             |
| ----------------------- | ------------------------------- |
| `AgentStreamEvent`      | Live activity feed              |
| `HookRegistry`          | Lifecycle monitoring            |
| `Plugin`                | Extensible functionality        |
| `SessionManager`        | Resume previous conversations   |
| `MemoryManager`         | Persistent agent knowledge      |
| `ContextManager`        | Context window inspector        |
| `InterventionHandler`   | Interactive tool approvals      |
| `Sandbox`               | Isolated execution environments |
| `CancelHandle`          | Stop running agents             |
| `AgentMetrics`          | Token usage and performance     |
| `AgentTrace`            | Execution timeline              |
| `InvokeLimits`          | Execution budgets               |
| `AgentSkills`           | Reusable skill library          |
| `BackgroundTasksConfig` | Background tool execution       |
| `MockModel`             | Deterministic integration tests |

We should use these directly wherever possible instead of developing competing implementations.

For example, Strands already supports session and memory storage under:

```text
.agent/
├── sessions/
├── memory/
└── skills/
```

SQLite can then be reserved for application-level metadata, workspace relationships, run indexing, and audit events rather than duplicating Strands' conversation storage.

## **6. Permission system**

Since the built-in tools are enabled by default, I would make permissions a first-class feature of the application.

| Mode        | Behavior                                  |
| ----------- | ----------------------------------------- |
| Read-only   | Inspect files and perform research        |
| Interactive | Request approval for sensitive operations |
| Workspace   | Permit scoped file modifications          |
| Sandbox     | Autonomous execution within isolation     |
| Trusted     | Explicitly authorized host operations     |

Strands already exposes human approval, Cedar and Dogwood authorization, and sandbox extension points. We can integrate those instead of building an independent policy engine.

Tool selection, authorization, and OS-level isolation should remain separate controls. Enabling only certain built-in tools does not constitute a security sandbox.

## **7. Simplified repository structure**

```text
agent-harness/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── crates/
│   ├── harness-core/
│   ├── harness-strands/
│   ├── harness-protocol/
│   ├── harness-runtime/
│   ├── harness-workspace/
│   ├── harness-storage/
│   ├── harness-tools/
│   ├── harness-tui/
│   ├── harness-cli/
│   └── harness-server/
├── agents/
│   ├── planner.toml
│   ├── engineer.toml
│   ├── researcher.toml
│   └── reviewer.toml
├── skills/
├── workflows/
├── themes/
└── tests/
```

`harness-strands` would be the integration boundary between our application and the Strands SDK.

## **8. Initial dependencies**

```text
# Agent runtime
cargo add strands@0.1.0 strands-harness@0.1.0
cargo add tokio --features full
cargo add tokio-util futures

# Terminal interface
cargo add ratatui crossterm ratatui-textarea

# Data and configuration
cargo add serde --features derive
cargo add serde_json schemars toml
cargo add uuid --features v4,serde

# CLI and error handling
cargo add clap --features derive
cargo add anyhow thiserror

# Observability
cargo add tracing tracing-subscriber

# Rendering
cargo add pulldown-cmark syntect similar nucleo

# Testing
cargo add --dev insta proptest tempfile
```

## **9. Important development considerations**

The Rust implementation was announced on November 30, 2026, and is currently a **v0.1.0 developer preview**.

There are several considerations:

- The minimum supported Rust version is 1.96.
- Minor SDK releases may introduce breaking API changes.
- The `strands-harness` 0.1.0 documentation build on docs.rs currently reports a failure.
- Not all Python and TypeScript capabilities necessarily have identical Rust implementations.
- The proposed dependency stack has not been compiled or integration-tested.

I would pin SDK versions, commit `Cargo.lock`, maintain integration tests, and isolate SDK-specific types within `harness-strands`.

## **10. Where our application should differentiate**

With Strands handling agent execution, the highest-value engineering work becomes:

- **Agent command center:** Inspect and control concurrent agent sessions.
- **Execution visualization:** Live tool calls, task graphs, subagent relationships, and execution timelines.
- **Context observability:** Inspect context usage, cached tokens, archived content, and compaction.
- **Human-in-the-loop controls:** Approve, reject, interrupt, redirect, and constrain agents.
- **Workspace isolation:** Parallel development using Git worktrees and sandboxed environments.
- **Session management:** Detachable sessions, recovery, branching, and replay.
- **Cost management:** Per-agent budgets, model selection, and resource consumption.
- **Extensibility:** MCP servers, custom Rust tools, skills, and reusable workflows.

The resulting product would be less like another coding chatbot and more like **an agent operating environment built on Strands, combining the interaction models of Codex, tmux, k9s, and Lazygit in a single native Rust application.**
