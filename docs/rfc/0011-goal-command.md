---
id: "0011"
title: "work until a goal is met"
status: approved
date: "2026-12-12"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as /goal."
tags: ["driver", "tui"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0011: work until a goal is met

## Summary

Add a `/goal` command to the interactive UI. `/goal <condition>` sets a condition for
the session, such as `all tests in buu-tui pass`. After each run, buu asks the model for a verdict on the condition. For a condition that is not met, buu sends the agent back to work, up to a limit of ten turns.

The change is in the service task and the driver of `buu-agent`. It reuses the request
that `/compact` makes.

## Context and problem statement

An agent often stops before the work is done. It fixes one of three failing tests and
reports the other two. The user then types `continue` again and again, and has to
watch the screen to do so.

## Goals and non-goals

Goals:

- The user states one condition, and buu continues until the condition is met.
- The loop has a fixed limit, and a cancel stops it at once.
- The user sees the goal, the turn count and the reason of each check.
- A message that the user types has priority over an automatic turn.

Non-goals:

- A goal for print, JSON, RPC or ACP mode.
- A goal that is saved with the session.
- A separate small model for the check.
- More than one goal.

## Proposed solution

### Behavior

| Input               | What it does                                               |
| ------------------- | ---------------------------------------------------------- |
| `/goal <condition>` | Sets the goal. If the agent is idle, the work starts       |
| `/goal`             | Shows the goal, the turn count and the last reason         |
| `/goal clear`       | Removes the goal                                           |

1. `/goal <condition>` sends a first prompt:
   `Goal: <condition>. Work until it is met.` The service takes commands in order, so
   a `/goal` typed during a run starts when that run and the prompts queued before it
   have ended. The first prompt is an automatic prompt, shown with the label `goal`,
   and it does not count as one of the ten turns.

2. After a run that ends in the normal way, buu makes a check call. The model gets
   the conversation and the condition. The request names the tools of the agent, as the
   request of `/compact` does, because providers reject tool calls in the history when
   it names none. The question tells the model not to call them. The reply is
   a verdict and a reason of one sentence. A cancel during the check stops the loop.

3. If the goal is met, buu shows `goal met: <reason>` and removes the goal.

4. If the goal is not met, buu sends an automatic prompt and counts one turn:

   ```text
   The goal is not met yet: <reason>
   Goal: <condition>
   Continue.
   ```

5. After ten automatic turns, buu stops and shows
   `goal not met after 10 turns: <reason>`. The goal remains set. The next prompt of
   the user starts the count again.

6. Esc or Ctrl-C cancels the run and stops the loop. The goal remains set.

7. A run that ends with an error stops the loop.

8. If the user has a prompt in the queue, that prompt runs first. The check follows
   after it. Before each check the service moves the waiting commands from the channel
   to its own queue to find out.

9. If the verdict does not parse, buu stops the loop and shows what the model wrote.

10. `/new` and `/resume` remove the goal. `/fork`, `/model` and `/compact` do not.

In the UI:

- An automatic prompt shows in the conversation with the label `goal`, not as a
  message of the user.
- The sidebar has a section with the goal, the count, such as `turn 3 of 10`, and the
  last reason. An automatic prompt counts as a run in the UI, so `UiEvent::AutoPrompt`
  adds one to the runs in flight.
- Approvals work as before. With approvals on, the loop waits at each approval prompt.

The check is not part of the conversation. The automatic prompts are, and a resumed
session shows them.

### Design

- `driver.rs` gets the check, next to `compact`. `summarize` and `judge` share one
  private function, `complete`, that sends the request and reads the text:

  ```rust
  pub struct Verdict {
      pub met: bool,
      pub reason: String,
  }

  /// Asks the model if `condition` holds for the conversation so far.
  pub async fn judge(&self, condition: &str) -> strands::Result<Verdict>;
  ```

  The request has the system prompt and the messages of the agent, as the request of
  `/compact` has. The provider can then read them from its prompt cache. The last message requests one line of JSON: `{"met": true, "reason": "..."}`.

- `parse_verdict` is a pure function. It accepts the JSON with or without a code fence
  around it, and rejects other text.

- The service task in `service.rs` is now a `Worker` struct. It has the state
  `Goal { condition, turns, reason }`. After a run that ended with `Done`, and with no
  prompt of the user in the queue, it calls `judge` and acts on the verdict. A run
  reports how it ended: `Done`, `Cancelled` or `Error`.

- `Command` gets `Goal(Option<String>)`. `Some` sets the goal and starts the work, and
  `None` removes it. A prompt of the user sets the count to zero.

- `UiEvent` gets `Goal { condition, turns, limit, reason }` for the sidebar, with
  `condition` set to `None` when there is no goal, and `AutoPrompt { text }` for the
  conversation. The RPC and JSON output print both as
  events, and those modes never send the command.

- The limit is the constant `GOAL_MAX_TURNS = 10`.

### Tasks for the worker

1. Read `AgentDriver::compact` and the request that it builds. Read how the service task gets the end state of a run: `Done`, `Cancelled` or `Error`. Correct
   this RFC where a detail differs, before any code.
2. Write `judge` and `parse_verdict`, with unit tests for the parser.
3. Add the goal state, `Command::Goal` and the two events to the service.
4. Add `Action::Goal`, the label for an automatic prompt and the sidebar section in
   `buu-tui`. Add the help line.
5. Update the "Interactive keys and commands" and "RPC protocol" sections of
   `README.md`, and the module table in `docs/DEVELOPMENT.md`.
6. Run `just check`.

These rules from `AGENTS.md` apply:

- Drive the agent with `strands::testing::MockModel`. Script the answers of the check
  in the order of the calls.
- Front ends use `UiEvent`. `Verdict` does not leave `buu-agent` as a Strands type.

### Acceptance checks

Unit tests of `parse_verdict`:

- `{"met": true, "reason": "3 tests pass"}` parses, with and without a code fence.
- `yes` and an empty text are rejected.

Tests of the service, with a scripted model:

- The goal is met at the first check. The events have the notice with the reason and
  one `AutoPrompt`, the first prompt.
- The goal is not met, then met. The events have an `AutoPrompt` with the reason, and
  the model ran two times for the work and two times for the check.
- The goal is never met. The service stops after ten automatic turns, and the goal is
  still set.
- A cancel during a run stops the loop, and the check does not run.
- A run that ends with an error does not lead to a check.
- A verdict that does not parse stops the loop, and the notice has the text.
- A prompt of the user in the queue runs before the automatic prompt.
- `Goal(None)` removes the goal, and the next run has no check.
- After `NewSession`, the goal is gone.
- The conversation has the automatic prompts and does not have the check.

Tests in `buu-tui`:

- `/goal`, `/goal clear` and `/goal all tests pass` parse to `Action::Goal`.
- The drawn sidebar has the goal and the count.
- An `AutoPrompt` shows with the label `goal`.

## Impact and migration

For a user who does not type `/goal`, buu works as before. To roll back, revert the commit. buu
stores nothing new, and an automatic prompt in a saved session is a normal user message.

## Drawbacks

- Each check is one more model call on the main model, with the whole conversation as
  input. The prompt cache lowers the price, and it does not remove it.
- The loop uses tokens while the user is away. The limit of ten turns bounds it.
- The model judges its own work, and it can say that a goal is met too early. A goal
  that a command can prove, such as a passing test, works best.
- With `--yolo`, the loop runs tools for up to ten turns with no person in between.
- A goal is lost at `--resume`, and the user has to set it again.

## Alternatives considered

- A pinned goal that buu only shows and repeats to the model, with no loop. It is
  smaller, and the user still types `continue`.
- A small model for the check. It is cheaper. buu cannot build the small model of a
  provider today, because that code is private in `strands-harness`.
- A command as the condition, such as `cargo test`, with the exit code as the verdict.
  It cannot be wrong about the result, and it fits only goals that a command can prove.
- A check that runs as a tool call of the agent. The agent then selects the time to stop, which is the fault that this feature corrects.

## Supporting materials

- `AgentDriver::compact` in `crates/buu-agent/src/driver.rs` builds a request with the
  system prompt of the agent and calls `stream_aggregated` on the model.
- The service task in `crates/buu-agent/src/service.rs` keeps a queue of commands and
  drops the queued prompts after a cancel.

## Open questions

1. Is ten the right limit, and does it need a key or an argument?
2. Does a later change save the goal for `--resume`?
3. Does print mode get a `--goal` option in a later change?
4. Does the condition also accept a command, with the exit code as the verdict?

## Decision

The proposal is approved and built in commit `3512ccd`. Each goal has code and a test in the tree. A review on 2026-12-20 read the code and the tests, and `just test` passes.

- Follow-up: tests that `/resume` clears the goal and that `/fork`, `/model` and `/compact` keep it.

## References

- `crates/buu-agent/src/driver.rs`: `AgentDriver::compact` and `AgentDriver::run`.
- `crates/buu-agent/src/service.rs`: the service task and its queue.
- `crates/buu-tui/src/sidebar.rs`: the sections of the sidebar.
