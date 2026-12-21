# RFC close-out: expected outcome

This document defines the outcome of the RFC close-out work and records the verdicts that
justify it. Each item is a target with a check that proves it. [Status](#status) records what is done.

Source of the verdicts: a read-only review of the code, tests and docs on 2026-12-20. The
reviewers read the source only. They did not run `cargo test`, `just check` or `just bench-tui`,
so "a test exists" means the test is in the source, not that it passes.

## Goal

RFCs 0001 to 0004 and 0006 to 0014 move from Open to Closed in
[`rfc/INDEX.md`](rfc/INDEX.md), each with a filled Decision section and an outcome. RFC 0005
remains open, because no fallback-model code exists.

Close an RFC when its code is built and its tests pass, and when its docs match the code. List any test
gap as a follow-up in the Decision section instead of blocking the close-out.

## Verdicts

| RFC  | Title               | Verdict          | Blocks close-out     |
| ---- | ------------------- | ---------------- | -------------------- |
| 0001 | `/models` picker    | Built, test gaps | No                   |
| 0002 | `web_fetch` tool    | Built, test gaps | No, with a follow-up |
| 0003 | `/config` command   | Built, doc gap   | No                   |
| 0004 | `web_search` tool   | Built, test gaps | No                   |
| 0005 | Fallback model      | Not built        | Remains open         |
| 0006 | `/agent` command    | Fully built      | No                   |
| 0007 | `/export` command   | Fully built      | No                   |
| 0008 | `@` file completion | Fully built      | No                   |
| 0009 | Project commands    | Fully built      | No                   |
| 0010 | LSP diagnostics     | Built, test gaps | No                   |
| 0011 | `/goal` command     | Fully built      | No                   |
| 0012 | `/btw` command      | Fully built      | No                   |
| 0013 | Start banner        | Defect           | Yes                  |
| 0014 | Syntax tools        | Fully built      | No                   |

## Expected outcome

### O1. The full check passes

`just check` passes in full. If a tool is missing from the `PATH`, the report says which check
did not run. A pass is the evidence that the tests run and succeed. Do not weaken, skip, or remove a test
to get it.

### O2. The banner renders reverse video

`apply_sgr` in `crates/buu-tui/src/banner.rs` handles SGR code 7 (reverse video). A cell with
code 7 swaps its foreground and background colors. Code 27 clears the swap. Code 0 clears it
too.

`crates/buu-tui/src/banner.ans` has 6 `ESC[7m` codes today, and the current parser ignores
every one of them. The fix follows the test-first rule in `AGENTS.md`:

1. A test builds a cell from a sequence with code 7 and asserts the swapped colors. It fails
   against the current code.
2. The code change makes it pass.
3. A test over `banner.ans` asserts that every cell after a code 7 has the swapped colors.

RFC 0013 closes only after O2 passes and the maintainer has looked at the banner in a real
terminal with 24-bit color. Only a person can judge how the banner looks.

### O3. Each RFC file records its closure

For each closing RFC:

- `status` changes from `draft` to the closed status that `rfc/TEMPLATE.md` and
  `DEVELOPMENT.md` define, and `updated` gets the close date.
- `outcome` gets one line that says what was built.
- The Decision section is filled. It records that the work is built and gives the commit. It also
  lists the follow-ups from the table below.

### O4. The index matches the files

`rfc/INDEX.md` lists the closed RFCs under Closed, with the outcome. RFC 0005 stays under Open.
The commit for each RFC comes from `git log`, not from memory.

### O5. Docs match the code

- RFC 0003: the README lists `banner` as a changeable key. The RFC text says 21 keys, or the
  Decision notes that the table grew from 18 to 21.
- RFC 0001: the RFC text or the Decision notes the `chatgpt` provider as a fifth provider.
- RFC 0008: [`INTERFACES.md`](INTERFACES.md) describes the `@` popup, or the Decision records
  that `INTERFACES.md` is out of scope for key bindings.

### O6. The follow-ups are recorded, not hidden

Every test gap below appears in the Decision section of its RFC, and the close-out does not claim
more coverage than exists.

## Follow-ups

These do not block a close-out. They are the known test and doc gaps.

| RFC  | Follow-up                                                                                                                                                                                                                                                                                                                                                                                             |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0001 | Tests for the `timeout` and `bad reply` reasons, redirect refusal, the 4 MiB body limit and the 128-character id limit.                                                                                                                                                                                                                                                                               |
| 0002 | A test that a helper agent's fetch goes through the guard. The RFC requires it. Also tests for a Monty program, the ACP `fetch` kind, `/fork`, `/model`, `/compact` and `/resume` handling of approved hosts, and the "data, not instructions" prompt rule.                                                                                                                                           |
| 0003 | Tests for a failed rename on save and for Enter on `model` opening the picker.                                                                                                                                                                                                                                                                                                                        |
| 0004 | Tests for the start notice with a policy and `builtin_tools`, and for the notice after a model or agent switch.                                                                                                                                                                                                                                                                                       |
| 0006 | Drawn-frame tests for the list and for `AgentSwitched`.                                                                                                                                                                                                                                                                                                                                               |
| 0008 | A test for the system-prompt rule about `@` paths.                                                                                                                                                                                                                                                                                                                                                    |
| 0009 | A drawn-UI test that `/help` shows a project command.                                                                                                                                                                                                                                                                                                                                                 |
| 0010 | The fake-server tests skip silently when `python3` is missing. Make a missing `python3` a visible skip or a failure. The `lsp_diagnostics` test asserts only `ok == true` under `Approval::Deny`. Make it assert the stored list and that no approval request was sent. Add tests for the `not ready` line at agent level, the sandbox `wrap` path, the 2 s forced stop, and the sidebar LSP section. |
| 0011 | Tests that `/resume` clears the goal, and that `/fork`, `/model` and `/compact` keep it.                                                                                                                                                                                                                                                                                                              |
| 0012 | Tests that a helper agent never gets a note, and that an empty queue leaves the model input unchanged.                                                                                                                                                                                                                                                                                                |
| 0013 | Tests that `-c` and `--resume` pass `banner: false`, that `/new` pushes a banner, and that `banner = false` parses. Confirm `banner.ans` is excluded in `.typos.toml`, `.ls-lint.yml` and `.editorconfig`.                                                                                                                                                                                            |
| 0014 | Tests that `syntax = false` removes the tools and the check, and tests for each output cap and the 1 MiB skip. Also note that `search()` stops silently after 5,000 files.                                                                                                                                                                                                                            |

## Out of scope

- RFC 0005 (fallback model). It remains open.
- New features. They start as new RFCs.
- Changes to the lint, format or toolchain files that `AGENTS.md` locks.
- `git commit` and `git push`. The user decides when to commit.

## Done when

1. `just check` passes, or the report lists each skipped check and the reason.
2. O2 has a failing-then-passing test, and the maintainer has seen the banner.
3. Thirteen RFCs (0001 to 0004 and 0006 to 0014) show closed in their files and in the index.
   RFC 0005 shows open.
4. The follow-up table is copied into the Decision sections, with no row dropped.
5. `just lint-md` and `just lint-prose` pass on every edited document.

## Risks

| Risk                                                                                | Handling                                                                  |
| ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| The review read code only, so a verdict could be wrong.                             | `just check` runs first. Any failing test reopens that RFC.               |
| No test covers the banner defect, which is a rendering claim.                       | O2 adds the test before the fix, and a person checks the result.          |
| An RFC closes while a required test is missing, such as the 0002 helper-agent test. | The test stays in the follow-up table, and the Decision section names it. |

## Status

Updated 2026-12-20.

| Outcome   | State                                                                                                                                                    |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| O1        | `just lint` and `just test` pass. `just fmt-check` fails only on an untracked `repomix-output.json` that a `repomix` run created. Delete it, then rerun. |
| O2        | Done. `apply_sgr` reads codes 7 and 27, and two new tests failed before the change. The maintainer has not yet looked at the banner.                     |
| O3 and O4 | Done for 12 RFCs. RFC 0013 remains open until the maintainer approves the banner.                                                                        |
| O5        | Done. The README lists `banner`, and the Decision sections of 0001, 0003 and 0008 record the deviations.                                                 |
| O6        | Done. Each Decision section lists its follow-ups.                                                                                                        |
