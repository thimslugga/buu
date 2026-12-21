For the agent harness in the mockup, I would build a **native Rust, event-driven, multi-agent runtime with a Ratatui frontend**.

Rather than building the entire application around an existing agent framework, I would own the core orchestration engine and leverage existing Rust libraries for model inference, tool execution, terminal rendering, persistence, and observability. This gives us greater control over agent lifecycles, context management, concurrency, permissions, and recovery.

## **1. LLM and agent libraries**

| Library                                                                   | Purpose                                   | Recommendation            |
| ------------------------------------------------------------------------- | ----------------------------------------- | ------------------------- |
| [genai](https://github.com/jeremychone/rust-genai)                        | Unified multi-provider LLM client         | Primary model abstraction |
| [rig-core](https://github.com/0xPlaygrounds/rig)                          | Agents, tools, embeddings, streaming      | Framework alternative     |
| [async-openai](https://github.com/64bit/async-openai)                     | OpenAI API integration                    | Native provider adapter   |
| [aws-sdk-bedrockruntime](https://crates.io/crates/aws-sdk-bedrockruntime) | AWS Bedrock inference                     | Native AWS provider       |
| [rmcp](https://github.com/modelcontextprotocol/rust-sdk)                  | Official MCP Rust SDK                     | Core dependency           |
| [agent-client-protocol](https://crates.io/crates/agent-client-protocol)   | Communication with external coding agents | Interoperability          |
| [swiftide](https://github.com/bosun-ai/swiftide)                          | Indexing, retrieval and agent pipelines   | Optional RAG subsystem    |
| [AutoAgents](https://github.com/liquidos-ai/AutoAgents)                   | Multi-agent orchestration framework       | Alternative architecture  |
| [mistralrs](https://github.com/EricLBuehler/mistral.rs)                   | Local model inference                     | Optional local backend    |

`genai` provides a relatively thin multi-provider abstraction, whereas Rig and AutoAgents provide higher-level agent execution capabilities.

I would start with **genai + rmcp + a custom agent loop**, rather than inherit the execution semantics of a larger framework.

## **2. Terminal interface**

These libraries would implement nearly everything in the mockup.

| Crate                          | Purpose                                  |
| ------------------------------ | ---------------------------------------- |
| [ratatui](https://ratatui.rs/) | Layouts, panels, tables, charts, widgets |
| `crossterm`                    | Keyboard, mouse and terminal events      |
| `ratatui-textarea`             | Multiline prompt editor                  |
| `pulldown-cmark`               | Markdown parsing                         |
| `syntect`                      | Code syntax highlighting                 |
| `ansi-to-tui`                  | Colored command output                   |
| `ratatui-image`                | In-terminal image rendering              |
| `nucleo`                       | High-performance fuzzy searching         |
| `portable-pty`                 | Interactive terminal subprocesses        |
| `vt100`                        | Embedded terminal emulation              |
| `unicode-width`                | Accurate character positioning           |
| `tachyonfx`                    | Terminal animation effects               |

Ratatui provides the immediate-mode rendering architecture, while Crossterm handles the underlying terminal interaction. The maintained `ratatui-textarea` fork provides multiline editing, selection, undo/redo, and search.

## **3. Agent orchestration engine**

This is the most important subsystem to develop ourselves.

| Crate                  | Purpose                                       |
| ---------------------- | --------------------------------------------- |
| `tokio`                | Asynchronous execution and scheduling         |
| `tokio-util`           | Cancellation tokens and task lifecycle        |
| `tokio-stream`         | Asynchronous event streaming                  |
| `futures`              | Concurrent operations and stream composition  |
| `petgraph`             | Task dependency graphs and execution ordering |
| `dashmap`              | Concurrent agent registry                     |
| `parking_lot`          | Synchronization primitives                    |
| `async-trait`          | Pluggable asynchronous interfaces             |
| `backon`               | Retry policies and exponential backoff        |
| `governor`             | API rate limiting                             |
| `schemars`             | JSON Schema generation for tools              |
| `serde` / `serde_json` | Typed serialization                           |
| `uuid`                 | Session, task and agent identifiers           |

Every agent should have an independent lifecycle, context window, model configuration, permissions, token budget and cancellation token. A supervisor should manage the agents rather than allowing them unrestricted recursive delegation.

Use bounded Tokio channels for commands and an ordered event stream to communicate state changes to the UI.

## **4. Tool execution and code intelligence**

| Crate            | Purpose                                    |
| ---------------- | ------------------------------------------ |
| `tokio::process` | Asynchronous shell command execution       |
| `portable-pty`   | Interactive shell sessions                 |
| `gix`            | Native Rust Git operations                 |
| `git2`           | Alternative Git integration using libgit2  |
| `tree-sitter`    | AST parsing and structural code navigation |
| `lsp-types`      | Language Server Protocol integration       |
| `ignore`         | Git-aware filesystem traversal             |
| `grep-searcher`  | Ripgrep's search engine                    |
| `globset`        | Efficient filesystem pattern matching      |
| `similar`        | Text and code diffs                        |
| `imara-diff`     | High-performance diff algorithms           |
| `notify`         | Filesystem change monitoring               |
| `reqwest`        | HTTP and REST API tools                    |
| `chromiumoxide`  | Browser automation through CDP             |
| `bollard`        | Docker API integration                     |
| `openssh`        | Remote command execution                   |

Using Tree-sitter, LSP, and Ripgrep's underlying libraries would give agents substantially better code-navigation capabilities than repeatedly dumping entire source files into their context windows.

## **5. Security and sandboxing**

| Crate          | Purpose                               |
| -------------- | ------------------------------------- |
| `landlock`     | Linux filesystem access restrictions  |
| `rustix`       | Low-level operating system interfaces |
| `libseccomp`   | Linux syscall filtering               |
| `cap-std`      | Capability-oriented filesystem APIs   |
| `wasmtime`     | Sandboxed WebAssembly plugins         |
| `secrecy`      | Sensitive value management            |
| `zeroize`      | Clearing sensitive memory             |
| `keyring`      | Operating system credential storage   |
| `cedar-policy` | Fine-grained authorization policies   |

Landlock provides unprivileged Linux processes with additional access restrictions, making it particularly relevant for autonomous command execution.

I would implement five permission profiles:

| Profile      | Permissions                              |
| ------------ | ---------------------------------------- |
| Observe      | Read-only filesystem access              |
| Workspace    | Read/write within the project            |
| Approve      | Human approval for privileged operations |
| Isolated     | Containerized autonomous execution       |
| Unrestricted | Explicitly authorized host access        |

The permission engine must remain outside the LLM's control. Filesystem restrictions alone are insufficient; subprocesses, network access, credentials and resource limits also need enforcement.

## **6. Persistence and memory**

| Crate          | Purpose                               |
| -------------- | ------------------------------------- |
| `sqlx`         | Asynchronous SQLite/PostgreSQL access |
| `redb`         | Pure Rust embedded key-value database |
| `lancedb`      | Vector storage and similarity search  |
| `fastembed`    | Local embedding generation            |
| `tokenizers`   | Model tokenization                    |
| `tiktoken-rs`  | OpenAI-compatible token counting      |
| `blake3`       | Content hashing and deduplication     |
| `zstd`         | Compressed session history            |
| `object_store` | Local and cloud artifact storage      |

I would use **SQLite with WAL mode and an append-only event journal** initially. SQLx supports both SQLite and PostgreSQL, allowing the persistence layer to evolve without replacing the entire database interface.

The persisted state should support session recovery, event replay, agent checkpoints, conversation branching, context compaction, artifact history and tool-call auditing. External operations must also be reconciled during recovery to prevent duplicate side effects.

## **7. Observability and testing**

| Crate                   | Purpose                            |
| ----------------------- | ---------------------------------- |
| `tracing`               | Structured runtime instrumentation |
| `tracing-subscriber`    | Filtering and log formatting       |
| `tracing-opentelemetry` | Distributed tracing integration    |
| `opentelemetry`         | Standard telemetry interfaces      |
| `metrics`               | Application metrics                |
| `sysinfo`               | CPU, memory and process statistics |
| `hdrhistogram`          | Latency distributions              |
| `insta`                 | TUI and event snapshot testing     |
| `proptest`              | Property-based testing             |
| `wiremock`              | Mock LLM and HTTP endpoints        |
| `loom`                  | Concurrency testing                |
| `criterion`             | Performance benchmarking           |

Every inference request, tool invocation, agent delegation and state transition should have correlated identifiers and structured telemetry.

## **8. Proposed system architecture**

```mermaid
flowchart TD
    tui["Ratatui TUI"]
    cli["Headless CLI"]
    client["HTTP / ACP Client"]
    protocol["Typed Command / Event Protocol"]

    subgraph runtime["Harness Runtime"]
        supervisor["Agent Supervisor"]
        scheduler["Task Scheduler"]
    end

    subgraph agents["Agents"]
        planner["Planner Agent"]
        engineer["Engineer Agent"]
        research["Research Agent"]
        reviewer["Reviewer Agent"]
    end

    gateway["Model Gateway"]
    policy["Permissions & Policy Engine"]
    registry["Tool Registry"]
    sandbox["Sandbox Runtime"]
    mcp["MCP Servers"]
    journal["SQLite Event Journal"]
    telemetry["OpenTelemetry"]

    tui --> protocol
    cli --> protocol
    client --> protocol
    protocol --> supervisor
    supervisor --> scheduler
    scheduler --> planner
    scheduler --> engineer
    scheduler --> research
    scheduler --> reviewer
    agents --> gateway
    agents --> policy
    policy --> registry
    registry --> sandbox
    registry --> mcp
    runtime --> journal
    runtime --> telemetry
```

The TUI should be a detachable client, similar to tmux. Closing the interface should not terminate running agents.

## **9. Rust workspace structure**

```text
agent-harness/
├── Cargo.toml
├── crates/
│   ├── harness-core/
│   ├── harness-runtime/
│   ├── harness-agent/
│   ├── harness-scheduler/
│   ├── harness-protocol/
│   ├── harness-providers/
│   ├── harness-context/
│   ├── harness-memory/
│   ├── harness-tools/
│   ├── harness-mcp/
│   ├── harness-acp/
│   ├── harness-sandbox/
│   ├── harness-policy/
│   ├── harness-storage/
│   ├── harness-telemetry/
│   ├── harness-config/
│   ├── harness-server/
│   ├── harness-client/
│   ├── harness-tui/
│   └── harness-cli/
├── plugins/
├── agents/
├── workflows/
├── themes/
└── tests/
```

Additional infrastructure libraries would include `clap` for CLI arguments, `toml` for configuration, `axum` for the HTTP server, `tower` for middleware, `thiserror` for library errors and `anyhow` for application errors.

## **10. Existing projects worth studying**

| Project                                                              | What to study                                       |
| -------------------------------------------------------------------- | --------------------------------------------------- |
| [OpenAI Codex](https://github.com/openai/codex)                      | TUI architecture, sandboxing, protocol design       |
| [Goose / Open Intelligence Kit](https://github.com/aaif-goose/goose) | Modular agent runtime, compaction, extensions       |
| [Tau](https://github.com/tau-agent/tau)                              | Daemon architecture, task scheduling, Git worktrees |
| [Rig](https://github.com/0xPlaygrounds/rig)                          | Provider abstractions and tool definitions          |
| [AutoAgents](https://github.com/liquidos-ai/AutoAgents)              | Multi-agent communication                           |
| [Swiftide](https://github.com/bosun-ai/swiftide)                     | Code indexing and retrieval                         |
| [WezTerm](https://github.com/wezterm/wezterm)                        | Terminal emulation and subprocess management        |
| [Helix](https://github.com/helix-editor/helix)                       | Tree-sitter, LSP and terminal interaction           |

Goose's Open Intelligence Kit is particularly worth evaluating because it exposes composable agent state machines, operations, providers and context management. However, it is currently described as alpha software.

Tau is also architecturally close to our mockup, with a persistent daemon, detachable Ratatui client, isolated Git worktrees and subprocess plugins.

## **11. Recommended initial stack**

I would avoid introducing every library above on day one. The initial foundation should be:

| Component              | Selection                        |
| ---------------------- | -------------------------------- |
| Language               | Rust, Edition 2024               |
| Async runtime          | Tokio                            |
| TUI                    | Ratatui + Crossterm              |
| LLM gateway            | GenAI                            |
| Agent loop             | Custom                           |
| Scheduling             | Petgraph + Tokio                 |
| Tool interoperability  | RMCP                             |
| Agent interoperability | ACP                              |
| Database               | SQLx + SQLite                    |
| Code intelligence      | Tree-sitter + Ripgrep            |
| Terminal execution     | Portable-PTY                     |
| Authorization          | Cedar                            |
| Sandboxing             | Landlock + OS-specific isolation |
| Plugin runtime         | Wasmtime                         |
| Observability          | Tracing + OpenTelemetry          |
| Testing                | Insta + Proptest + Wiremock      |

This assumes a local-first, Linux-first, provider-agnostic harness with eventual support for remote execution. I have not compiled this dependency combination or verified every crate's version compatibility.

**The primary design principle:** Own the agent harness, not the surrounding
infrastructure. The actual differentiators should be orchestration, context
engineering, session recovery, parallel execution, permission enforcement, and
the operator experience—not reimplementing HTTP clients, terminal rendering, or
model-provider integrations.
