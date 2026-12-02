# buu

[![Round pink buu mascot laughing in a purple cape](docs/images/buu-avatar.webp)](docs/images/buu.png)

A small terminal coding agent in the style of [pi](https://github.com/badlogic/pi-mono),
built on the [Strands](https://github.com/strands-agents/harness-sdk) Rust harness
(`strands` and `strands-harness`, pinned to `=0.1.0`, a developer preview).

Tools: `read`, `write`, `edit`, `shell`, plus any MCP server you configure.
Sessions are saved to `.agent/sessions` and can be resumed.

## Install

From a checkout, with Rust 1.96 or newer:

```bash
scripts/install.sh     # builds with cargo and installs to /usr/local/bin or ~/.local/bin
cargo install --path . # or let cargo choose the place (~/.cargo/bin)
```

`scripts/install.sh --help` lists the options. `--dir` picks the install directory.
Run outside a checkout, or with `--release`, the script downloads a prebuilt binary and
checks it against the release's `SHA256SUMS`. No releases are published yet, so build
from a checkout for now.

## Run in a container

The `Containerfile` builds an image with buu, `bash`, `git` and the CA certificates.
Build it with podman, then run it in your project:

```bash
podman build --tag buu .
podman run --rm -it --userns=keep-id:uid=1000,gid=1000 \
    --volume "${PWD}:/work:Z" --env ANTHROPIC_API_KEY buu
```

The project is mounted at `/work`, so buu saves sessions in your `.agent/sessions` and
the files it writes belong to you. `--userns=keep-id:uid=1000,gid=1000` maps your user
to the image's user, and `:Z` relabels the directory for SELinux. Put buu's options
after the image name, such as `buu -p "summarise this repo" --yolo`. The `--sandbox`
option does not work in the container.

## Usage

```bash
export ANTHROPIC_API_KEY=... # or use AWS credentials for Bedrock

buu                                 # interactive UI
buu "fix the failing test"          # interactive, with a first prompt
buu -p "summarise this repo" --yolo # print the answer and exit
buu --json -p "..." --yolo          # one JSON event per line
buu --rpc                           # JSON lines over stdin/stdout
buu --tools ./my-tools              # extra disk tools
buu --sandbox                       # shell runs in bubblewrap
buu -c                              # continue the last session
buu --resume a418a51d               # resume a session by id
```

The model is `--model`, then `BUU_MODEL`, then `model` in the config file. With
none set, `buu` uses Anthropic when `ANTHROPIC_API_KEY` is set, and otherwise
the harness default (Bedrock).

### Options

| Option                 | What it does                                                                 |
| ---------------------- | ---------------------------------------------------------------------------- |
| `-p`, `--print`        | Run the prompt, print the answer, and exit                                   |
| `--json`               | Run the prompt, print one JSON event per line, and exit                      |
| `--rpc`                | Read and write JSON lines on stdin and stdout                                |
| `-c`, `--continue`     | Continue the most recent session in this directory                           |
| `--resume <id>`        | Resume a session by id                                                       |
| `--list-sessions`      | List saved sessions and exit. Add `--tree` to nest forks under their parents |
| `--no-session`         | Do not save the session                                                      |
| `-m`, `--model <name>` | Model as `provider/name`. Also set by `BUU_MODEL`                            |
| `--yolo`               | Run tools without asking. Print and JSON modes need it for `shell` and edits |
| `--sandbox`            | Run `shell` commands in bubblewrap                                           |
| `--mcp <file>`         | JSON file that lists MCP servers                                             |
| `--skills <dir>`       | Extra skills directory. Repeat the option for more than one                  |
| `--tools <dir>`        | Extra directory of disk tools. Repeat the option for more than one           |
| `--config <file>`      | Config file. The default is `~/.config/buu/config.toml`                      |

## Approvals

`read` always runs. `write`, `edit` and `shell` need approval.

| Mode        | Behaviour                                                           |
| ----------- | ------------------------------------------------------------------- |
| Interactive | Asks `y`/`n` in the UI                                              |
| RPC         | Sends an `approval_request` event and waits for an `approval` reply |
| Print, JSON | Denies, because nobody can answer. Use `--yolo` to allow            |

`--yolo` (or `approval = "off"` in the config) turns approvals off. Approval is
per tool, not per path.

## Interactive keys and commands

Enter sends. Ctrl-J inserts a newline. Esc or Ctrl-C cancels the run and drops
queued messages. Messages typed while a run is going are queued. Up/Down move
through history, PageUp/PageDown scroll, Ctrl-D quits.

`/model <provider/name>`, `/new`, `/fork`, `/resume <id>`, `/sessions`, `/help`, `/quit`.
`/fork` copies the current session to a new id and continues there, so you can
try another direction and `/resume` the original later. `/sessions` (or
`--list-sessions --tree`) shows forks nested under their parents.
`/compact` replaces the conversation history with a summary that the model writes.
Any other `/name args` runs `~/.config/buu/prompts/<name>.md`, with `$ARGUMENTS`
and `$1`..`$9` filled in.

## Config

`~/.config/buu/config.toml` (all keys optional, unknown keys are rejected, and
secrets do not belong here):

```toml
model = "anthropic/claude-opus-5-5"
mcp_servers = "/home/me/.config/buu/mcp.json"   # {"name": {...}} map
skills = ["/home/me/skills"]
approval = "ask"                                 # or "off"
instructions = "Extra text added to the system prompt."
protect = [".env", ".git", "~/.ssh"]             # never read, written or edited
sandbox = false                                  # run shell commands in bubblewrap
sandbox_rw = ["~/.cargo"]                        # extra writable paths in the sandbox
sandbox_offline = false                          # true cuts the network in the sandbox
```

The harness loads an `AGENTS.md` in the working directory.

## RPC protocol

One JSON object per line.

- **In:** `prompt` (`text`), `cancel`, `model` (`model`), `new_session`, `resume`
  (`id`), `fork`, `compact`, `approval` (`id`, `approve`), `shutdown`.
- **Out:** `ready` (`session`), the events `text`, `tool_start`, `tool_end`,
  `done`, `cancelled`, `error` and `notice`, and `approval_request` (`id`,
  `prompt`).

A bad input line gets an `error` reply and the server keeps running.

## Exit codes

`0` success, `1` agent error, `2` usage, `3` config or start-up failure, `130` cancelled.

## Extensions

A compiled-in extension is a Rust type with the `buu::Extension` trait (tools
and SDK plugins). Add it to `DriverOptions::extensions`. To extend buu without
recompiling, use disk tools (below), MCP servers, skills, or prompt templates.

### Disk tools

Rust cannot load compiled code at run time in a stable way, so a disk tool is an
external program described by a file. Put `*.toml` files in
`~/.config/buu/tools/` (or pass `--tools <dir>`):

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
Bad files are skipped with a warning. Built-in names cannot be reused. Disk tools need
approval like `write` and `shell`, and are not covered by the shell sandbox, so
only install programs you trust.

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

## Limitations

- The UI shows only the first 6 lines of each tool output.
- The sandbox leaves the network open unless `sandbox_offline = true`.
- Compiled Rust extensions cannot be loaded from disk (use disk tools or MCP).

## Contributing

[DEVELOPMENT.md](DEVELOPMENT.md) covers building, testing, the checks that run on
commit, and the commit message rules. Coding agents start with
[AGENTS.md](AGENTS.md).

## License

Licensed under the Apache License 2.0.
