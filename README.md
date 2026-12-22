# Buu Agent Harness

[![Round pink buu mascot laughing in a purple cape](docs/images/buu-avatar.webp)](docs/images/buu.png)

A minimal Rust-based coding agent built on the
[Strands harness SDK](https://github.com/strands-agents/harness-sdk). Both `strands`
and `strands-harness` are pinned to the current developer preview release `=0.1.0`.

## Overview

- Tools: `read`, `write`, `edit`, `shell`, `web_fetch` and `web_search`, plus any MCP server you configure.
- Sessions are saved to `.agent/sessions` and can be resumed.
- Interactive TUI, print and JSON modes, a JSON-lines RPC server, and an editor mode over ACP.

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

## Quick start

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

The model is `--model`, then `BUU_HARNESS_MODEL`, then `model` in the config file. See
[USAGE.md](docs/USAGE.md) for the full rules, the ChatGPT sign-in and the container image.

## Documentation

| File                                      | Covers                                                                   |
| ----------------------------------------- | ------------------------------------------------------------------------ |
| [USAGE.md](docs/USAGE.md)                 | Container, model choice, ChatGPT sign-in, keys, slash commands           |
| [CONFIGURATION.md](docs/CONFIGURATION.md) | Config file, `AGENTS.md` loading, skills, agent profiles                 |
| [SECURITY.md](docs/SECURITY.md)           | Approvals, Cedar policy, protected paths, sandbox, web tools             |
| [EXTENDING.md](docs/EXTENDING.md)         | Helper agents, Monty, command-line tools, syntax tools, language servers |
| [EDITORS.md](docs/EDITORS.md)             | Agent Client Protocol setup for Zed and other editors                    |
| [INTERFACES.md](docs/INTERFACES.md)       | Options, environment, exit codes, RPC, and ACP contracts                 |
| [DEVELOPMENT.md](docs/DEVELOPMENT.md)     | Building, testing, commits, releases                                     |

## Contributing

[DEVELOPMENT.md](docs/DEVELOPMENT.md) covers building, testing, the checks that run on
commit, and the commit message rules. Coding agents start with
[AGENTS.md](AGENTS.md).

## License

Licensed under the Apache License 2.0.
