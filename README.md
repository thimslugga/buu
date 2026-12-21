# Buu Agent Harness

[![Round pink buu mascot laughing in a purple cape](docs/images/buu-avatar.webp)](docs/images/buu.png)

A minimal Rust-based coding agent built on the
[Strands harness SDK](https://github.com/strands-agents/harness-sdk). Both `strands`
and `strands-harness` are pinned to the current developer preview release `=0.1.0`.

## Overview

- Tools: `read`, `write`, `edit`, `shell`, `web_fetch` and `web_search`, plus any MCP server you configure.
- Sessions are saved to `.agent/sessions` and can be resumed.

## Install

From a checkout, with Rust 1.97.1 or newer:

```bash
cargo install --path crates/buu-cli # let cargo choose the place (~/.cargo/bin)
scripts/install.sh                  # or builds with cargo and installs to /usr/local/bin or ~/.local/bin
```

`scripts/install.sh --help` lists the options. `--dir` picks the install directory.
Run outside a checkout, or with `--release`, the script downloads a prebuilt binary and
checks it against the release's `SHA256SUMS`. No releases are published yet, so build
from a checkout for now.

## Run in a container

The `Containerfile` builds a custom image with buu, `bash`, `git` and the CA
certificates. Build it with podman, then run it in your project:

```bash
podman build --tag buu . -f ./Containerfile

podman run --rm -it \
    --userns=keep-id:uid=1000,gid=1000 \
    --volume "${PWD}:/work:Z" \
    --env ANTHROPIC_API_KEY \
    buu
```

The project is mounted at `/work`, so buu saves sessions in your `.agent/sessions` and
the files it writes belong to you. `--userns=keep-id:uid=1000,gid=1000` maps your user
to the image's user, and `:Z` relabels the directory for SELinux. Put buu's options
after the image name, such as `buu -p "summarise this repo" --yolo`. The `--sandbox`
option does not work in the container.

## Usage

```bash
export ANTHROPIC_API_KEY=... # or use AWS credentials for Bedrock

buu                                 # interactive TUI
buu "fix the failing test"          # interactive TUI, with an initial prompt
buu -p "summarise this repo" --yolo # print the answer and exit
buu -p "..." --yolo --json          # one JSON event per line
buu --rpc                           # JSON lines over stdin/stdout
buu acp                             # Agent Client Protocol, for editors
buu --tools ./my-tools              # extra command-line tools
buu --sandbox                       # shell runs in bubblewrap
buu -c                              # continue the last session
buu --resume a418a51d               # resume a session by id
buu login chatgpt                   # sign in to a ChatGPT subscription
```

The model is `--model`, then `BUU_HARNESS_MODEL`, then `model` in the config file. With
none set, `buu` uses Anthropic when `ANTHROPIC_API_KEY` is set, then the ChatGPT
subscription when you are signed in, and otherwise the harness default (Bedrock).

The reasoning effort is `--model-effort`, then `BUU_HARNESS_MODEL_EFFORT_LEVEL`, then
`model_effort` in the config file. The levels are `auto`, `off`, `minimal`, `low`, `medium`, `high`, `xhigh` and
`max`. The default is `auto`, the level the model's vendor uses. buu stops at start-up
when the provider doesn't support the level.

### ChatGPT subscription

A `chatgpt/` model bills a ChatGPT subscription and takes no API key:

```bash
buu login chatgpt          # opens the sign-in page in your browser
buu login chatgpt --device # shows a code to enter on another device
buu --model chatgpt/gpt-6.2-sol
buu logout chatgpt
```

After the sign-in, `buu` with no model set starts with `chatgpt/gpt-6.2-sol`. When
another model is set, `login` asks if it saves that model as `model` in the config file.

- buu stores the sign-in in `~/.config/buu/auth/chatgpt.json`, which only your user can
  read, and refreshes the tokens when they expire.
- Over SSH or with no desktop, `login` uses the device code.
- The plan of your account decides which models it can use.
- `model_effort = "max"` is not a level of these models. Use `xhigh`.
- `web_search` is off for these models.
- OpenAI documents this backend for its own clients only. It can change with no
  notice, and the terms of your plan apply to how you use it.

### Options

| Option                   | What it does                                                                                   |
| ------------------------ | ---------------------------------------------------------------------------------------------- |
| `--config <file>`        | Config file. Also set by `BUU_HARNESS_CONFIG_FILE`. The default is `~/.config/buu/config.toml` |
| `--agent <name>`         | Agent profile from `~/.config/buu/agents/`. Also set by `BUU_AGENT`                            |
| `-m`, `--model <name>`   | Model as `provider/name`. Also set by `BUU_HARNESS_MODEL`                                      |
| `--model-effort <level>` | Reasoning effort of the model. Also set by `BUU_HARNESS_MODEL_EFFORT_LEVEL`                    |
| `--yolo`                 | Run tools without asking. Print and JSON modes need it for `shell` and edits                   |
| `-p`, `--print`          | Run the prompt, print the answer, and exit                                                     |
| `--json`                 | Run the prompt, print one JSON event per line, and exit                                        |
| `--rpc`                  | Read and write JSON lines on stdin and stdout                                                  |
| `-c`, `--continue`       | Continue the most recent session in this directory                                             |
| `--resume <id>`          | Resume a session by id                                                                         |
| `--list-sessions`        | List saved sessions and exit. Add `--tree` to nest forks under their parents                   |
| `--ephemeral-session`    | Do not save the session                                                                        |
| `--mcp <file>`           | JSON file that lists MCP servers                                                               |
| `--skills <dir>`         | Extra skills directory. Repeat the option for more than one                                    |
| `--tools <dir>`          | Directory of command-line tools. Repeat to add more directories                                |
| `--sandbox`              | Run `shell` commands in bubblewrap                                                             |

## Approvals

`read` always runs. `write`, `edit` and `shell` need approval. `web_fetch` asks one time
for each host (see "Web fetch"). `web_search` never asks (see "Web search").

| Mode            | Behaviour                                                           |
| --------------- | ------------------------------------------------------------------- |
| Interactive TUI | Asks `y`/`n` in the UI                                              |
| Print, JSON     | Denies, because nobody can answer. Use `--yolo` to allow            |
| RPC             | Sends an `approval_request` event and waits for an `approval` reply |
| ACP             | Sends `session/request_permission` and waits for the editor's reply |

`--yolo` (or `approval = "off"` in the config) turns approvals off. Approval is
per tool, not per path.

## Interactive keys and commands

Enter sends. Ctrl-J inserts a newline. Esc or Ctrl-C cancels the run and drops
queued messages. Messages typed while a run is going are queued. Up/Down move
through history, PageUp/PageDown scroll, Ctrl-D quits. After you scroll up, Ctrl-End
jumps back to the latest message.

Tool calls that follow each other form a group. Each call shows its size and its
duration. An `edit` or `write` shows the lines it added and removed, and the first 16
lines of its diff. A failed call shows the last line of its output. Ctrl-O expands the
diffs and the tool output, and collapses them again. A long output shows its first 24
and its last 16 lines.

The calls of a helper agent show under its `subagent` call, and the calls of a Monty
program show under its `programmatic_tool_caller` call. Collapsed, the latest three show.

The frame of the input box names the project, the git branch, the model and the
session. A sidebar shows context use, output speed, cache hits, MCP servers and skills.
It needs a terminal at least 90 columns wide, and `/sidebar` hides or shows it.

`Ctrl-T` and `/terminal` show a shell in the lower 60 percent of the conversation area. A
terminal with fewer than 24 rows gives the whole area to the shell. The shell is `$SHELL`,
or `sh`, in the working directory. It runs with your rights and outside the sandbox, the
approvals and the `protect` list, as a second terminal window does. While the panel shows, each key goes to the
shell, and `Ctrl-T` hides the panel. `Shift-PageUp` and `Shift-PageDown` scroll the output. The shell goes
on while the panel is hidden, and the hint at the top right of the input box gets a `*` when new
output came. A shell that exits closes the panel, and the next show starts a new one. A run of
the agent goes on while the panel shows. `terminal_key` sets another key, and
`terminal = false` turns the panel off.

Type `@` at the start of a word to list the files of the project. The files that git
tracks and the new files that git does not ignore show, or, outside a repository, the
files to a depth of four. A path that `protect` covers does not show. Type part of a
name, move with Up and Down, and press Tab or Enter to put the path in the prompt. A
directory shows its content. Esc closes the list and keeps the text. The model gets the
prompt as you typed it, and a rule in its instructions says to read the file that an
`@` path names. A path with a space goes in as `@"my notes/plan.md"`.

A new session starts with a banner. It has the mascot in color. Beside it are the version,
the model, the project and its git branch, the agent profile if there is one, and a hint. The picture
needs a terminal with 24-bit color (`COLORTERM=truecolor`) and at least 72 columns and
18 rows for the conversation. A smaller area gets the word `buu` in letters, and a
smaller one still gets the line `buu 0.1.0`. The banner scrolls up with the first
message. `-c` and `--resume` have none, and `/new` shows it again. `banner = false` in the
config file turns it off.

`/theme` lists the themes and `/theme <name>` sets one: `default`, `catppuccin-latte`,
`catppuccin-frappe`, `catppuccin-macchiato`, `catppuccin-mocha` or `tokyo-night`.
`default` uses the 16 colours of the terminal. The others need 24-bit colour.

`/models` lists the models of each provider: `anthropic`, `openai`, `bedrock`,
`bedrock-mantle` and `chatgpt`. Move with the arrow keys, type to filter, and press Enter to switch
the session to the selected model. buu asks Anthropic and OpenAI for their current
models and shows a built-in list until they answer. A provider without credentials is
dim, and its header names the variable to set or the command to run. `/model <provider/name>` switches to a
model by its name.

`/config` lists the configuration keys, each with its value and where the value comes
from: the built-in default, the config file or the agent profile. A command-line option
or an environment variable can set it too. Move with the arrow keys, type to filter, and press Enter to change a key. A
toggle switches, `model_effort` and `theme` open a list of values, and `model` opens the model
list. `/config <key>` shows one key and its allowed values, and `/config <key> <value>`
changes it. The keys you can change are `model`, `model_effort`, `theme`, `sidebar`,
`subagent`, `monty`, `todos` and `banner`. The other keys are view only. A change applies to the
session and is saved to the config file, with its comments kept. With `--ephemeral-session`,
a change to `model`, `model_effort`, `subagent`, `monty` or `todos` is saved and applies at the
next start. A change to `banner` always applies at the next start. A key that a profile or an option also sets keeps that value at the next
start, and the notice says so.

`/effort` opens a list of the reasoning efforts, and `/effort <level>` sets one. It is a short form
of `/config model_effort`. A level that the provider does not support gives an error and leaves the
agent as it was. A `chatgpt/` model does not take `max`.

`/new`, `/fork`, `/resume <id>`, `/sessions`, `/help`, `/quit`.
`/fork` copies the current session to a new id and continues there, so you can
try another direction and `/resume` the original later. `/sessions` (or
`--list-sessions --tree`) shows forks nested under their parents.
`/btw QUESTION` asks a side question about the conversation so far. The answer shows in
a panel that Esc closes. The question and the answer stay out of
the conversation and out of the saved session. It works during a run and does not stop
the run. The request has the tool list of the agent, and the model gets the line
`Answer briefly. Do not call tools.` A message that you type during a run waits in the
queue. To change course, press Esc and send a new prompt.

`/ponytail` asks the model for the smallest complete change. The model skips features that
nobody asked for and reuses what the project has. Each reply ends with what it skipped and the
risk that remains. The levels are `lite`, `full` and `ultra`. `/ponytail LEVEL` sets the level of the
session, and the session saves it, so `/resume` and `/fork` bring it back. `/ponytail` alone
turns the mode on at the default level, or at `full`, and shows the status when it is on.
`/ponytail default LEVEL` or the `ponytail` key sets the level of new sessions. It is `off`
by default. Sending `stop ponytail` or `normal mode` alone turns the mode off. The sidebar
shows the level. A helper agent does not get the rules, but the main agent is told to pass
them on in the task. The rules are in the system prompt. A toggle misses the prompt cache
once. `contrib/skills/ponytail/` is the same idea as a skill and is optional.

`/goal <condition>` sets a goal for the session, such as `all tests in buu-tui pass`, and
starts the work. After each run, buu asks the model if the goal is met. If it is not, buu
sends the agent back to work with the reason, up to 10 automatic turns after a prompt of
yours. A prompt that you type goes first and starts the count again. Esc cancels the loop,
and the goal stays. `/goal` shows the goal, the turn count and the last reason, and
`/goal clear` removes it. `/new` and `/resume` also remove it, and a goal is not saved
with the session. The sidebar shows the goal, and the conversation labels each automatic
prompt `goal`. Each check is one more call to the main model, and with `--yolo` the loop
runs tools with nobody to approve them, so set a goal that a command can prove, such as a
passing test.

`/export` writes the conversation to `buu-<session id>.md` in the working directory, and
`/export <path>` writes to a path. The file has the prompts, the answers and the tool
calls, and the output of the calls that failed. It has no diffs. buu does not overwrite
a file that exists. Secrets from the conversation, such as command output, can end up in the file. Read
it before you share it.
`/compact` frees context. The model writes a summary of the older turns, and the last
two prompts and everything after them stay word for word, each tool call with its result.
If the summary fails or is cut off, the history stays as it was.
Any other `/name args` runs the prompt template `<name>.md`, with `$ARGUMENTS` and
`$1`..`$9` filled in. buu looks in `.agent/commands/` of the project first, so a
repository can share its commands, and then in `~/.config/buu/prompts/`. A project
command replaces a user command with the same name, and a file cannot replace a
built-in command. A file can start with front matter between two `---` lines. buu reads
`description` and `argument-hint` from it, ignores other keys, and removes the block
from the prompt. Without front matter, the description is the first line of the file.
`/help` lists the commands of both directories with their descriptions. `/` as the first
character of the input opens a list of command names. Tab completes the name, and
Enter sends the line as typed. [`contrib/commands`](contrib/commands) has an example.
A cloned repository can bring a command, so read a project command before you run it.

## Configuration

`~/.config/buu/config.toml` (all keys optional, unknown keys are rejected, and
secrets do not belong here):

```toml
model = "anthropic/claude-opus-5-5"
model_effort = "auto"                              # reasoning effort, see Usage
instructions = "Extra text added to the system prompt."
theme = "catppuccin-mocha"                         # interactive UI colours, see /theme
sidebar = true                                     # false hides the sidebar
banner = true                                      # false starts a session with no banner
terminal = true                                    # false turns off the terminal panel (Ctrl-T)
approval = "ask"                                   # or "off"
subagent = true                                    # false removes the subagent tool
monty = true                                       # false removes programmatic_tool_caller
todos = true                                       # false removes todo_write
syntax = true                                      # false removes outline, find_symbol, get_symbol and the syntax check
builtin_tools = ["read", "write", "edit", "shell", "web_fetch", "web_search"] # leave a name out to remove that tool
sandbox = false                                    # run shell commands in bubblewrap
sandbox_offline = false                            # true cuts the network in the sandbox
sandbox_rw = ["~/.cargo"]                          # extra writable paths in the sandbox
protect = [".env", ".env.prod", ".git", "~/.ssh"]  # never read, written or edited
skills = ["/home/<user>/skills"]
mcp_servers = "/home/<user>/.config/buu/mcp.json"  # {"name": {...}} map
policy = "~/.config/buu/policy.cedar"              # Cedar policy for tool calls, see below
```

buu loads the `AGENTS.md` of the working directory. Inside a git repository it also loads
the `AGENTS.md` files of the directories above it, from the repository root down. A crate
gets the rules of its repository as well as its own. The search stops at the
repository root, and a link that leaves the repository is skipped. Where two files
disagree, the model is told to follow the one nearer to the working directory.

Put your own rules for a project in `AGENTS.local.md` and keep the file out of version
control. buu loads it from the working directory and, inside a git repository, from
each directory up to the repository root. It comes after the `AGENTS.md` beside it, and
the model is told to follow it where the two disagree.

For rules that apply to every project, write `~/.config/buu/AGENTS.md`. buu loads it
before the project files, and the model is told to follow a project file over it.

Skills come from `.agent/skills` in the working directory, or from the directories that
`skills` and `--skills` name. buu also loads `~/.config/buu/skills/` when it exists, in
every project. A project skill replaces a skill there that has the same name.

### Agent profiles

A profile is a named set of config keys for one kind of work. Write it as
`~/.config/buu/agents/<name>.toml` and start it with `buu --agent <name>`. It takes the
same keys as `config.toml`, and a key in the profile replaces that key of the config
file. `description` says what the profile is for, and the interactive UI shows it at
the start. The [`contrib/agents`](contrib/agents) directory has profiles to copy. An
example, `~/.config/buu/agents/planner.toml`:

```toml
description = "Plans the work and changes no file"
model = "anthropic/claude-opus-5-5"
model_effort = "high"
builtin_tools = ["read", "shell"]
instructions = """
You plan work and do not carry it out. Read the code, then answer with a numbered plan
that names the files to change.
"""
```

`/agent` lists the profiles with their descriptions, and Enter switches to one. `/agent <name>`
switches by name, and `/agent off` goes back to the config file alone. A switch reads the
config file and the profile again. The agent then runs on the new settings, and the
conversation stays. Options of the command line still win over the profile. The notice lists the
safety keys that changed, such as `approval` or `sandbox`. A switch needs sessions, so it
does not work with `--ephemeral-session`. A profile that does not load leaves the session as it was.

A profile applies to the whole session and works in every mode. buu stops at start-up
when the profile doesn't exist, and the message lists the ones that do.

## Helper agents and Monty programs

Besides `read`, `write`, `edit` and `shell`, the model has these tools:

- `subagent` hands a task to a helper agent with its own context. The helper works in
  the background while the main agent goes on, and its answer arrives as the result of
  the call. The helper has the same tools as the main agent.
- `programmatic_tool_caller` runs Python that the model writes, in the
  [Monty](https://github.com/pydantic/monty) interpreter. The code calls the other tools
  as functions, and only what it prints comes back. The interpreter has no file, network
  or process access of its own.
- `todo_write` keeps a to-do list for work that takes several steps. The sidebar shows
  the list, and the model sees it again every ten model calls. The list is saved with
  the session. buu doesn't ask before the model changes it.

Approvals, protected paths, the shell sandbox and the Cedar policy apply to every call a
helper or a program makes. buu doesn't ask before it starts a helper or a program.

Monty runs inside the buu process unless a `monty` worker is on the `PATH` (or `MONTY_BIN`
names one). A worker gives crash isolation and a hard memory limit. Install it with
`cargo install monty-runtime --version 1.5.0 --locked`.

Limits: the sidebar counts the tokens of the main agent only, not those of its helpers.
When more than one helper starts at the same moment, a call can show under the wrong helper.

## Cedar policy

`--policy FILE` or `policy` in the config names a [Cedar](https://cedarpolicy.com) policy
file. Each tool call is a request with the action `Action::"<tool name>"`, and the tool
input is in `context.input`. A call runs only when a rule permits it. An example:

```cedar
permit(principal, action == Action::"read", resource);
permit(principal, action == Action::"subagent", resource);
permit(principal, action == Action::"todo_write", resource);
permit(principal, action == Action::"shell", resource)
when { context.input.command like "cargo *" };
```

The [`contrib/policies`](contrib/policies) directory has longer examples:

- `read-only.cedar` lets the agent read, plan and delegate. It denies `write`, `edit`
  and `shell`.
- `cargo-project.cedar` allows edits under `src`, `tests` and `docs`, and the shell
  commands `cargo` and read-only `git`.
- `deny-list.cedar` allows every call except a list of commands and files.

The `.dw` files there are [Dogwood](https://github.com/dogwood-policy/dogwood) policies,
which add rules over earlier calls, such as an edit only after a read of the same file.
buu doesn't load them yet.

The policy combines with approvals by mode:

| Mode             | What happens to a call                                        |
| ---------------- | ------------------------------------------------------------- |
| Interactive, RPC | The policy filters, then buu asks you about what it permits   |
| ACP              | The policy filters, then the editor asks you about the rest   |
| `--yolo`         | The policy alone decides                                      |
| Print, JSON      | The policy alone decides, in place of the denial of all edits |

buu stops at start-up when the file is missing or doesn't parse.

## RPC protocol

One JSON object per line.

- **In:** `prompt` (`text`), `cancel`, `model` (`model`), `new_session`, `resume`
  (`id`), `fork`, `compact`, `approval` (`id`, `approve`), `shutdown`.
- **Out:** `ready` (`session`), the events `text`, `tool_start`, `tool_end`,
  `usage`, `todos`, `done`, `cancelled`, `error` and `notice`, and `approval_request`
  (`id`, `prompt`).

The `output` of a `tool_end` holds at most about 4,000 characters. A longer output keeps
its start and its end, with a line between them that counts what was left out. For
`shell`, `output` is the text of stdout, then stderr, then `exit code N` when the command
failed, and `ok` is false for a non-zero exit code.

A `tool_start` or `tool_end` of a call made by a helper agent or by a Monty program has
a `parent` field with the id of the `subagent` or `programmatic_tool_caller` call.

A `tool_end` of a successful `write` or `edit` has a `diff` field with the unified diff
of the file. `usage` reports the tokens of one model call: `input`, `output`,
`cache_read`, `cache_write`, `total`, `context_window` and `ms`. `--json` prints the
same events.

A `todos` event has `items`, the model's whole to-do list after a change. Each item has
`content`, `active_form` (the wording while in progress) and `status`: `pending`,
`in_progress` or `completed`. An empty list means the model cleared it.

A bad input line gets an `error` reply and the server keeps running.

## Editors (ACP)

`buu acp` speaks the [Agent Client Protocol](https://agentclientprotocol.com/protocol/overview),
version 1: JSON-RPC over stdin and stdout, one message per line. An editor with ACP
support starts buu as a subprocess. In Zed, add this to `settings.json`:

```json
{
  "agent_servers": {
    "buu": {
      "type": "custom",
      "command": "buu",
      "args": [
        "acp"
      ],
      "env": {}
    }
  }
}
```

buu answers `initialize`, `session/new`, `session/load`, `session/prompt` and
`session/cancel`. During
a prompt it sends text, tool calls and tool results as `session/update` messages. It asks
for approval with `session/request_permission`, with the options to allow or to reject
the call once. `--yolo` turns the requests off. The model's to-do list goes out as a
`plan` update.

Limits of this first version:

- buu works in the directory that `session/new` names. One process serves one directory.
- `session/load` takes the id of a session saved in `.agent/sessions` of that directory
  and replays its conversation. A replayed `write` or `edit` has no diff.
- It ignores the MCP servers that the editor passes. Use `--mcp` or the config file.
- A prompt holds text and resource links, and the model gets each link as its URI.

## Exit codes

`0` success, `1` agent error, `2` usage, `3` config or start-up failure, `130` cancelled.

## Extensions

A compiled-in extension is a Rust type with the `buu::Extension` trait (tools
and SDK plugins). Add it to `DriverOptions::extensions`. To extend buu without
recompiling, use [command-line tools](#command-line-tools), MCP servers, skills, or prompt templates.

### Command-line tools

A command-line tool is an external program buu can call. Describe each program
in a TOML file under `~/.config/buu/tools/` or pass its directory with `--tools <dir>`.

```toml
name = "word_count"
description = "Count the words in some text."
command = "./word_count.sh"      # "./" paths are relative to this file
args = []
timeout_secs = 30                # 1 to 600

[input_schema]                   # JSON Schema, written as TOML
type = "object"
required = ["text"]
[input_schema.properties.text]
type = "string"
```

The program gets the tool input as JSON on stdin and prints its answer on
stdout (64 KiB kept). A non-zero exit becomes a tool error that includes stderr.
buu warns about invalid definitions and reserves the built-in tool names.
Command-line tools need approval and run outside the shell sandbox.
Only install programs you trust.

## Syntax tools

buu reads Rust, Python, TypeScript, JavaScript and Bash files with tree-sitter, inside its own
process and without setup. These tools run without an approval:

- `outline` lists the symbols of a file with their line ranges. The model then reads
  only the range that it needs.
- `find_symbol` finds where a name is defined, in one file or in the project.
- `get_symbol` returns the source of a definition, with line numbers.

A search follows `.gitignore` and skips a path that `protect` covers and a file over 1 MiB.
After a `write` or an `edit`, buu also adds the syntax errors of the file to the result,
at most 10. The model can then fix a broken file in the same turn. The parser misreads
some rare valid syntax. The last line of the block tells the model to ignore it for
valid code. The check never blocks
or changes a write. If the file already had errors before the edit, the heading says
`present before this edit`. A parse that takes more than 100 milliseconds is skipped.
`syntax = false` in `config.toml` turns the tools and the check off.

A grammar is a Cargo feature (`syntax-rust`, `syntax-python`, `syntax-typescript` and
`syntax-bash`), and all four are on by default. To build a smaller binary, run
`cargo build --release --no-default-features` with the features that you want.

## Language servers

buu can start language servers and add their findings to the result of `write` and
`edit`. The model then sees a type error or a lint finding in the same step. buu starts
only the servers that you list in `config.toml` or in an agent profile. A project file
cannot name a program to start:

```toml
[lsp.ruff]
command = "ruff"
args = ["server"]
language = "python"
extensions = ["py", "pyi"]
```

[`contrib/lsp`](contrib/lsp) has a file for each language, with a table for `ruff`, `bash-language-server`,
`rust-analyzer`, `typescript-language-server`, `rumdl` and `ryl`. A server starts at the
first `write` or `edit` of a file with one of its extensions, with the working
directory as its root. After the change, buu waits up to two seconds for the
diagnostics of that file and adds the errors and warnings to the tool result, errors
first, at most 20 lines. For a file without findings the result stays as it was. When
the server is not ready in time, the result says so, and the `lsp_diagnostics` tool
gives the latest findings later. The tool runs without an approval. The sidebar lists
the servers that run. A server that does not start or that exits gives one notice, and
buu does not start it again in the session. With the sandbox on, each server runs in
bubblewrap. A path that `protect` covers does not go to a server. A server is a
program with your rights and some servers run project code, so list only servers that
you trust.

## Protected paths

`protect` entries are paths (`~` and relative paths allowed) or bare names such
as `.env`, which match any path component with that name. `read`, `write` and
`edit` are checked on the normalized path, so `..` does not get around it, and
the check holds even with `--yolo`. `shell` is best-effort on its own: a command that
mentions a protected entry is blocked, but a shell can build paths in ways a string
check misses. For real confinement of the shell, use the sandbox below.

## Shell sandbox

`--sandbox` (or `sandbox = true`) runs every `shell` command inside
[bubblewrap](https://github.com/containers/bubblewrap): the whole filesystem is
read-only except the project directory and any `sandbox_rw` paths, `/tmp` is
private, and existing `protect` paths are hidden (directories become empty,
files unreadable). A command that tries to write outside the project fails with
`Read-only file system`, and a `cd ..` does not help. `buu` refuses to start if
`bwrap` is missing instead of running unsandboxed. The UI shows your original
command, not the `bwrap` line.

With `sandbox_offline = true` the network is cut off and only a loopback
interface remains (this also blocks downloads such as `cargo fetch`). By default
the network is open, so a command can send data out. Bare names in `protect`
(such as `.env`) are hidden only in the project directory, and only `shell` is
sandboxed (`read`, `write` and `edit` use `protect`).

## Web fetch

`web_fetch` reads a web page. The tool takes a `url` and an optional `prompt`. With a
`prompt`, a small model answers it from the page. The fetch runs inside the buu process,
so it works with no `curl` on the machine.

- buu asks one time for each host in a session. After you approve, later fetches of that
  host run without a question. A refusal is not remembered. `/new` and `/resume` clear
  the approved hosts.
- buu denies cloud metadata addresses, such as `169.254.169.254`, in every mode. The
  private ranges and `localhost` are allowed after you approve the host.
- With `--yolo`, the Cedar policy alone decides. In print and JSON mode a fetch is
  denied unless a policy permits it.
- `sandbox_offline = true` removes the tool.
- buu does not check where a redirect leads, or which address a DNS name resolves to.

## Web search

`web_search` lets the model find a page, and `web_fetch` then reads it. The provider
runs the search inside the model call, so buu cannot ask before a search and the Cedar
policy does not see it. The provider may bill each search.

- The tool is on for `anthropic/` and `openai/` models, and for `bedrock/` and
  `bedrock-mantle/` models. On a Bedrock model without native search, the call needs
  the IAM permission `bedrock-agentcore:InvokeWebSearch`.
- buu leaves the tool out when a Cedar policy is set, when `sandbox_offline = true`,
  and when the model has no search, such as a model from `ollama/`.
- If `builtin_tools` lists `web_search` and buu leaves it out, buu shows the reason at
  the start and after a model or agent switch.
- The UI does not show a native search as a tool line, because the stream does not
  report it.

## Limitations

- The UI shows only the first 6 lines of each tool output.
- The sandbox leaves the network open unless `sandbox_offline = true`.
- Compiled Rust extensions cannot be loaded from disk (use command-line tools or MCP).

## Contributing

[DEVELOPMENT.md](docs/DEVELOPMENT.md) covers building, testing, the checks that run on
commit, and the commit message rules. Coding agents start with
[AGENTS.md](AGENTS.md).

## License

Licensed under the Apache License 2.0.
