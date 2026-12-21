---
id: "0016"
title: "add an integrated terminal to the interactive UI"
status: approved
date: "2026-12-20"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "built, with `Ctrl-T` and `/terminal` for a shell panel, and ADR-0003 for the crates"
tags: ["tui", "terminal"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0016: add an integrated terminal to the interactive UI

## Summary

Add a terminal panel to the interactive UI. A key toggles it. The panel runs the shell of the user in a pseudo-terminal. It shows the output and sends keys to the shell. The agent session goes on
behind the panel, and the shell keeps running when the panel is hidden.

## Context and problem statement

To run a command and check a result, the user must quit buu or open a second terminal. A
quit ends the session view and interrupts a run. The other choice, `!` followed by a command
in other agents, runs one command and loses the shell state, and the user cannot answer a prompt. The
user wants a real shell one key away.

## Goals and non-goals

Goals:

- One key shows and hides a terminal panel. The same key leaves the panel.
- The panel runs `$SHELL` (or `sh`) in the working directory, with a full terminal: colors,
  cursor movement, a command that waits for input, and a full-screen program such as `less`.
- The shell keeps its state and its output while the panel is hidden.
- The panel scrolls back through its output.
- A run of the agent is not blocked while the panel is open.
- The panel resizes with the terminal.
- Quitting buu ends the shell.

Non-goals:

- Several terminals, tabs or splits. One shell for each session of buu.
- Showing the output of the terminal to the agent. A later RFC can add a way to share it.
- A terminal on Windows. buu targets Linux and macOS here.
- Mouse input in the panel.
- Putting the terminal under the sandbox, the approvals or the `protect` list. The shell
  belongs to the user, as a second terminal window does.

## Proposed solution

### Behavior

1. `Ctrl-T` and `/terminal` show the panel. The panel takes the lower 60 percent of the
   screen above the input box, or the whole screen when the terminal is under 24 rows.
2. The shell starts at the first show, in the working directory, with the environment of buu.
   A shell that exits ends the panel with a notice, and the next show starts a new shell.
3. While the panel has focus, each key goes to the shell, except `Ctrl-T`, which hides the
   panel and returns focus to the input box. `Shift-PageUp` and `Shift-PageDown` scroll the
   output of the panel.
4. Output arrives while the panel is hidden. The hint at the top right of the input box shows a `*` when new
   output came after the last view.
5. A run of the agent goes on while the panel is open, and the conversation keeps drawing in
   the area above the panel.
6. A paste goes to the shell as a bracketed paste when the shell asked for it.
7. A change of size resizes the pseudo-terminal, so a program such as `less` redraws.
8. The key is set by `terminal_key` in the configuration, and `terminal = false` turns the
   feature off. Both apply at the next start. At `false`, `/terminal` prints a notice.

### Design

- A new crate `buu-term`, in `crates/core/`, holds the pseudo-terminal and the screen model. It starts the shell with `portable-pty` and reads its output on a blocking task. A `vt100` parser takes the bytes. The crate depends on neither Strands nor the agent crates.
- `buu-tui` draws the `vt100` screen into the panel area of the ratatui buffer and encodes
  each `KeyEvent` as the bytes that a terminal sends. The encoder is a table with tests.
- Dependencies between crates stay one way: `buu-config`, then `buu-term`, then `buu-tui`.
- `buu-tui` gets `UiEvent`-free state: the panel is a front-end feature, so the service and
  the RPC and ACP modes do not know about it.
- The shell gets `TERM=xterm-256color`. buu leaves the other variables as they are.
- On quit, buu sends a hangup to the shell and waits up to 300 milliseconds. The workspace lints deny `unsafe`, and `portable-pty` offers only the hangup. A kill signal needs `unsafe` code, and buu does not send one.

### Tasks for the worker

1. Check the licenses of `portable-pty` and `vt100` with `cargo deny`. Record the choice of
   crates in an ADR, because they are new dependencies.
2. Write the key encoder tests first: letters, `Ctrl` letters, arrows, function keys, the
   editing keys and `Alt` as an escape prefix.
3. Write a test that runs `sh -c 'printf hi'` in a pseudo-terminal and finds `hi` on the
   screen model, and a test that a resize reaches the child.
4. Add the crate, the panel, the toggle and the scrollback.
5. Add the unread mark and the two configuration keys, with `KEYS` rows.
6. Update `docs/INTERFACES.md`, the README, `docs/DEVELOPMENT.md` and
   `docs/ARCHITECTURE.md`.
7. Run `just check`, then try `vim`, `less`, `htop` and a `sudo` prompt by hand in a real
   terminal, and record the result in this RFC.

## Impact and migration

The feature adds two dependencies and one crate. The default key `Ctrl-T` is free today.
A user who does not want the feature sets `terminal = false`.

## Drawbacks

- A terminal emulator is a lot of code to maintain. Programs that use rare escape sequences can draw
  wrongly in the panel.
- The shell runs with the rights of the user and outside the rules of buu. The README says so.
- `Ctrl-T` is also a binding of some terminal programs. The key is configurable.

## Alternatives considered

- A `!` prefix that runs one command. It has no shell state and no way to answer a prompt.
- Suspend buu with `Ctrl-Z` and return with `fg`. It works today, and the screen of buu is
  lost on each return.
- Open the shell in a `tmux` pane or a second window. It needs a multiplexer, and the pane is not linked to the session.
- A full-screen terminal instead of a panel. It hides the conversation, which the user wants
  to see beside the output.

## Open questions

- Should the panel be a lower split or a full-screen overlay by default?
- Which key? `Ctrl-T` is free in buu. `Ctrl-\`` is common in editors and often not sent by
  terminals.
- Should a later RFC let the agent read the output of the terminal with an `@terminal`
  mention?

## Decision

The proposal is approved and built, with [ADR-0003](../decisions/0003-terminal-panel-crates.md) for `portable-pty` and `vt100`. The new crate is `crates/core/buu-term`. The key encoder, the `terminal_key` parser, the panel and the toggle are in `buu-tui`. `cargo deny check` passes with the new crates.

- Tests cover the output on the screen, keys to the program, a resize, the working directory, the end of the program, the unread mark, scrollback, the alternate screen with cursor movement and colors, the key encoder, the binding parser, and the panel in the UI.
- Changes from the plan: the shell gets a hangup and no kill. The hint is at the top right of the input box. Bracketed paste is on only while the panel shows, and the key settings apply at the next start.
- Follow-up: the by-hand check of `vim`, `less`, `htop` and a `sudo` prompt in a real terminal is not done. Only a scripted full-screen program ran in a test.
- Follow-up: a shell that ignores the hangup stays after buu quits.
- Follow-up: a bad `terminal_key` in the configuration stops the UI at the start with an error. A test for that path is missing.
- Follow-up: the unread hint shows only when the frame is at least 60 columns wide.

## References

- `crates/buu-tui/src/lib.rs`: `App::edit_key` and `draw`.
- `portable-pty` and `vt100` on crates.io.
