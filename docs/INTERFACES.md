# Interfaces of buu

This file lists each contract that a user, a script or an editor can depend on. A
change that adds, renames or removes an entry updates its table in the same change.
The guides in `README.md`, `USAGE.md`, `CONFIGURATION.md`, `SECURITY.md`, `EXTENDING.md` and `EDITORS.md` describe the behavior behind each entry.

Source of truth for each table:

| Table                       | Code                                               |
| --------------------------- | -------------------------------------------------- |
| Command line                | `crates/buu-cli/src/cli.rs`                        |
| Exit codes                  | `crates/buu-agent/src/exit.rs`                     |
| Configuration keys          | `Config` in `crates/core/buu-config/src/config.rs` |
| Events                      | `UiEvent` in `crates/buu-agent/src/driver.rs`      |
| RPC input                   | `RpcIn` in `crates/buu-cli/src/modes.rs`           |
| Agent Client Protocol (ACP) | `crates/extend/buu-acp/src/lib.rs`                 |
| Slash commands              | `crates/buu-tui/src/commands.rs`                   |

## Command line

```text
buu [OPTIONS] [PROMPT]...
buu acp [OPTIONS]
buu login chatgpt [--device]
buu logout chatgpt
```

### Subcommands

| Subcommand         | What it does                                                           |
| ------------------ | ---------------------------------------------------------------------- |
| `acp`              | Serves the Agent Client Protocol on stdin and stdout, for editors      |
| `login PROVIDER`   | Signs in to an account and stores the sign-in. `--device` uses a code  |
| `logout PROVIDER`  | Revokes the tokens at the provider and removes the stored sign-in      |

A subcommand takes no prompt. buu rejects it together with `--print`, `--json`, `--rpc`,
`--continue` or `--resume`. A prompt whose first word is the name of a subcommand needs
quotes.

`PROVIDER` is `chatgpt`. `login` prints the page to open or the code to enter, and exits
with `0` after the sign-in and with `3` when it fails. In a terminal, when another model
is set, `login` asks one question and on a yes saves `model` in the configuration file. A model string `chatgpt/NAME`
then uses the subscription.

### Mode options

The first row that matches selects the front end.

| Order | Condition                                    | Front end   |
| ----- | -------------------------------------------- | ----------- |
| 1     | `acp`                                        | ACP         |
| 2     | `--rpc`                                      | RPC         |
| 3     | `--json`                                     | JSON        |
| 4     | `-p`, `--print`                              | Print       |
| 5     | No prompt, and stdin is not a terminal       | Print       |
| 6     | Otherwise                                    | Interactive |

`--json` and `--rpc` cannot be used together.

### Options

The `acp` column shows the options that the `acp` subcommand also takes.

| Option                | Value   | `acp` | What it does                                                                          |
| --------------------- | ------- | ----- | ------------------------------------------------------------------------------------- |
| `-m`, `--model`       | `MODEL` | Yes   | Model, as `provider/name`                                                             |
| `--model-effort`      | `LEVEL` | Yes   | Reasoning effort: `auto`, `off`, `minimal`, `low`, `medium`, `high`, `xhigh` or `max` |
| `--config`            | `FILE`  | Yes   | Configuration file. A missing `FILE` stops buu with the exit code 3                   |
| `--agent`             | `NAME`  | Yes   | Agent profile, laid over the configuration file                                       |
| `--yolo`              | none    | Yes   | Run tools without asking                                                              |
| `--sandbox`           | none    | Yes   | Run `shell` commands in bubblewrap                                                    |
| `--mcp`               | `FILE`  | Yes   | JSON file that lists MCP servers                                                      |
| `--policy`            | `FILE`  | Yes   | Cedar policy file for tool calls                                                      |
| `--skills`            | `DIR`   | Yes   | Extra skills directory. Can repeat                                                    |
| `--tools`             | `DIR`   | Yes   | Directory of command-line tool definitions. Can repeat                                |
| `--ephemeral-session` | none    | Yes   | Do not save the session                                                               |
| `-c`, `--continue`    | none    | No    | Continue the most recent session in this directory                                    |
| `--resume`            | `ID`    | No    | Resume a saved session by id, or exit with 2. Not with `--continue`                   |
| `--list-sessions`     | none    | No    | List the saved sessions and exit                                                      |
| `--tree`              | none    | No    | With `--list-sessions`: nest forks under their parents                                |
| `-p`, `--print`       | none    | No    | Print mode                                                                            |
| `--json`              | none    | No    | JSON mode                                                                             |
| `--rpc`               | none    | No    | RPC mode                                                                              |

