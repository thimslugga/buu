---
id: "0018"
title: "add a /skills command"
status: draft
date: "2026-12-20"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: ""
tags: ["tui", "skills"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0018: add a /skills command

## Summary

Add `/skills`. It lists the available skills with their descriptions, and lets the user
disable a skill and enable it again. The choice is saved, and the agent is rebuilt without
the disabled skills.

## Context and problem statement

The sidebar lists skill names. The user cannot see a description, the directory a skill came
from, or turn one off. A skill with a vague description loads at the wrong time, and the
only cure is to move or delete the file.

## Goals and non-goals

Goals:

- `/skills` opens a list of skills. Each row shows the name, a short description and the
  source directory.
- A key on a row shows the full description.
- Enter disables or enables the skill. The change applies to the session at once and is
  saved.
- A disabled skill is not offered to the model.

Non-goals:

- Creating or editing a skill.
- Installing a skill from a URL.
- RPC and ACP commands.

## Proposed solution

### Behavior

1. `/skills` opens the overlay list with the keys of `/config`.
2. buu finds skills in the directories that it already uses: the `skills` key, `--skills`,
   the user directory and `./.agent/skills`. A row shows which one.
3. Enter changes `disabled`. buu saves the name to the key `skills_disabled` and rebuilds
   the agent without that skill. The conversation carries over.
4. With `--ephemeral-session` the change is saved and applies at the next start.
5. A name in `skills_disabled` that matches no skill gives a notice at start and is kept.

### Design

- `Config` gets `skills_disabled: Vec<String>` and a row in `KEYS`.
- `settings::save` writes a list of strings. RFC-0017 adds the same feature, so the first
  RFC to land adds it.
- `buu-agent` loads each skill with the `Skill` loader of Strands and drops the disabled ones. It passes the rest to the harness as skill sources. `session_and_skills` in `driver.rs`
  is the place.
- A new `UiEvent::Skills` gives the rows to the front end.

### Tasks for the worker

1. Check that the loader of Strands finds the same skills as the harness does for a
   directory, including nested directories and the default `./.agent/skills`. Record the
   answer in `docs/findings.md`.
2. Write tests first. Cover the list of a directory, a disable that removes a skill from the prompt, and an enable that restores it.
3. Add the key, the event and the overlay.
4. Update `docs/INTERFACES.md`, the README and `docs/DEVELOPMENT.md`.
5. Run `just check`.

## Impact and migration

The default is an empty list, so nothing changes for a current user.

## Drawbacks

- buu loads the skills itself, so a difference between its loader and the harness loader
  would show as a skill that is listed and not offered, or the reverse.

## Alternatives considered

- Move the skill file out of the directory. This is the current way.
- Let the model choose. The model already chooses from the descriptions, and the user wants
  a switch that does not depend on that choice.

## Open questions

- Should the list also show the skills that the model loaded in this session?

## Decision

<!-- Fill this section when the proposal closes. -->

## References

- `crates/buu-agent/src/driver.rs`: `session_and_skills`.
- [RFC-0017](0017-mcp-command.md): the same overlay and list save.
