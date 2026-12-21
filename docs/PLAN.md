# Plan: a Rust coding-agent harness on Strands (pi-style)

## Outcome

A Rust-based single binary (`buu`) that is similar to what
the pi coding agent does and is built on the Strands Rust crates:

- Interactive terminal chat in a project directory, with streaming output.
- A small core toolset (read, write, edit, bash) plus tools from MCP servers.
- Sessions you can resume, `AGENTS.md` context loading, skills, and
  user-written extensions.
- Non-interactive modes (print, JSON events, RPC) so other programs can drive it.
- Starts in milliseconds and uses little memory.

"Done" means that the binary from `cargo install` completes a real edit-and-test
task in a scratch repo against Bedrock and against Anthropic. It must also
resume the session afterwards and pass the acceptance checks in Phase 6.

## What notes.md says (sources checked)

Verified from the Strands blog post and the `harness-sdk` README:

- Two crates, v0.1.0 developer preview: `strands` (SDK: agent loop, tools,
  models, hooks, MCP, streaming, structured output, sessions) and
  `strands-harness` (assembled agent via `create_harness(HarnessAgentOptions)`,
  which returns a `strands::Agent`).
- Needs Rust 1.96+ and Tokio. Source: `harness-rs/` and `strands-rs/` in
  `strands-agents/harness-sdk`.
- Harness already includes: tuned system prompt, shell, file, web fetch and
  web search tools, programmatic tool calling (Monty sandbox), subagents,
  skills, to-do list, context management, prompt caching, sessions
  (`.agent/sessions`), long-term memory (`.agent/memory`), human/model/Cedar
  tool approval, OpenTelemetry, portable config, `mcp_servers` option.
- The SDK provides Bedrock, Mantle, Anthropic, OpenAI, and custom models with
  fallback and classifier routing. It also provides hooks, plugins and
  middleware, cancellation and interrupts, a `#[tool]` macro for custom tools,
  a `stream()` call that yields `AgentStreamEvent` (`ModelStreamUpdate`,
  `BeforeToolCall`, `AgentResult`), and pluggable sandbox and storage.
- Semver: 0.x minor releases may break the API. Pin exact versions.

Not yet verified (check in Phase 0, do not assume): the exact names of the
built-in file and edit tools, how to turn off built-in tools, how skills and
`AGENTS.md` are discovered, the session API for branching, and the hook points
available for extensions.

## What "like pi" means here

Pi's design is the target. It has a minimal core with a short system prompt and
few tools, and everything else is provided by extensions, skills, and prompt
templates. Features to match:

| Pi feature                                                   | Plan                                                                                              |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| Core tools (read, write, edit, bash)                         | Use harness built-ins if they match; otherwise write them with `#[tool]`                          |
| Interactive TUI with streaming, tool output, queued messages | `ratatui` + `crossterm` driven by `agent.stream()`                                                |
| Modes: interactive, print, JSON, RPC                         | One core, four front ends (Phase 4)                                                               |
| Sessions, resume, branch/tree                                | Harness sessions first; branching is a stretch goal                                               |
| `AGENTS.md` loading from cwd and parents                     | Load into instructions at start-up                                                                |
| Skills, prompt templates                                     | Harness skills support; add `/name` prompt templates                                              |
| Extensions (custom tools, commands, UI hooks)                | Compiled-in Rust plugins via SDK hooks, plus MCP and skills for runtime extension (see Decisions) |
| Model switching mid-session                                  | Model strings like `bedrock/...`, `anthropic/...`; `/model` command                               |
| Auth and provider config                                     | Env vars and a TOML config file; no secrets in files                                              |

