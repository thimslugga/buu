---
id: "0003"
title: "build the terminal panel on portable-pty and vt100"
status: accepted
date: "2026-12-20"
deciders: ["thimslugga"]
tags: ["tui", "dependencies"]
supersedes: []
superseded_by: []
---

<!-- rumdl-disable-next-line MD025 -->
# ADR-0003: build the terminal panel on portable-pty and vt100

## Context

RFC-0016 adds a shell panel to the interactive UI. The panel needs two parts that buu does not have: a
pseudo-terminal that runs the shell, and a model of the screen that the shell draws. The screen model
has to follow cursor movement, colors, the alternate screen and scrollback, because programs such
as `less` and `vim` depend on them.

## Decision

`crates/core/buu-term` uses `portable-pty` 0.9.0 to start the shell and to resize the terminal,
and `vt100` 0.18.1 to parse the output into a screen. Both are MIT licensed, and
`cargo deny check` passes with them. `buu-tui` draws the screen and encodes the keys.

The reasons are scope and upkeep. `portable-pty` comes from WezTerm and handles the system calls
for the pseudo-terminal, the session leader and the controlling terminal. `vt100` is a parser
and a screen with scrollback, and it has no drawing code of its own, so buu draws it with ratatui.

## Alternatives considered

- `alacritty_terminal`. It is a full emulator with more features, and it brings a large
  dependency tree and an API that changes between releases.
- `termwiz` for both parts. It is in the lock file already, through another crate, but its
  screen model is larger than buu needs.
- Pseudo-terminal code written for buu with `libc`. It avoids a crate and needs `unsafe`, which the
  workspace lints deny.
- A parser written for buu. It is a lot of code to test, and the escape sequences of real programs are many.

## Consequences

### Positive

- The panel runs real programs, including full-screen ones.
- buu has no `unsafe` code for the pseudo-terminal.

### Negative

- The lock file gets ten packages: `portable-pty`, `vt100`, `vte`, `nix` 0.28, `serial2`,
  `shared_library`, `shell-words`, `downcast-rs`, `cfg_aliases` and `winreg`.
- A program that uses a rare escape sequence can draw wrongly in the panel.
- `portable-pty` supports Windows, and buu does not test the panel there.
