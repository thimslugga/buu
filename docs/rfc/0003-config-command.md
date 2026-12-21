---
id: "0003"
title: "add a command to view and change the configuration"
status: approved
date: "2026-12-12"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as /config."
tags: ["tui", "configuration"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0003: view and change the configuration with `/config`

## Summary

Add a `/config` command to the interactive UI. `/config` opens a list of the configuration keys
with their values and where each value comes from. The user changes seven of them
there, or with `/config <key> <value>`. A change applies to the running session, and
buu writes it to `config.toml`.

This is the first time that buu writes its configuration file. The change adds a module to
`buu-config`, one command and one event to `buu-agent`, and a second overlay to
`buu-tui`. It makes `toml_edit` a direct dependency, and the lock file already has it.

## Context and problem statement

A value in the configuration of buu comes from one of these places: the default, `config.toml`, an agent
profile, a command-line option, or an environment variable. Today the user cannot see
which place set a value. An example: `model_effort = "high"` is in `config.toml`, the user
starts `buu --agent planner`, and the profile sets `model_effort = "low"`. The UI does not
show that the model effort is `low`, or why.

To change a key, the user edits `config.toml` by hand and starts buu again.
`/theme`, `/sidebar` and `/model` change the running session only, and the change is
lost at exit.

## Goals and non-goals

Goals:

- `/config` shows each key, its value and its source.
- The user changes `model`, `model_effort`, `theme`, `sidebar`, `subagent`, `monty` and
  `todos` from the UI.
- A change applies to the session at once and is saved for the next start.
- A save does not remove the comments or the layout of `config.toml`.
- A failed change leaves the session and the file as they were.

Non-goals:

- Changes to the safety keys: `approval`, `sandbox`, `sandbox_offline`, `protect` and
  `policy`. The view shows them, and the user edits the file.
- Changes to the list keys, the path keys and `instructions`.
- Saving to an agent profile.
- The RPC and ACP front ends, and a `buu config` subcommand.
- A change to `/theme`, `/sidebar`, `/model` or `/models`. They change the session
  only, as they do today.

## Proposed solution

### Behavior

| Input                   | What it does                                        |
| ----------------------- | --------------------------------------------------- |
| `/config`               | Opens the configuration overlay                     |
| `/config <key>`         | Prints the value, the source and the allowed values |
| `/config <key> <value>` | Changes the key, applies it and saves it            |

```text
┌ config ─────────────────────────────────────────────────────┐
│ >                                                           │
│                                                             │
│ model                                                       │
│   model          anthropic/claude-opus-5-5    --model       │
│   model_effort   low                          profile       │
│ interface                                                   │
│   theme          catppuccin-mocha             config file   │
│   sidebar        true                         default       │
│ tools                                                       │
│   subagent       true                         default       │
│   monty          true                         default       │
│   todos          false                        config file   │
│ view only                                                   │
│   approval       ask                          default       │
│   protect        .env, .git, ~/.ssh           config file   │
│                                                             │
│ ↑↓ move · enter select · esc close                          │
└─────────────────────────────────────────────────────────────┘
```

The overlay works this way:

1. It lists the 18 keys of `Config` in groups. A row has the key, the value and the
   source. The path of the configuration file shows in the notice after a save.
2. The sources are `default`, `config file`, `profile`, and the option or variable
   that set the value, such as `--model` or `BUU_HARNESS_MODEL_EFFORT_LEVEL`.
3. The view-only keys are dim, and the cursor skips them.
4. Enter on `sidebar`, `subagent`, `monty` or `todos` switches the value.
5. Enter on `model_effort` or `theme` opens a second list with the allowed values. Enter
   there selects one, and Esc goes back.
6. Enter on `model` opens the model picker of RFC-0001.
7. Typing filters the rows by key. Esc and Ctrl-C close the overlay.

The user can change these keys:

| Key            | Allowed values                                                    | How it applies |
| -------------- | ----------------------------------------------------------------- | -------------- |
| `model`        | A `provider/name` string                                          | Agent rebuild  |
| `model_effort` | `auto`, `off`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max` | Agent rebuild  |
| `subagent`     | `true`, `false`, `on`, `off`                                      | Agent rebuild  |
| `monty`        | `true`, `false`, `on`, `off`                                      | Agent rebuild  |
| `todos`        | `true`, `false`, `on`, `off`                                      | Agent rebuild  |
| `theme`        | The names that `/theme` lists                                     | At once        |
| `sidebar`      | `true`, `false`, `on`, `off`                                      | At once        |

Rules for a change:

- buu applies the change first and saves it after the change worked. If the agent
  rebuild fails, buu saves nothing and shows the error.
- An agent rebuild waits for the end of a run, because commands run in order. It is
  the path that `/model` uses, and the conversation carries over.
- With `--ephemeral-session`, a rebuild loses the conversation. buu then saves the key and
  does not rebuild. The notice says that the change applies at the next start.
- If the save fails, the change remains for the session, and the notice gives the error.
- buu saves to the file that `--config` gives, or to `~/.config/buu/config.toml`. If
  the file or its directory does not exist, buu creates it.
- If a profile or an option also sets the key, the notice says that it overrides the
  saved value at the next start.

Notices after a change:

```text
model_effort: high (saved to ~/.config/buu/config.toml)
model_effort: high (saved, but the profile "planner" sets model_effort and overrides the file)
model_effort: high (saved, applies at the next start)
model_effort: high (not saved: permission denied)
```

Notices for a rejected input:

```text
unknown key: speed (keys: model, model_effort, theme, sidebar, subagent, monty, todos)
model_effort cannot be "fast" (values: auto, off, minimal, low, medium, high, xhigh, max)
protect is view only here: edit ~/.config/buu/config.toml
```

### Design

A new module, `crates/core/buu-config/src/settings.rs`, has the key table, the view
and the save:

```rust
pub enum Source {
    Default,
    File,
    Profile(String),
    /// A command-line option or an environment variable, such as `--model`.
    Flag(String),
}

pub enum Kind {
    Bool,
    OneOf(&'static [&'static str]),
    Text,
}

