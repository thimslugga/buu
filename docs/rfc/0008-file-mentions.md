---
id: "0008"
title: "complete file paths after an at sign in the input box"
status: approved
date: "2026-12-12"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as @ file completion."
tags: ["tui", "input"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0008: complete file paths after `@` in the input box

## Summary

In the input box of the interactive UI, `@` opens a list of the files in the project.
The user types part of a name, selects a path, and the path goes into the prompt. The
model gets the path as text and reads the file with `read`.

The change adds a completion popup to `buu-tui`. [RFC-0009](0009-project-commands.md)
uses the popup for command names as well.

## Context and problem statement

To point the model at a file today, the user types the whole path from memory, such as
`crates/core/buu-config/src/instructions.rs`. A wrong letter costs a failed `read` and
one more model call.

## Goals and non-goals

Goals:

- The user inserts a correct project path with a few keys.
- The list has the files that git tracks and the new files that git does not ignore.
- The prompt goes to the model as the user sees it.
- The popup does not slow the typing.

Non-goals:

- The content of the file in the prompt. The model reads the file itself.
- Completion for symbols, URLs or sessions.
- Fuzzy matching.
- Images and other attachments.
- The RPC and ACP front ends.

## Proposed solution

### Behavior

```text
  crates/buu-tui/src/num.rs
▸ crates/buu-tui/src/sidebar.rs
  crates/buu-tui/src/text.rs                    3 of 3
╭──────────────────────────────────────────────────────╮
│ fix the width in @buu-tui/s                          │
╰──────────────────────────────────────────────────────╯
```

1. As the first character of the input or after a space, `@` opens the popup.
   An `@` inside a word, as in `a@b.com`, does not open it.
2. The text after `@` up to the cursor is the query. The popup lists the paths that
   contain the query, with no regard to case. A match in the file name comes before a
   match in a directory name, and a shorter path comes first.
3. The popup shows at most eight rows, above the input box, over the bottom of the
   conversation, with the number of matches in its frame. On a short terminal it shows
   fewer rows, and below three rows high it does not draw.
4. Up and Down move the selection. Tab or Enter replaces the query with the path and
   adds a space. Esc closes the popup and leaves the text as it is.
5. A directory row ends with `/`. After the user accepts it, the popup shows the
   content of that directory.
6. A path with a space goes in as `@"my notes/plan.md"`.
7. With the popup closed, the keys work as they do today.

The list of paths:

- Inside a git repository, buu runs
  `git ls-files -z --cached --others --exclude-standard` in the working directory.
- Outside a repository, or after a `git` failure, buu walks the working directory to a depth of four. It skips hidden directories, `target` and `node_modules`.
- buu leaves out the paths that `protect` covers. The list of `protect` is the one that
  the session started with, and `/agent` does not change it.
- The list has at most 20,000 paths. buu builds it in a background task at the first
  `@`, and again at each later `@` that opens the popup.

The prompt goes out as typed, with the `@`. The system prompt gets one rule:
``A word that starts with `@` is a path in the working directory. To get its content, read the file.``

### Design

- A new module, `crates/buu-tui/src/complete.rs`, has the popup and its logic:

  ```rust
  /// The start of the word at the cursor and its text, for a word that starts with `trigger`.
  pub fn token_at(input: &str, cursor: usize, trigger: char) -> Option<(usize, &str)>;

  /// The paths of a project, with the directories between them and a lower-case copy.
  pub struct Index {/* ... */}

  impl Index {
      /// The paths that contain `query`, best first, at most `limit`, and the count of
      /// all matches. The path that is the query is left out.
      pub fn rank(&self, query: &str, limit: usize) -> (Vec<&str>, usize);
  }

  pub struct Popup {
      pub start: usize,
      pub matches: Vec<String>,
      pub selected: usize,
      pub total: usize,
  }
  ```

- `App` gets `complete: complete::State`, with the popup, the last `Arc<Index>`, and
  the flags for a scan. `on_key` sends Up, Down, Tab, Enter and Esc to an open popup
  first, and it updates the popup after each other key. Esc closes the popup for the
  word until the word ends. The directories are derived from the file paths, so the
  list has rows for them.

- `complete::scan` builds the list of paths. `run` starts it with `spawn_blocking` and
  takes the result from a channel in the event loop, so that a large repository does
  not block a key.

- `buu_tui::Options` gets `protect: buu_agent::protect::Protect`, which `buu-cli` builds
  from the `protect` key.

- `SYSTEM_PROMPT` and `base_prompt` in `crates/buu-agent/src/driver.rs` get the rule.
  The rule shows when the `read` tool is on.

### Tasks for the worker

1. Read `App::on_key`, `input_layout` and `draw` in `crates/buu-tui/src/lib.rs`. Make
   sure where the popup fits above the input box on a small terminal. Correct this RFC
   where a detail differs, before any code.
2. Write `complete.rs` with its unit tests.
3. Write the path list with the git command, the walk and the filter.
4. Connect the popup to `on_key`, `draw` and `run`.
5. Add the rule to the system prompt.
6. Update the "Interactive keys and commands" section of `README.md` and the module
   table in `docs/DEVELOPMENT.md`.
7. Run `just check` and `just bench-tui`.

These rules from `AGENTS.md` apply:

- In the TUI, convert numbers with `buu_tui::num`, and take colors from the theme.
- Clippy denies `unwrap` outside tests.
- Put the directories of a test under `target/` or in a `tempfile` directory.

### Acceptance checks

Unit tests in `complete.rs`:

- `token_at` finds the word for `@src` at the start and after a space. It returns
  `None` for `a@b.com` and for a cursor outside the word. It works with text that has
  characters of more than one byte.
- `rank` puts a match in the file name before a match in a directory name, and a
  shorter path before a longer one. It ignores case and respects the limit.

Tests of the path list:

- The parser splits the output of the git command at the zero bytes.
- The walk of a temporary directory skips `.git`, `target` and a directory at depth
  five.
- A path that the filter rejects is not in the list.

Tests in `buu-tui`, with `TestBackend`:

- After the user types `@nu`, the popup shows the paths that have `nu`.
- Tab replaces `@nu` with the selected path and a space, and the popup closes.
- A directory row keeps the popup open with the content of the directory.
- Esc closes the popup, and the input still has `@nu`.
- A path with a space goes in with double quotes.
- With the popup open, Enter does not send the prompt.
- The drawn screen has the popup above the input box and the count.

Measured:

- `just bench-tui` gives the same time for typed text as the baseline in
  `docs/PLAN.md`, within the spread of the runs. Done: the median was 0.20 ms against
  0.4 ms. The run types no `@`, and the cost of the ranking on a list of 20,000 paths is
  not measured.

## Impact and migration

A message that has `@` followed by text now opens a popup. Esc or a space closes it,
and the text goes out as before. To roll back, revert the commit.

## Drawbacks

- The model can ignore the rule and not read the file. The alternative that sends the
  content does not have this fault.
- The list is as old as the last `@`. A file that a tool creates during a run shows
  only after the next `@`.
- A repository with more than 20,000 files gets a cut list, and a file can be absent.
- The popup takes Up, Down, Tab and Enter while it is open, and a user has to learn
  that Esc gives them back.
- The walk outside a repository can list build output that a tool put in a directory
  with another name.

## Alternatives considered

- Send the content of each file with the prompt. It saves a tool call for each file
  and spends context at once. buu then has to apply `protect` and a size limit itself.
- Complete with Tab on any path-like word, and not on `@`. The user then gets a popup
  for words that are not paths.
- Walk the directory in each case, with no git command. It needs a parser for
  `.gitignore` files, or it lists ignored files.

## Supporting materials

- `App` in `crates/buu-tui/src/lib.rs` has the input as a `String` and the cursor as
  a character index.
- `git_branch` in that file already reads the repository of the working directory.
- `docs/PLAN.md` has the baseline for typed text: a median of 0.4 ms.

## Open questions

1. Does a long path show cut at the start or in the middle in the popup?
2. Does the popup also open for `@` in the middle of a run, while the input is queued?
   The proposal says yes.
3. Does the list include directories as rows of their own, as proposed, or only files?

## Decision

The proposal is approved and built in commit `1adf560`. Each goal has code and a test in the tree. A review on 2026-12-20 read the code and the tests, and `just test` passes.

- `docs/INTERFACES.md` does not list the keys of the popup. The README does.
- Follow-up: a test for the system prompt rule about `@` paths.

## References

- `crates/buu-tui/src/lib.rs`: `App::on_key`, `input_layout`, `draw` and `git_branch`.
- `crates/buu-agent/src/protect.rs`: the check for protected paths.
- [RFC-0009](0009-project-commands.md): completion of command names with the popup.
