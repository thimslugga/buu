---
id: "0006"
title: "switch the agent profile inside a session"
status: approved
date: "2026-12-12"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as /agent."
tags: ["tui", "configuration"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0006: switch the agent profile inside a session

## Summary

Add an `/agent` command to the interactive UI. `/agent` lists the agent profiles, and
`/agent <name>` switches the running session to one. The conversation carries over. A
user can plan with the `planner` profile and then build with `implementer`, in one
session.

The change moves the start-up code of `buu-cli` into one function that the service
can call again.

## Context and problem statement

A profile is a file in `~/.config/buu/agents/`, and `buu --agent <name>` applies it at
the start. To change the profile, the user quits, starts buu with another `--agent`
and `-c`, and loses the place on the screen. Nothing in the UI lists the profiles.

## Goals and non-goals

Goals:

- `/agent` shows the profiles with their descriptions and marks the current one.
- `/agent <name>` applies the whole profile, as `--agent <name>` does at the start.
- The conversation, the session and the screen carry over.
- A profile that fails to load leaves the session as it was.

Non-goals:

- A change to a profile file from the UI.
- A profile for one helper agent.
- The RPC and ACP front ends.

## Proposed solution

### Behavior

| Input           | What it does                                                  |
| --------------- | ------------------------------------------------------------- |
| `/agent`        | Opens a list of the profiles, with a first row for no profile |
| `/agent <name>` | Switches to the profile                                       |
| `/agent off`    | Switches to the configuration file with no profile            |

1. The list uses `overlay.rs` ([RFC-0001](0001-models-picker.md), done). A row has the name
   and the description. Enter switches, and Esc closes.

2. A switch loads the configuration file and the profile again from disk. An edit to a
   profile file applies at the next switch.

3. The command-line options of the start still have priority over the profile.
   `buu --yolo` keeps the approvals off after a switch.

4. The switch builds the agent again after the current run, as `/model` does.

5. After the switch, the UI shows the description, the model, the theme and the
   sidebar of the profile. It also lists the safety keys that changed:

   ```text
   agent: implementer (Writes the code for a plan)
   approval: ask -> off
   sandbox: true -> false
   ```

6. If the profile does not exist or does not parse, buu shows the error and the
   profiles that exist. The old agent goes on.

7. With `--ephemeral-session`, a rebuild loses the conversation. buu then refuses the switch
   and says why.

A profile file with the name `off.toml` cannot be selected with `/agent`. `--agent off`
still selects it.

### Design

In `buu-cli`:

- `main.rs` gets one function that goes from the command line and a profile name to
  the driver options:

  ```rust
  /// The driver options and what the UI shows for a profile. `None` is the config file alone.
  fn load_agent(
      cli: &Cli,
      name: Option<&str>,
      agents: Option<&Path>,
      ask: &Approval,
  ) -> Result<Loaded, String>;
  ```

  The start does not call it. `main.rs` starts as before, and `load_agent` is the
  second path, for `/agent`. It builds the options with `driver_options`, as the start does.

In `buu-agent`:

- `service.rs` gets a loader type and a second way to start the service:

  ```rust
  pub struct Loaded {
      pub opts: DriverOptions,
      pub info: AgentInfo,
  }

  pub type Loader = Arc<dyn Fn(Option<&str>) -> Result<Loaded, String> + Send + Sync>;

  pub fn spawn_with(driver: AgentDriver, loader: Loader) -> Service;
  ```

- `AgentInfo` has what a front end shows. The profile name and its description come first. The model, the theme, the sidebar flag, the MCP server names and the skill names follow. The last field holds the rows of `/config` for the new profile.

- `Command` gets `SwitchAgent(Option<String>)`. The service calls the loader, then
  `AgentDriver::replace_options`, which is `rebuild` with the new options and the
  current session id.

- `UiEvent` gets `AgentSwitched { info }`. The UI finds the safety keys that changed by
  comparing the rows of `info` with its own rows.

- `AgentDriver::replace_options` initializes the new agent and sets its system prompt
  again. The SDK restores the saved system prompt of a session when the plugins start,
  so without this a switch kept the old instructions. `rebuild` now does this for
  `/model`, `/config` and `/resume` as well.

In `buu-tui`:

- `commands.rs` gets `Action::Agent(Option<String>)`.
- The list reads the profile names with `buu_config::config::agent_names` and the
  descriptions from the files.
- `apply_event` updates the model, the theme, the sidebar and the lists from
  `AgentSwitched`. The rows of `/config` come from `info`, because the source of each
  value changes with the profile ([RFC-0003](0003-config-command.md), done).

### Tasks for the worker

1. Read `main.rs` from the configuration load to `AgentDriver::new`. List each value that the
   UI takes from the configuration or the profile. Correct this RFC where a detail differs,
   before any code.
2. Move that code into `load`. Make sure that the start still gives the same exit
   codes and messages.
3. Add `Loader`, `spawn_with`, `Command::SwitchAgent`, `AgentDriver::replace_options`
   and `UiEvent::AgentSwitched` in `buu-agent`.
4. Add `Action::Agent`, the list and the event handling in `buu-tui`. Add the help line.
5. Update the "Agent profiles" section of `README.md` and the module table in
   `docs/DEVELOPMENT.md`.
6. Run `just check`.

These rules from `AGENTS.md` apply:

- The CLI prints only through `print_line` and `report`.
- A front end does not use a Strands type. `Loaded` passes through the UI as one value.
- Reuse `overlay.rs` and the `App::config` rows. Do not copy them.

### Acceptance checks

Tests in `buu-agent`, with a scripted model and a loader that the test writes:

- After `SwitchAgent`, the service sends `AgentSwitched`, and the agent has the tools
  and the instructions of the new options.
- The conversation after the switch has the prompt from before the switch.
- A loader that returns an error leads to a notice, and a later prompt runs on the old agent.
- The new system prompt, not the saved one, reaches the model after the switch.
- With sessions off, the service refuses the switch.

Tests in `buu-cli`, with a temporary agents directory:

- `load` with a profile gives the keys of the profile over the keys of the file.
- `load` with `--model` on the command line gives that model for each profile.
- `load` with a profile that does not exist returns the message with the list.

Tests in `buu-tui`:

- `/agent`, `/agent planner` and `/agent off` parse to `Action::Agent`.
- The drawn list has the names, the descriptions and the mark on the current profile.
- `AgentSwitched` changes the model in the frame and the theme.

## Impact and migration

The file formats do not change, and buu works as before for a user who does not type `/agent`. To roll
back, revert the commit.

## Drawbacks

- A profile can turn a safety key off in the middle of a session. The notice lists
  the change, and the user typed the command.
- The system prompt changes in the middle of a conversation. The model then reads
  earlier turns that followed other instructions.
- A rebuild forgets the to-do list of the model, as `/model` does.
- The move of the start-up code touches each mode, and an error there breaks the start.

## Alternatives considered

- Apply only the `instructions` and the tools of a profile, and leave the safety keys
  as they were at the start. It is safer, and a profile then means two things.
- A typed command with no list. It is smaller. The overlay exists, and the list is a small addition.
- Build the driver options inside the UI. The UI then needs the command-line options
  and the Strands types.

## Supporting materials

- `Config::load_with_agent` in `crates/core/buu-config/src/config.rs` lays a profile
  over the configuration file.
- `AgentDriver::rebuild` keeps the session id and builds the new agent before it
  replaces the old one.
- `contrib/agents/` has the example profiles.

## Open questions

1. Does a switch apply the safety keys of the profile, as proposed, or only the keys
   that do not weaken a guard?
2. Does `/agent` with sessions off work for an empty conversation?
3. Does the sidebar show the current profile?

## Decision

The proposal is approved and built in commit `ae03bb7`. Each goal has code and a test in the tree. A review on 2026-12-20 read the code and the tests, and `just test` passes.

- Follow-up: drawn-frame tests for the list and for the switch of the agent.

## References

- `crates/buu-cli/src/main.rs`: `driver_options` and `agent_notice`.
- `crates/buu-agent/src/service.rs`: `Command` and `spawn`.
- `crates/core/buu-config/src/config.rs`: `load_with_agent` and `agent_names`.
- [RFC-0001](0001-models-picker.md): the shared overlay. [RFC-0003](0003-config-command.md): the rows of `/config`.
