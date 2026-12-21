---
id: "0015"
title: "add a built-in ponytail mode"
status: approved
date: "2026-12-20"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as /ponytail with a session level and a default level."
tags: ["driver", "tui", "config"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0015: add a built-in ponytail mode

## Summary

Add a `ponytail` mode to buu, modeled on the pi extension of the same name
(`pi-extension/index.js` in the upstream repository). The mode has four levels: `off`,
`lite`, `full` and `ultra`. At a level other than `off`, buu adds a block of rules to the
system prompt. The rules tell the model to make the smallest change that fully solves the
task, and to end its reply with what it skipped and what risk remains.

As in the extension, the level has two scopes. The session level changes with
`/ponytail LEVEL` and is saved with the session. The default level is the configuration key
`ponytail`, which `/ponytail default LEVEL` saves. A change of the session level does not
rebuild the agent.

## Context and problem statement

A user who wants this behavior today has two choices. One is to copy `contrib/skills/ponytail/`
into the skills directory, which the model then loads when its description matches the task.
The other is to paste the rules into the `instructions` key of a profile, as
`contrib/agents/coder.toml` does in a shorter form. Neither choice has a switch. The user
cannot turn the mode on for one hard task and off again, or move between `lite` and
`ultra`, without editing a file and restarting.

A skill loads only when its description matches the task. The user then gets the rules some
of the time. A mode that the user chose must apply to each turn.

## Goals and non-goals

Goals:

- `/ponytail LEVEL` changes the level of the running session, and the conversation is
  untouched.
- The session level is saved with the session. `/resume` and `/fork` bring it back.
- A separate default level applies to each new session. The user saves it with
  `/ponytail default LEVEL` or the `ponytail` key, and a profile can set it.
- At `off`, the system prompt is byte for byte the one that buu builds today.
- The sidebar shows the level when it is not `off`.
- Each level has a clear text, and a test shows that the three texts differ.
- The user can turn the mode off in chat with `stop ponytail` or `normal mode`, as in the
  extension.
- A helper agent hears about the mode in the task that the main agent gives it. The block
  itself stays in the prompt of the main agent.

Non-goals:

- A rewrite of the main system prompt.
- A setting that changes the tools or the approval rules. The mode changes advice only.
- The skill aliases of the extension: review, audit, gain, debt, help and task-to-pr.
- An environment variable or a command-line flag for the level.
- RPC and ACP commands. Those front ends can set the key in the configuration.
- The running indicator of the extension.
- Argument completion after `/ponytail `. The popup completes command names only.
- Syncing the text with the upstream skill after a release. The text belongs to buu.

## Proposed solution

### Behavior

The behavior follows the extension. Where it differs, the text says so.

1. The key `ponytail` takes `off`, `lite`, `full` or `ultra`. It is the default level. The
   default of the key is `off`. A value outside that list stops buu at start with an error
   that states the key and the allowed values. It does not fall back to `off`.

2. A new session, from a start or from `/new`, starts at the default level.

3. `/ponytail LEVEL` sets the session level. The notice reads `Ponytail mode set to LEVEL.`
   A value outside the list leaves the level as it was and gives the notice
   `Unknown ponytail mode: VALUE. Use off, lite, full or ultra.`

4. `/ponytail` with no argument depends on the level. When the level is not `off`, it shows
   the status. When the level is `off`, it sets the session level to the default level, or to
   `full` if the default is `off`.

5. `/ponytail status` shows `Ponytail: current LEVEL, default LEVEL`.

6. `/ponytail default LEVEL` saves the default level to `config.toml`, with the save path
   of `/config`. It does not change the session level. If a profile or a variable also sets
   the key, the notice says that the default stays as that source sets it.
   `/config ponytail LEVEL` does the same.

7. The session level goes into the saved session, as the extension does with its
   `ponytail-mode` entry. buu keeps it in the app state of the agent, under the key
   `ponytail`, and the snapshot of the session saves that state. `/resume ID` restores it,
   and `/fork` copies it. A session saved with no level starts at the default level.

8. buu builds the ponytail block from the session level at the start of each run, as the
   extension does in `before_agent_start`. At `off` the block is left out. A change of the
   level applies at the next run, and a change during a run waits for its end. The agent is
   not rebuilt, and the first request after a change misses the prompt cache once.

9. At a level other than `off`, the system prompt is the base prompt, the tool notes, the
   ponytail block, and then the project instructions. A project can still adjust the block
   in its `AGENTS.md`.

10. When the level is not `off` and a message is exactly `stop ponytail` or `normal mode`,
    ignoring case and the punctuation and spaces at its end, buu sets the session level to
    `off` before it sends the message. The message still reaches the model. A longer
    message that contains the phrase, such as `add a normal mode toggle`, leaves the level as it was.

11. A helper agent does not inherit the system prompt of the main agent
    (`docs/findings.md`), so it does not get the block. At a level other than `off`, the
    `subagent` entry in the system prompt has one more sentence. It tells the main agent
    to give the helper its task in the same terms and to say that the helper must make the
    smallest complete change. A Monty program runs inside the main agent, so it is under
    the same block.

12. The sidebar has a Ponytail section with the level when the level is not `off`. `/config` lists the key with its value and its source.

Difference from the extension: its default level is `full`. The default here is `off`,
because the mode changes how the model answers.

### The text

The block has a base text and one line for the level. The base text follows the rules of the
upstream skill, shortened for the system prompt. The text in the skill that explains how to
turn the mode on and off is not part of it.

```text
Work as a lazy senior developer. The best code is the code never written. Solve the whole
problem with the least new code. End each reply with one or two lines: what you skipped or
did not check, and any risk the user must know.

Before you write, read the task and the code it touches. List each place that your change
must reach: callers, tests, fixtures, config, exports. Check what the change could break
for users, such as data it would destroy or expose and callers that stop working. That is
scope. Extra features are not.

Take the first option that fully works:
1. Skip a feature, option or flexibility that nobody asked for, and name it in one line. A
   vague request gets the smallest version that does the core job.
2. Use what the codebase already has, the way the surrounding code uses it.
3. Use the standard library or a platform feature, unless the project has its own.
4. Use an installed dependency. Never add a dependency for a few lines.
5. Write one line that a reader gets at a glance.
6. Otherwise write the minimum code that works.

Be lazy about the solution and never about the change. Finish every part the task needs,
including the callers, tests and fixtures that your change breaks. Add no abstraction,
wrapper, option, config or "for later" code. Keep the structure of the codebase. Deletion
beats addition. Comment only the why that the code cannot show, in one line. For a bug,
grep each caller of the function and fix the root cause once, in the shared code. Code that
you move keeps its error handling and validation. Between options of equal size, take the
one that is correct on edge cases. New non-trivial logic, such as a branch, a loop, a parser,
money or security, gets one small test or an assert-based check. A shortcut with a known
limit gets a comment in the form `shortcut: <the limit>, <when to upgrade>`.

Never cut validation at trust boundaries, error handling that prevents data loss, security,
accessibility, the calibration that real hardware needs, or anything the user asked for.
```

The level line follows the base text:

| Level   | Line added after the base text                                                                       |
| ------- | ---------------------------------------------------------------------------------------------------- |
| `lite`  | `Build what the user asked. Name the smaller option in one line and let the user pick.`              |
| `full`  | None. The base text is the full level.                                                               |
| `ultra` | `Also question the request. Before you build, push back on any part that the need does not justify.` |

The `shortcut:` comment form comes from the upstream file. The first page fetch lost the
text inside angle brackets, so I read the raw file again and the copy in `contrib/skills/ponytail/`.
Both give the form `shortcut: <the limit>, <when to upgrade>`.

### Design

- A new module `crates/buu-agent/src/ponytail.rs` has `enum Level { Off, Lite, Full,
  Ultra }`, `Level::parse`, `Level::as_str`, `fn block(level) -> Option<String>` and
  `fn is_deactivation(text) -> bool`. The enum has only unit variants, so it needs no
  `Option` fields.
- `DriverOptions` gets `ponytail: Level`, the default level. `AgentDriver` holds the
  session level. `build_agent` appends the block between the tool notes and
  `parent_instructions` for the level that the driver holds.
- A new `Command::Ponytail(Level)` reaches the service. The driver stores the level and
  stores the level in the app state. At the start of each run the driver calls
  `set_system_prompt` with the text for that level, as `build_agent` already does for a
  restored session. The driver sends a new event, `UiEvent::Ponytail`,
  so that the UI shows the level. `/ponytail default LEVEL` uses `Command::Set`, the
  `/config` path.
- The session saves the level in the app state of the agent, the place where the to-do
  list lives (`TODO_STATE_KEY` in `driver.rs`).
- `buu-config` gets `ponytail: Option<String>` in `Config`, validated against `Level` in
  `Config::parse`. `KEYS` in `settings.rs` gets the row
  `key("ponytail", "interface", Some(Kind::OneOf(LEVELS)), "off")`. The test that requires
  a row for each key then passes.
- `commands.rs` in `buu-tui` parses `/ponytail [LEVEL | status | default LEVEL]`. The UI
  checks each message to send with `is_deactivation` while the level is not `off`.
- `buu-tui` shows the level in the sidebar.
- The existing test that checks `prompt == SYSTEM_PROMPT` at `driver.rs:1757` stays and
  covers the `off` case. A new test covers each other level.

### Tasks for the worker

1. Record in `docs/findings.md` what the Strands source shows. `Agent::app_state` is saved
   in the snapshot (`strands-0.1.0/src/agent/snapshot.rs`, lines 223 and 279), and
   `set_system_prompt` exists on the agent. The restore of a session brings back the saved
   system prompt, so buu sets the prompt again after the restore, as `build_agent` does.
2. Write the tests first. Parse tests for the key, including a bad value. A prompt test for
   each level. A test that `off` equals today's prompt. Parse tests for each form of
   `/ponytail`. A test of `is_deactivation` with the exact phrases, the trailing
   punctuation, and a longer message that must not match. A service test that
   `Command::Ponytail` changes the prompt of the next call and keeps the conversation. A
   test that `/resume` and `/fork` restore the level.
3. Add the module, the option, the command, the event, the config key and the settings row.
4. Add the sentence for helper agents to the `subagent` prompt handling, and test that it is
   present only when both `subagent` and the mode are on.
5. Add the sidebar line and a test for it.
6. Update `docs/INTERFACES.md` (the command and the key), the README and the module table
   in `docs/DEVELOPMENT.md`.
7. Run `just check`.
8. Run one live task at each level with a real model. Compare the diff size against `off`
   on a fixed task, and record the numbers in this RFC.

## Impact and migration

The default is `off`, so nothing changes for a current user. A user who keeps the
`contrib/skills/ponytail` skill can leave it or remove it. With both on, the model reads the
rules twice, which costs tokens and changes nothing else. The README says so.

To roll back, set `ponytail = "off"` or run `/ponytail off`. A saved session that has a level
reads as the default level on a build without this change, because the level is extra data.

## Drawbacks

- The block adds an estimated 600 tokens to each request. Task 8 measures it. Prompt caching limits the cost after the
  first request.
- A model follows the rules most of the time and not always. The mode is advice, and it
  does not guarantee a small diff.
- The text is buu's own copy. If the upstream skill improves, someone must port the change.
- A change of the level breaks the prompt cache once, because the system prompt changes.
- The level now has two scopes, which is more to explain than one key.

## Alternatives considered

- Load the skill. `contrib/skills/ponytail/` already exists. buu would force-load it while
  the mode is on. This adds less code, but the text then depends on the skills directory of
  the user.
- A profile with `instructions`. This works today and has no runtime switch.
- An output style. The existing `contrib/output-styles/` files change prose style. Ponytail
  also changes how the model chooses code, so the fit is poor.
- One saved key and an agent rebuild on each change. This is simpler to explain, but a try
  of `ultra` for one task then changes every later session, and a rebuild restarts the
  plugins.
- Session-only level with no default. The user must set it again at each start.

## Supporting materials

- The upstream skill:
  <https://github.com/DietrichGebert/ponytail/blob/main/skills/ponytail/SKILL.md>. It is
  about 860 tokens and defines three levels in one table.
- `contrib/skills/ponytail/SKILL.md`: the copy in this repository.

## Open questions

- Is `off` the right default? The extension defaults to `full`. This RFC proposes `off`.
- Should the block go before or after the project instructions? The RFC puts it before, so
  that a project can adjust it. A project can say in its `AGENTS.md` that the mode is off for
  its work.
- Should a helper agent get the block itself, not only a sentence in its task? That needs a
  plugin that sets the prompt when the helper starts. The RFC leaves it out of the first
  version, and a later RFC can add it.

## Decision

The proposal is approved and built. The code is in the working tree and is not committed
yet. The tests use a scripted model, and `cargo test --workspace` and clippy pass.

- The app state of the agent holds the session level, and the session snapshot saves it.
  `/resume` brings it back, and a test covers a level set before the first run.
- A front end sees the level through `UiEvent::Ponytail`. The service sends it at a change and
  not at the start while the level is `off`, so a script on RPC gets the same events as before by default.
- Live check on 2026-12-20, through the ChatGPT sign-in, one run for each level, with `--yolo`
  in a scratch repository. The task was `Add word counting to textutil.py.` The diffs were
  5, 4, 5 and 4 added lines of code for `off`, `lite`, `full` and `ultra`, plus a test of 10, 7,
  6 and 7 lines. The mode takes effect, because the `lite` and `full` replies end with a limit or
  risk, and the `ultra` reply states its scope before it builds. The task was too small to
  show a size difference, and one run for each level is not a measurement. A larger task and
  several runs are still open.
- Follow-up: the helper agent gets a sentence in its task and not the block itself.

## References

- `crates/buu-agent/src/driver.rs`: `SYSTEM_PROMPT`, `build_agent` and `AgentDriver::set`.
- `crates/core/buu-config/src/settings.rs`: `KEYS` and `Kind`.
- `crates/buu-tui/src/commands.rs`: the slash command parser.
- `contrib/agents/coder.toml`: a profile with short rules in `instructions`.
- [RFC-0003](0003-config-command.md): `/config`, which `/ponytail` reuses.
