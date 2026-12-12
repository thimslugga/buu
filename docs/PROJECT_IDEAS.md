# Proposed improvements for buu

The plan marks phases 0 through 6 complete. A Bedrock acceptance run and a check
with a live model on a real terminal are still open. [Plan status](PLAN.md#status)

The first ideas on this list are built:

- Expandable tool output. Ctrl-O expands a tool call. A long output keeps its start
  and its end, and a `shell` command that exits non-zero shows as failed with its last
  line under the call.
- A benchmark for terminal startup. `just bench-tui` times the first frame and the
  first keystroke of the release binary in a pseudo-terminal. The plan holds the baseline.
- Compaction that keeps recent turns. `/compact` summarizes the older turns and keeps
  the last two prompts and what follows them. A failed or truncated summary leaves the history as it was.
- Project instructions from parent directories. Inside a git repository, buu loads the
  `AGENTS.md` files from the repository root down to the working directory. It also
  loads a user's own `AGENTS.local.md` files.
- ACP support, first milestone. `buu --acp` serves the Agent Client Protocol for
  editors. [What is left](#acp-support)

The idea that remains waits for a need: request identifiers in RPC when a client asks for
them.

## Identify prompts in stdio RPC

RPC already identifies tool calls and approval requests. A client that queues
two prompts has to infer which one started. Cancellation can drop a queued
prompt before it runs. [RPC protocol](../crates/buu-cli/src/modes.rs) and [queue](../crates/buu-agent/src/service.rs).

**Medium effort, when a client needs it.** Accept an optional `request_id` and
echo it when reporting whether a prompt started or entered the queue. Use the
same ID for completion or cancellation, including a prompt dropped from the
queue. Preserve the event stream for callers that omit the ID. Test two
queued requests followed by cancellation and verify that the client can
account for each request without parsing a notice.

## ACP support

Let an editor start buu as a subprocess and send prompts over stdio.
Add an agent front end that speaks the Agent Client Protocol (ACP) over
JSON-RPC and reuses buu's driver. Preserve the existing
`--rpc` format for scripts. [Protocol overview](https://agentclientprotocol.com/protocol/overview)

The first milestone is built in [`crates/extend/buu-acp`](../crates/extend/buu-acp/src/lib.rs). `initialize` answers
with protocol version 1, and `session/new` creates a session in the client's working
directory. `session/load` restores a saved session and replays its conversation.
`session/prompt` streams text and tool updates. Approval requests go through
`session/request_permission`, and `session/cancel` ends the turn with the
cancelled stop reason. [`tests/acp.rs`](../crates/extend/buu-acp/tests/acp.rs) checks each of these
with a scripted model. No editor has driven it yet.
[Prompt turn](https://agentclientprotocol.com/protocol/v1/prompt-turn)

Left for later milestones:

- Start the MCP servers that the client passes with a session.
- Serve sessions in more than one directory from one process. buu reads the
  process working directory in the driver, the sandbox and the path protection.
- Send usage numbers and file diffs in the protocol's own formats.

## Later milestones

Defer a provider catalog, language bindings, and workflow automation until a concrete
use case justifies maintaining them. buu already uses Strands for providers
and exposes stdio RPC to other programs. [Project scope](PLAN.md#what-like-pi-means-here)