pub struct Setting {
    pub key: &'static str,
    pub group: &'static str,
    /// The value as text. Lists are joined with a comma and a space.
    pub value: String,
    pub source: Source,
    /// `None` for a view-only key.
    pub kind: Option<Kind>,
}

/// One row for each key of `Config`, in the order of the overlay. A flag is a key, its
/// value and the option or variable that gave it.
pub fn describe(
    file: Option<&toml::Table>,
    profile: Option<(&str, &toml::Table)>,
    flags: &[(&str, String, String)],
) -> Vec<Setting>;

/// Checks `value` against the kind of `key` and gives it back in its saved form.
pub fn check(key: &str, value: &str) -> Result<toml_edit::Value, String>;

/// Writes `key` to the file at `path` and leaves the other lines as they are.
pub fn save(path: &Path, key: &str, value: &str) -> Result<(), String>;
```

`save` takes these steps:

1. Read the file from disk again. An edit that another program made since the start
   is then part of the result. A file that does not exist counts as empty.
2. Parse the text with `toml_edit`, and stop with the error for text that does not parse.
3. Set the key. Parse the new text with `Config::parse`. If that fails, stop.
4. If the path is a symbolic link, write to the file that it points to.
5. Write the text to a temporary file in the same directory, then rename it over the
   configuration file. A crash in the middle then leaves the old file whole.

A test destructures `Config` with each field named. It fails to compile after a new
field, so the key table always covers each field. `theme` has the kind `Text` in `buu-config`,
because only `buu-tui` knows the theme names, and the UI checks the name.

In `buu-agent`:

- `Command` gets `Set { key: String, value: String }`. The service calls the new
  `AgentDriver::set`, which handles `model`, `model_effort`, `subagent`, `monty` and `todos`
  through the private `rebuild`.
- `UiEvent` gets `Setting { key, value }`. The service sends it after a rebuild that
  worked. After a failed rebuild it sends a notice with the error, and the old agent
  goes on.
- `/model` and `/models` do not change. They use `Command::SwitchModel` and save nothing.

In `buu-cli`:

- `main.rs` already knows the options, the configuration file and the profile. It calls
  `settings::describe` and passes the rows to the UI in `buu_tui::Options`. It also
  passes the path of the configuration file and the `--ephemeral-session` flag. The file
  and the profile are read again with `config::read_table`, which is now public.
- The RPC, JSON and ACP front ends never send `Command::Set`. They ignore
  `UiEvent::Setting`.

In `buu-tui`:

- `commands.rs` gets `Action::Config { key, value }`, with both parts optional.
- The list overlay of RFC-0001 is the shared `overlay.rs`. It does not know about models
  or configuration keys.
- A new `settings.rs` in `buu-tui` has `ConfigState` (the rows, the path, the open
  lists), turns the rows of `describe` into overlay rows, and handles Enter for each
  kind. A choice in a list becomes `KeyOutcome::Change`, which `/config KEY VALUE` also
  uses through `App::change`.
- For `theme` and `sidebar`, the UI applies the value and calls `settings::save`. For
  the other five keys it sends `Command::Set` and saves after `UiEvent::Setting`.
- After a save, the UI updates its copy of the rows. The source of the key becomes
  `config file`.

Build RFC-0001 first. The `model` row needs its picker, and both features share
`overlay.rs`.

### Tasks for the worker

1. Read `AgentDriver::rebuild` and `Config::load_with_agent`. Make sure that a failed
   `build_agent` leaves the old agent in place. Correct this RFC where a detail
   differs, before any code.
2. Add `toml_edit` to `[workspace.dependencies]` and to
   `crates/core/buu-config/Cargo.toml`. Make sure that `git diff Cargo.lock` shows only
   the new edge. Run `just lint-deny`.
3. Write `crates/core/buu-config/src/settings.rs` with its unit tests.
4. Add `Command::Set` and `UiEvent::Setting` in `buu-agent`, with a service test.
5. Build the rows in `crates/buu-cli/src/main.rs` and pass them to the UI.
6. Add the configuration overlay and `Action::Config`. The list code is already in
   `crates/buu-tui/src/overlay.rs`. Add the help line in `commands.rs`.
7. Update the "Interactive keys and commands" and "Configuration" sections of
   `README.md`, and the module table in `docs/DEVELOPMENT.md`.
8. Run `just check`.

These rules from `AGENTS.md` apply:

- Dependencies between the crates go one way. `buu-config` does not depend on
  `buu-agent` or on a front end.
- Put test files under `target/` or in a `tempfile` directory, and do not write to the
  real `~/.config/buu`.
- Clippy denies `unwrap` outside tests. Return the errors as text for the notice.
- Keep secrets out of the configuration file, as the current keys do.

### Acceptance checks

Unit tests in `buu-config/src/settings.rs`:

- `describe` gives `default` for a key that is not set, `config file` for a key of
  the file, `profile` for a key of the profile, and the option name for a flag. A flag
  has priority over the profile, and the profile has priority over the file.
- `save` changes one line of a file that has comments, blank lines and other keys.
  The other lines are the same byte for byte.
- `save` adds a key that the file does not have, and creates a file and a directory
  that do not exist.
- `save` rejects `speed`, `model_effort = "fast"`, `sidebar = "maybe"` and the view-only
  key `protect`. The file does not change.
- `save` on a file with a TOML error returns the error, and the file does not change.
- `save` through a symbolic link changes the target, and the link remains a link.
- The fields of `Config` and the keys of the table are the same set.

Tests in `buu-agent`, with the scripted model:

- `Command::Set` with `subagent` and `false` sends `UiEvent::Setting`, and the agent
  then has no `subagent` tool.
- `Command::Set` with `model` and `nope/x` sends a notice with the error and no
  `UiEvent::Setting`. A later prompt runs on the old agent.

Tests in `buu-tui`, with `TestBackend`:

- `/config`, `/config model_effort` and `/config model_effort high` parse to `Action::Config` with
  the right parts.
- The drawn overlay has the groups, a value, a source and the path of the configuration file.
- The cursor skips a view-only row.
- Enter on `sidebar` hides the sidebar and writes `sidebar = false` to a file in a
  temporary directory.
- Enter on `model_effort` opens the list of the eight levels.
- `/config model_effort` prints the value, the source and the allowed values.
- `/config protect .env` prints the view-only notice and does not write the file.
- After `UiEvent::Setting` for `model_effort`, the file has the new value. With the
  `--ephemeral-session` flag set, the UI saves and sends no `Command::Set`.

## Impact and migration

Existing configuration files load as before. buu does not write the file until the user
changes a key with `/config`. To roll back, revert the commit. A file that
`/config` wrote is a normal configuration file, and an older buu reads it.

## Drawbacks

- buu now writes a file that only the user wrote before. A fault in `save` can damage
  it. The temporary file, the second parse and the tests are the guard.
- `/config theme x` saves, and `/theme x` does not. The user has to learn the
  difference.
- A rebuild key changes after the current run, not at once. With `--ephemeral-session` it
  changes only at the next start.
- A value from a profile or an option hides the saved value at the next start. The
  notice explains it, and the user can still find it confusing.
- The key table repeats what `Config` and the README already list. A test compares
  it with `Config`, and the README needs a manual update.
- A tool that generates `config.toml` from a template replaces the file and loses the
  change. buu follows a symbolic link, and it cannot follow a template.

## Alternatives considered

- Session only. It does not need write code, and the user still edits the file by hand to
  retain a key.
- Save only. It does not need rebuild code, and each change needs a restart.
- A typed command with no overlay. It is smaller and matches `/theme`. The user chose
  both forms.
- All single-value keys, the safety keys included. A typed `/config approval off`
  then turns the approvals off in the middle of a session.
- Write the file with the `toml` crate. It does not need `toml_edit`, and it removes the
  comments of the user.

## Supporting materials

- `Config` in `crates/core/buu-config/src/config.rs` has 18 fields and rejects unknown
  keys.
- `AgentDriver::rebuild` builds the new agent before it replaces the old one, and the
  session carries over with sessions on.
- `toml_edit` 0.25.21 is in `Cargo.lock`.
- `crates/buu-cli/src/main.rs` resolves the options over the configuration in
  `driver_options`.

## Open questions

1. Does `description` show in the overlay? It belongs to a profile. If a profile is
   active, the proposal shows it.
2. Does a long value, such as `instructions`, show its first 40 characters, as
   proposed, or open in a larger view?
3. Do `/theme`, `/sidebar` and `/model` also save in a later change?

## Decision

The proposal is approved and built in commit `288accb`. Each goal has code and a test in the tree. A review on 2026-12-20 read the code and the tests, and `just test` passes.

- The table has 21 keys, not 18, because later work added keys. `banner` is changeable and applies at the next start.
- Follow-up: tests for a failed rename on save and for Enter on `model` opening the picker.

## References

- `crates/core/buu-config/src/config.rs`: `Config`, `load_with_agent` and `config_path`.
- `crates/buu-agent/src/service.rs`: `Command` and the service task.
- `crates/buu-agent/src/driver.rs`: `AgentDriver::rebuild` and `UiEvent`.
- `crates/buu-tui/src/lib.rs`: `App::set_theme`, `act` and `Options`.
- [RFC-0001](0001-models-picker.md): the model picker and the shared overlay.
