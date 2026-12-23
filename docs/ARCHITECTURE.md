# Architecture of buu

High-level component design. Each component is described by its responsibility
and the contracts it exposes or depends on. The details of each feature are in
the design docs of its release. [INTERFACES.md](INTERFACES.md) lists the contracts
that users, scripts and editors depend on, and
[DEVELOPMENT.md](DEVELOPMENT.md#project-layout) lists each module.

---

## Design tenets

- **The agent loop belongs to the Strands harness.** buu builds a harness agent and
  adds front ends, configuration and safety checks around it. It has no agent loop
  of its own.
- **One agent, several front ends.** Each front end sends a `Command` and reads
  `UiEvent`s. A feature that changes the agent works in every mode at once.
- **Strands types stay in `buu-agent`.** Front ends use `UiEvent` only, and
  an upgrade of the SDK changes one crate.
- **A tool call that changes something needs a yes.** `write`, `edit`, `shell` and
  each added tool ask first. A mode with nobody to ask denies the call.
- **Extension works without a recompile.** MCP servers, skills, prompt templates and
  command-line tool definitions are files. A compiled-in `Extension` is for the
  cases that need a hook.
- **Tests run offline.** The tests use a scripted model. They run without a
  key and without the network.
- **Start fast.** `docs/PLAN.md` holds the baseline for the first frame, and
  `just bench-tui` measures it.

## Release principles

- **Each release has a complete loop.** No half-features that only work after
  the next release.
- **Configuration grows with features.** Don't expose config knobs until the
  feature they control exists.

---

## Overview

```text
                 terminal        stdout      stdin/stdout     editor
                    |              |              |              |
              +-----------+  +-----------+  +-----------+  +-----------+
 front ends   |  buu-tui  |  | print and |  |    RPC    |  |  buu-acp  |
              |           |  |   JSON    |  |           |  |           |
              +-----------+  +-----------+  +-----------+  +-----------+
                    |          (modes.rs in buu-cli)             |
                    +--------------+--------------+--------------+
                                   |
                     Command  down | up  UiEvent, ApprovalRequest
                                   |
              +---------------------------------------------+
 buu-agent    |  Service: one task, a queue of commands     |
              |  AgentDriver: builds and runs the agent     |
              |  Extensions: protect, sandbox, CLI tools    |
              +---------------------------------------------+
                    |                              |
              +-----------+              +-------------------+
 buu-config   |  Config,  |              | strands-harness,  |
              |  AGENTS,  |              | strands           |
              |  sessions |              | (model providers, |
              +-----------+              |  tools, sessions) |
                                         +-------------------+

 buu-cli: main.rs reads the command line and the configuration, builds the
 driver, and starts one front end.
```

The crates depend on each other in one direction: `buu-config`, then `buu-lsp` and `buu-syntax`, then `buu-agent`,
then `buu-tui` and `buu-acp`, then `buu-cli`. `buu-term` has no workspace dependency, and
only `buu-tui` uses it.

---

## Configuration

`buu-cli` collects the configuration once, at the start, and passes it to the driver
as `DriverOptions`. It is the only component that reads the command line and the
configuration file.

For one value, buu uses the first source in this list that has it:

1. The command-line option.
2. The environment variable.
3. The agent profile, `agents/NAME.toml`.
4. The configuration file, `config.toml`.
5. The built-in default.

`Config::load_with_agent` lays the profile over the configuration file and rejects an
unknown key. Instructions for the model come from files, in this order:

1. The user's `AGENTS.md`.
2. For each directory from the repository root down to the working directory, its
   `AGENTS.md` and then its `AGENTS.local.md`.

Where two files disagree,
the model follows the later one.

Credentials come from the environment and are not part of the configuration.

---

## Components

### `buu-config`

- **Responsibility:** read the files of the user and of the project.
- **Exposes:** `Config` and the paths of the configuration directory, `instructions`
  (the `AGENTS.md` files as one text), `sessions` (the saved sessions and their
  forks), and `settings` (the table of keys, the source of each value, and saving a
  key to the file).
- **Depends on:** the file system. It has no async code and no Strands type.

### `buu-lsp`

- **Responsibility:** talk to a language server and collect its diagnostics.
- **Exposes:** `Client` (start a server, send the text of a file, read the latest
  diagnostics, shut down) and `format_diagnostics`.
- **Depends on:** `buu-config` for the `LspServer` type, and `tokio`. It has no
  Strands type.

### `buu-syntax`

- **Responsibility:** read source files with tree-sitter.
- **Exposes:** `Language` (from the file extension), `outline` (the symbols of a text
  with their line ranges) and `syntax_errors`. Each grammar is a Cargo feature, a parse ends
  after 100 milliseconds, and a text with a NUL byte is not parsed.
- **Depends on:** `tree-sitter` and the grammar crates. It has no async code and no
  Strands type.

### `buu-term`

- **Responsibility:** run a shell in a pseudo-terminal and model its screen.
- **Exposes:** `Terminal` (start a program, write keys, resize, read the screen, scroll the
  view, read the unread mark and the end of the program).
- **Depends on:** `portable-pty` and `vt100`. A thread reads the output, and a callback
  wakes the front end. The keys go out on a second thread, because a write waits when
  the program does not read. It has no async code and no Strands type. The shell belongs to
  the user: it runs outside the sandbox, the approvals and the `protect` list.

### `buu-agent`

- **Responsibility:** own the agent. This is the only crate with `strands` and
  `strands-harness` in its dependencies.
- **Exposes:**
  - `AgentDriver`: builds the harness agent from `DriverOptions`. It runs a prompt and
    turns the stream of the SDK into `UiEvent`s. It also switches the model, and it
    starts, resumes, forks and compacts a session.
  - `Service` and `Command`: the driver on its own task. A front end sends commands
    on a channel, reads events on another, and cancels with a `Notify`. The task also
    holds the goal of `/goal`: after a run it asks `AgentDriver::judge` if the goal is met
    and sends the automatic prompts.
  - `Loader` and `AgentInfo`: a front end gives the service a function that loads an
    agent profile again, and `Command::SwitchAgent` uses it.
  - `Approval` and `ApprovalRequest`: the request for a yes before a tool call.
  - `Extension`: a trait for compiled-in tools and SDK plugins. `protect`,
    `sandbox` and `cli_tools` are the extensions of this crate.
  - `models`: the list of models for `/models`, from a built-in table and a lookup
    at the providers.
  - `syntax`: an extension with the `outline`, `find_symbol` and `get_symbol` tools and
    a hook that adds the syntax errors of a file to the result of `write` and `edit`.
  - `chatgpt`: the `chatgpt/` models of a ChatGPT subscription. `rig` signs in, stores
    the tokens and refreshes them. The Responses model of `strands` sends the requests.
  - `exit`: the exit codes.
- **Depends on:** `buu-config`, the Strands crates, `rig-core` and `rig-reqwest` for the
  sign-in, and the network for the model providers and the model list.

### `buu-tui`

- **Responsibility:** the interactive terminal UI.
- **Exposes:** `run(service, approvals, options)`.
- **Design:** `App` holds the state. Key events and `UiEvent`s change it, and `draw`
  renders it. `App` works without a terminal, and the tests use a test backend.
- **Depends on:** `buu-agent` for `Service`, `UiEvent` and the model list, and
  `buu-config` for the sessions and the prompt templates.

### `buu-acp`

- **Responsibility:** serve the Agent Client Protocol to an editor.
- **Exposes:** `serve_acp(input, output, new_session)`. The caller passes a function
  that builds a `Service` for the directory that the editor names.
- **Depends on:** `buu-agent`.

### `buu-cli`

- **Responsibility:** the `buu` binary.
- **Exposes:** the command line in `cli.rs`. `modes.rs` has the print, JSON and RPC
  front ends.
- **Design:** `main.rs` is the only place that knows each component. It loads the
  configuration, builds the `DriverOptions` and the extensions, starts the
  `Service`, and gives it to one front end.
- **Depends on:** each other crate.

---

## Key data flows

### Start

1. `main.rs` reads the command line and loads the configuration with the profile.
2. It selects the front end. `acp` starts here and builds an agent later, for each
   session of the editor.
3. It selects the session: the one that `--resume` or `--continue` names, or else a
   new one.
4. It builds the `DriverOptions` and the extensions, then the `AgentDriver`.
5. `service::spawn` moves the driver to its own task, and the front end starts.

### One prompt

1. The front end sends `Command::Prompt`. During a run, the `Service` queues it.
2. The `Service` calls `AgentDriver::run`.
3. The driver streams the model. Text becomes `text` events, and each tool call
   becomes a `tool_start` and a `tool_end`.
4. Each model call adds a `usage` event, and a change of the to-do list adds a
   `todos` event.
5. The run ends with one of `done`, `cancelled` or `error`.

### Approval of a tool call

1. The SDK stops before a tool that is not in the list of tools without approval.
2. A Cedar or Dogwood policy, when the user set one, also checks the call. A Dogwood
   policy holds a history of the calls, and the driver keeps it across a rebuild.
3. With `Approval::Ask`, the driver sends an `ApprovalRequest` with a reply channel.
4. The front end passes the question on. The UI shows a box. RPC sends
   `approval_request`, and ACP sends `session/request_permission`.
5. The answer goes back on the reply channel, and the SDK runs or refuses the call.

Print and JSON mode have nobody to ask and use `Approval::Deny`. `--yolo` uses
`Approval::Off`.

### Cancel

The front end notifies the `cancel` handle. The driver stops the run and sends
`cancelled`, and the `Service` drops the queued prompts. A cancel that comes while a
prompt waits behind another command, such as `compact`, cancels that prompt when its
turn comes. An idle `Service` ignores a cancel.

### Model or session change

`Command::SwitchModel`, `NewSession`, `Resume`, `Fork` and `Compact` run in order with
the prompts. The driver rebuilds the agent where it must, and the result comes back
as a `notice` event.

---

## Boundaries and invariants

| Invariant                                                          | What keeps it                                                       |
| ------------------------------------------------------------------ | ------------------------------------------------------------------- |
| Only `buu-agent` depends on `strands` and `strands-harness`        | `cargo-deny`, and the ast-grep rule `no-strands-in-front-end`       |
| A front end does not depend on another front end                   | `cargo-deny`                                                        |
| A front end uses `UiEvent`, not an SDK type                        | The compiler, through the rule on dependencies                      |
| `unsafe` code does not exist                                       | `unsafe_code = "forbid"`                                            |
| Code outside tests does not call `unwrap`, `expect` or `panic!`    | Clippy                                                              |
| The command line prints only through `print_line` and `report`     | Clippy                                                              |
| The TUI converts numbers through `buu_tui::num`                    | Clippy, in `buu-tui`                                                |
| A run ends with one of `done`, `cancelled` or `error`              | `AgentDriver::run`. Each front end waits for `UiEvent::is_terminal` |
| An exit code keeps its meaning                                     | `exit.rs`, and `INTERFACES.md`                                      |
| A secret is not in a file of the repository                        | `gitleaks`                                                          |
| With the sandbox on, one hook does the path check and the wrapping | `SandboxExtension`                                                  |
| A test runs without a key and without the network                  | The scripted model, `strands::testing::MockModel`                   |

Other limits:

- One `buu` process works in one directory. In ACP mode, `session/new` moves the
  process to the directory of the editor.
- A session is a directory under `.agent/sessions` of the working directory. buu
  does not share sessions between directories.
- The versions of `strands` and `strands-harness` are exact pins. `docs/findings.md`
  records what was verified about them.