## Environment variables

| Variable                         | Same as          | Notes                                                                   |
| -------------------------------- | ---------------- | ----------------------------------------------------------------------- |
| `BUU_HARNESS_MODEL`              | `--model`        | The option overrides it                                                 |
| `BUU_HARNESS_MODEL_EFFORT_LEVEL` | `--model-effort` | The option overrides it                                                 |
| `BUU_HARNESS_CONFIG_FILE`        | `--config`       | The option overrides it                                                 |
| `BUU_AGENT`                      | `--agent`        | The option overrides it                                                 |
| `XDG_CONFIG_HOME`                | none             | Parent of the `buu` configuration directory. The default is `~/.config` |
| `MONTY_BIN`                      | none             | Path of the Monty worker program                                        |

buu reads the API keys of the providers from the environment and never from a file of
its own: `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, and the AWS variables such as
`AWS_PROFILE` and `AWS_ACCESS_KEY_ID`. The sign-in of `buu login` is the exception. It
is in `CONFIG/auth/`. `ANTHROPIC_BASE_URL` and `OPENAI_BASE_URL` replace the endpoint of
a provider. With no model set and `ANTHROPIC_API_KEY` present, the model is
`anthropic/claude-opus-5-5`. With no model set, no such key and a stored sign-in, the
model is `chatgpt/gpt-6.2-sol`.

`scripts/install.sh` has its own variables. `docs/DEVELOPMENT.md` lists them.

## Precedence

For a value with more than one source, buu uses the first source in this list that has
it:

1. The command-line option.
2. The environment variable.
3. The agent profile.
4. The configuration file.
5. The built-in default.

## Exit codes

Scripts can depend on these codes.

| Code  | Meaning                                |
| ----- | -------------------------------------- |
| `0`   | Success                                |
| `1`   | The agent run failed                   |
| `2`   | Bad command line                       |
| `3`   | Configuration or start-up failure      |
| `130` | Cancelled by the user                  |

In print and JSON mode, a reader that closes the output cancels the run, as in
`buu -p PROMPT | head -1`. The exit code is then `0`. Another failed write to the output
also cancels the run, with the exit code `1`.

## Files and directories

`CONFIG` is `$XDG_CONFIG_HOME/buu`, or `~/.config/buu`.

| Path                       | What it holds                                              |
| -------------------------- | ---------------------------------------------------------- |
| `CONFIG/config.toml`       | The configuration file                                     |
| `CONFIG/agents/NAME.toml`  | The agent profile `NAME`                                   |
| `CONFIG/prompts/NAME.md`   | The prompt template of the slash command `/NAME`           |
| `.agent/commands/NAME.md`  | A project prompt template. It replaces the one of `CONFIG` |
| `CONFIG/skills/`           | Skills for each project                                    |
| `CONFIG/tools/`            | Command-line tool definitions, as `*.toml` files           |
| `CONFIG/AGENTS.md`         | Instructions for each project                              |
| `CONFIG/auth/chatgpt.json` | The tokens of `buu login chatgpt`. Only the owner reads it |
| `AGENTS.md`                | Project instructions, from the repository root down        |
| `AGENTS.local.md`          | The user's own project instructions                        |
| `.agent/sessions/ID/`      | One saved session, in the working directory                |
| `.agent/skills/`           | Project skills                                             |

## Configuration keys

Each key is optional. buu rejects an unknown key. An agent profile takes the same
keys.

| Key               | Type            | Default                                                                                                |
| ----------------- | --------------- | ------------------------------------------------------------------------------------------------------ |
| `model`           | string          | See "Environment variables"                                                                            |
| `model_effort`    | string          | `auto`                                                                                                 |
| `instructions`    | string          | none                                                                                                   |
| `approval`        | `ask` or `off`  | `ask`                                                                                                  |
| `builtin_tools`   | list of strings | `read`, `write`, `edit`, `shell`, `web_fetch` and `web_search`                                         |
| `subagent`        | boolean         | `true`                                                                                                 |
| `monty`           | boolean         | `true`                                                                                                 |
| `todos`           | boolean         | `true`                                                                                                 |
| `syntax`          | boolean         | `true`. `false` removes the three syntax tools and the check after `write` and `edit`                  |
| `mcp_servers`     | path            | none                                                                                                   |
| `skills`          | list of paths   | empty                                                                                                  |
| `policy`          | path            | none                                                                                                   |
| `protect`         | list of strings | empty                                                                                                  |
| `sandbox`         | boolean         | `false`                                                                                                |
| `sandbox_offline` | boolean         | `false`                                                                                                |
| `sandbox_rw`      | list of paths   | empty                                                                                                  |
| `theme`           | string          | `default`                                                                                              |
| `sidebar`         | boolean         | `true`                                                                                                 |
| `ponytail`        | string          | `off`. The ponytail level of a new session: `off`, `lite`, `full` or `ultra`                           |
| `banner`          | boolean         | `true`                                                                                                 |
| `terminal`        | boolean         | `true`. `false` turns the terminal panel off. A change applies at the next start                       |
| `terminal_key`    | string          | `ctrl-t`. The key of the terminal panel: `ctrl-` or `alt-` and one character, or `f1` to `f12`         |
| `description`     | string          | none. For an agent profile                                                                             |
| `lsp`             | table of tables | empty. One `[lsp.NAME]` table for each language server: `command`, `args`, `language` and `extensions` |

## Tools of the model

| Tool                       | Needs approval         | Turned off by                                                                     |
| -------------------------- | ---------------------- | --------------------------------------------------------------------------------- |
| `read`                     | No                     | `builtin_tools`                                                                   |
| `write`                    | Yes                    | `builtin_tools`                                                                   |
| `edit`                     | Yes                    | `builtin_tools`                                                                   |
| `shell`                    | Yes                    | `builtin_tools`                                                                   |
| `web_fetch`                | One time for each host | `builtin_tools`, `sandbox_offline = true`                                         |
| `web_search`               | No                     | `builtin_tools`, `sandbox_offline = true`, a Cedar policy, a model with no search |
| `subagent`                 | No                     | `subagent = false`                                                                |
| `programmatic_tool_caller` | No                     | `monty = false`                                                                   |
| `todo_write`               | No                     | `todos = false`                                                                   |
| `lsp_diagnostics`          | No                     | no `[lsp.NAME]` table                                                             |
| `outline`                  | No                     | `syntax = false`                                                                  |
| `find_symbol`              | No                     | `syntax = false`                                                                  |
| `get_symbol`               | No                     | `syntax = false`                                                                  |

Tools also come from the MCP servers of `mcp_servers` and from the command-line tool
definitions. Each of those tools needs approval. A call that a helper agent or a Monty
program makes goes through the approval itself.

## Syntax tools

`outline` takes `path` and an optional `kind` and returns the symbols of one file, one line
for each, as `START-END  KIND NAME`, indented by depth. `find_symbol` takes `name` and an
optional `path` (a file or a directory) and returns `PATH:LINE KIND NAME`, at most 50.
`get_symbol` takes the same arguments and returns the source of each definition, at most
five, under a header `PATH:START-END KIND NAME`, with the line numbers of `read`. The
languages are Rust, Python, TypeScript, JavaScript and Bash. The tools skip a path that
`protect` covers and a file over 1 MiB, and a search follows `.gitignore`.

After a successful `write` or `edit` of a file with one of these languages, the result
can end with a block that starts `Syntax errors (tree-sitter):`, with at most 10 lines
`PATH:LINE:COLUMN MESSAGE` and a last line that says the parser can misread rare syntax. When the file already had errors before the call, the heading
ends with `, present before this edit:`. The check never blocks a write.

## Events

JSON mode prints these events, one JSON object on a line. RPC mode sends the same
events. Each object has a `type` field.

| `type`           | Fields                                                                                                     | Ends a run |
| ---------------- | ---------------------------------------------------------------------------------------------------------- | ---------- |
| `text`           | `text`                                                                                                     | No         |
| `tool_start`     | `id`, `name`, `input`, and `parent` for a nested call                                                      | No         |
| `tool_end`       | `id`, `name`, `ok`, `output`, `diff` for a `write` or `edit` that worked, and `parent` for a nested call   | No         |
| `usage`          | `input`, `output`, `cache_read`, `cache_write`, `total`, `context_window`, `ms`                            | No         |
| `todos`          | `items`: a list of `content`, `active_form` and `status`                                                   | No         |
| `goal`           | `condition` (`null` for no goal), `turns`, `limit`, `reason`, `checking` (the check runs now)              | No         |
| `auto_prompt`    | `label` (`goal`), `text`: a prompt that buu sent, not the user                                             | No         |
| `aside`          | `question`, `text`: the answer to a side question of `/btw`                                                | No         |
| `aside_failed`   | `question`, `error`: a side question failed                                                                | No         |
| `ponytail`       | `level`: the ponytail level of the session, sent at a change and not at the start while it is `off`        | No         |
| `lsp`            | `servers`: the names of the language servers that run                                                      | No         |
| `agent_switched` | `info`: the profile, its description, model, theme, sidebar, MCP servers, skills and the rows of `/config` | No         |
| `setting`        | `key`, `value`                                                                                             | No         |
| `history`        | `session`, `items`: the conversation so far, oldest first. The answer to the RPC message `history`         | No         |
| `notice`         | `message`                                                                                                  | No         |
| `done`           | `stop_reason`                                                                                              | Yes        |
| `cancelled`      | none                                                                                                       | Yes        |
| `error`          | `message`                                                                                                  | Yes        |

A `setting` event reports that the running agent changed a key after a `/config` change.
Only the interactive UI sends the request that causes one. The `status` of a to-do item is `pending`, `in_progress` or `completed`. `parent` is the
`id` of the `subagent` or `programmatic_tool_caller` call that made the nested call.
When the SDK does not know the context window, `context_window` is `null`.

Each item of a `history` event is `{"type":"user","text":..}` for a prompt, or a `text`,
`tool_start` or `tool_end` event. These `tool_end` events have no `diff`. Send `history`
after `resume`, or at the start of `buu --rpc --resume ID`, to show the saved
conversation. During a run, the answer comes after the run ends. If buu can't read the
conversation, it sends a `notice` that starts with `history failed:`.

## RPC protocol

Each line is one JSON object with a `type` field.

Input:

| `type`        | Fields          | What it does                                   |
| ------------- | --------------- | ---------------------------------------------- |
| `prompt`      | `text`          | Runs a prompt, or queues it during a run       |
| `cancel`      | none            | Cancels the run and drops the queued prompts   |
| `model`       | `model`         | Switches the model                             |
| `new_session` | none            | Starts a new session                           |
| `resume`      | `id`            | Switches to a saved session, or sends a notice |
| `fork`        | none            | Copies the session and continues in the copy   |
| `compact`     | none            | Replaces older turns with a summary            |
| `history`     | none            | Sends the conversation so far                  |
| `approval`    | `id`, `approve` | Answers an `approval_request`                  |
| `shutdown`    | none            | Stops the server                               |

Other output:

| `type`             | Fields         | When                                        |
| ------------------ | -------------- | ------------------------------------------- |
| `ready`            | `session`      | Once, at the start                          |
| `approval_request` | `id`, `prompt` | A tool call needs approval                  |
| `error`            | `message`      | An input line that buu cannot read          |

### Event details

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

## Agent Client Protocol

`buu acp` speaks version 1 of the protocol: JSON-RPC, one message on a line.

| Direction      | Method                       | Notes                                          |
| -------------- | ---------------------------- | ---------------------------------------------- |
| Editor to buu  | `initialize`                 |                                                |
| Editor to buu  | `session/new`                | Names the working directory                    |
| Editor to buu  | `session/load`               | Replays a session saved in that directory      |
| Editor to buu  | `session/prompt`             | Text and resource links                        |
| Editor to buu  | `session/cancel`             |                                                |
| buu to editor  | `session/update`             | See the next table                             |
| buu to editor  | `session/request_permission` | Allow once or reject once. Not with `--yolo`   |

| `sessionUpdate`       | Carries                                        |
| --------------------- | ---------------------------------------------- |
| `agent_message_chunk` | Text of the answer                             |
| `user_message_chunk`  | A prompt of a replayed session                 |
| `tool_call`           | The start of a tool call                       |
| `tool_call_update`    | The result of a tool call                      |
| `plan`                | The to-do list of the model                    |

## Slash commands

| Command                   | What it does                                                                         |
| ------------------------- | ------------------------------------------------------------------------------------ |
| `/help`, `/?`             | Lists the commands, with the files of both directories                               |
| `/quit`, `/exit`, `/q`    | Quits                                                                                |
| `/new`                    | Starts a new session                                                                 |
| `/fork`                   | Copies the session and continues in the copy                                         |
| `/resume ID`              | Switches to a saved session                                                          |
| `/sessions`               | Lists the saved sessions, with forks under parents                                   |
| `/btw QUESTION`           | Asks a side question and shows the answer in a panel, outside the conversation       |
| `/ponytail`               | Shows the status while the mode is on, or turns it on at the default level or `full` |
| `/ponytail LEVEL`         | Sets the level of the session: `off`, `lite`, `full` or `ultra`                      |
| `/ponytail status`        | Shows the level of the session and the default level                                 |
| `/ponytail default LEVEL` | Saves the default level for new sessions. The session keeps its level                |
| `/goal`                   | Shows the goal, the turn count and the last reason                                   |
| `/goal CONDITION`         | Sets the goal and works until it is met, up to 10 automatic turns                    |
| `/goal clear`             | Removes the goal                                                                     |
| `/export`                 | Writes the conversation to `buu-ID.md`                                               |
| `/export PATH`            | Writes the conversation to a new file at `PATH`                                      |
| `/compact`                | Replaces older turns with a summary                                                  |
| `/models`, `/model`       | Opens the list of models                                                             |
| `/model PROVIDER/NAME`    | Switches to a model by its name                                                      |
| `/effort`                 | Opens the list of reasoning efforts, with the current one marked                     |
| `/effort LEVEL`           | Sets the reasoning effort, rebuilds the agent and saves the key `model_effort`       |
| `/theme`                  | Lists the themes                                                                     |
| `/agent`                  | Opens the list of agent profiles                                                     |
| `/agent NAME`             | Switches to a profile. `off` is no profile                                           |
| `/config`                 | Opens the list of configuration keys                                                 |
| `/config KEY`             | Shows a key, its source and its allowed values                                       |
| `/config KEY VALUE`       | Changes a key, applies it and saves it                                               |
| `/theme NAME`             | Sets a theme                                                                         |
| `/sidebar`                | Shows or hides the sidebar                                                           |
| `/terminal`               | Shows the terminal panel. The `terminal_key` key shows and hides it                  |
| `/NAME ARGS`              | Runs the prompt template `.agent/commands/NAME.md`, or else `CONFIG/prompts/NAME.md` |
