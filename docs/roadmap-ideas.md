# Proposed improvements for buu

The plan marks phases 0 through 6 complete. Its next step still points to
Phase 0. Update that section to name the outstanding Bedrock acceptance run
and the check on a real terminal. After those checks, start with expandable
tool output and a benchmark for terminal startup. [Plan status](PLAN.md#status)

## Expand tool output in the terminal

The TUI shows the first six lines of a tool result. The driver keeps up to
4,000 characters for display. A compiler error or failed assertion at the end
of a long command can fall beyond either limit. [Terminal UI](../src/tui.rs)
and [driver](../src/driver.rs).

**Small change.** Add a key to expand and collapse the captured output. For a
failed shell command, reserve space within the current character limit for
the last lines and mark any omitted middle section. Test a failure on line
seven and another whose error appears beyond character 4,000. In both cases
the user can inspect the error without rerunning the command.

## Measure time to first keystroke

The startup test measures how long it takes to build the agent and finish
a scripted turn. It sorts the samples before reporting the one labeled
`first`. Capture the first run before sorting and keep the median for
comparison. [Startup test](../tests/startup.rs)

**Small benchmark.** Launch the release binary in a pseudo-terminal. Record
the time to the first visible frame. Once terminal echo is off, type a short
string and measure when it appears in the input box. Exit without sending
the prompt. Report median and p95 for both timings with fresh and reused
session directories. Establish a baseline on the same machine before setting
a regression threshold.

## Keep recent turns through manual compaction

The explicit `/compact` command replaces the entire conversation with a
summary. If the summary drops the user's latest correction or the exact text
of a test failure, the next turn loses it. [Driver](../src/driver.rs)

**Medium effort.** Summarize older turns and retain recent messages verbatim.
Keep each tool call with its result. Check whether the pinned Strands
`SummarizingConversationManager` can perform this split for the explicit
command. Reject a failed or truncated summary before replacing any history.
[Strands manager][manager]

With a scripted model, compact a conversation and resume the session. Verify
that the latest correction and the recent tool result are still present, with
the result linked to its original call ID. A failed summary should leave the
previous history intact. [Driver tests](../tests/driver.rs)

## Load project instructions in nested directories

Starting buu inside a crate loads the working directory's `AGENTS.md`.
The plan also calls for parent instructions. A crate can have its own build
rules and still depend on conventions set at the repository root.
[Plan](PLAN.md#phase-1-core-agent-driver-2-3-days) and [harness findings](findings.md).

**Small to medium effort.** Within Git, load instructions from the repository
root down to the working directory. Account for the harness loading the local
file. In a nested-crate test, verify that root rules appear before crate rules,
each file appears once even through a symlink, and instructions from outside
the repository stay out. Outside Git, load instructions from the working directory.

## Identify prompts in stdio RPC

RPC already identifies tool calls and approval requests. A client that queues
two prompts has to infer which one started. Cancellation can drop a queued
prompt before it runs. [RPC protocol](../src/modes.rs) and [queue](../src/service.rs).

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

Schedule compaction and parent instructions after the terminal work. Defer
a provider catalog, language bindings, and workflow automation until a concrete
use case justifies maintaining them. buu already uses Strands for providers
and exposes stdio RPC to other programs. [Project scope](PLAN.md#what-like-pi-means-here)

[manager]: https://docs.rs/crate/strands/0.1.0/source/src/conversation_manager/summarizing_conversation_manager.rs
