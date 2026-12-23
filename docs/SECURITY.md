# Security

What buu guards, and what it does not.

## Approvals

`read` always runs. `write`, `edit` and `shell` need approval. `web_fetch` asks one time
for each host (see [Web fetch](#web-fetch)). `web_search` never asks (see [Web search](#web-search)).

| Mode            | Behaviour                                                           |
| --------------- | ------------------------------------------------------------------- |
| Interactive TUI | Asks `y`/`n` in the UI                                              |
| Print, JSON     | Denies, because nobody can answer. Use `--yolo` to allow            |
| RPC             | Sends an `approval_request` event and waits for an `approval` reply |
| ACP             | Sends `session/request_permission` and waits for the editor's reply |

`--yolo` (or `approval = "off"` in the config) turns approvals off. Approval is
per tool, not per path.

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

The [`contrib/policies`](../contrib/policies) directory has longer examples:

- `read-only.cedar` lets the agent read, plan and delegate. It denies `write`, `edit`
  and `shell`.
- `cargo-project.cedar` allows edits under `src`, `tests` and `docs`, and the shell
  commands `cargo` and read-only `git`.
- `deny-list.cedar` allows every call except a list of commands and files.

The policy combines with approvals by mode:

| Mode             | What happens to a call                                        |
| ---------------- | ------------------------------------------------------------- |
| Interactive, RPC | The policy filters, then buu asks you about what it permits   |
| ACP              | The policy filters, then the editor asks you about the rest   |
| `--yolo`         | The policy alone decides                                      |
| Print, JSON      | The policy alone decides, in place of the denial of all edits |

buu stops at start-up when the file is missing or doesn't parse.

### Dogwood policy

A policy file with the extension `.dw` is a
[Dogwood](https://dogwood-policy.github.io/dogwood/index.html) policy. Dogwood is Cedar
plus conditions over earlier calls. This rule permits an edit only after a read of the
same file:

```text
permit(principal, action == Action::"edit", resource)
when temporal {
    formerly within 1h Action::"read"::response{ input.path: context.input.path }
};
```

`contrib/policies` has three examples:

- `read-before-edit.dw` permits an edit only after a read of the same file.
- `shell-budget.dw` permits 20 shell commands in an hour.
- `test-before-commit.dw` permits `git commit` only after `cargo test`.

Use these policies to guide the agent. For protection, use the sandbox, `protect` and the
approvals: the Dogwood project says that its engine is not for production enforcement.

How it works in buu:

- buu checks the policy against the tools at the start, MCP tools included. A rule for a
  tool that is off or misspelled stops buu.
- Each call has a `request` event, and a `response` event when it ends. Neither event has
  the output or the exit code.
- The calls of helper agents and of Monty programs count too. A background call gets its
  `response` when it ends.
- Paths are compared as text. A read of `./a.rs` does not match an edit of
  `/project/a.rs`.
- buu holds the history in memory. `/model`, `/effort` and `/fork` keep it. `/new`,
  `/resume` and a restart of buu clear it. A change of the policy or of the tools also
  clears it, and buu shows a notice.

## Protected paths

`protect` entries are paths (`~` and relative paths allowed) or bare names such
as `.env`, which match any path component with that name. `read`, `write` and
`edit` are checked on the normalized path, so `..` does not get around it, and
the check holds even with `--yolo`. `shell` is best-effort on its own: a command that
mentions a protected entry is blocked, but a shell can build paths in ways a string
check misses. For real confinement of the shell, use the shell sandbox in this file.

## Shell sandbox

`--sandbox` (or `sandbox = true`) runs every `shell` command inside
[bubblewrap](https://github.com/containers/bubblewrap): the whole filesystem is
read-only except the project directory and any `sandbox_rw` paths, `/tmp` is
private, and existing `protect` paths are hidden (directories become empty,
files unreadable). The command has its own process namespace and its own session: it
does not see or signal a process outside the sandbox, and it has no controlling
terminal. A command that tries to write outside the project fails with
`Read-only file system`, and a `cd ..` does not help. `buu` refuses to start if
`bwrap` is missing instead of running unsandboxed. The UI shows your original
command, not the `bwrap` line.

With `sandbox_offline = true` the network is cut off and only a loopback
interface remains (this also blocks downloads such as `cargo fetch`). The key needs the
sandbox. Without `sandbox = true` or `--sandbox`, buu stops at the start with the exit
code 3, because the shell keeps the network outside the sandbox. By default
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
- buu denies a URL that is not `http` or `https`, such as `file:///etc/passwd`, in every
  mode.
- With `--yolo`, the policy alone decides. In print and JSON mode a fetch is
  denied unless a policy permits it.
- `sandbox_offline = true` removes the tool.
- buu does not check where a redirect leads, or which address a DNS name resolves to.

## Web search

`web_search` lets the model find a page, and `web_fetch` then reads it. The provider
runs the search inside the model call, so buu cannot ask before a search and the
policy does not see it. The provider may bill each search.

- The tool is on for `anthropic/` and `openai/` models, and for `bedrock/` and
  `bedrock-mantle/` models. On a Bedrock model without native search, the call needs
  the IAM permission `bedrock-agentcore:InvokeWebSearch`.
- buu leaves the tool out when a policy is set, when `sandbox_offline = true`,
  and when the model has no search, such as a model from `ollama/`.
- If `builtin_tools` lists `web_search` and buu leaves it out, buu shows the reason at
  the start and after a model or agent switch.
- The UI does not show a native search as a tool line, because the stream does not
  report it.

## Current limitations

- The sandbox leaves the network open unless `sandbox_offline = true`.
