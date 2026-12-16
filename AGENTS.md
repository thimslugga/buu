# AGENTS.md - Agent instructions

buu is a terminal coding agent in Rust, built on the Strands harness crates.
`README.md` is for users and `docs/DEVELOPMENT.md` is for contributors.

## Project layout

- `crates/`: the code. `docs/DEVELOPMENT.md` lists each crate and its modules.
- `scripts/`: shell and Python scripts. `pyproject.toml` sets their rules.
- `contrib/`: files that the community contributed, such as example agent profiles. They are
  not part of the software.
- `.ast-grep/` and `sgconfig.yml`: project rules that Clippy and `cargo-deny` cannot express.
- `docs/ARCHITECTURE.md`: the components, the data flows and the invariants.
- `docs/INTERFACES.md`: the contracts for users, scripts and editors.
- `docs/DEVELOPMENT.md`: the module map and the tool table. It also describes the hooks and the workflow.
- `docs/PLAN.md`: the plan and its status.
- `docs/findings.md`: what was verified about the Strands crates.
- `docs/rfc/`: design proposals, with `TEMPLATE.md` and `INDEX.md`.
- `docs/decisions/`: architecture decision records (ADRs), with `TEMPLATE.md` and `INDEX.md`.
- `docs/diagrams/`: diagrams in Mermaid.
- `docs/references/`: reference resources.

These files set the rules for the whole repository. Change one only when the user
asks: `.editorconfig`, `.gitattributes`, `.gitmodules`, `.mailmap`, `.rumdl.toml`,
`.shellcheckrc`, `rustfmt.toml` and `rust-toolchain.toml`.

## Rust

Great Rust code pushes invariants into the type system so invalid states cannot even compile. Instead of relying on defensive runtime checks, null guards, or scattered comments, idiomatic Rust reads like a declarative pipeline of transformations where the compiler guarantees safety.

Hallmarks of Idiomatic Rust:

- Making illegal states unrepresentable. Rather than using structs full of Option<T> fields or boolean flags (e.g., is_logged_in: bool), great Rust models state machines with enum variants that carry only the data valid for that specific state.
- Borrowing instead of cloning. Function signatures take the least restrictive type needed—such as accepting &str instead of String, or &[T] instead of &Vec<T>. Reaching for .clone() everywhere to appease the borrow checker is usually a sign that data ownership needs to be restructured.
- Explicit, propagating error handling. Production Rust avoids .unwrap() or .expect() outside of tests or guaranteed invariants. Functions return Result<T, E> (often using thiserror for libraries and anyhow for applications) and chain operations cleanly with the ? operator.
- Iterator pipelines over manual indexing. Instead of C-style for i in 0..vec.len() loops that incur bounds checks and off-by-one risks, idiomatic Rust transforms data using zero-cost iterator chains (.iter().filter(...).map(...).collect()).
- Leveraging the From / Into traits. Conversions between domain types and external data structures are implemented via standard traits rather than ad-hoc helper methods.

- Argument Parsing. Use clap with the derive feature. Defining your CLI flags, positional arguments, and subcommands as Rust structs and enums gives you type-safe parsing, automatic --help generation, and validation out of the box.
- Error Handling. Use anyhow for application-level binaries. Pair it with .with_context(|| ...) so users see human-readable explanations (e.g., "Failed to read config at /etc/app.toml") instead of raw OS errors like "No such file or directory". (Save thiserror for if you expose your core logic as a reusable library).

### Terminal Citizenship

A tool feels "native" and trustworthy when it respects standard shell conventions:

- Respect stdout vs. stderr. Send primary output data (especially structured output like JSON) strictly to stdout. Send logs, warnings, progress bars, and errors to stderr so users can safely pipe your tool into jq, grep, or files without corrupting data.
- Support --json and Non-TTY Environments. Detect if output is being piped using std::io::IsTerminal. Automatically disable ANSI colors and interactive prompts when not attached to a terminal, and honor the NO_COLOR environment variable.
- Return Meaningful Exit Codes. Exit with 0 on success, 1 for general runtime errors, and 2 for invalid CLI usage (clap handles 2 automatically).
- Handle Ctrl+C and Broken Pipes. Ensure your tool exits cleanly on SIGINT (using the ctrlc crate if cleaning up temp files) and doesn't panic with a broken pipe error when piped into commands like head.

