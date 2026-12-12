# Agent instructions

buu is a terminal coding agent in Rust, built on the Strands harness crates.
`README.md` is for users and `docs/DEVELOPMENT.md` is for contributors.

## Project layout

- The contrib directory is used as an unorganized (or, at best, lightly organized) bin of various useful things contributed by the community around the software, but which is not necessarily a good candidate for being a proper part of the software

## Commands

```bash
just check      # run before you report a change as done
just fmt        # format Rust, Markdown, shell and YAML
just test       # all tests, offline, with a scripted model
just lint-prose # lint Markdown prose with Vale
```

```bash
cargo test --test driver NAME # one integration test
```

`just check` needs `cargo-deny`, `rumdl`, `ryl`, `shellcheck`, `shfmt`, `hadolint`,
`typos`, `vale`, `git-cliff`, `oxfmt`, `oxlint` and `ls-lint` on the `PATH`. If one is missing,
say which check you skipped.

## Rules

- Keep secrets, credentials, API keys and passwords out of files. Read keys from the environment.
- Do not commit or push unless asked. Do not use `--no-verify` unless asked.
- Commit on `main` and push to `origin/main`. Do not create a feature branch unless asked.
- Do not mention licensing or attribution unless asked.
- Do not call a real model API unless asked. `just acceptance` does, and it costs money.
- Do not change the pinned versions of `strands` and `strands-harness`. Read
  `docs/findings.md` before any change that touches them.
- Keep `scripts/install.sh` POSIX `sh`: no bash-only syntax, because users pipe it from
  `curl`. Test it with a copy under another name, run from outside the checkout.
- Leave the base image digests in `Containerfile` to Dependabot. Keep its Rust version
  at least as new as `rust-version` in `Cargo.toml`. Add a path to `.dockerignore` only when
  the build needs it.

## Commit messages

The `commit-msg` hook rejects a message that breaks these rules.

- Write Conventional Commits: `type(scope): description`. Use `feat`, `fix`, `docs`,
  `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore` or `revert`.
- Start the description in lowercase, in the imperative mood, with no full stop.
  Keep the header under 101 characters.
- Leave attribution out of commits and pull requests. The hook rejects
  `Co-Authored-By`, `Assisted-by`, `Claude-Session` and `Generated with` lines.
  `.claude/settings.json` turns off Claude Code's own.
- Check a message with `scripts/vale-hook.sh commit FILE`.

## Tests

- Drive the agent with `strands::testing::MockModel`. Tests run offline, without an API key.
- Put sandbox test projects under `target/`, not `/tmp`. Bubblewrap gives `/tmp` a
  private tmpfs, which makes the parent directory writable and hides the escape
  that the test looks for.
- Start each integration test file with `#![cfg(test)]`. In a workspace, Clippy applies
  the `unwrap`, `expect` and `panic!` denials to its helper functions without it.
- After you move the checkout, run `touch crates/*/tests/*.rs`. Test binaries embed the
  old path.

## Rust

- Edition 2024, `rust-version` 1.96. `unsafe` is forbidden. Clippy runs the `pedantic`
  group, and CI runs it with warnings as errors.
- Clippy denies `unwrap`, `expect`, `panic!`, `dbg!`, `todo!`, `unimplemented!`,
  `println!` and `eprintln!` outside tests. Return errors with `?`. The CLI prints
  only through `print_line` and `report` in `crates/buu-cli/src/main.rs`.
- Clippy denies `#[allow]`. Fix the code. Where a lint is wrong for one item, add
  `#[expect(clippy::NAME, reason = "...")]` to that item.
- In the TUI, convert numbers with `buu_tui::num::ratio` and `buu_tui::num::cells`, not `as`.
- Front ends (`buu-tui`, `buu-acp`, and `modes.rs` in `buu-cli`) use `UiEvent`, not
  Strands types. Strands types live in `buu-agent`. Do not add `strands` or
  `strands-harness` to the dependencies of another crate. The tests of `buu-cli` and
  `buu-acp` use `strands` as a dev-dependency for the scripted model.
- Dependencies between the crates go one way: `buu-config`, then `buu-agent`, then
  `buu-tui` and `buu-acp`, then `buu-cli`. A front end does not depend on another front end.
- Hooks from separate plugins run in no dependable order. `SandboxExtension` runs the
  `protect` check and the command wrapping in one hook for that reason.
- The SDK starts plugins on the first run, so time a build together with a first run.

## Markdown and prose

- Run `just lint-prose` and `just lint-md` after you edit Markdown. Vale applies the
  Google style and the ai-tells rules, and it fails on errors.
- Frequent failures: semicolons, a count lead-in such as `Two hooks run`, a `, so`
  clause, `we` or `our`, a formal word such as `implement`, and a capital letter
  after a colon. Put flagged example phrases in backticks, which Vale skips.
- Instruction files (`AGENTS.md`, `CLAUDE.md`, `SKILL.md`) also get the `Prompts`
  style. Write commands, not advice. Skip `you should`, `make sure to`, vague verbs,
  shouted words, dates and Windows-style paths. Stay under 300 words a section and
  2,500 words a file.
- Add a term that Vale flags wrongly to
  `.github/styles/config/vocabularies/buu/accept.txt`. Do not switch a rule off.
- Leave `docs/notes.md` (scratch notes) and `CHANGELOG.md` (generated) alone.

## Vale and hooks

- Edit only `.github/styles/config/vocabularies/buu/` and `.../commits/`. Everything
  else in `.github/styles/` is downloaded, ignored by git and replaced by `vale sync`.
- Keep commit-message rules in `.vale-commit.ini`. A section without a file
  extension in `.vale.ini` makes `vale .` lint every file.
- To update a Vale package, change its URL in `.vale.ini`, run
  `vale sync --plain-progress`, and copy the printed digest next to the URL.
- `TokenIgnores` has no effect on commit messages.

## Config files

`.editorconfig`, `.gitattributes`, `.rumdl.toml` and `.shellcheckrc` set the formatting
and lint rules for the whole repository. Change one only when the user requests it.

## Where things are

- `crates/`: the code. `docs/DEVELOPMENT.md` lists each crate and its modules.
- `docs/PLAN.md`: the plan and its status.
- `docs/findings.md`: what was verified about the Strands crates.
- `docs/adr/` and `docs/rfc/`: design decisions and proposals, with templates in
  `docs/templates/`. `docs/DEVELOPMENT.md` describes the workflow. `docs/diagrams/` is empty so far.
- `docs/DEVELOPMENT.md` holds the module map and the tool table. It also describes the hooks.
