---
id: "0007"
title: "export a session to a Markdown file"
status: approved
date: "2026-12-12"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as /export."
tags: ["tui", "sessions"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0007: export a session to a Markdown file

## Summary

Add an `/export` command to the interactive UI. It writes the conversation of the
current session to a Markdown file that a person can read, share or commit. The change
adds one module to `buu-agent` and one command to the service. It does not add a dependency.

## Context and problem statement

A session is saved in `.agent/sessions` in the format of Strands. That format is for
the agent, and a person cannot read it with ease. To share what the agent did, a user
copies text out of the terminal, and the tool calls are lost.

`AgentDriver::history` already turns the saved messages into a list of user texts,
agent texts and tool calls. The ACP front end uses that list to replay a session.

## Goals and non-goals

Goals:

- `/export` writes one Markdown file with the prompts, the answers and the tool calls.
- The file renders well on GitHub and in an editor.
- buu does not overwrite a file that exists.
- The command works with `--ephemeral-session`.

Non-goals:

- Other formats, such as HTML or JSON.
- An export from the command line by session id.
- An import of an exported file.
- The diff of each `write` and `edit`, because the saved session does not have the diffs.
- The conversations of helper agents. The file has their tool calls only.

## Proposed solution

### Behavior

| Input            | What it does                                                    |
| ---------------- | --------------------------------------------------------------- |
| `/export`        | Writes `buu-<session id>.md` in the working directory           |
| `/export <path>` | Writes to the path. `~` and a relative path are allowed         |

1. The export waits for the end of the current run, because commands run in order.
2. After the write, a notice gives the path and the number of messages:
   `exported 42 messages to buu-a418a51d.md`.
3. If the file exists, buu does not write, and the notice says so. The user gives
   another path or removes the file.
4. For a session with no messages, the notice is `nothing to export`.
5. If the directory of the path does not exist, the notice gives the error. buu does
   not create directories for an export.

The file has this form:

````text
# buu session a418a51d

- Project: buu
- Model: anthropic/claude-opus-5-5
- Exported: 2026-12-12 10:31 UTC

## User

Fix the failing test.

## buu

I read the test first.

- `read` crates/buu-tui/src/num.rs (ok)
- `shell` cargo test -p buu-tui (failed)

  <details><summary>output</summary>

  ```text
  test num::tests::ratio_of_zero ... FAILED
  ```

  </details>

The test fails because `ratio` divides by zero.
````

Rules for the content:

- A `## User` section has the prompt as the user typed it.
- A `## buu` section has the text and the tool calls of one answer, in order.
- A tool call is one list item with the tool name, a short form of the input and
  `ok` or `failed`. The short form is the one that the UI shows.
- The output of a failed call follows in a `details` block, cut to 40 lines. The
  output of a successful call is left out.
- The fence around the output of a failed call is longer than the longest run of
  backticks in that output. Text that has a fence of its own then cannot end the block.
  The prompts and the answers go in as they are, so a heading in them is a heading in
  the file.
- The count in the notice is the number of prompts plus the number of answer texts.
  A tool call is not a message.
- The file ends with one newline.

### Design

- A new module, `crates/buu-agent/src/export.rs`, has one pure function:

  ```rust
  pub struct ExportMeta {
      pub session: String,
      pub project: String,
      pub model: String,
      /// The time of the export, as text. The caller gives it, and a test uses a fixed one.
      pub exported: String,
  }

  /// The Markdown text of a conversation, and the number of messages in it.
  pub fn markdown(items: &[HistoryItem], meta: &ExportMeta) -> (String, usize);
  ```

- `Command` gets `Export(PathBuf)`. The service calls `AgentDriver::history`, then
  `markdown`, and writes the file with `OpenOptions::new().write(true).create_new(true)`.
  That call fails for a file that exists, and no second program can get in between.

- `commands.rs` in `buu-tui` gets `Action::Export(Option<String>)`. The UI resolves
  `~` and the default name, and sends the full path.

- The short form of a tool input, `summarize_input`, moves from `buu-tui` to
  `export.rs`. Only the UI used it before, and it now uses the `buu-agent` copy.

- `export.rs` also has `write_new` for the file and `utc_text` for the time, so that
  a date crate is not a dependency. `AgentDriver` gets `model_name`.

### Tasks for the worker

1. Read `AgentDriver::history` and `summarize_input`. Make sure that `history` works
   with sessions off. Correct this RFC where a detail differs, before any code.
2. Write `export.rs` with its unit tests, and export it from `lib.rs`.
3. Move the short form of a tool input to `buu-agent`.
4. Add `Command::Export` to the service, and `Action::Export` with the help line to
   `buu-tui`.
5. Update the "Interactive keys and commands" section of `README.md` and the module
   table in `docs/DEVELOPMENT.md`.
6. Run `just check`.

These rules from `AGENTS.md` apply:

- Put the files of a test under `target/` or in a `tempfile` directory.
- Clippy denies `unwrap` outside tests. Return the write error as text for the notice.

### Acceptance checks

Unit tests of `markdown`:

- A conversation with a prompt, a text, a successful call and a failed call gives the
  expected file. Compare it with a snapshot.
- An output that has a fence of three backticks gets a fence of four around it.
- The output of a failed call with 100 lines is cut to 40, with a line that counts the
  rest.
- An empty list gives a count of zero.

Tests of the service, with a scripted model:

- After one run, `Export` writes the file, and the notice has the path and the count.
- A second `Export` to that path leaves the file as it was, and the notice says that
  the file exists.
- `Export` to a directory that does not exist gives a notice with the error.
- `Export` works with sessions off.

Tests in `buu-tui`:

- `/export` and `/export notes/run.md` parse to `Action::Export`.
- The default path has the session id and ends with `.md`.

## Impact and migration

The command is new, and it does not change saved data. To roll back, revert the commit.

## Drawbacks

- The file can have secrets that were in the conversation, such as the output of a
  command. buu does not filter them, and the user decides where the file goes.
- The file has no diffs, and a reader does not see what an `edit` changed.
- A long session gives a long file. buu does not split it.
- The form of the file is one more thing to hold stable for users who process it.

## Alternatives considered

- Write the transcript of the UI as plain text. It has the diffs of the current run,
  and it loses everything from before a `--resume`.
- Include the output of each call. The file then grows by a large factor, and most of
  it is file content that the repository already has.
- Overwrite the file. It is simpler, and a typing mistake can then destroy a file.

## Supporting materials

- `HistoryItem` in `crates/buu-agent/src/driver.rs` has `User` and `Agent`, and an
  `Agent` item is a `Text`, a `ToolStart` or a `ToolEnd` event.
- The README states that a replayed `write` or `edit` has no diff.

## Open questions

1. Does the file also get the output of successful calls, behind a `details` block?
2. Does `buu --export <id>` follow in a later change, for scripts?
3. Does buu refuse to export into a path that `protect` lists?

## Decision

The proposal is approved and built in commit `5ae8a00`. Each goal has code and a test in the tree. A review on 2026-12-20 read the code and the tests, and `just test` passes.

## References

- `crates/buu-agent/src/driver.rs`: `AgentDriver::history` and `HistoryItem`.
- `crates/buu-agent/src/service.rs`: `Command` and the service task.
- `crates/buu-tui/src/lib.rs`: `summarize_input`.
- `crates/extend/buu-acp/src/lib.rs`: the replay of a session, which uses `history`.