### Performance & Distribution

- Buffer Your I/O. Always wrap file and standard input/output streams in BufReader and BufWriter, and lock stdout/stderr (io::stdout().lock()) when printing in tight loops. Unbuffered terminal writes are one of the most common bottlenecks in CLI tools.

## Documentation

Keep the docs in sync with the code. If you deviate from a doc while you write the
code, update the doc in the same change. A better approach or an edge case that changes
the design is the usual cause.

- Read `docs/ARCHITECTURE.md` before you change a component boundary or add a component.
- Update `docs/INTERFACES.md` in the same change when you add, rename or remove a
  command-line option, a subcommand, a slash command, a configuration key, an event
  type, an RPC message or an exit code.
- Update the module table in `docs/DEVELOPMENT.md` when you add a module.

### RFCs and ADRs

- Start with an RFC to compare options and get agreement. RFCs are longer, and they
  invite review and a rollout plan.
- Write an ADR once the direction is approved. A small choice can go straight to an
  ADR. An ADR is one page: the context, the decision and its trade-offs. Mark it
  superseded when a later one replaces it.
- Copy `docs/rfc/TEMPLATE.md` or `docs/decisions/TEMPLATE.md`. `docs/DEVELOPMENT.md`
  describes the workflow and the statuses.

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

## Commands

```bash
just check      # run before you report a change as done
just fmt        # format Rust, Markdown, shell, Python and YAML
just lint       # every linter
just lint-ast   # the ast-grep rules and their tests
just lint-py    # ruff and ty for the Python scripts
just lint-prose # lint Markdown prose with Vale
just test       # all tests, offline, with a scripted model
just build
```

```bash
cargo test NAME               # single test by name
cargo test --test FILE        # single integration test file
cargo test --test driver NAME # one integration test
cargo clippy -- -D warnings   # lint (warnings are errors)
```

A Python script that needs a package gets it through `uv`: add it to the `dev` group in
`pyproject.toml` and run `uv lock`. Do not use `pip`.

>Note: `just check` needs `cargo-deny`, `rumdl`, `ryl`, `shellcheck`, `shfmt`, `hadolint`,
>`typos`, `vale`, `git-cliff`, `oxfmt`, `oxlint`, `ls-lint`, `ast-grep`, `ruff`, `ty` and
>`uv` on the `PATH`. If one is missing, say which check you skipped.

## Rust

- Edition 2024, `rust-version` 1.97.1. `unsafe` is forbidden. Clippy runs the `pedantic`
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
- Dependencies between the crates go one way: `buu-config`, then `buu-lsp` and `buu-syntax`, then `buu-agent`, then
  `buu-tui` and `buu-acp`, then `buu-cli`. A front end does not depend on another front end.
- Hooks from separate plugins run in no dependable order. `SandboxExtension` runs the
  `protect` check and the command wrapping in one hook for that reason.
- The SDK starts plugins on the first run, so time a build together with a first run.
- A new `UiEvent` needs an arm in each `match` on it, in `buu-tui`, `buu-acp` and
  `modes.rs` of `buu-cli`.
- Add each new configuration key to `KEYS` in
  `crates/core/buu-config/src/settings.rs`. A test fails without the row.

## Testing

### Test-driven development

New logic that has a branch, a parser or a state change follows TDD:

1. Write the tests first. Stub the function signature so the file compiles.
2. Run `cargo test` and confirm the new tests fail before you write the code under test.
3. Write the code until all tests pass, then run `cargo clippy -- -D warnings`.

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

## Fearless refactoring

Never add backward-compatible fallback logic:

- If a file is expected to exist, read it and propagate the error. Do not skip it
  silently.
- If a config value is required, stop at startup with an error. Do not substitute
  a default that hides a misconfiguration.
- If a type or function is renamed or removed, delete the old name. Do not keep a
  re-export, an alias or a deprecation shim.
- When you change a data structure or an interface, update all call sites in the
  same change.
