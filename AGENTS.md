# AGENTS.md - Agent instructions

buu is a terminal coding agent in Rust, built on the Strands harness crates.
`README.md` is for users and `docs/DEVELOPMENT.md` is for contributors.

## Project layout

- `.editorconfig`:
- `.gitattributes`:
- `.gitmodules`:
- `.mailmap`:
- `.rumdl.toml`:
- `.shellcheckrc`:
- `crates/`: the code.
- `contrib/`: a lightly organized collection of files that the community contributed. They are useful, and they are not part of the software proper.
- `docs/DEVELOPMENT.md`: lists each crate and its modules. holds the module map and the tool table. It also describes the hooks. It also describes the workflow.
- `docs/PLAN.md`: the plan and its status.
- `docs/findings.md`: what was verified about the Strands crates.
- `docs/templates/`: templates for design decision and proposal.
- `docs/adr/`: design decisions.
- `docs/rfc/`: design proposals.
- `docs/diagrams/`: mermaid diagrams.
- `docs/references`: reference resources.

## Documentation

Design decisions are in `docs/`. Read the relevant doc before starting any
task:

| Doc                                   | When to read                                                                                                                                  |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `docs/ARCHITECTURE.md`                | Changing a component boundary or adding a component. Also when scoping work: it lists what is in the current release and what is not          |
| `docs/INTERFACES.md`                  | Adding, renaming, or removing any CLI subcommand/flag, LSP capability, code action, or JSON output field. Update its table in the same change |
| `docs/design/releases/vX.Y/design.md` | Building anything in the current release                                                                                                      |
| `docs/design/releases/vX.Y/plan.md`   | Order of the work and testing checkpoints for the current release                                                                             |
| `docs/design/components/*.md`         | Building a specific component                                                                                                                 |

**Starting a new release cycle:** copy `docs/design/releases/templates/design.md` and
`docs/design/releases/templates/plan.md` into `docs/design/releases/vX.Y/`, fill in the release
name, stories, and steps, then work through the plan in order.

**Docs must stay in sync with the code.** If you deviate from a design doc
while you write the code, update the relevant doc in the same change. A better
approach or an edge case that changes the design is the usual cause. Never let
the docs drift from the code.

## Architecture

See [ARCHITECTURE.md](docs/ARCHITECTURE.md) for the full component design, data flows, and
invariants.

## Commands

```bash
just check      # run before you report a change as done
just fmt        # format Rust, Markdown, shell and YAML
just lint       # lint
just lint-prose # lint Markdown prose with Vale
just test       # all tests, offline, with a scripted model
just build
```

```bash
cargo build                   # build
cargo test                    # all tests
cargo test NAME               # single test by name
cargo test --test FILE        # single integration test file
cargo test --test driver NAME # one integration test
cargo clippy -- -D warnings   # lint (warnings are errors)

# Debug CLI — invoke components directly without a running editor
cargo run -- parse FILE # print links extracted from a file
cargo run -- index DIR  # print the note index built from a directory
```

>Note: `just check` needs `cargo-deny`, `rumdl`, `ryl`, `shellcheck`, `shfmt`, `hadolint`,
>`typos`, `vale`, `git-cliff`, `oxfmt`, `oxlint`, `ls-lint`, `ast-grep`, `ruff` and `ty` on the `PATH`. If one is missing,
>say which check you skipped.

## Core rules

- Formatting and lint rules for the whole repository only change when the user requests it.
- You must not commit or push unless asked. Do not use `--no-verify` unless asked.
- Commit on `main` and push to `origin/main`. Do not create a feature branch unless asked.
- Keep secrets, credentials, API keys and passwords out of files. Read secrets and API keys from the environment.
- You must not mention licensing or attribution unless asked.
- You must not call a real model API unless asked. `just acceptance` does, and it costs money.
- You must not change the pinned versions of `strands` and `strands-harness` unless asked. Read
  `docs/findings.md` before any change that touches them.
- Keep `scripts/install.sh` POSIX `sh`: no bash-only syntax, because users pipe it from
  `curl`. Test it with a copy under another name, run from outside the checkout.
- Leave the base image digests in `Containerfile` to Dependabot. Keep its Rust version
  at least as new as `rust-version` in `Cargo.toml`. Add a path to `.dockerignore` only when
  the build needs it.

## Rust

- Edition 2024, `rust-version` 1.96. `unsafe` is forbidden. Clippy runs the `pedantic`
  group, and CI runs it with warnings as errors.
