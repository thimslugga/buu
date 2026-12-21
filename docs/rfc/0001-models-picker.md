---
id: "0001"
title: "list the models and select one with /models"
status: approved
date: "2026-12-12"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as /models and the model picker."
tags: ["tui", "models"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0001: list the models and select one with /models

## Summary

Add a `/models` command to the interactive UI. It opens a list of models, grouped by
provider, and Enter switches the session to the selected model. buu asks Anthropic and
OpenAI for their current models, and it falls back to a list compiled into buu.

The change adds a module to `buu-agent` and the first overlay to `buu-tui`. It also makes
`reqwest` a direct dependency of `buu-agent`. The lock file already has `reqwest` through
`strands`.

## Context and problem statement

Today `/model <provider/name>` switches the model, and the user must know the exact
string. `/model` with no argument prints `usage: /model <provider/name>`. If the user mistypes the string, as in `/model anthropic/claude-opus-55`, the switch
fails with a `model switch failed` notice. buu doesn't show which models exist or which
providers have credentials.

The Strands crates resolve these provider names: `anthropic`, `openai`, `bedrock` and
`bedrock-mantle`. The `strands` crate embeds a model data file, `model-info.json`, but
its lookup is private to the crate. buu needs its own source for the list.

## Goals and non-goals

Goals:

- `/models` shows the models of the four providers in one list.
- The user selects a model with the arrow keys and Enter, and types no model string.
- The list shows which providers have no credentials, and what to set.
- The list opens with no network.

Non-goals:

- A live lookup for Bedrock. It needs signed AWS requests and one more AWS crate.
- Saving the choice. The switch lasts for the session, as `/model` does today.
- The RPC and ACP front ends, and a `--list-models` option.
- A configuration key for extra models.

## Proposed solution

### Behavior

`/models` opens the picker over the conversation. `/model` with no argument does the
same. `/model <provider/name>` works as before.

```text
┌ models ──────────────────────────────────────────────┐
│ > opus                                               │
│                                                      │
│ anthropic · live                                     │
│ ● anthropic/claude-opus-5-5         Claude Opus 5.5  │
│   anthropic/claude-opus-5           Claude Opus 5    │
│ openai · set OPENAI_API_KEY                          │
│   openai/gpt-5.4                                     │
│ bedrock · built-in                                   │
│   bedrock/global.anthropic.claude-opus-5-5           │
│                                                      │
│ ↑↓ move · enter select · esc close                   │
└──────────────────────────────────────────────────────┘
```

1. The picker opens at once with the built-in list. It does not wait for the network.
2. In the background, buu asks Anthropic and OpenAI for their models. When an answer
   arrives, it replaces the built-in entries of that provider. The cursor stays on the
   same model.
3. Providers show in a fixed order: `anthropic`, `openai`, `bedrock`, `bedrock-mantle`.
   Each provider has a header row with the source, `live` or `built-in`. After a
   failed lookup the header gives the reason, such as `built-in (timeout)`.
4. A provider with no credentials shows what to set in its header, such as
   `set OPENAI_API_KEY`. Its entries are dim, and the cursor skips them.
5. The current model has a mark, and the cursor starts on it.
6. Enter closes the picker and switches the model through `Command::SwitchModel`, the
   path that `/model` uses. During a run, the switch waits until the run ends, because
   commands run in order.
7. An approval request takes the keys first. The picker covers the conversation only, and
   the approval prompt in the input box remains in view.

| Key                    | What it does                                                 |
| ---------------------- | ------------------------------------------------------------ |
| Up, Down               | Move the cursor over the entries that can be selected        |
| PageUp, PageDown       | Move one page                                                |
| A printable character  | Add to the filter. It matches the id and the label, any case |
| Backspace              | Delete the last character of the filter                      |
| Enter                  | Select the entry and close                                   |
| Esc, Ctrl-C            | Close with no change. A run in progress goes on              |

A provider has credentials by these rules:

| Provider                    | Has credentials when                                       | Live lookup          |
| --------------------------- | ---------------------------------------------------------- | -------------------- |
| `anthropic`                 | `ANTHROPIC_API_KEY` is set                                 | `GET /v1/models`     |
| `openai`                    | `OPENAI_API_KEY` is set                                    | `GET /models`        |
| `bedrock`, `bedrock-mantle` | An AWS variable is set, or an AWS file exists in `~/.aws/` | None, built-in list  |

The AWS variables are `AWS_ACCESS_KEY_ID`, `AWS_PROFILE`, `AWS_BEARER_TOKEN_BEDROCK`,
`AWS_WEB_IDENTITY_TOKEN_FILE`, `AWS_CONTAINER_CREDENTIALS_RELATIVE_URI` and
`AWS_CONTAINER_CREDENTIALS_FULL_URI`. The AWS files are `~/.aws/credentials` and
`~/.aws/config`.

### Design

A new module, `crates/buu-agent/src/models.rs`, builds the list. It uses no Strands
type, and the UI can call it directly.

```rust
pub struct ModelEntry {
    /// The `provider/name` string that `Command::SwitchModel` takes.
    pub id: String,
    /// The provider's display name, when it gives one.
    pub label: Option<String>,
}

pub enum Source {
    BuiltIn,
    Live,
    /// The lookup failed. The text is a short reason for the header.
    LiveFailed(String),
}

pub struct ProviderModels {
    pub provider: &'static str,
    /// What to set when the provider has no credentials.
    pub missing: Option<String>,
    pub source: Source,
    pub models: Vec<ModelEntry>,
}

/// The environment variables and the home directory, passed in for tests.
pub struct Env {/* ... */}

pub fn builtin(env: &Env) -> Vec<ProviderModels>;
pub async fn list(env: &Env) -> Vec<ProviderModels>;
```

`Env` exists for the tests. `std::env::set_var` is unsafe in edition 2024, and the
workspace lints forbid `unsafe`. A test passes an `Env` in place of a process variable.

The lookup does not go through the service task. That task waits on `driver.run` during
a run, and `/models` must open while the agent works. The UI starts `models::list` on
its own task and takes the result from a channel in its event loop.

Rules for the live lookup:

- Anthropic: `GET {base}/v1/models?limit=1000` with the headers `x-api-key` and
  `anthropic-version: 2026-10-21`, the version that `strands` 0.1.0 sends. The base is `ANTHROPIC_BASE_URL`, or
  `https://api.anthropic.com`. The label is `display_name`. Keep the order of the reply.
- OpenAI: `GET {base}/models` with `Authorization: Bearer`. The base is
  `OPENAI_BASE_URL`, or `https://api.openai.com/v1`. Keep an id that starts with `gpt-`,
  or with `o` and a digit. Drop an id that contains `embedding`, `audio`, `realtime`,
  `tts`, `transcribe`, `image`, `search` or `instruct`. Sort by `created`, newest first.
- Each request has a 5 second limit, and the two requests run in parallel. Read one
  page only, and at most 4 MiB of it.
- Do not follow a redirect. A redirect to another host must not get the key.
- Treat the reply as untrusted text. Drop control characters from ids and labels, drop an
  id longer than 128 characters, and keep at most 200 entries for each provider.
- On any failure, keep the built-in entries and set `Source::LiveFailed` with a short
  reason, such as `timeout`, `no network`, `HTTP 401`, `bad reply` or `empty reply`.
  The reason never has the key or the body of the reply.

The built-in list is a constant table in `models.rs`. Take the ids from
`model-info.json` in the `strands` 0.1.0 crate and from `DEFAULT_ANTHROPIC_MODEL` in
`crates/buu-cli/src/main.rs`. List the current generation only, at most six for each
provider. The open questions propose a first list.

In `buu-tui`:

- `commands.rs` gets `Action::Models` for `/models` and for `/model` with no argument.
- A new `overlay.rs` has a list overlay. It takes header rows and entry rows, and it
  has the cursor, the filter, the scroll, and the drawing. It does not know about models.
  [RFC-0003](0003-config-command.md) uses it for `/config`.
- A new `picker.rs` turns the catalog into overlay rows.
- `App` gets `catalog: Vec<ProviderModels>` and `picker: Option<Overlay>`. The catalog
  starts as `models::builtin` and keeps the last live answer between opens.
- `KeyOutcome` gets `SwitchModel(String)`. `on_key` sends keys to the picker after the
  approval branch, and `run` turns the outcome into `Command::SwitchModel`.
- `draw` draws the picker last, in a centered box that fits inside the conversation area. A list
  taller than the box scrolls with the cursor.

### Tasks for the worker

1. Read the list-models reference of Anthropic and of OpenAI. Read how
   `strands-harness-0.1.0/src/models.rs` uses `ANTHROPIC_BASE_URL` and `OPENAI_BASE_URL`.
   Correct the rules in this RFC where a detail differs, before any code.
2. Add `reqwest` to `[workspace.dependencies]` with `default-features = false` and the
   feature `rustls`, then to `crates/buu-agent/Cargo.toml`. Confirm that
   `git diff Cargo.lock` shows only the new edge under `buu-agent`. Run `just lint-deny`.
3. Write `crates/buu-agent/src/models.rs` with `Env`, the built-in table, the
   credential rules, the parsing and `list`. Export it from `lib.rs`.
4. Add `Action::Models` and the help line in `crates/buu-tui/src/commands.rs`.
5. Write `crates/buu-tui/src/overlay.rs` and `picker.rs`, and connect them in `lib.rs` as
   the design says.
   Convert numbers with `buu_tui::num`, and take colors from the theme.
6. Update the "Interactive keys and commands" section of `README.md` and the module
   table in `docs/DEVELOPMENT.md`.
7. Run `just check`.

These rules from `AGENTS.md` apply:

- No test calls a real provider.
- `strands` is not a dependency of `buu-tui`.
- Clippy denies `unwrap` outside tests, and the UI converts numbers with `buu_tui::num`.
- Keep keys out of files and logs.

### Acceptance checks

Tests in `models.rs`, all offline:

- A saved Anthropic reply and a saved OpenAI reply parse into the expected entries. The
  OpenAI filter drops `text-embedding-3-small` and keeps `gpt-5.4`.
- An id with an escape character loses it, and a reply with 300 entries keeps 200.
- With an empty `Env`, every provider has `missing` set. With `ANTHROPIC_API_KEY` set,
  only `anthropic` has none.
- A local `tokio::net::TcpListener` plays the provider. A good reply gives
  `Source::Live`. Status 500 leaves the built-in entries, with `Source::LiveFailed`.
- A built-in id starts with its provider name and `/`, and no id repeats.

Tests in `buu-tui`, with `TestBackend` as the existing tests use:

- `/models` and `/model` parse to `Action::Models`, and `/model a/b` still parses to
  `Action::SwitchModel`.
- With the picker open, Down then Enter returns `KeyOutcome::SwitchModel` with the id of
  the second entry, and the picker closes.
- The cursor skips the entries of a provider with `missing` set.
- Typing `opus` leaves only the entries that contain `opus`.
- Esc closes the picker during a run and returns no `KeyOutcome::Cancel`.
- The drawn screen has the four provider headers and the mark on the current model.

## Impact and migration

`/model` with no argument opens the picker in place of the usage notice. The other
commands do not change. buu stores nothing new. To roll back, revert the commit.

## Drawbacks

- When the user opens `/models`, buu sends the API key to the list endpoint. It is the
  host that the model calls already use.
- The built-in list goes stale until a new buu release.
- The AWS rule is a guess. A machine that gets its credentials from an instance role has
  none of the variables or files. Its Bedrock entries are dim, and
  `/model bedrock/<id>` still works.
- The OpenAI filter works on names. It can show a model that Strands cannot run, and
  it can hide a model with a new kind of name.
- The picker is the first overlay, and it adds one more state to the key handling.

## Alternatives considered

- Print a numbered list and switch with `/model 3`. It is smaller and matches `/theme`
  today, but the user still types.
- Only the built-in list, or only a list from the configuration file. Both work offline with the
  current dependencies. Both go stale or start empty.
- A live lookup for Bedrock as well. It needs `aws-sdk-bedrock` or hand-signed requests.
- Send the lookup through the service task. The task is busy during a run, and the
  picker then opens late.

## Supporting materials

- `strands-harness` accepts the provider names `anthropic`, `bedrock`, `bedrock-mantle` and
  `openai` (`Provider::ALL` in `strands-harness-0.1.0/src/models.rs`). It reads
  `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `AWS_REGION` and the two base URL variables.
- `strands` 0.1.0 depends on `reqwest` 0.13 with the features `rustls` and `json`.
- `model-info.json` in `strands` 0.1.0 has 144 model ids.

## Open questions

1. Is the built-in list right? For `anthropic` it has `claude-fable-5-2`,
   `claude-opus-5-5`, `claude-sonnet-5-5` and `claude-haiku-5-5`. For `bedrock` it has
   the same four with the `global.anthropic.` prefix. For `openai` it has `gpt-6.2-sol`,
   `gpt-6.2-astra`, `gpt-6.1-sol`, `gpt-6.1-terra`, `gpt-6-luna` and `gpt-5.6`. For
   `bedrock-mantle` it has `openai.gpt-6.1-sol`, `openai.gpt-6.1-terra` and
   `openai.gpt-5.6-luna`.
2. The AWS rule is only a guess. Does a dim Bedrock entry stay locked? The other
   choice is that Enter selects it and shows a warning.
3. Does the RPC protocol get a `list_models` message in a later change?

## Decision

The proposal is approved and built in commit `0f6d109`. Each goal has code and a test in the tree. A review on 2026-12-20 read the code and the tests, and `just test` passes.

- A fifth provider, `chatgpt`, joined the list after the RFC (ADR-0002). Its entries are built in, with no live lookup.
- Follow-up: tests for the failure reasons `timeout` and `bad reply`. Add tests for redirect refusal and for the limits on the body (4 MiB) and the id (128 characters).

## References

- `crates/buu-tui/src/commands.rs`: the `/model` command.
- `crates/buu-agent/src/service.rs`: `Command::SwitchModel` and the service task.
- `crates/buu-agent/src/driver.rs`: `AgentDriver::switch_model`.
- `crates/buu-tui/src/lib.rs`: `App::on_key`, `draw` and `run`.
- [`docs/findings.md`](../findings.md): what was verified about the Strands crates.
