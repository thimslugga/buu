---
id: "0009"
title: "load slash commands from the project and list them"
status: approved
date: "2026-12-12"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as project slash commands with completion."
tags: ["tui", "commands"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0009: load slash commands from the project and list them

## Summary

A project can bring its own slash commands in `.agent/commands/`. A command file can
describe itself in a short front matter block. `/help` lists the commands, and `/` in
the input box completes their names. The change is in `commands.rs` of `buu-tui`, and
it uses the popup of [RFC-0008](0008-file-mentions.md).

## Context and problem statement

Today `/name args` runs the prompt template `~/.config/buu/prompts/<name>.md`. buu
reads the file at each use, and a new file works without a restart. That feature has
these limits:

- The templates are per user. A team cannot share a command with a repository.
- `/help` does not list the templates, and the user has to remember each name.
- A template cannot say what it is for or which arguments it takes.

## Goals and non-goals

Goals:

- A command file in the repository works for each person who clones it.
- The user can see the commands that exist, with a description of each.
- The user can complete a command name with a few keys.
- A new or changed file works without a restart, as it does today.

Non-goals:

- Commands that run a program.
- Commands from MCP servers.
- Commands that a compiled-in extension registers.
- Keys of the front matter that change the model or the tools for one command.
- The RPC and ACP front ends.

## Proposed solution

### Behavior

buu looks for `/name` in this order:

1. The built-in commands.
2. `.agent/commands/<name>.md` in the working directory.
3. `~/.config/buu/prompts/<name>.md`.

A project command replaces a user command with the same name. That is the rule that
skills follow. A file cannot replace a built-in command.

A command file can start with front matter:

```markdown
---
description: Review the staged changes
argument-hint: [focus]
---

Review the output of `git diff --staged`. Focus on $ARGUMENTS.
```

- The front matter is the block between two `---` lines at the top of the file. Each
  line in it is `key: value`.
- buu reads `description` and `argument-hint`. It ignores other keys, so that a file
  from another tool still loads.
- buu removes the block before it fills `$ARGUMENTS` and `$1` to `$9`.
- A file with no front matter works as it does today. Its description is its first
  line, cut to 60 characters.
- A block with no closing `---` line is not front matter. The whole file is the template.

`/help` shows the commands after the built-in ones:

```text
Project commands (.agent/commands):
/review [focus]         Review the staged changes
User commands (~/.config/buu/prompts):
/standup                Summarize the commits of the last day
```

Completion:

1. `/` as the first character of the input opens the popup with the built-in commands
   and the command files.
2. The text after `/` filters the names. A row has the name, the hint and the
   description.
3. Tab replaces the text with the name and a space. Enter sends the line as typed.
4. The popup closes after the first space.

buu reads the two directories each time it shows `/help` or opens the popup.

### Design

- `commands.rs` gets the list, the table of built-in commands and the front matter:

  ```rust
  pub enum CommandSource {
      BuiltIn,
      Project,
      User,
  }

  pub struct CommandInfo {
      pub name: String,
      pub hint: String,
      pub description: String,
      pub source: CommandSource,
  }

  /// The commands, built-in first, then by directory in the order of `dirs`, sorted by name.
  /// A name that an earlier source has is left out, and so are `exit`, `q` and `?`.
  pub fn list(dirs: &CommandDirs) -> Vec<CommandInfo>;

  /// The text of `/help`. It replaces the `HELP` constant.
  pub fn help(dirs: &CommandDirs) -> String;

  /// The front matter keys of a file and the template text after them.
  fn split_front_matter(text: &str) -> (Vec<(&str, &str)>, &str);
  ```

- `parse` takes `&CommandDirs`, a slice of (source, directory), in the place of the one
  `prompts` path. The rule for
  names does not change: letters, digits, `-` and `_`. It blocks `/../x`.

- The built-in commands get a table with name, hint and description. `HELP` and the
  popup both read it, and the two cannot drift apart.

- `buu_tui::Options` gets `command_dirs` in the place of `prompts_dir`. `buu-cli`
  passes `.agent/commands` of the working directory and `config::prompts_dir()`.

- The popup is `complete.rs` from RFC-0008. `Popup` has a `kind` and a `labels` list.
  With `/` as the first character of the input, the candidates are the `CommandInfo`
  rows, ranked by name with the names that start with the query first. buu reads the
  directories each time the popup opens. Tab completes the name. Enter does not
  complete a command: it sends the line as typed.

### Tasks for the worker

1. Read `commands.rs` and each caller of `parse`. Correct this RFC where a detail
   differs, before any code.
2. Add the table of built-in commands, and build `HELP` from it.
3. Add `split_front_matter`, `list` and the directory order to `parse`.
4. Connect the popup. `complete.rs` exists from RFC-0008.
5. Add an example command to `contrib/commands/`.
6. Update the "Interactive keys and commands" section of `README.md` and the module
   table in `docs/DEVELOPMENT.md`.
7. Run `just check`.

These rules from `AGENTS.md` apply:

- Put the directories of a test in a `tempfile` directory.
- The `contrib` directory is excluded from the Vale and rumdl checks.

### Acceptance checks

Unit tests in `commands.rs`:

- A file in the project directory replaces a file with the same name in the user
  directory.
- A file with the name `quit.md` does not replace `/quit`.
- The front matter is not part of the prompt, and `$ARGUMENTS` is filled after it.
- `list` gives the `description` and the `argument-hint` of a file with front matter.
- A key that buu does not know is ignored.
- A file with an open `---` block is a template as a whole.
- A file with no front matter gets its first line as the description.
- `list` is sorted, and each row has the right source.
- `/../etc/passwd` is still not a command.

Tests in `buu-tui`, with `TestBackend`:

- `/help` has the project command with its hint and description.
- After the user types `/re`, the popup has `/resume` and `/review`.
- Tab completes the name and adds a space, and the popup closes.
- A file that the test adds after the start shows in the next popup.

## Impact and migration

The user directory and the template syntax do not change. A file in
`~/.config/buu/prompts/` that starts with a `---` block now loses that block from its
prompt. To roll back, revert the commit.

## Drawbacks

- A cloned repository can bring a command with a harmful prompt. The user has to type
  the command, `/help` shows where it comes from, and the approvals still apply.
- The project directory has the name `commands` and the user directory has the name
  `prompts`. A user can mix up the names.
- The popup takes Tab after `/`.
- buu reads two directories at each popup. For some hundred files this is fast, and
  for a directory on a slow network disk it is not.

## Alternatives considered

- Load the commands one time at the start. It is faster, and a new file then needs a
  restart, which is a step back from today.
- A YAML parser for the front matter. It accepts each YAML form, and it is one more
  dependency for two keys.
- `.agent/prompts/` as the project directory, to match the user directory. The user
  chose the name `commands`.

## Supporting materials

- `load_template` in `crates/buu-tui/src/commands.rs` reads the file at each call.
- The project already uses `.agent/skills` and `.agent/sessions`.
- `config::skill_dirs` gives a project skill priority over a user skill with the same
  name.

## Open questions

1. Does buu also read `~/.config/buu/commands/`, so that the two directories have one
   name?
2. Does the ACP front end send the list to the editor in a later change?
3. Does buu show a notice the first time that a project command runs in a repository?

## Decision

The proposal is approved and built in commit `d6af110`. Each goal has code and a test in the tree. A review on 2026-12-20 read the code and the tests, and `just test` passes.

- Follow-up: a drawn-UI test that `/help` shows a project command.

## References

- `crates/buu-tui/src/commands.rs`: `parse`, `load_template`, `expand` and `HELP`.
- `crates/core/buu-config/src/config.rs`: `prompts_dir` and `skill_dirs`.
- [RFC-0008](0008-file-mentions.md): the completion popup.
