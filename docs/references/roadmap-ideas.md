# Proposed improvements for buu

The plan marks phases 0 through 6 complete. A Bedrock acceptance run and a check
with a live model on a real terminal are still open. [Plan status](../PLAN.md#status)

The first ideas on this list are built:

- Expandable tool output. Ctrl-O expands a tool call. A long output keeps its start
  and its end, and a `shell` command that exits non-zero shows as failed with its last
  line under the call.
- A benchmark for terminal startup. `just bench-tui` times the first frame and the
  first keystroke of the release binary in a pseudo-terminal. The plan holds the baseline.
- Compaction that keeps recent turns. `/compact` summarizes the older turns and keeps
  the last two prompts and what follows them. A failed or truncated summary leaves the history as it was.
- Project instructions from parent directories. Inside a git repository, buu loads the
  `AGENTS.md` files from the repository root down to the working directory.

The ideas that remain wait for a need: request identifiers in RPC when a client asks for
them, and the ACP adapter after v1.

## Identify prompts in stdio RPC

RPC already identifies tool calls and approval requests. A client that queues
two prompts has to infer which one started. Cancellation can drop a queued
prompt before it runs. [RPC protocol](../../src/modes.rs) and [queue](../../src/service.rs).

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

For the first milestone, negotiate the protocol version with `initialize`
and create a session in the client's working directory with `session/new`.
Stream text and tool updates during `session/prompt`. Route approval requests
through `session/request_permission` and honor `session/cancel`. Advertise
session loading only after the adapter can restore a session.

Test with a stdio client and a scripted model. Verify that text arrives before
the prompt response, that denying a write leaves the file intact, and that
cancelling a turn returns the cancelled stop reason. Send another prompt on
the same session to check that it remains usable.
[Prompt turn](https://agentclientprotocol.com/protocol/v1/prompt-turn)

## Later milestones

Defer a provider catalog, language bindings, and workflow automation until a concrete
use case justifies maintaining them. buu already uses Strands for providers
and exposes stdio RPC to other programs. [Project scope](../PLAN.md#what-like-pi-means-here)
