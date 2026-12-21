---
id: "0010"
title: "show the model the diagnostics of language servers"
status: approved
date: "2026-12-12"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as LSP diagnostics in the results of write and edit."
tags: ["tools", "lsp"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0010: show the model the diagnostics of language servers

## Summary

buu starts the language servers that the user lists in the configuration file. The model changes a file with `write` or `edit`. buu then asks the matching server for its diagnostics and adds them to the tool result. The model sees a type error or a lint
finding in the same step, and it does not have to run a check command first.

The change adds a new crate, `crates/core/buu-lsp`, with a small client for the
Language Server Protocol (LSP). It does not add a dependency from outside the workspace.

## Context and problem statement

Today the model learns about an error in a new file only after it runs a command. Examples are `cargo check`, `ruff check` and `shellcheck`. That costs a model call
and an approval for each command, and the model often skips it.

Many tools already speak LSP: `bash-language-server`, `rumdl`, `ryl`,
`typescript-language-server`, `ruff` and `rust-analyzer`. A language server reports
the problems of a file a short time after the file changes.

## Goals and non-goals

Goals:

- After a `write` or an `edit`, the tool result has the errors and the warnings of
  that file.
- A tool gives the model the diagnostics of a file later, for a slow server.
- The user sets up a server with a few lines in the configuration file.
- A server that is slow, absent or broken does not block the agent.
- The feature works in each mode, because it is in the driver.

Non-goals:

- Navigation: definitions, references, hover and symbols.
- Changes through a server: rename, format and code actions.
- Servers that a project file configures. Only the user configuration can name a
  program to start.
- An installer for language servers.
- More than one workspace root.

## Proposed solution

### Behavior

Configuration:

```toml
[lsp.ruff]
command = "ruff"
args = ["server"]
language = "python"
extensions = ["py", "pyi"]

[lsp.bash]
command = "bash-language-server"
args = ["start"]
language = "shellscript"
extensions = ["sh", "bash"]
```

buu does not start a server by default. `contrib/lsp/` gets an example table for each
of the six servers in the context section.

1. A server starts at the first `write` or `edit` of a file with one of its
   extensions. The root is the working directory.

2. After a successful `write` or `edit`, buu sends the new text to the server and
   waits up to two seconds for the diagnostics of that file.

3. buu adds the diagnostics to the tool result:

   ```text
   Diagnostics (ruff):
   src/app.py:12:5 error F821 Undefined name `foo`
   src/app.py:30:1 warning E501 Line too long (104 > 100)
   ```

4. Errors come first, then warnings. Hints and information are left out. The list has
   at most 20 lines, with a line that counts the rest.

5. For a file without errors or warnings, buu leaves the tool result as it is.

6. If the wait ends first, buu adds one line:
   `Diagnostics (rust-analyzer): not ready. Call lsp_diagnostics later.`

7. A new tool, `lsp_diagnostics`, takes an optional `path`. It returns the latest
   diagnostics of the file, or of each open file. It runs without an approval, as `read` does.

8. The sidebar lists the servers that run, under the MCP servers.

9. If a server does not start or exits, buu shows one notice and does not start it
   again in the session. The `write` or `edit` still succeeds.

10. At the end of buu, each server gets `shutdown` and `exit`. buu ends a server that
    does not exit in two seconds.

Safety rules:

- A language server is a program with the rights of the user, and some servers run
  code of the project. For that reason only the user configuration and an agent
  profile can list one.
- With `sandbox = true`, buu starts each server inside bubblewrap, with the wrapper
  that `shell` uses.
- For a path that `protect` covers, buu does not send the file to a server.

### Design

`crates/core/buu-lsp` has the client. It has no Strands type, and it depends on
`tokio`, `serde` and `serde_json`.

```rust
pub struct ServerConfig {
    pub command: String,
    pub args: Vec<String>,
    pub language: String,
    pub extensions: Vec<String>,
}

pub struct Diagnostic {
    pub line: u32,
    pub column: u32,
    pub severity: Severity,
    pub code: Option<String>,
    pub message: String,
}

impl Client {
    /// Connects over any pair of streams. `spawn` uses the pipes of a child process.
    pub async fn connect<R, W>(reader: R, writer: W, root: &Path) -> Result<Self, String>;
    pub async fn spawn(
        config: &ServerConfig,
        wrap: Option<&dyn Fn(&str) -> String>,
        root: &Path,
    ) -> Result<Self, String>;
    /// Sends the text and waits for the diagnostics of the file, up to `wait`.
    pub async fn update(&self, path: &Path, text: &str, wait: Duration) -> Option<Vec<Diagnostic>>;
    pub fn latest(&self, path: Option<&Path>) -> Vec<(PathBuf, Vec<Diagnostic>)>;
    pub async fn shutdown(self);
}
```

- The client writes its own JSON-RPC messages with the `Content-Length` header. It
  sends `initialize`, `initialized`, `textDocument/didOpen`, `textDocument/didChange`
  with the full text, `textDocument/didSave`, `shutdown` and `exit`.
- It reads `textDocument/publishDiagnostics` and stores the latest list for each file.
- It answers each request of the server with an empty result. A server that requests its configuration then does not wait.
- `Config` in `buu-config` gets `lsp: BTreeMap<String, LspServer>`, and it rejects an
  unknown key in a server table. `LspServer` is the one type for the server table, and
  `buu-lsp` takes it from `buu-config`, so the crate has no `ServerConfig` of its own.
  `LspServer::handles` picks the server for a path. `Client::connect` takes the language
  id as a fourth argument, and `Client::shutdown` takes `&self`. `Client::is_closed`
  tells that a server exited.
- `Extension` gets `on_events` and `shutdown`. The driver gives each extension a sink for
  `UiEvent`s, and it calls `shutdown` at the end. The new `UiEvent::Lsp { servers }`
  feeds the sidebar. The plugin has the hook, and its `get_tools` gives the tool.
- The hook is an async `AfterToolCallEvent` hook. It adds a text block to the result
  with `result_mut`, and it does not read the diff that the activity hook makes.
- A server that exits during a call gives the notice and no `not ready` line.
- `crates/buu-agent/src/lsp.rs` has an `Extension`. Its plugin adds an
  `AfterToolCallEvent` hook that changes the result of `write` and `edit`, and its tool
  is `lsp_diagnostics`. `lsp_diagnostics` joins `NO_APPROVAL_TOOLS`.
- The dependency order becomes `buu-config`, then `buu-lsp`, then `buu-agent`.

### Tasks for the worker

1. Read the LSP specification for the messages in the design. Read the documentation
   of each of the six servers for its command line and its language id. Find out how
   an `AfterToolCallEvent` hook changes a result, and that the hook also covers helper
   agents. Correct this RFC where a detail differs, before any code.
2. Create `crates/core/buu-lsp` with the framing, the client and its tests. Add it to
   the workspace and to the dependency rule in `AGENTS.md`.
3. Add the `lsp` tables to `Config`, with tests.
4. Write `crates/buu-agent/src/lsp.rs`, and connect it in `crates/buu-cli/src/main.rs`.
5. Add the sidebar section and the notice in `buu-tui`.
6. Add the six example files to `contrib/lsp/`.
7. Add an "LSP" section to `README.md`. Update the layout and the tables in `docs/DEVELOPMENT.md`. If the new path needs a line in `CODEOWNERS`, add it.
8. Run `just check`.

These rules from `AGENTS.md` apply:

- A crate in `crates/core/` has no Strands type.
- Start each integration test file with `#![cfg(test)]`.
- Do not start a real language server in a test.
- Hooks from separate plugins run in no dependable order, and this hook must not depend on the hook that makes the diff.

### Acceptance checks

Tests in `buu-lsp`, with `tokio::io::duplex` and a server that the test plays:

- The reader handles a message that arrives in two parts, and two messages that
  arrive in one read.
- `connect` sends `initialize` and then `initialized`.
- `update` returns the diagnostics that the server publishes for the file.
- `update` returns `None` after the wait, and `latest` has the list after the server
  publishes it.
- A request of the server gets an answer with its id.
- `shutdown` sends `shutdown` and then `exit`.

Tests of the formatting and the configuration:

- 30 diagnostics give 20 lines, errors first, and a line that counts 10 more.
- A hint is left out.
- `[lsp.ruff]` parses, and a table with an unknown key is rejected.
- A file `a.py` matches a server with the extension `py`, and `a.pyc` does not.

Tests in `buu-agent`, with a scripted model and a client on a duplex stream:

- The result of an `edit` has the `Diagnostics` block.
- The result of an `edit` of a clean file is the same as today.
- A server that exits leads to one notice, and the `edit` succeeds.
- `lsp_diagnostics` returns the stored list and does not send an approval request.
- A `write` to a path that `protect` covers does not send text to the server.

## Impact and migration

For a user with no `[lsp.*]` table, buu works as before and does not start an extra program. To
turn the feature off, remove the tables. To roll back, revert the commit.

## Drawbacks

- A server uses memory and processor time for the whole session.
  `rust-analyzer` on a large project is an example.
- A server can run code of the project. The user chooses the servers, and the sandbox
  option limits them.
- The wait adds up to two seconds to an `edit` for a slow server.
- The client is hand-written, and a server with an unusual start-up can fail with it.
- The columns of LSP count UTF-16 units. buu prints them as they come, and a line
  with wide characters can show a column that is off.
- The new crate and the new configuration tables are more to maintain.

## Alternatives considered

- Run a check command after each edit, with a table from extension to command. It does not need a protocol, and each run starts a new process and reads the whole project.
- The `lsp-types` crate and an LSP client crate. They cover the whole protocol, and
  they are large for seven messages.
- A tool only, with no automatic block after an edit. It is simpler, and the model
  then has to remember to call it.
- Navigation tools in the same change. They help on a large code base, and they
  double the size of the client and of the tests.

## Supporting materials

- `AfterToolCallEvent` in `strands-0.1.0/src/hooks/events.rs` has `result_mut` and
  `set_result`.
- `crates/buu-agent/src/driver.rs` already adds an `AfterToolCallEvent` hook, for the
  diff of an edit.
- `ShellSandbox::wrap` in `crates/buu-agent/src/sandbox.rs` turns a command into a
  bubblewrap command.

## Open questions

1. Is the wait of two seconds right, and does it need a key?
2. Does a `read` also open the file in the server, so that the first edit is faster?
3. Do the navigation tools follow in a later RFC?
4. Does print mode wait for a slow server at the end, or exit at once as proposed?

## Decision

The proposal is approved and built in commit `9f3af55`. Each goal has code and a test in the tree. A review on 2026-12-20 read the code and the tests, and `just test` passes.

- Follow-up: make the fake-server tests report a missing `python3` instead of passing silently.
- Follow-up: make the `lsp_diagnostics` test assert the stored list and that no approval request was sent. Add tests for the `not ready` line, the sandbox wrapper, the forced stop after 2 seconds and the sidebar section.

## References

- `crates/buu-agent/src/extension.rs`: the `Extension` trait.
- `crates/buu-agent/src/cli_tools.rs`: an extension that adds tools from the
  configuration.
- `crates/buu-agent/src/sandbox.rs`: `ShellSandbox::wrap`.
- [RFC-0003](0003-config-command.md): done. Add `lsp` as a view-only row of `KEYS` in `crates/core/buu-config/src/settings.rs`.
