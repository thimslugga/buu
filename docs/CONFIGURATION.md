# Configuration

`~/.config/buu/config.toml` (all keys optional, unknown keys are rejected, and
secrets do not belong here):

```toml
model = "anthropic/claude-opus-5-5"
model_effort = "auto"                              # reasoning effort, see USAGE.md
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
sandbox_offline = false                            # true cuts the network in the sandbox, and needs sandbox = true
sandbox_rw = ["~/.cargo"]                          # extra writable paths in the sandbox
protect = [".env", ".env.prod", ".git", "~/.ssh"]  # never read, written or edited
skills = ["~/skills"]
mcp_servers = "~/.config/buu/mcp.json"             # {"name": {...}} map
policy = "~/.config/buu/policy.cedar"              # Cedar or Dogwood (`.dw`) policy, see SECURITY.md
```

In `skills`, `mcp_servers`, `policy` and `sandbox_rw`, a leading `~/` is your home
directory. A relative path there is relative to the directory where buu starts, not to
the configuration file. Use `~/` or an absolute path for a file that each project shares.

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

## Agent profiles

A profile is a named set of config keys for one kind of work. Write it as
`~/.config/buu/agents/<name>.toml` and start it with `buu --agent <name>`. It takes the
same keys as `config.toml`, and a key in the profile replaces that key of the config
file. `description` says what the profile is for, and the interactive UI shows it at
the start. The [`contrib/agents`](../contrib/agents) directory has profiles to copy. An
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
safety keys that changed, such as `approval` or `sandbox`. The command fails with `--ephemeral-session`, which has no sessions, and a profile that does not load leaves the session as it was.

A profile applies to the whole session and works in every mode. buu stops at start-up
when the profile doesn't exist, and the message lists the ones that do.
