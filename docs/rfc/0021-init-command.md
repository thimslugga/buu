---
id: "0021"
title: "add an /init command"
status: draft
date: "2026-12-20"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: ""
tags: ["tui", "docs"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0021: add an /init command

## Summary

Add `/init`. It sends the agent a fixed prompt to study the repository and write an
`AGENTS.md` file with the structure, the commands and the rules that a future session needs.

## Context and problem statement

A new project has no `AGENTS.md`. The agent then starts each session without knowledge of it.
The user writes the file by hand or asks the agent in free words, and the result differs each
time.

## Goals and non-goals

Goals:

- `/init` starts one run with a built-in prompt, using the normal tools and approvals.
- The prompt requests a short file with the layout, the commands to build, test and lint, the code conventions that the repository shows, and the rules that the maintainers wrote down.
- If `AGENTS.md` exists, the agent reads it and proposes edits instead of replacing it.
- The agent checks each command it writes against the build files before it lists it.

Non-goals:

- A new tool or a new mode. The command sends a prompt.
- Generating other files such as `CLAUDE.md`.
- A configurable template. Another prompt can come from `.agent/commands/` files, as RFC-0009 allows.

## Proposed solution

### Behavior

1. `/init` is a built-in command, so a project file named `init` does not replace it.
2. It sends the prompt as the next user prompt. The conversation shows the prompt with the
   label `init`, as the goal check labels its prompts.
3. The prompt tells the agent to read the README, the build files (`Cargo.toml`,
   `package.json`, `justfile`, `Makefile` and the like), the CI files, and a sample of the
   source, and to write `AGENTS.md` at the project root.
4. The prompt limits the file to about 150 lines and plain commands in code blocks. It forbids secrets and any command that the agent did not find in a file.
5. The `write` tool asks for approval as usual. With `--yolo` it writes at once.
6. `/init` during a run is queued as any prompt.

### Design

- `commands.rs` adds a `BUILTIN` row and an arm that returns `Action::Prompt` with the text
  of a constant `INIT_PROMPT`. The text is in its own file, `init_prompt.md`, included with `include_str!`, so a reader can edit it as prose.
- The prompt file passes the `Prompts` Vale style, as other instruction files do.

### Tasks for the worker

1. Write the prompt text. Check it against a real run on two repositories, one with an
   `AGENTS.md` and one without, and record the results in this RFC.
2. Write tests first. Cover the parse of `/init`, the sending of the text as a prompt, and the rule that a project command named `init` does not replace it.
3. Add the row, the arm and the file.
4. Update `docs/INTERFACES.md` and the README.
5. Run `just check`.

## Impact and migration

None. The command is new.

## Drawbacks

- The result depends on the model, and the file needs a human read before it is committed.
- A run of the command costs tokens in proportion to the repository.

## Alternatives considered

- A skill. A skill loads when the model decides, and the user wants a command that always
  runs.
- A project command file. It works today and needs the file in each project.

## Open questions

- Should `/init` refuse to run when `AGENTS.md` exists and is over some size?

## Decision

<!-- Fill this section when the proposal closes. -->

## References

- [RFC-0009](0009-project-commands.md): project commands.
- `crates/buu-tui/src/commands.rs`: `BUILTIN` and `parse`.
