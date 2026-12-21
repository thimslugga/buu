#!/usr/bin/env just --justfile

# buu - project tasks
#
# Needs: cargo, cargo-deny, rumdl, ryl, shellcheck, shfmt, typos, prek, git-cliff,
# hadolint, oxfmt, oxlint, ls-lint, gitleaks (`just lint-secrets` only; the prek hook builds its own copy), vale
# (`just lint-prose`), and podman (`just build-container` and `just cross` only).

just := just_executable()
git := require('git')
git-cliff := require('git-cliff')
gh := require('gh')
cargo := require('cargo')
cargo-deny := require('cargo-deny')
jq := require('jq')
typos := require('typos')

set script-interpreter := ['bash', '-euo', "pipefail"]
set shell := ["bash", "-euo", "pipefail", "-c"]
set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

set default-list
set default-script
set positional-arguments
set dotenv-load := false
#set unstable

name                    := 'buu'
project_root            := justfile_directory()
cargo_target_dir        := env('CARGO_TARGET_DIR', 'target')
version                 := `git describe --tags --always`
ldflags                 := "-X main.version=" + version

bin := "target/debug/buu"

# List the recipes
[private]
default:
    @just --justfile "{{justfile()}}" --list --unsorted
    @echo ""
    @echo "Available variables:"
    @just --justfile "{{justfile()}}" --evaluate | sed 's/^/    /'
    @echo ""
    @echo "Override variables using 'just key=value ...' (also ALL_UPPERCASE ones)"

# Return system information
system-info:
    @echo "os: {{os()}}"
    @echo "family: {{os_family()}}"
    @echo "architecture: {{arch()}}"
    @echo "home directory: {{ home_directory() }}"

# Edit this project in Zed
edit:
    zed {{ project_root }}

# ---- Git hooks -------------------------------------------------------------

# Install the git hooks (prek): the pre-commit checks, the commit-message check, and
# the pre-push checks (cargo deny and the tests).
[group('hooks')]
hooks-install:
    prek install --prepare-hooks --hook-type pre-commit --hook-type commit-msg --hook-type pre-push

# Run every hook on every tracked file.
[group('hooks')]
hooks-run:
    prek run --all-files

# Rust

# Install and setup rust toolchain
install-rust:
    #!/usr/bin/env bash
    curl --proto '=https' --tlsv1.2 -sSf 'https://sh.rustup.rs' | sh -s -- -y
    echo "sourcing $HOME/.cargo/env..."
    source $HOME/.cargo/env

update:
    cargo +nightly -Z unstable-options update --breaking
    cargo update

rust-info:
    rustc --version
    cargo --version

rustup *args:
    rustup {{ args }}

rust-add-component *args:
    rustup component add {{ args }}

rust-update:
    just rustup update

rust-add-rustfmt:
    just rust-add-component rustfmt

rust-add-clippy:
    just rust-add-component clippy

rust-add-rust-src:
    just rust-add-component rust-src


# ---- build -----------------------------------------------------------------

# Debug build: target/debug/buu
[group('build')]
build-dev:
    cargo build

# Optimized build (thin LTO, stripped): target/release/buu. The same as `just build-release`.
[group('build')]
build: build-release

# Optimized build (thin LTO, stripped): target/release/buu
[group('build')]
build-release:
    cargo build --release

# Build a release binary for another Linux target in a container (needs cross and podman)
[group('build')]
cross target='x86_64-unknown-linux-gnu':
    CROSS_CONTAINER_ENGINE=podman cross build --release --locked --target {{target}}

# Build the container image with podman. The result is tagged `buu`
[group('build')]
build-container:
    podman build --tag buu --file Containerfile .

# Build the API docs
[group('build')]
build-docs:
    cargo doc --no-deps

# Install buu into ~/.cargo/bin
[group('build')]
install:
    cargo install --path crates/buu-cli --locked

# Run buu. Example: just run -p "list the files" --yolo
[group('build')]
run *args:
    cargo run --quiet -- "$@"

# ---- test ------------------------------------------------------------------

# Run all tests. They use a scripted model: no credentials or network needed.
[group('test')]
test:
    cargo test --all-targets

# Live acceptance check: fixes a seeded failing test (real API calls, needs a provider key).
[group('test')]
acceptance: build-dev
    scripts/acceptance.sh {{ bin }}

