---
id: "0013"
title: "show a banner at the start of the interactive UI"
status: draft
date: "2026-12-12"
updated: "2026-12-14"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: ""
tags: ["tui"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0013: show a banner at the start of the interactive UI

## Summary

A new session in the interactive UI starts with a banner. It has a picture of the
project mascot in color, with the version, the model, the working directory
and one hint next to it. A `banner` key turns it off.

The change is one small module in `buu-tui`, one text file with the picture, and one
key in `Config`. The first draft of the picture was one-color ASCII. The maintainer
rejected it, because 16 rows of ASCII do not look like the mascot, and chose a picture in
color blocks.

## Context and problem statement

Today a new session starts with an empty conversation area. A new user does not see
which version runs, which model answers, or that `/help` exists. The model and the
project are in the frame of the input box, in small text.

The project has a mascot in `docs/images/buu.png`. The README shows it, and the terminal UI does not.

## Goals and non-goals

Goals:

- A new user sees the mascot, the name, the version, the model and where to get help.
- The banner does not get in the way: it scrolls up with the first message.
- The banner fits a terminal of 80 columns and 24 rows, and it gets smaller on a
  smaller terminal.
- The first frame is as fast as today.

Non-goals:

- A banner in print, JSON, RPC or ACP mode.
- Animation.
- A picture that buu makes from the PNG file at run time. The picture is text in the
  source.
- Terminal image protocols, such as `sixel` or the Kitty protocol.
- Tips that change from start to start.

## Proposed solution

### Behavior

The full banner has the picture on the left and the text on the right:

```text
+----------------------------------+
|                                  |   buu 0.1.0
|                                  |
|        picture of the mascot     |   model    anthropic/claude-opus-5-5
|        32 columns by 16 rows     |   project  ~/workspace/buu (main)
|        in 24-bit color           |   agent    planner
|                                  |
|                                  |   /help lists the commands. Ctrl-D quits.
+----------------------------------+
```

The frame in this example marks the area of the picture. The banner has no frame.

1. The banner is the first item of the conversation in a new session. The first
   prompt goes under it, and the banner scrolls up with the conversation.

2. buu does not show it for `-c` and `--resume`, where the old conversation fills the
   screen.

3. `/new` shows it again at the top of the new session.

4. The `agent` line shows only with a profile. The branch shows only inside a git
   repository.

5. The size of the conversation area selects one of these forms:

   | Area                            | Form                                         |
   | ------------------------------- | -------------------------------------------- |
   | At least 72 columns and 18 rows | The picture, with the text on its right      |
   | At least 40 columns and 12 rows | The word `buu` in letters and the text       |
   | Smaller                         | One line: `buu 0.1.0`                        |

6. The picture uses the accent color of the theme. The text uses the dim color.

7. `banner = false` in the configuration file turns the banner off.

The word in letters, for the middle form:

```text
 _
| |__  _   _ _   _
| '_ \| | | | | | |
| |_) | |_| | |_| |
|_.__/ \__,_|\__,_|
```

Rules for the picture:

- It shows the mascot of `docs/images/buu.png` from the front, as the image does.
- It has 32 columns and 16 rows.
- It is made of block characters with 24-bit color. Each cell is one column wide, and the
  width of a row is its number of cells.
- A cell with no color shows the terminal background. The picture then fits a dark and a light terminal.
- It needs 24-bit color. Without `COLORTERM=truecolor` or `24bit`, the banner has the
  letters form.

### Design

- The picture is a text file, `crates/buu-tui/src/banner.ans`, with 24-bit color codes. `banner.rs` reads it
  with `include_str!`, and the binary has no image code.

- A new module, `crates/buu-tui/src/banner.rs`, has the letters as a constant and one
  function:

  ```rust
  pub struct BannerInfo<'a> {
      pub version: &'a str,
      pub model: &'a str,
      pub project: &'a str,
      pub branch: Option<&'a str>,
      pub agent: Option<&'a str>,
  }

  /// The lines of the banner for an area of this size.
  pub fn lines(info: &BannerInfo, width: u16, height: u16, theme: &Theme) -> Vec<Line<'static>>;
  ```

- For the full form, `lines` puts the rows of the picture and the rows of the text
  side by side, with the text centered on the height of the picture.

- The conversation gets a new item kind, `Item::Banner`. `rows` calls `lines` for it
  with the current width, and a resize draws it again.

- `Config` gets `banner: Option<bool>`, and `buu_tui::Options` gets `banner: bool` and
  the version. `buu-cli` passes `env!("CARGO_PKG_VERSION")`.

### Tasks for the worker

1. Done. `draw_conversation` shows its placeholder only while `items` is empty, so a
   first `Item::Banner` replaces it. The row cache keys on the width, and the form of the
   banner also depends on the size. The form goes into the cache key. The form comes
   from the size of the terminal, because the height of the conversation area changes
   with each line of the input box and would rebuild each row.
2. Make the picture from `docs/images/buu.png`. Start from the output of a tool that
   turns an image into text. `chafa` with half-block symbols gives the picture, after
   the beige background of the image is made transparent. Save it as
   `crates/buu-tui/src/banner.ans`.
3. Show the picture to the maintainer and get an approval before the next task. The likeness of the picture is not a thing that a test can measure.
4. Write `banner.rs` with its tests.
5. Add `Item::Banner`, the option and the `/new` case.
6. Add the `banner` key to `Config` and to the "Configuration" section of `README.md`.
   Add the key to `KEYS` in `crates/core/buu-config/src/settings.rs` as a key that the
   user can change ([RFC-0003](0003-config-command.md) is done). A test fails without it.
7. Update the module table in `docs/DEVELOPMENT.md`.
8. Run `just check` and `just bench-tui`.

These rules from `AGENTS.md` apply:

- In the TUI, convert numbers with `buu_tui::num`, and take colors from the theme.
- `.editorconfig` is a protected file. If the picture needs an exception there, ask
  the user first.
- The typos check and the file-name check can flag `banner.ans`. Add an exclusion for
  the file, and do not change the picture to pass a check.

### Acceptance checks

Tests in `banner.rs`:

- `banner.ans` parses to 16 rows of 32 cells, with 24-bit colors and no escape code left.
- For an area of 80 columns and 20 rows, the lines have the rows of the picture, the
  version, the model and the hint.
- For an area of 60 columns and 14 rows, the lines have the five rows of the letters
  and do not have a row of the picture.
- For an area of 30 columns, the result is the one line `buu 0.1.0`.
- A line is never wider than the width that the test gives.
- With no profile, the lines have no `agent` row. With no branch, the project row has
  no brackets.

Tests in `buu-tui`, with `TestBackend`:

- A new session draws the banner at the top of the conversation area.
- With `banner: false`, the screen is the same as today.
- After the first prompt, the banner is above the prompt.
- A session that starts with history has no banner.
- `/new` puts a banner at the top of the new session.

Other checks:

- `banner = false` parses in `Config`.
- `just bench-tui` gives the baseline of `docs/PLAN.md` for the first frame, within
  the spread of the runs.
- The maintainer approved the picture. The first draft in ASCII was rejected, and the
  color picture was chosen from the options.

## Impact and migration

Each user sees the banner after the upgrade. `banner = false` restores the empty
start. To roll back, revert the commit.

## Drawbacks

- The full banner takes up to 16 rows of the first screen.
- A picture of 32 columns and 16 rows is coarse, and it needs a terminal with 24-bit
  color. A later change to the mascot needs the picture made again with `chafa`.
- The banner repeats the model and the project, which the frame of the input box
  already has.
- A user who starts buu many times a day can find it noise, and has to learn the key.
- A snapshot test of the screen at the start changes with each version number. The
  tests must pass a fixed version.

## Alternatives considered

- Only the word `buu` in letters. It is small and clear at each size. The
  maintainer chose the mascot.
- A picture in color, made of half-block characters. It is much closer to the image.
  It needs 24-bit color, and the `default` theme uses the 16 colors of the terminal.
- Decode the PNG file at the start. The picture then follows the image file. It adds
  an image crate and 750 KB to the binary, and it slows the first frame.
- A terminal image protocol. It shows the real image, and only some terminals support
  one.

## Supporting materials

- `docs/images/buu.png` is the mascot, 1254 by 1254 pixels.
- `run` in `crates/buu-tui/src/lib.rs` shows the start-up notices as the first items
  of the conversation.
- `docs/PLAN.md` has the baseline for the first frame: a median of 5.6 ms.
- The letters are the word `buu` in the standard font of the `figlet` program.

## Open questions

1. Does the banner also show the count of the MCP servers and of the skills?
2. Is the banner on by default, as proposed?
3. Does a terminal with 16 colors get a picture in a later change?

## Decision

<!-- Fill this section at the close of the proposal. -->

## References

- `docs/images/buu.png`: the mascot.
- `crates/buu-tui/src/lib.rs`: `Item`, `App::rows`, `draw_conversation` and `run`.
- `crates/buu-tui/src/theme.rs`: the colors of a theme.
- `crates/core/buu-config/src/config.rs`: `Config`.
