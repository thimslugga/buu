---
id: "0020"
title: "answer a side question in a separate context with /btw"
status: approved
date: "2026-12-20"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "built: /btw asks a side question, and the note feature is removed"
tags: ["driver", "tui"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0020: answer a side question in a separate context with /btw

## Summary

Change `/btw` to ask a side question. `/btw QUESTION` sends the question to the model, with the conversation so far as background. The answer shows in a panel, and the conversation is unchanged. It works while the agent runs.

The current `/btw NOTE` (RFC-0012) gives a note to the running agent. This change deletes that feature. There is no `/note` command and no alias, and the agent no longer takes notes during a run.

## Context and problem statement

During a long run the user wants a quick answer, such as what a flag does or what the agent
meant. Typing it as a message queues it behind the run, or `/btw` today steers the agent. A
question as a normal message also fills the conversation and the context window with a
detour.

## Goals and non-goals

Goals:

- `/btw QUESTION` answers from the conversation so far and from the model, with no tool calls.
- The question and the answer are not part of the saved conversation.
- It works during a run and does not interrupt it.
- The answer shows in a panel that Esc closes.
- A failed question shows an error in the panel and changes nothing else.

Non-goals:

- Tool calls in a side question. It cannot read files or run commands.
- A follow-up conversation inside the panel. One question gives one answer.
- Streaming the answer in the first version.
- RPC and ACP commands.

## Proposed solution

### Behavior

1. `/btw QUESTION` opens the panel with `thinking` and then the answer. With no question, it
   prints the usage.
2. The request has the system prompt of the agent, the messages of the conversation so far,
   and the question as the last user message with the line `Answer briefly. Do not call
   tools.` The request keeps the tool list of the agent, because a provider can refuse a
   history with tool calls when the request has no tools. A model that calls a tool anyway
   gives an error in the panel.
3. During a run, the messages are the ones that the last model call used.
4. The answer is not saved, and it does not count in the sidebar totals of the main thread.
5. Esc closes the panel. A second `/btw` replaces the first panel.
6. The note feature of RFC-0012 is removed in the same change. This covers the `/btw NOTE` meaning, the note queue and its hook, the `user_note` rule in the system prompt, the `NoteDelivered` event, the waiting and delivered states in the conversation, and the `btw` label of automatic prompts. A message that the user types during a run still waits in the queue, and Esc still cancels the run.

### Design

- The driver keeps a copy of the messages, which a `BeforeModelCall` hook updates, in a
  shared cell next to `Activity`. The side question reads that cell, so it does not use the agent object that the run uses.
- `Aside::ask(question)` builds the `ModelRequest` from the copy and calls the model through
  a clone of the model handle, on a task of its own. It shares `complete_text` with the goal check.
- `Service` has an `aside` handle in place of a command. The commands run in order, so a
  command would wait for the run. The answer arrives as `UiEvent::Aside` or `UiEvent::AsideFailed`.
- `commands.rs` replaces the note parse with the side question. The removal list is in the tasks.

### Tasks for the worker

1. Check that a clone of the model handle can make a request while the agent streams, for the
   providers that buu supports. Record the answer in `docs/findings.md`. If it cannot, a
   side question waits for the run, and this RFC changes.
2. Write tests first. Cover an answer that arrives during a scripted run, an unchanged conversation and session file, and an error report for a failed request.
3. Add the cell, the command, the event and the panel.
4. Delete the note feature: `crates/buu-agent/src/notes.rs`, `NotesPlugin` and the `Notes` handle in the driver and the service, `settle_notes`, `UiEvent::NoteDelivered`, the `user_note` rule of the system prompt, the `Action::Note` parse and the note states of the UI. Also delete the note tests in `crates/buu-cli/tests/driver.rs` and the match arms for the removed event in `buu-tui`, `buu-acp` and `modes.rs`. Leave the `AutoPrompt` event for the goal loop. Remove the rows and text about notes from the README, `docs/INTERFACES.md`, `docs/DEVELOPMENT.md` and `docs/findings.md`, and add a line to the Decision of RFC-0012 that RFC-0020 removed the feature.
5. Resume a saved session that has `user_note` blocks and check that it loads and that the model still sees them as text.
6. Run `just check`.

## Impact and migration

`/btw` changes meaning, and the steering feature is gone. A user who typed `/btw` to steer the agent now gets a side question. To change course in a run, the user presses Esc and sends a new prompt. The README and the `/help` text say so. Saved sessions that contain `user_note` blocks should still load, because the blocks are plain text in the history. A task below checks this.

## Drawbacks

- Each side question sends the whole conversation again, with no tools, so it misses the
  prompt cache that the main thread builds, and it costs tokens.
- The removal takes away mid-run steering. Only Esc and a new prompt remain for that.

## Alternatives considered

- Keep the note feature under another name, such as `/note`. The maintainer chose to delete it.
- Keep `/btw` as it is and name the side question `/aside` or `/side`. This avoids the break, and the maintainer asked for `/btw` with the side-question meaning.
- Answer as a helper agent. A helper has tools and a context of its own, so it costs more
  and does not see the conversation.

## Open questions

- Should the side question see the tool results of the conversation, or only the text?
  The RFC includes all of them, because the answer often depends on them.

## Decision

The proposal is approved and built. `/btw QUESTION` answers in a panel, outside the conversation and the session. The note queue, its hook, the `user_note` rule and the note states of the UI are deleted.

- Scripted tests cover an answer during a run, an unchanged session file, a failed request and a question before the first model call.
- Change from the plan: the request keeps the tool list of the agent, and the service has an `aside` handle in place of a command. The reasons are in the Design section.
- Follow-up: resume a saved session that has `user_note` blocks. This was not tried.
- Follow-up: a live check against a real provider, with a question during a long run.
- Follow-up: the sidebar does not show the tokens of side questions.

## References

- [RFC-0012](0012-btw-command.md): the note feature that this RFC removes.
- `crates/buu-agent/src/driver.rs`: `complete`, which the goal check uses.
