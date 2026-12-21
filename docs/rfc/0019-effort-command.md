---
id: "0019"
title: "add an /effort command"
status: approved
date: "2026-12-20"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as /effort."
tags: ["tui", "models"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0019: add an /effort command

## Summary

Add `/effort`. `/effort LEVEL` sets the reasoning effort of the model, and `/effort` with no
argument opens a list of the levels. It is a short form of `/config model_effort`.

## Context and problem statement

The key `model_effort` takes `auto`, `off`, `minimal`, `low`, `medium`, `high`, `xhigh` or
`max`. The user changes it with `/config`, which takes four keystrokes through a long list.
The levels are not visible until the user opens that list.

## Goals and non-goals

Goals:

- `/effort` opens a list of the eight levels, with the current one marked.
- `/effort LEVEL` sets the level and saves it. The agent is rebuilt, as `/model` does.
- A level that the provider does not support fails the rebuild with an error, and the agent stays as it was.
- `/effort` shows the current level and the source of the value.

Non-goals:

- A new set of levels.
- A different level for each model.
- Changing the effort of a helper agent on its own.

## Proposed solution

### Behavior

1. `/effort` with no argument opens the overlay with the levels. Enter applies the level.
2. `/effort LEVEL` goes through `Command::Set` for `model_effort`, the path of `/config`. The
   notices and the failure rules are the same. A word that is not a level leaves the setting as it was and lists the levels.
3. After a change the notice is the one of `/config`. The harness fails the build for a level that the provider does not take, and the notice then shows that error. A model instance, which only tests use, ignores the setting.
4. With `--ephemeral-session` the change is saved and applies at the next start.

### Design

- `commands.rs` parses `/effort [LEVEL]` into `Action::Effort(Option<String>)`.

- The overlay reuses `EFFORTS` from `buu-config`.

### Tasks for the worker

1. Read how the harness applies `maybe_effort` for each provider and for a model instance. Result: the harness maps the level to each provider and fails for an unsupported one, and it ignores the level for a model instance. A `chatgpt/` model refuses `max`. Record this in `docs/findings.md`.
2. Write tests first. Cover the parse, the list and the change.
3. Add the command and the notice.
4. Update `docs/INTERFACES.md` and the README.
5. Run `just check`.

## Impact and migration

None. `/config model_effort` keeps working.

## Drawbacks

- The key `model_effort` has two commands that change it.

## Alternatives considered

- Keep `/config` only. It works and is slow for a setting that people change often.

## Open questions

- Should the list hide the levels that the current model does not take? The first version shows all eight, and a bad choice gives the error of the harness.

## Decision

The proposal is approved and built. The code is in the working tree and is not committed yet.
`/effort` opens the list of levels, and `/effort LEVEL` goes through the `/config` path. The
spike found that the harness fails the build for an unsupported level, so the RFC dropped the
planned `supports_effort` check and its notice.

## References

- `crates/core/buu-config/src/settings.rs`: `EFFORTS` and `KEYS`.
- [RFC-0003](0003-config-command.md): `/config`.
