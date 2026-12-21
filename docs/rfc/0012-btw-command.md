---
id: "0012"
title: "send a note to the agent during a run"
status: approved
date: "2026-12-12"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as /btw."
tags: ["driver", "tui"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0012: send a note to the agent during a run

## Summary

Add a `/btw` command to the interactive UI. `/btw <note>` during a run gives the note
to the agent at its next model call, and the run goes on. The user can correct or add to the work and does not have to cancel.

The change adds a small queue and a hook to `buu-agent` and one handle to the service. It
does not use the `ContextInjector` plugin of Strands: that plugin shows a block to one
model call only, as `docs/findings.md` explains.

## Context and problem statement

During a run, a message that the user types waits in a queue until the run ends. The
agent reads `use the staging database, not production` only after it finished the
work on the wrong database. The other choice today is Esc, which cancels the run and
loses its progress.

## Goals and non-goals

Goals:

- A note of the user is in the input of the next model call of the running agent.
- The run does not stop, and a tool call in progress finishes first.
- The note is part of the saved conversation.
- A note is never lost in silence.

Non-goals:

- A side question that buu answers outside the conversation.
- Reminders for the user.
- Notes to helper agents. A note goes to the main agent.
- The RPC and ACP front ends.

## Proposed solution

### Behavior

1. During a run, `/btw <note>` puts the note in a queue. The conversation shows it at
   once with the label `btw` and the state `waiting`.

2. Before the next model call of the main agent, a hook adds the queued notes to the
   latest user message as normal text blocks, in order. The model reads them in that
   call and in each call after it, and the saved conversation has them. The state
   changes to `delivered`.

3. The model gets a note in this form:

   ```text
   <user_note>
   Use the staging database, not production.
   </user_note>
   ```

4. If the run ends and a note still waits, buu sends the waiting notes as a normal
   prompt at once, shown with the label `btw`. This happens for a note that the user
   typed during the last model call. The prompt goes before any other queued prompt.

5. For an idle agent, `/btw <note>` is the same as a prompt with the note.

6. Esc or Ctrl-C cancels the run and drops the waiting notes, as it drops the queued
   messages today. A notice counts what it dropped.

7. `/btw` with no text shows `usage: /btw <note>`.

The system prompt gets one rule:
``A `user_note` block is a message that the user sent while you worked. Follow it from
that point on.``

### Design

- `buu-agent` gets a queue of notes that the driver and the service share:

  ```rust
  /// A handle to add notes for the running agent. Cloning it gives the same queue.
  #[derive(Clone, Default)]
  pub struct Notes(Arc<Mutex<VecDeque<String>>>);

  impl Notes {
      pub fn push(&self, note: String);
      /// Takes each waiting note out of the queue.
      pub fn drain(&self) -> Vec<String>;
  }
  ```

- `build_agent` adds a `NotesPlugin`. For the main agent only, the first agent that the
  plugin sets up, it adds a `BeforeModelCallEvent` hook. The hook drains the queue and
  pushes one `user_note` text block for each note into the latest user message. For an
  empty queue it does nothing. A note waits for the next call when the last message is not a user message.

- The message is part of the conversation, so Strands saves the notes in the session.

- `Service` gets `pub notes: Notes`, next to `cancel`. A front end calls `push` on it
  directly. A `Command` is the wrong path for a note, because the task of the service reads commands only between runs.

- After `driver.run` returns, the service drains the queue. If it has notes, the
  service puts one `Command::Prompt` with them at the front of its queue.

- `UiEvent` gets `NoteDelivered { text }`, sent from the hook through the sink that the
  extensions use. `AutoPrompt` gets a `label`, so that `goal` and `btw` prompts differ.

- At the end of a run, the service drains the queue. A cancel drops the notes with a
  notice, and other ends send them as one prompt.

- `commands.rs` in `buu-tui` gets `Action::Note(String)`. During a run, the UI calls `push`. For an idle agent, it sends a prompt.

### Tasks for the worker

1. Done: the findings are in `docs/findings.md`. An injected block reaches one model call.
   The design uses a hook for that reason.
2. Add `Notes`, the plugin and the event in `buu-agent`.
3. Add the handle and the rule for the end of a run to the service.
4. Add `Action::Note`, the label and the two states in `buu-tui`. Add the help line.
5. Add the rule to the system prompt.
6. Update the "Interactive keys and commands" section of `README.md` and the module
   table in `docs/DEVELOPMENT.md`.
7. Run `just check`.

These rules from `AGENTS.md` apply:

- Drive the agent with `strands::testing::MockModel`.
- Lock a mutex with `unwrap_or_else(PoisonError::into_inner)`, because Clippy denies
  `unwrap` outside tests.
- Hooks from separate plugins run in no dependable order, and the injector must not depend on another plugin.

### Acceptance checks

Tests in `buu-agent`, with a scripted model that first calls a tool and then answers:

- A note that the test pushes during the tool call is in the input of the second
  model call, inside a `user_note` block, and in each call after it.
- The service sends `NoteDelivered` with the text of the note.
- A second note arrives after the first, in the same model call.
- After the run, the saved conversation has the note. A resumed session has it too.
- A note that the test pushes after the last model call leads to a second run with
  the note as its prompt.
- A cancel drops a waiting note, and the notice counts one.
- With an empty queue, the input of each model call is the same as today.

Tests in `buu-tui`:

- `/btw use staging` parses to `Action::Note`, and `/btw` alone gives the usage notice.
- During a run, the note shows with the label and `waiting`, and `NoteDelivered`
  changes it to `delivered`.
- For an idle agent, the UI sends a prompt and does not push a note.

## Impact and migration

For a user who does not type `/btw`, buu works as before. With no notes, the plugin adds nothing
to a model call. To roll back, revert the commit.

## Drawbacks

- A note arrives only between model calls, and a long tool call finishes before the model reads the note.
- The model can give a note less weight than a normal message. The rule in the system
  prompt is the only lever.
- A note stays in the conversation, and it takes tokens in each later call.
- A helper agent does not get the note. The main agent has to pass it on.
- The plugin runs before each model call, also in the modes that never send a note.

## Alternatives considered

- Cancel the run and send the note with a prompt to continue. It does not need a plugin, and the agent loses the tool call in progress.
- A `BeforeModelCallEvent` hook that adds a user message. It is close to what the
  plugin does, and buu then has to save the message in the session itself.
- Deliver each queued message of the user during the run, with no command. It is the
  simplest for the user, and it changes how the queue works today.

## Supporting materials

- `ContextInjector` in `strands-0.1.0/src/vended_plugins/context_injector/mod.rs`
  writes text into the latest user message before a model call. Its documentation
  states that the block is saved in the conversation and the session.
- `InjectionTrigger::EveryTurn` in `strands-0.1.0/src/injection/mod.rs` fires before
  each model call, tool-result turns included.
- `Service` in `crates/buu-agent/src/service.rs` already shares the `cancel` handle
  with the front ends.

## Open questions

1. Does a note that waits at the end of a run start a new run, as proposed, or wait
   for the next prompt?
2. Does the RPC protocol get a `note` message in a later change?
3. Do the side question and the reminders follow in a later RFC?

## Decision

The proposal is approved and built in commit `eb2ffbc`. Each goal has code and a test in the tree. A review on 2026-12-20 read the code and the tests, and `just test` passes.

RFC-0020 removed this feature. `/btw` now asks a side question, and the note queue, its hook and the `user_note` rule are gone.

## References

- `crates/buu-agent/src/driver.rs`: `build_agent` and the plugins of the agent.
- `crates/buu-agent/src/service.rs`: `Service`, `cancel` and the service task.
- `crates/buu-tui/src/commands.rs`: the slash commands.
- [`docs/findings.md`](../findings.md): what was verified about the Strands crates.
