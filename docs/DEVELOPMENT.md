# Development

How to build, test, and change buu. For how to use it, see the [README](../README.md) and the guides in this directory.
Coding agents start with [AGENTS.md](../AGENTS.md).

## Prerequisites

- Rust 1.97.1 or newer. `rust-toolchain.toml` selects the stable channel with
  `rustfmt` and `clippy`.
- [`just`](https://just.systems) runs every task.
- The tools below, on your `PATH`. `just check` fails if one is missing.
- Or [mise](https://mise.jdx.dev), which installs all of them except `podman`. Run
  `mise trust`, then `mise install`. `mise.toml` pins the versions, and CI uses the
  same file.

| Tool         | Used for                                                   | Configuration                                                      |
| ------------ | ---------------------------------------------------------- | ------------------------------------------------------------------ |
| `cargo`      | Build, format, lint, and test                              | `rustfmt.toml`, `clippy.toml`, `rust-toolchain.toml`, `Cargo.toml` |
| `cargo-deny` | Advisories, licenses, bans, and sources                    | `deny.toml`                                                        |
| `ast-grep`   | Project rules that Clippy and `cargo-deny` cannot express  | `sgconfig.yml`, `.ast-grep/`                                       |
| `rumdl`      | Markdown layout and formatting                             | `.rumdl.toml`                                                      |
| `ryl`        | YAML                                                       | `.ryl.toml`                                                        |
| `shellcheck` | Shell scripts                                              | `.shellcheckrc`                                                    |
| `ruff`       | Lint and format of the Python scripts, in the Google style | `pyproject.toml`                                                   |
| `ty`         | Types in the Python scripts                                | `pyproject.toml`                                                   |
| `uv`         | Packages from PyPI, when a Python script needs one         | `pyproject.toml`                                                   |
| `shfmt`      | Shell formatting                                           | `.editorconfig`                                                    |
| `typos`      | Spelling in code and docs                                  | `.typos.toml`                                                      |
| `vale` 3.29+ | Prose in the Markdown files and commit messages            | `.vale.ini`, `.vale-commit.ini`, `.github/styles/`                 |
| `gitleaks`   | Leaked secrets (`just lint-secrets`)                       | `.gitleaks.toml`                                                   |
| `git-cliff`  | The changelog                                              | `cliff.toml`                                                       |
| `prek`       | Git hooks                                                  | `prek.toml`                                                        |
| `hadolint`   | The Containerfile                                          | none                                                               |
| `oxfmt`      | JSON formatting                                            | `.oxfmtrc.json`                                                    |
| `oxlint`     | JavaScript and TypeScript (none yet)                       | `.oxlintrc.json`                                                   |
| `ls-lint`    | File and directory names                                   | `.ls-lint.yml`                                                     |
| `podman`     | Building the image (`just build-container` only)           | `Containerfile`, `.dockerignore`                                   |

`.editorconfig`, `.gitattributes`, `.rumdl.toml` and `.shellcheckrc` set the formatting
and lint rules for the whole repository.

## Tasks

Run `just` to list every recipe. The ones you use most:

| Recipe                     | What it does                                                                   |
| -------------------------- | ------------------------------------------------------------------------------ |
| `just check`               | Format check, every linter, and the tests                                      |
| `just fmt`                 | Format Rust, Markdown, shell, and YAML                                         |
| `just lint`                | Clippy, ast-grep, rumdl, shellcheck, ruff, ty, ryl, typos, cargo-deny and Vale |
| `just test`                | All tests. They use a scripted model, so no credentials or network             |
| `just run -p "..." --yolo` | Run buu with arguments                                                         |
| `just lint-prose`          | Lint the prose with Vale. Add `--minAlertLevel=suggestion` to see more         |
| `just hooks-install`       | Install the git hooks                                                          |
| `just acceptance`          | Live check against a real provider. It makes real API calls and needs a key    |
| `just startup`             | Time an agent build and one scripted run (release build)                       |
| `just bench-tui`           | Time the first frame and the first keystroke of the UI (release build)         |
| `just lint-secrets`        | Scan the working tree for secrets. `secrets-history` scans the history         |
| `just changelog`           | Write `CHANGELOG.md`                                                           |

## Project layout

```text
Cargo.toml      the workspace: package fields, lints and dependency versions
crates/         the code. A crate has src/, and tests/ for its integration tests
  core/buu-config/  config file, agent profiles, instruction files, session directories
  core/buu-lsp/     a client for language servers, for their diagnostics
  core/buu-syntax/  symbols and syntax errors of source files, from tree-sitter
  core/buu-term/    a shell in a pseudo-terminal, with a screen model of its output
  buu-agent/        the agent on the Strands harness, its service and the extensions
  buu-tui/          the interactive terminal UI
  extend/buu-acp/   the Agent Client Protocol front end, for editors
  buu-cli/          the command line, the print, JSON and RPC front ends, and the
                    `buu` binary (main.rs)
scripts/        acceptance.sh (live check), install.sh (installer) and vale-hook.sh
                (prek hooks)
Containerfile   the container image, with .dockerignore as its build context
docs/           ARCHITECTURE.md (components and invariants), INTERFACES.md (the
                contracts for users, scripts and editors), PLAN.md (plan and status),
                findings.md (SDK notes), decisions/, rfc/, diagrams/ and references/
                (notes and source material)
.github/        Workflows, Dependabot config, CODEOWNERS, and the Vale styles directory
```

The dependencies go one way: `buu-config`, then `buu-lsp` and `buu-syntax`, then `buu-agent`, then `buu-tui` and
`buu-acp`, then `buu-cli`. `buu-term` has no workspace dependency, and only `buu-tui` uses it. Only `buu-agent` has `strands` and `strands-harness` in its
dependencies, and the compiler then rejects a Strands type in a front end. `buu-cli`
and `buu-acp` have `strands` as a dev-dependency, because their tests use the scripted
model. `crates/core/` is for crates with no Strands types, and `crates/extend/` is for
optional front ends.

| Crate        | Module            | Role                                                                                                              |
| ------------ | ----------------- | ----------------------------------------------------------------------------------------------------------------- |
| `buu-cli`    | `main.rs`         | Program entry. Builds the driver, then starts the chosen front end                                                |
| `buu-cli`    | `cli.rs`          | Command-line options and mode selection                                                                           |
| `buu-cli`    | `modes.rs`        | Print, JSON and RPC front ends                                                                                    |
| `buu-acp`    | `lib.rs`          | ACP front end for editors: JSON-RPC over stdin and stdout                                                         |
| `buu-tui`    | `lib.rs`          | The interactive terminal UI: state, keys, layout and the event loop                                               |
| `buu-tui`    | other files       | Drawing: `transcript`, `markdown`, `highlight`, `sidebar`, `theme`, `text` and `num`                              |
| `buu-tui`    | `commands.rs`     | Slash commands, prompt templates and their front matter                                                           |
| `buu-tui`    | `shell.rs`        | The terminal panel: layout, keys, the unread mark and the screen drawing                                          |
| `buu-tui`    | `termkey.rs`      | The bytes that a terminal sends for a key, and the `terminal_key` binding                                         |
| `buu-tui`    | `panel.rs`        | The panel of a `/btw` side question                                                                               |
| `buu-tui`    | `overlay.rs`      | A list in a box over the conversation. `picker.rs` fills it for `/models`                                         |
| `buu-tui`    | `banner.rs`       | The banner of a new session: the color picture (`banner.ans`), the letters and the text                           |
| `buu-tui`    | `complete.rs`     | The list of project paths, its ranking, and the popup that `@` opens                                              |
| `buu-tui`    | `agents.rs`       | The `/agent` list, and what the UI takes from a switched profile                                                  |
| `buu-tui`    | `settings.rs`     | The `/config` list, and the changes that it and `/config KEY VALUE` make                                          |
| `buu-agent`  | `driver.rs`       | `AgentDriver`: builds the harness agent, turns its stream into `UiEvent`s                                         |
| `buu-agent`  | `exit.rs`         | The exit codes that the front ends return                                                                         |
| `buu-agent`  | `service.rs`      | Runs the driver on its own task: prompt queue, cancel, the goal loop, and model and session changes               |
| `buu-agent`  | `export.rs`       | Turns a conversation into a Markdown file, and writes it to a new path                                            |
| `buu-agent`  | `web.rs`          | The guard of `web_fetch`: metadata hosts denied, one approval for each host                                       |
| `buu-agent`  | `chatgpt.rs`      | The `chatgpt/` models: the sign-in through `rig`, and the model for the subscription backend                      |
| `buu-agent`  | `dogwood.rs`      | Checks the tool calls against a Dogwood policy, and holds its history                                             |
| `buu-agent`  | `ponytail.rs`     | The ponytail levels, the block for the system prompt and the phrases that turn the mode off                       |
| `buu-agent`  | `aside.rs`        | Side questions of `/btw`: the copy of the conversation, the plugin that updates it and the request                |
| `buu-agent`  | `models.rs`       | Builds the model list of `/models` from a built-in table and a live lookup                                        |
| `buu-agent`  | `extension.rs`    | The `Extension` trait for compiled-in tools and plugins                                                           |
| `buu-agent`  | `protect.rs`      | The path-protection plugin                                                                                        |
| `buu-agent`  | `sandbox.rs`      | Wraps `shell` commands in bubblewrap                                                                              |
| `buu-agent`  | `cli_tools.rs`    | Command-line tool definitions and execution                                                                       |
| `buu-lsp`    | `client.rs`       | The client: handshake, file text, diagnostics, shutdown                                                           |
| `buu-lsp`    | `frame.rs`        | The `Content-Length` framing of the messages                                                                      |
| `buu-term`   | `lib.rs`          | `Terminal`: the shell in a pseudo-terminal, the reader and writer threads and the `vt100` screen                  |
| `buu-syntax` | `lib.rs`          | `Language`, from the file extension, and the bounded parse                                                        |
| `buu-syntax` | `outline.rs`      | The symbols of a text, with line ranges and depth                                                                 |
| `buu-syntax` | `errors.rs`       | The syntax errors of a text: error and missing nodes                                                              |
| `buu-agent`  | `lsp.rs`          | The extension: the hook after `write` and `edit`, and the `lsp_diagnostics` tool                                  |
| `buu-agent`  | `syntax.rs`       | The extension: the syntax check after `write` and `edit`, and the `outline`, `find_symbol` and `get_symbol` tools |
| `buu-config` | `config.rs`       | `config.toml`, agent profiles and the XDG paths                                                                   |
| `buu-config` | `instructions.rs` | `AGENTS.md` files from above, `AGENTS.local.md` files and the user's `AGENTS.md`                                  |
| `buu-config` | `settings.rs`     | The table of config keys, where each value comes from, and saving a key to the file                               |
| `buu-config` | `sessions.rs`     | Listing saved sessions and their forks                                                                            |

## Proposals and decisions

Open a request for comments (RFC) when a change needs design review. A change
to the stdio RPC protocol may need input from client authors about compatibility.
Record a settled choice that is costly to reverse in
an architecture decision record (ADR). A bug fix that restores documented
behavior can go straight to a pull request.

1. Copy the [RFC template](rfc/TEMPLATE.md) into `docs/rfc/`, or the
   [ADR template](decisions/TEMPLATE.md) into `docs/decisions/`. Each directory has
   its own sequence starting at `0001`. Use the next number in the filename
   (`NNNN-short-title.md`), the quoted `id` field, and the heading.
2. For an RFC, list its author and reviewers. Add the draft to the open
   [RFC index](rfc/INDEX.md). When ready for feedback, set the status to
   `in-review` and discuss the proposal in its pull request. Refresh the
   `updated` date and index row when the status changes.
3. When the maintainer accepts a proposal, record each lasting choice in an
   accepted ADR and link back to the RFC in its context. Set the RFC status to
   `approved`, list the quoted ADR IDs in `adr`, and move the index row to
   Closed with links to those ADRs. For `rejected` or `withdrawn`, put the
   reason in `outcome` and in the closed row. Fill in Decision when closing.
4. For a choice already made, go directly to an ADR and cite where the team
   agreed to it. Add a row to the [ADR index](decisions/INDEX.md) in number
   order. Preserve the rationale once committed. To replace an accepted ADR,
   write a new one and link the two using `supersedes` and `superseded_by`.
   Mark the old record `superseded`, or `deprecated` if it has no replacement.

Refresh the marked index tables in the same pull request. List open RFCs by
most recent update first and closed RFCs by oldest update first. For a tied
date, sort by ID in the same direction. Run `just lint-prose` and `just lint-md`.
During review, check the index against the document and follow the links
between approved RFCs and ADRs.

## Testing

`just test` runs unit tests and the integration tests in the `tests/` directory of each
crate. `tests/driver.rs` is in `buu-cli`, `tests/acp.rs` is in `buu-acp`, and the other
files are in `buu-agent`. They drive the
agent with `strands::testing::MockModel`, which plays back scripted turns. The tests
run offline and work without an API key.

- `tests/driver.rs`: tools, approvals, sessions, forks, compaction, RPC, and the
  print and JSON modes.
- `tests/acp.rs`: the ACP front end, driven over an in-memory pipe as an editor drives it.
- `tests/mcp_skills.rs`: a real stdio MCP server (`tests/fixtures/mcp_fake.py`, needs
  `python3`) and skills loaded from a directory.
- `tests/agents.rs`: helper agents, Monty programs and Cedar policies. A helper runs
  alongside its parent. The test model gives each its own script.
- `tests/instructions.rs`: parent `AGENTS.md` files in a nested crate. It holds one test,
  because the test changes the working directory of its process.
- `tests/sandbox.rs`: real bubblewrap. The tests skip themselves when `bwrap` does not work.
  With `BUU_REQUIRE_BWRAP` set, as in CI, they fail instead.
- `tests/cli_tools.rs`: command-line tools run as real programs.
- `tests/startup.rs`: a timing measurement, ignored by default. Run it with `just startup`.
- `scripts/bench_tui.py`: starts the release binary in a pseudo-terminal and reports
  the median and the p95 of the time to the first frame and of the time from a
  keystroke to its drawing. It doesn't send a prompt or call a model. Run it
  with `just bench-tui`, and add `--runs N` or `--json` after the recipe name.
  It needs `python3`. `docs/PLAN.md` holds the baseline.

`just acceptance` is the one live check. It builds a scratch repo with a failing test,
asks buu to fix it, then resumes the session. It needs `ANTHROPIC_API_KEY` (or AWS
credentials with `BUU_HARNESS_MODEL=bedrock/...`) and costs real API calls.

Test binaries embed the checkout's path (`CARGO_MANIFEST_DIR`). After you move the
repository, run `touch crates/*/tests/*.rs`. Otherwise the fixture tests fail.

## Git hooks

Install them with `just hooks-install`. prek runs these hooks:

- On commit, prek runs file checks (large files, case conflicts, shebangs, merge
  markers, TOML and YAML syntax, private keys, final newlines, line endings,
  trailing whitespace), `gitleaks`, `cargo fmt`, `cargo clippy`, `ast-grep`, `ruff`, `ty`, `rumdl`, `ryl`,
  `shellcheck`, `shfmt`, `hadolint`, `typos`, and Vale on the Markdown files you changed.
- On `commit-msg`, Vale checks the message (next section).
- On push, it runs `cargo deny check` and `cargo test`.

`just hooks-run` runs every hook on every tracked file. Skip the hooks once with
`git commit --no-verify` or `git push --no-verify`.

## Commit messages

Commits follow [Conventional Commits](https://www.conventionalcommits.org/).
`git-cliff` builds the changelog from them, and it drops a commit that does not
parse. The `commit-msg` hook rejects a message that:

- has no type, colon and space (`fix: ...`, `feat(tui): ...`), or has a type other
  than `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`,
  `chore` or `revert`
- has no blank line after the subject, a header over 100 characters, a capital
  letter at the start of the description, or a full stop at the end
- is not in the imperative mood (`added the sandbox` fails, `add the sandbox` passes)
- contains filler such as `This commit adds`, buzzwords such as `comprehensive tests`,
  unquantified claims such as `significantly faster`, or a trailing justification
- carries a `Co-Authored-By`, `Assisted-by`, `Claude-Session` or `Generated with`
  trailer. This project keeps attribution trailers out of its history.

`Signed-off-by` and `BREAKING CHANGE:` footers are fine. Merge, revert, `fixup!`
and `squash!` messages are skipped. Test a message without committing:

```bash
scripts/vale-hook.sh commit message.txt
```

`.claude/settings.json` turns off Claude Code's own attribution (the
`Co-Authored-By` trailer, the pull request line, and the `Claude-Session` link
that cloud and Remote Control sessions add), so the agent does not write trailers
that the hook would reject.

## Prose

Vale lints the Markdown files with the built-in `Vale` checks, the `Google` developer
documentation style, and `ai-tells`, a set of patterns common in AI-written prose.
It exits non-zero only for errors. Markdown layout is `rumdl`'s job.

The instruction files `AGENTS.md`, `CLAUDE.md` and `SKILL.md` (at any depth) also get
the `Prompts` style. It flags advice where a command belongs (`you should`,
`make sure to`), vague verbs, heavy emphasis, dates that go stale, Windows-style paths,
and files or sections that grow too long to read on every turn. For a skill it also
checks the name and the description in the front matter. Path, skill-name, front-matter
and third-person problems are errors and block a commit. The other rules are warnings,
so they show up but do not block.

- **Styles directory.** `.github/styles/`. `vale sync` fills it. Git ignores
  everything in it except the project vocabularies in
  `config/vocabularies/buu/` (project terms) and `config/vocabularies/commits/`
  (rejected trailers). Add a term that Vale flags wrongly to `buu/accept.txt`.
- **Pinned packages.** `.vale.ini` pins each package to a release URL and the
  SHA-256 digest of its archive, and `vale sync` refuses an archive that has
  changed. To update one, change its URL, run `vale sync --plain-progress` to print
  the new digest, and copy the digest into `.vale.ini`.
- **No global config.** The hooks and `just lint-prose` run Vale with `--no-global`.
  A styles directory in your home folder cannot change the result.
- **Missing styles.** A hook run installs any pinned package that has no directory in
  the styles directory. That happens on a fresh clone and after a pull that adds a
  package. It needs the network.
- **Commit rules live in their own file.** `.vale-commit.ini` holds the commit
  message rules. A section for commit messages in `.vale.ini` makes `vale .` lint
  every file in the tree, about ten times slower.
- **Ignored paths.** `target/`, `.agent/`, the styles directory, `tests/fixtures/`,
  `CHANGELOG.md`, `docs/references/` and the `contrib/` directory. Also
  `.kiro/steering/`, `.github/copilot-instructions.md`, and the local directories that
  `.gitignore` lists: `.claude/`, `.agents/`, `.codex/`, `.crush/`, `.venv/`, `worktrees/` and
  `.worktrees/`. Vale does not read `.gitignore`.
- **References.** `docs/references/` holds notes and copies of articles and
  papers. Vale and `typos` skip the directory. `rumdl` still checks the layout of the
  copies, and skips `harness.md`, `notes.md` and `strands-harness-plan.md`. Name a
  clipping in kebab-case, keep its title, source and author in the front matter, and
  tag its code blocks `text`.
  The code-block formatters then leave the code as the source has it.

## Secrets

`gitleaks` runs on commit and through `just lint-secrets`. `.gitleaks.toml` extends the
default rules, which cover Anthropic and Bedrock keys from gitleaks 8.30, so keep
gitleaks and the hook revision in `prek.toml` recent. It skips `target/`, `.agent/`,
the lint caches and `Cargo.lock`. Keep keys in the environment. A key file such as
`~/.config/buu/env` stays outside the repository.

## Dependencies

Dependabot (`.github/dependabot.yml`) proposes Cargo updates weekly. It proposes updates
to GitHub Actions and to the base images of the container monthly. Each update waits for
a cooldown of 3 to 14 days. Minor and patch
updates of ordinary crates arrive as one pull request. The `strands` and
`strands-harness` crates are pinned with `=` because a 0.x minor release can break
the API, so Dependabot proposes only their patch releases, together. Move them to a
new minor or major version by hand, after reading `docs/findings.md`.

Dependabot cannot update the Vale packages or the hook revisions in `prek.toml`.
Update those by hand. `rust-toolchain.toml` follows the floating `stable` channel, so
it has no pinned version to update. `cargo deny check` covers advisories and
licenses.

## Container image

The `Containerfile` builds a small runtime image: the `buu` binary, `bash`, `git` and
the CA certificates, running as user `1000:1000` in `/work`. `just build-container`
builds it with podman. The build has two stages on Amazon Linux 2023. The first
installs Rust with rustup, whose `RUST_VERSION` must be at least the `rust-version` in
`Cargo.toml`, and compiles with cache mounts. The second copies the binary onto the
same base image. The glibc versions then match. The image has three `RUN` steps.
`.dockerignore` limits the build context to `Cargo.toml`, `Cargo.lock` and `crates/`.

Both stages pin the base image by tag and digest, and Dependabot updates the two
together. Dependabot does not track `RUST_VERSION`. To bump a digest by hand, read the new
digest with `skopeo inspect --format '{{.Digest}}' docker://IMAGE:TAG`. API keys come from the
environment at run time. `buu --sandbox` does not work in the image, because
bubblewrap needs user namespaces.

## Installer

`scripts/install.sh` installs buu. It is POSIX `sh` because it is meant to run from
`curl`. It prints `::` status lines, a colored banner, and a "Get started" footer. Set
`NO_COLOR` to turn the colors off.

- **Source mode**, the default inside a checkout, runs `cargo install --locked` into a
  temporary root and reuses the checkout's `target/` directory. It first checks that
  Rust is at least the `rust-version` in `Cargo.toml`.
- **Release mode**, the default anywhere else, finds the latest release through the
  GitHub API. It downloads `buu-<linux|macos>-<amd64|arm64>` and `SHA256SUMS`, then
  installs only if the checksum matches. A release needs exactly those assets. No
  workflow produces them yet.

The binary goes to `INSTALL_DIR`, else `/usr/local/bin` when that is writable, else
`~/.local/bin`. The script never calls `sudo`. It copies the binary beside the target
and renames it, so replacing a running buu works. `BUU_REPO`, `BUU_API_URL` and
`BUU_DOWNLOAD_URL` point it at a fork or a mirror. To test release mode without a
release, serve a directory that copies GitHub's layout with `python3 -m http.server`
and set those variables to its address.

## Changelog and releases

`just changelog` writes `CHANGELOG.md` from the commit history. `feat` commits go
under Added, `fix` under Fixed, `perf` under Performance, `refactor` under Changed,
`docs` under Documentation and `revert` under Reverted. `test`, `chore`, `ci`,
`build` and `style` commits are left out. `just changelog-preview` shows what is not
released yet, and `just next-version` shows the version the commits imply.
`just build` and `just build-release` build with thin LTO and strip the binary. `just build-dev` makes a debug build.

### Publish a release

1. Set `version` in `Cargo.toml`, run `just changelog`, and commit both.
2. Tag the commit and push the tag: `git tag v0.1.0 && git push origin v0.1.0`.
3. `.github/workflows/release.yml` checks that the tag matches `Cargo.toml` and runs the
   tests. Then it builds `buu-linux-amd64`, `buu-linux-arm64` and `buu-macos-arm64`, and
   writes a `SHA256SUMS` file. It attests the build provenance of each binary. Last, it
   opens a draft release with notes from git-cliff.
4. Review the draft and publish it. `scripts/install.sh` reads only published releases.

A rerun of the workflow replaces the assets of the draft. It fails on a published
release. Verify a downloaded binary with
`gh attestation verify buu-linux-amd64 --repo thimslugga/buu`.

The Linux binaries build inside an Amazon Linux 2023 container. An amd64 runner and an
arm64 runner each build one natively. The binaries need glibc 2.34. That covers Amazon
Linux 2023, RHEL 9, and every newer Fedora, Debian, or Ubuntu release. The release fails if
a binary needs a newer glibc. The workflow reads the container image and its digest from
the runtime stage of the `Containerfile`, which Dependabot updates. The macOS binary
builds on an Apple silicon runner.

`Cross.toml` and `just cross <target>` stay for building with
[`cross`](https://github.com/cross-rs/cross) in Ubuntu 20.04 containers. Those binaries
need only glibc 2.31. The workflow has `cross` steps behind a `cross: true` flag in its
matrix, off for now.

## CI

`.github/workflows/ci.yml` runs on every pull request and on every push to `main`. A new
push to a pull request cancels the run it replaces. Its jobs cover `just check`:

| Job    | What it runs                                                                |
| ------ | --------------------------------------------------------------------------- |
| `lint` | `just fmt-check`, every non-Rust linter, and `just lint-prose`              |
| `test` | `cargo clippy -D warnings` and `cargo test --all-targets`, with `--locked`  |
| `msrv` | `cargo check` on the `rust-version` in `Cargo.toml`                         |
| `deny` | `cargo-deny`                                                                |

The other workflows:

- `container.yml` builds the image with podman and runs it. It starts only when the
  `Containerfile`, `.dockerignore`, `Cargo.toml` or `Cargo.lock` changes.
- `audit.yml` checks the advisory database every Monday.
- `release.yml` runs when a `v*` tag is pushed.

Each job has the condition `github.repository == 'thimslugga/buu'`. A fork skips every
job, and a pull request from a fork still runs them in this repository. Add the same
condition to a new job.

The workflows pin each action by commit, and Dependabot updates the pins. The `lint`
job installs its tools with mise, at the versions in `mise.toml`. `mise.lock` records a
download URL and a checksum for each tool, and CI refuses a download that differs.
After you change a version in `mise.toml`, run `mise lock` and commit both files.
Dependabot does not update these two files. Audit the workflows with
`actionlint` and `zizmor .github/workflows` after you edit one. `.github/zizmor.yml`
holds the zizmor settings.

## Code owners

`.github/CODEOWNERS` names `@thimslugga` as the owner of every path. The paths that
change what the project runs, trusts or releases have their own lines, so you can give
one to another owner later. The last pattern that matches a path decides its owner.
With one owner, leave "Require review from Code Owners" off, because GitHub does not
let an author approve their own pull request. Add a second owner or a team first.