# Time building an agent and one scripted run (release build).
[group('test')]
startup:
    cargo test --release --test startup -- --ignored --nocapture

# Time the first frame and the first keystroke of the interactive UI (release build, no model call).
[group('test')]
bench-tui *args: build-release
    scripts/bench_tui.py "$@" target/release/buu

# ---- format ----------------------------------------------------------------

# Format everything: Rust, shell scripts, TOML, JSON, YAML, Markdown, etc.
[group('format')]
fmt: fmt-rust fmt-sh fmt-py fmt-json fmt-yaml fmt-md

# Check formatting without changing files
[group('format')]
fmt-check:
    cargo fmt --all -- --check
    shfmt -d scripts
    ruff format --check
    oxfmt --check
    rumdl fmt --check .

# Format Rust
[group('format')]
fmt-rust:
    cargo fmt --all

# Format shell scripts
[group('format')]
fmt-sh:
    shfmt -w scripts

# Format the Python scripts
[group('format')]
fmt-py:
    ruff format

# Format JSON
[group('format')]
fmt-json:
    oxfmt

# Format YAML
[group('format')]
fmt-yaml:
    ryl format .

# Format Markdown
[group('format')]
fmt-md:
    rumdl fmt .

# ---- lint ------------------------------------------------------------------

# Run every linter
[group('lint')]
lint: lint-rust lint-ast lint-md lint-sh lint-py lint-yaml lint-js lint-names lint-container lint-typos lint-deny lint-prose

# Lint Rust via Clippy with warnings as errors
[group('lint')]
lint-rust:
    cargo clippy --all-targets -- -D warnings

# Check the project rules of sgconfig.yml with ast-grep, and test the rules
[group('lint')]
lint-ast:
    ast-grep scan
    ast-grep test --skip-snapshot-tests

# Check advisories, licenses, bans and sources.
[group('lint')]
lint-deny:
    cargo deny check

# Lint shell scripts
[group('lint')]
lint-sh:
    shellcheck scripts/*.sh

# Lint and type-check the Python scripts with the rules of pyproject.toml
[group('lint')]
lint-py:
    uv sync --locked --quiet
    ruff check
    ty check

# Lint JavaScript and TypeScript. There are none yet, so this passes with no files.
[group('lint')]
lint-js:
    oxlint --no-error-on-unmatched-pattern

# Lint Containerfile
[group('lint')]
lint-container:
    hadolint Containerfile

# Lint YAML
[group('lint')]
lint-yaml:
    ryl check .

# Lint Markdown
[group('lint')]
lint-md:
    rumdl check .

# Install the Vale styles (Google, ai-tells) into .github/styles. Run once, and after editing .vale.ini.
[group('lint')]
vale-sync:
    vale --no-global sync

# Lint the prose with Vale (run `just vale-sync` once first). Example: just lint-prose --minAlertLevel=suggestion
[group('lint')]
lint-prose *args:
    vale --no-global "$@" .

# Check spelling in code and docs.
[group('lint')]
lint-typos:
    typos

# Check file and directory names
[group('lint')]
lint-names:
    ls-lint

# Scan the working tree for secrets (needs gitleaks on PATH).
[group('lint')]
lint-secrets:
    gitleaks dir . --redact --no-banner

# Scan the whole git history for secrets.
[group('lint')]
secrets-history:
    gitleaks git . --redact --no-banner

# ---- all-in-one ------------------------------------------------------------

# What CI runs: formatting, lints, tests.
[group('ci')]
check: fmt-check lint test

# ---- release ---------------------------------------------------------------

# Write CHANGELOG.md from the Conventional Commits (git-cliff, then tidy).
[group('release')]
changelog:
    git cliff --output CHANGELOG.md
    rumdl fmt --no-exclude CHANGELOG.md

# Show the changes that are not released yet.
[group('release')]
changelog-preview:
    git cliff --unreleased

# Show the next version the commits imply.
[group('release')]
next-version:
    git cliff --bumped-version

# ---- housekeeping ----------------------------------------------------------

# Clean all build artifacts
[group('housekeeping')]
clean:
    cargo clean

[group('housekeeping')]
clean-dist: clean
    rm -rf .cargo target
