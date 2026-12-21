---
id: "0017"
title: "add a command to manage the MCP servers"
status: draft
date: "2026-12-20"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: ""
tags: ["tui", "mcp"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0017: add a command to manage the MCP servers

## Summary

Add `/mcp`. It lists the MCP servers, with their state and tools, and lets the user disable
a server and enable it again. The choice is saved, and the agent is rebuilt without the
disabled servers.

## Context and problem statement

`mcp_servers` names a JSON file. The sidebar lists the server names. The user cannot see
whether a server connected, which tools it gave, or why it failed. To turn a server off the
user edits the file and restarts.

## Goals and non-goals

Goals:

- `/mcp` opens a list of servers. Each row shows the name, the state (`connected`, `failed`
  or `disabled`), and the number of tools.
- A failed server shows the reason.
- A key on a row shows the tools of that server with their descriptions.
- Enter on a row disables or enables the server. The change applies to the session at once
  and is saved.
- The sidebar shows the failed and disabled servers.

Non-goals:

- Adding, removing or editing a server from the UI. The user edits the JSON file.
- OAuth sign-in to a server.
- RPC and ACP commands.
- Per-tool switches.

## Proposed solution

### Behavior

1. `/mcp` opens the overlay list, as `/config` does, with the same keys.
2. The state comes from the connection of each server when the agent was built. A server
   that could not connect shows `failed` with the error text.
3. The tools of a server are the tools of the agent whose names start with the server name,
   as `docs/findings.md` records.
4. Enter changes `disabled`. buu saves the list to the key `mcp_disabled` of `config.toml` and removes the server from the inline map that it passes to the harness. Then it rebuilds the agent. The conversation carries over, as for `/model`.
5. With `--ephemeral-session` the rebuild loses the conversation. The change is saved and
   applies at the next start, as for `model_effort`.
6. A profile that sets `mcp_disabled` overrides the file, and the notice says so.

### Design

- `Config` gets `mcp_disabled: Vec<String>`. A row in `KEYS` shows it.
- `settings::save` learns to write a list of strings. Today it writes one value.
- `buu-agent` reads the JSON file itself and drops the disabled names. It passes the rest as the inline option of the harness.
- A new `UiEvent::Mcp` gives the rows to the front end after each build.

### Tasks for the worker

1. Find out what the harness reports about a server that failed to connect. Record the
   answer in `docs/findings.md`. If the harness hides it, buu needs its own
   `McpClient::connection_state` probe. Revise this RFC with the result before any code.
2. Write tests first. Cover a list with a failed server, a disable that removes the tools, an enable that restores them, and the save of the list.
3. Add the config key, the list save, the event and the overlay.
4. Update `docs/INTERFACES.md`, the README and `docs/DEVELOPMENT.md`.
5. Run `just check`.

## Impact and migration

The default of `mcp_disabled` is empty, so nothing changes for a current user.

## Drawbacks

- Every server restarts in a rebuild, and a slow one delays the switch.
- The failure text depends on what the harness gives.

## Alternatives considered

- Edit the JSON file and restart. This is the current way.
- Disable by a field inside the JSON file. The file would then mix the setup of the server
  with a user choice, and a shared file would change for everyone.

## Open questions

- Does the harness give the failure reason? Task 1 answers.
- Should a disabled server keep its tools listed in the overlay, dimmed?

## Decision

<!-- Fill this section when the proposal closes. -->

## References

- `crates/buu-agent/src/driver.rs`: the `mcp_servers` option of the harness.
- [RFC-0003](0003-config-command.md): the overlay and the save path.
