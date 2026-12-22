# Usage

How to run and use buu day to day. For the install steps, see the [README](../README.md). For every option, see [INTERFACES.md](INTERFACES.md).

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

## Choose a model

The model is `--model`, then `BUU_HARNESS_MODEL`, then `model` in the config file. With
none set, `buu` uses Anthropic when `ANTHROPIC_API_KEY` is set, then the ChatGPT
subscription when you are signed in, and otherwise the harness default (Bedrock).

The reasoning effort is `--model-effort`, then `BUU_HARNESS_MODEL_EFFORT_LEVEL`, then
`model_effort` in the config file. The levels are `auto`, `off`, `minimal`, `low`, `medium`, `high`, `xhigh` and
`max`. The default is `auto`, the level the model's vendor uses. buu stops at start-up
when the provider doesn't support the level.

## ChatGPT subscription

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

`Ctrl-T` and `/terminal` show a shell in the lower 60 percent of the conversation area. A
terminal with fewer than 24 rows gives the whole area to the shell. The shell is `$SHELL`,
or `sh`, in the working directory. It runs with your rights and outside the sandbox, the
approvals and the `protect` list, as a second terminal window does. While the panel shows, each key goes to the
shell, and `Ctrl-T` hides the panel. `Shift-PageUp` and `Shift-PageDown` scroll the output. The shell goes
on while the panel is hidden, and the hint at the top right of the input box gets a `*` when new
output came. A shell that exits closes the panel, and the next show starts a new one. A run of
the agent goes on while the panel shows. `terminal_key` sets another key, and
`terminal = false` turns the panel off.

The frame of the input box names the project, the git branch, the model and the
session. A sidebar shows context use, output speed, cache hits, MCP servers and skills.
It needs a terminal at least 90 columns wide, and `/sidebar` hides or shows it.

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
`description` and `argument-hint` from it and ignores other keys. The block does not
reach the prompt. Without front matter, the description is the first line of the file.
`/help` lists the commands of both directories with their descriptions. `/` as the first
character of the input opens a list of command names. Tab completes the name, and
Enter sends the line as typed. [`contrib/commands`](../contrib/commands) has an example.
A cloned repository can bring a command, so read a project command before you run it.

## Current limitations

- The TUI shows only the first 6 lines of each tool output.