Deliberately out of scope for v1: sub-agent swarms (the harness's single `subagent` tool is on), plan mode, permission
pop-ups beyond a simple approve/deny, IDE integration, a web UI.

After v1, `buu acp` serves the [Agent Client Protocol for editors](PROJECT_IDEAS.md#acp-support).

## Decisions to make early

Status: decisions 1-4 approved by the user (recommendations adopted).
Decision 1 is still confirmed by the Phase 0 spike. Decision 5: name is `buu`.

1. **Harness or bare SDK?** Recommendation: start on `strands-harness`
   (`create_harness`) and override defaults, since it gives sessions, context
   management and caching for free. Drop to the `strands` SDK only if the
   harness system prompt or tool set cannot be made small enough to feel like
   pi. Phase 0 decides this with a spike.
2. **Extensions in a compiled language.** Pi loads TypeScript at runtime; Rust
   cannot. Options: (a) compiled-in plugins, (b) MCP servers over stdio,
   (c) skills and prompt templates, (d) Monty-run Python via programmatic tool
   calling. Recommendation: deliver (b) and (c) in v1, since they build on existing
   machinery, and design a small `Extension` trait for (a) in Phase 5.
3. **TUI library.** Recommendation: `ratatui`. Keep the UI behind a trait so
   print and RPC modes share the same agent driver.
4. **Config location.** Follow XDG: config in `~/.config/<name>/`, state in
   `~/.local/state/<name>/`. Project-local state stays in `.agent/` because the
   harness already uses it.
5. **Name and license.** The name is `buu`. The license is Apache-2.0, to match upstream.

## Phases

### Phase 0: spike and verify (1 day)

- `cargo new`, pin `strands` and `strands-harness` to the exact 0.1.x versions.
- Run the notes.md example against Bedrock and Anthropic.
- Read `harness-rs` source and the Rust API reference; fill in every
  "not yet verified" item listed earlier. Record answers in `docs/findings.md`.
- Clone `strands-agents/harness-sdk` to a scratch directory to read the
  `harness-rs/` examples. Treat the clone as untrusted and do not build inside it
  with credentials set.
- Exit: the spike prints a streamed reply and a tool call, and decision 1 is made.

### Phase 1: core agent driver (2-3 days)

- `AgentDriver` wraps the agent, turns `AgentStreamEvent` into the project's own
  `UiEvent` enum, supports cancel (Ctrl-C) and message queueing.
- Tools: read, write, edit (exact-string replace, fails on ambiguous match),
  bash (timeout, output cap, working directory). Reuse built-ins where they fit.
- System prompt: short and pi-like, and it loads `AGENTS.md` from the working directory upward.
- Exit: scripted test drives the agent to create and edit a file in a temp dir.

### Phase 2: print and JSON modes (1-2 days)

- `sh -p "prompt"` prints the final answer, and `--json` emits one event per line.
- Stable exit codes and stderr/stdout split (see the `cli-guidelines` skill).
- These modes become the test harness for everything after.

### Phase 3: interactive TUI (3-5 days)

- Scrollback with streamed markdown, collapsible tool calls, input editor with
  history, status line (model, tokens, cache hit rate).
- Slash commands: `/model`, `/resume`, `/new`, `/compact`, `/quit`.
- Exit: manual run of a 20-minute coding task without a crash or UI glitch.

### Phase 4: sessions and RPC (2-3 days)

- Resume by id, continue the last session, and list sessions.
- RPC mode: JSON over stdio so editors and scripts can drive the agent.

### Phase 5: extensibility (3-4 days)

- Config-driven MCP servers (`mcp_servers`), skill directories, prompt
  templates in `~/.config/<name>/prompts/`.
- `Extension` trait for compiled-in plugins: add tools, slash commands, hooks
  on tool calls (use for an approval policy and a "protect these paths" rule).

### Phase 6: hardening and release (2-3 days)

- Approval policy: read is allowed by default. Write and bash ask first outside
  the project directory. A `--yolo` flag turns approvals off.
- Tests: unit tests for edit tool and config; integration tests with a fake
  model provider (the SDK takes custom models) so CI works without credentials.
- CI: `cargo fmt`, `clippy -D warnings`, `cargo test`, `cargo deny`.
- Measure cold start and peak memory, and compare them with the blog's 50 ms and 48 MB.
- Acceptance checks:
  1. Fix a seeded failing test in a scratch repo, end to end, on both providers.
  2. Stop the process mid-run. `--continue` restores the session.
  3. Print mode in a shell pipeline returns correct exit codes.
  4. A tool from a stdio MCP server is callable.
  5. Cold start under 100 ms excluding network.

## Risks

| Risk                                                     | Mitigation                                                         |
| -------------------------------------------------------- | ------------------------------------------------------------------ |
| 0.x API churn                                            | Pin exact versions; isolate Strands types behind the `AgentDriver` |
| Harness defaults too heavy for a pi-style minimal prompt | Phase 0 spike; fall back to bare SDK                               |
| Rust 1.96+ not packaged on Fedora                        | Use `rustup` in a toolbox container                                |
| Runtime extensions impossible in Rust                    | MCP + skills in v1; trait-based plugins later                      |
| Credentials leak into logs or session files              | Redact in the event logger; never write keys to config             |
| Agent runs destructive shell commands                    | Approval policy in Phase 6                                         |

## Next step

Phases 0 through 6 are built. The check that is still open:

- Run a real coding task in the interactive UI on a real terminal, with a live model.
  The sidebar numbers (context, speed, cache hits) have unit tests only.

After that, the [project ideas](PROJECT_IDEAS.md) that remain wait for a need: request
identifiers in RPC, and the later ACP milestones. The first ACP milestone is built and
tested with a scripted model. No editor has driven it yet.

## Status

Built in this repository (it was developed in a `buu/` subfolder and moved up). Verification level is stated per item.

| Phase           | State | Evidence                                                                                                                  |
| --------------- | ----- | ------------------------------------------------------------------------------------------------------------------------- |
| 0 Spike         | Done  | `docs/findings.md`; live Anthropic run succeeded                                                                          |
| 1 Driver        | Done  | scripted-model tests; live run (before Phase 2-5 changes)                                                                 |
| 2 Print, JSON   | Done  | tests for output split, JSON lines, exit codes; CLI error paths run by hand                                               |
| 3 TUI           | Done  | unit and render tests of the UI state and each drawing module; started, handled commands and quit cleanly in a real pty   |
| 4 Sessions, RPC | Done  | resume test (history restored), fork test, RPC round-trip test                                                            |
| 5 Extensibility | Done  | MCP tool called through a real stdio server; skills are offered to the model; `Extension` trait; prompt templates; config |
| 6 Hardening     | Done  | approvals (allow, deny, ask) and path protection tested; fmt and clippy clean; `cargo deny check` passes; CI file written |

Measured (release build): `--version` 3 ms and 16 MiB; agent build plus first
scripted run median 5.8 ms (max 11.4 ms), peak 17 MiB, so the under-100 ms
start criterion holds, excluding network and MCP start-up.

Interactive UI baseline (`just bench-tui`, release build, 20 runs for each case, 120x40
pseudo-terminal, `AMD Ryzen 5 4600G`), measured with the sidebar, the themes and the
syntax highlighter built in:

| Timing                               | Median | p95    |
| ------------------------------------ | ------ | ------ |
| Process start to the first frame     | 5.6 ms | 6.1 ms |
| Typed text shows in the input box    | 0.4 ms | 0.5 ms |

A fresh directory and a reused one give the same times. buu reads and writes nothing in
the working directory until the first prompt. `just startup` on the same machine: first
run 10.1 ms, median 6.6 ms, peak 16 MiB. No regression threshold is set yet. Measure on
the same machine before and after a change.

Live checks (Anthropic, `claude-opus-5-5`, debug build):

- `scripts/acceptance.sh` passed: fixed a seeded failing test end to end
  (shell, edit, shell), listed and continued the saved session (it identified the
  fixed function), and JSON mode ended with a `done` event.
- Interactive UI in a real pty, with approvals on: a `write` was blocked until
  `y` was pressed (file created), and `n` denied it (file not created). Ctrl-D
  quit cleanly.
- `/compact` live over RPC: the model was given a code word and 4 messages were
  compacted into a summary. The next answer still returned the code word.
- Layout dump of the rendered screen at 80x24 and 50x16 found a real defect:
  the approval box was one row tall, hiding which tool was being approved. Fixed
  (box sized to the prompt, read from the top) with a regression test.

Session parentage: `/fork` records the parent; `/sessions` and
`--list-sessions --tree` show forks nested under it.

Bedrock: the user tested it and reported that it worked. The live checks listed
here were run on Anthropic.

ChatGPT subscription: the user tested `buu login chatgpt` and a prompt on 2026-12-20
and reported that it worked (ADR-0002). The tests of `chatgpt.rs` use a local server only.

Shell sandbox: `--sandbox` runs `shell` in bubblewrap (read-only filesystem
except the project, private /tmp, protected paths hidden). Verified with real
bwrap through the agent (writes outside the project fail; secrets are not
readable; `cd ..` does not grant write access) and live with the model: an allowed
write worked, `cat .env` was refused by `protect`, and a write to /var/tmp
failed read-only. The live run found that `protect` and the sandbox, as two
hooks, ran in an unexpected order and blocked every command; they are now one
hook with a fixed order, with a regression test. The network is not isolated.

Each command-line tool definition in `~/.config/buu/tools/*.toml` (or `--tools DIR`)
describes an external program that gets the input as JSON on stdin. Tested through the agent
with real executables (success and failure paths) and live with the model, which
discovered and called a `word_count` tool.

Sandbox network: `sandbox_offline = true` unshares the network namespace (tested
with real bwrap: only loopback is visible). Default is open.

Not built, by limit: loading compiled Rust code at run time (no stable ABI).

## Decisions recorded at hand-off

- The accepted extension options include command-line tools, MCP servers, skills,
  prompt templates, and the compiled-in `Extension` trait. No dylib or WASM
  plugin loader.
- The user reported the Bedrock run as working. The user still has to check the
  UI on a real terminal (`cargo run --release`). The work counts as complete once
  that is reported back.
