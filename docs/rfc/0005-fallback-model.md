---
id: "0005"
title: "switch to a fallback model after the main model fails"
status: draft
date: "2026-12-12"
updated: "2026-12-13"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: ""
tags: ["driver", "models"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0005: switch to a fallback model after the main model fails

## Summary

Add a `fallback_model` key. If a model call fails because the provider is overloaded
or down, buu builds the agent again on the fallback model and continues the run. The
user sees a notice with the reason. The change is in `buu-agent`, and it reuses the
rebuild that `/model` uses.

## Context and problem statement

Today, if the provider fails after the retries of Strands, the run ends with an error.
In one such case, Anthropic answers `overloaded` for some minutes, and each prompt ends with an error line. The user then types `/model bedrock/global.anthropic.claude-opus-5-5`
by hand and sends the prompt again.

Strands has a `ModelRouter` with a `FallbackStrategy` for this case. It takes model
instances, and `strands-harness` does not apply `effort`, prompt caching or native web
search to an instance or a router. Only `strands-harness` can build a model from a
`provider/name` string with those features, and that code is private.

## Goals and non-goals

Goals:

- A run continues on a second model after the main model fails for a reason that a
  second model can fix.
- The fallback model gets `effort`, prompt caching and the tools, as a model does after `/model`.
- The user sees which model answers, and how to go back.
- The feature works in each mode, because it is in the driver.

Non-goals:

- A list of fallback models. One key gives one model.
- A return to the main model without the user.
- A fallback for an error that the same request causes on each model, such as a full
  context window.
- The `ModelRouter` of Strands.

## Proposed solution

### Behavior

Configuration:

```toml
model = "anthropic/claude-opus-5-5"
fallback_model = "bedrock/global.anthropic.claude-opus-5-5"
```

`--fallback-model` and `BUU_HARNESS_FALLBACK_MODEL` set the key as well, in the order
that `--model` and `BUU_HARNESS_MODEL` use.

1. A model call fails, and the retries of Strands are used up.

2. If the error is in the fallback class, buu builds the agent on `fallback_model`.
   The conversation carries over through the session.

3. buu sends a notice, then continues the run:

   ```text
   anthropic/claude-opus-5-5 failed (overloaded). Continuing on bedrock/global.anthropic.claude-opus-5-5.
   /model anthropic/claude-opus-5-5 switches back.
   ```

4. The session remains on the fallback model until the user switches with `/model`.

5. buu falls back one time for each run. If the fallback model also fails, the run
   ends with the error, as it does today.

The fallback class:

| Error                                              | Falls back |
| -------------------------------------------------- | ---------- |
| Overloaded, rate limit, server error, timeout      | Yes        |
| No network route to the provider                   | Yes        |
| Missing or rejected credentials                    | Yes        |
| Context window full, request rejected as invalid   | No         |
| Cancel by the user, tool error, denied approval    | No         |

With `--ephemeral-session`, a rebuild loses the conversation. buu then ignores the key and
says so in a notice at the start.

### Design

- `Config` and `DriverOptions` get `fallback_model: Option<String>`. `DriverOptions`
  also gets `fallback_instance: Option<ModelSource>` for the tests, as `model_instance`
  is for the main model.

- A new function in `driver.rs` sorts an error into the class:

  ```rust
  /// The short reason for the notice, or `None` for an error that a second model cannot fix.
  fn fallback_reason(error: &strands::Error) -> Option<&'static str>;
  ```

- `AgentDriver::run` gets the logic. After a model error with a reason, and with a
  fallback that is not the current model, it calls `rebuild` with the fallback model.
  It then sends the notice `model: <name>`, which the UI already reads, and runs again.

- How the second run starts depends on what Strands saved. For a conversation that has the prompt of the user, the driver sends `Continue.` as the prompt. In the other case, the driver sends the prompt of the user again. Task 1 finds out which case is true.

- A flag on the driver records that this run already fell back.

### Tasks for the worker

1. Read the error type of `strands` 0.1.0 and the retry code in `src/retry/`. List the
   variants for each row of the table. Find out with a scripted model what the
   conversation has after a failed model call, and how a scripted model returns an
   error. Add what you find to `docs/findings.md`. Correct this RFC where a detail
   differs, before any code.
2. Add the key to `Config`, to `cli.rs` and to `driver_options`.
3. Write `fallback_reason` with a unit test for each variant.
4. Add the fallback to `AgentDriver::run`, with the notices.
5. Update the "Usage" and "Configuration" sections of `README.md`. Add a
   view-only row for the key to `KEYS` in `crates/core/buu-config/src/settings.rs`
   ([RFC-0003](0003-config-command.md) is done). A test in that file fails without it.
6. Run `just check`.

These rules from `AGENTS.md` apply:

- Drive the agent with `strands::testing::MockModel`. Do not call a real model API.
- Front ends use `UiEvent`. Keep the Strands error type inside `buu-agent`.

### Acceptance checks

Tests with scripted models, in `crates/buu-agent/tests/`:

- The main model fails with an overload error. The run ends with the answer of the
  fallback model, and the events have the notice and no error event.
- The conversation after the run has the user's prompt one time.
- The main model fails with a full context window. The run ends with the error, and
  the fallback model does not get a call.
- Both models fail. The run ends with one error event.
- A second prompt in the session goes to the fallback model first.
- With sessions off, the main model fails and the run ends with the error.
- A cancel during the first call does not start the fallback.

Other tests:

- `fallback_model` parses from the configuration, and the option has priority over the key.

## Impact and migration

For a user who does not set the key, buu works as before. To roll back, remove the key or revert
the commit. buu stores nothing new.

## Drawbacks

- The fallback model can cost more or answer worse, and the session remains on it.
- A rebuild forgets the to-do list of the model, as `/model` does.
- The table needs a new look after each Strands upgrade, because the error variants
  can change.
- After a fallback to another provider, a tool can go away. `web_search` in
  [RFC-0004](0004-web-search-tool.md) is an example.
- A partial answer that the main model streamed before it failed remains on the
  screen above the answer of the fallback model.

## Alternatives considered

- The `ModelRouter` of Strands. It switches inside one run and does not rebuild the agent. buu then
  has to build each provider model itself, and it loses `effort`, prompt caching and
  native web search for the session.
- A notice that proposes the `/model` command, with no automatic switch. It is the
  smallest option, and an unattended run in print mode still fails.
- A return to the main model at the next prompt. Each prompt then spends one failed
  call during a long outage.

## Supporting materials

- `ModelRouter::new` in `strands-0.1.0/src/models/routing/router.rs` takes model
  instances.
- `resolve_model` in `strands-harness-0.1.0/src/models.rs` logs that `effort` and
  prompt caching are not applied to an instance or a router.
- `AgentDriver::rebuild` builds the new agent before it replaces the old one.

## Open questions

1. Does the session return to the main model on its own at the next prompt? The proposal does not.
2. Is one fallback model enough, or does the key take a list?
3. Does a credentials error fall back? A fallback on another provider then helps, and it also hides a wrong key.

## Decision

<!-- Fill this section at the close of the proposal. -->

## References

- `crates/buu-agent/src/driver.rs`: `AgentDriver::run`, `rebuild` and `switch_model`.
- `crates/buu-cli/src/main.rs`: `driver_options` and the order of the model sources.
- [`docs/findings.md`](../findings.md): what was verified about the Strands crates.