- Clippy denies `unwrap`, `expect`, `panic!`, `dbg!`, `todo!`, `unimplemented!`,
  `println!` and `eprintln!` outside tests. Return errors with `?`. The CLI prints
  only through `print_line` and `report` in `crates/buu-cli/src/main.rs`.
- Clippy denies `#[allow]`. Fix the code. Where a lint is wrong for one item, add
  `#[expect(clippy::NAME, reason = "...")]` to that item.
- In the TUI, convert numbers with the functions of `buu_tui::num`, not `as`. Clippy
  denies `as` in that crate.
- Front ends (`buu-tui`, `buu-acp`, and `modes.rs` in `buu-cli`) use `UiEvent`, not
  Strands types. Strands types live in `buu-agent`. Do not add `strands` or
  `strands-harness` to the dependencies of another crate. The tests of `buu-cli` and
  `buu-acp` use `strands` as a dev-dependency for the scripted model.
- Dependencies between the crates go one way: `buu-config`, then `buu-agent`, then
  `buu-tui` and `buu-acp`, then `buu-cli`. A front end does not depend on another front end.
- Hooks from separate plugins run in no dependable order. `SandboxExtension` runs the
  `protect` check and the command wrapping in one hook for that reason.
- The SDK starts plugins on the first run, so time a build together with a first run.

## Testing

### Test-driven development

All new handler functions, index mutations, and non-trivial logic follow TDD:

1. Write the tests first. Stub the function signature so the file compiles
2. Run `cargo test` and confirm the new tests **fail** before writing the code under test
3. Write the code until all tests pass, then run `cargo clippy -- -D warnings`

Do not write the code under test before the failing tests exist.

### Guidelines

- Drive the agent with `strands::testing::MockModel`. Tests run offline, without an API key.
- Put sandbox test projects under `target/`, not `/tmp`. On Linux bubblewrap gives `/tmp` a
  private tmpfs, which makes the parent directory writable and hides the escape
  that the test looks for.
- Start each integration test file with `#![cfg(test)]`. In a workspace, Clippy applies
  the `unwrap`, `expect` and `panic!` denials to its helper functions without it.
- After you move the checkout, run `touch crates/*/tests/*.rs`. Test binaries embed the
  old path.

## Markdown and prose

- Run `just lint-prose` and `just lint-md` after you edit Markdown. Vale applies the
  Google style and the ai-tells rules, and it fails on errors.
- Frequent failures: semicolons, a count lead-in such as `Two hooks run`, a `, so`
  clause, `we` or `our`, a formal word such as `implement`, and a capital letter
  after a colon. Put flagged example phrases in backticks, which Vale skips.
- Instruction files (`AGENTS.md`, `CLAUDE.md`, `SKILL.md`) also get the `Prompts`
  style. Write commands, not advice. Skip `you should`, `make sure to`, `ensure to`, vague verbs,
  shouted words, dates and Windows-style paths. Stay under 300 words a section and
  2,500 words a file.
- Leave `docs/notes.md` (human scratch notes) and `CHANGELOG.md` (generated) alone.

## Vale and hooks

- Add a term that Vale flags wrongly to
  `.github/styles/config/vocabularies/buu/accept.txt`. Do not switch a rule off.
- Edit only `.github/styles/config/vocabularies/buu/` and `.../commits/`. Everything
  else in `.github/styles/` is downloaded, ignored by git and replaced by `vale sync`.
- Keep commit-message rules in `.vale-commit.ini`. A section without a file
  extension in `.vale.ini` makes `vale .` lint every file.
- To update a Vale package, change its URL in `.vale.ini`, run
  `vale sync --plain-progress`, and copy the printed digest next to the URL.
- `TokenIgnores` has no effect on commit messages.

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

## Skills

Skills provide specialized instructions and workflows for specific tasks.

## Fearless Refactoring

This is a personal project. Never add backward-compatible fallback logic:

- If a file is expected to exist, read it and propagate the error. Do not
  skip it silently.
- If a config value is required, stop at startup with an error. Do not substitute
  a default that hides a misconfiguration.
- If a type or function is renamed or removed, delete the old name. Do not keep a
  re-export, an alias or a deprecation shim.
- `unwrap()` and `expect("reason")` are appropriate for invariants that should
  never fail. Prefer `expect` with a clear message over bare `unwrap`.
- When changing a data structure or interface, update all call sites immediately
  rather than keeping old paths alive.
