---
id: "0004"
title: "turn on the web search tool"
status: approved
date: "2026-12-12"
updated: "2026-12-20"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: []
outcome: "Built as the `web_search` tool, off where buu cannot guard it."
tags: ["tools", "security"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0004: turn on the `web_search` tool

## Summary

Turn on the `web_search` tool that is part of `strands-harness`. The model can then
find a page, and with `web_fetch` from [RFC-0002](0002-web-fetch-tool.md) it can read
the page. buu does not get search code of its own. The change is a few lines in `driver.rs` and one
rule for the cases where the tool must be off.

## Context and problem statement

`web_fetch` reads a URL that the model already knows. A user asks which version of tokio fixed a bug. The model does not have a URL for that question, and today it guesses one.

`strands-harness` 0.1.0 has `web_search`, and it serves the tool in one of these ways:

| Way       | Models                                                   | Who runs the search                         |
| --------- | -------------------------------------------------------- | ------------------------------------------- |
| Native    | `anthropic/`, `openai/`, GPT models on `bedrock-mantle/` | The provider, inside the model call         |
| AgentCore | The other `bedrock/` and `bedrock-mantle/` models        | A Strands tool, through an AWS API with IAM |
| Exa       | Any model, only after an explicit choice                 | A third party that receives the queries     |

This proposal depends on these facts from the source:

- A native search is not a tool call in buu. The approval, the Cedar policy and the
  hooks of buu do not see it.
- A model instance and a model router have no search. Strands stops at the build if
  the tool list has `web_search` for such a model.
- `strands_harness::supports_web_search` is public and answers for a model string.

## Goals and non-goals

Goals:

- The model can search the web on each provider that buu supports.
- The tool is on by default, and `builtin_tools` can leave it out.
- buu does not offer the tool where the safety rules of the user cannot apply to it.
- An agent with a scripted model still builds, and the tests run offline.

Non-goals:

- The Exa mode.
- An approval for each search.
- A search tool of buu's own.
- A count of the searches or of their price in the sidebar.

## Proposed solution

### Behavior

1. `web_search` is a base tool. The default of `builtin_tools` gets the name, after
   `web_fetch`.
2. buu does not ask before a search. A native search runs inside the provider, and buu
   has no point at which to ask.
3. buu leaves the tool out in these cases:
   - `sandbox_offline = true`.
   - A Cedar policy is set, because a native search does not go through the policy.
   - `strands_harness::supports_web_search` is false for the model.
4. If buu leaves the tool out and the user listed it in `builtin_tools`, the UI shows
   a notice at the start with the reason.
5. If the tool is off, the system prompt does not list it.
6. The UI does not show a line for a native search. The Anthropic stream of `strands` 0.1.0
   only logs the `server_tool_use` blocks and does not send an event for them.

### Design

- `base_tools` in `crates/buu-agent/src/driver.rs` gets the entry
  `("web_search", BuiltinToolName::WebSearch)`.

- A new function in `driver.rs` gives the answer for one agent:

  ```rust
  /// `Ok(())` if `web_search` can be offered, or the reason it cannot.
  pub fn web_search_allowed(opts: &DriverOptions) -> Result<(), &'static str>;
  ```

- `build_agent` calls it and drops the name from the tools and from the prompt before it
  passes them to Strands. A mapping that names `web_search` makes the Strands build fail
  for a model with no search. The switch of a model with `/model`
  builds the agent again and runs the rule again.

- `AgentDriver::web_search_notice` gives the reason when `builtin_tools` lists the tool and
  the rule drops it. The service task shows it at the start and after a model or agent
  switch.

- `driver_options` in `crates/buu-cli/src/main.rs` drops the name for
  `sandbox_offline`, as it does for `web_fetch` in RFC-0002. The function is `tools_for`.

- `web_search` joins `NO_APPROVAL_TOOLS`. This matters for the AgentCore mode, where the
  search is a normal tool call.

### Tasks for the worker

1. Read `tools/web_search.rs` and `builtin_tools.rs` in `strands-harness` 0.1.0. Find
   out which stream events a native search sends, and which AWS permission the
   AgentCore mode needs. Add what you find to `docs/findings.md`. Correct this RFC
   where a detail differs, before any code.
2. Add the tool and `web_search_allowed` in `driver.rs`, with the notice.
3. Add the `sandbox_offline` rule in `crates/buu-cli/src/main.rs`.
4. Update `SYSTEM_PROMPT`, `BASE_TOOLS`, `base_prompt` and the `unknown tool` error text.
5. Add `"web_search"` to the profiles in `contrib/agents/` that get `web_fetch`, and to
   the list of valid names in the `the_example_profiles_load` test.
6. Update `README.md` and the tool table in `docs/DEVELOPMENT.md`. Say which AWS
   permission a Bedrock user needs.
7. Run `just check`.

These rules from `AGENTS.md` apply:

- Do not call a real model API or a real search in a test.
- Do not change the pinned versions of `strands` and `strands-harness`.

### Acceptance checks

- An agent with a scripted model and the default tools builds, and it has no
  `web_search` tool.
- `web_search_allowed` gives a reason for a set policy, for a model instance and for
  `ollama/llama3`. It gives `Ok` for `anthropic/claude-opus-5-5` with no policy.
- `tools_for` with `sandbox_offline = true` has no `web_search` in its tools.
- With `builtin_tools = ["read", "web_search"]` and a policy, the start notice has the
  reason.
- The system prompt of an agent with the tool off does not have the word `web_search`.

## Impact and migration

After the upgrade, a user with no `builtin_tools` key gets the tool for a model that
supports it. For a user with a Cedar policy or an explicit `builtin_tools` list, the tools do not change. To turn the tool off, set `builtin_tools` without `"web_search"`.

## Drawbacks

- A provider bills a native search on top of the tokens. buu does not show that price.
- A search query leaves the machine with no question to the user. A prompt injection
  can put data into a query.
- A user with a Cedar policy does not get the tool at all. That rule is safe and strict.
- On Bedrock the tool needs an AWS permission. Without it, each search fails at the call.
- After RFC-0005, a session on a fallback model can lose the tool, because the rule
  runs again for the new model.

## Alternatives considered

- Off by default. The user then adds the name to `builtin_tools`. It avoids the price
  for users who do not want the tool.
- The Exa mode for every model. One code path serves every provider, and a third party
  receives each query.
- Allow the tool under a Cedar policy for the AgentCore mode only. The policy sees
  those calls, but buu has to repeat the private Strands rule that selects the mode.

## Supporting materials

- `strands-harness-0.1.0/src/tools/web_search.rs` describes the three modes.
- `web_search_mode` in `strands-harness-0.1.0/src/builtin_tools.rs` returns an error
  for an explicit request on a model with no search.
- `web_search_kind` in `strands-harness-0.1.0/src/models.rs` is private.
  `supports_web_search` is public.

## Open questions

1. A provider bills each search. Is the tool on by default, as proposed?
2. Does a later change allow the tool under a policy for the AgentCore mode?
3. Does the sidebar show a count of the searches in a later change?

## Decision

The proposal is approved and built in commit `431362e`. Each goal has code and a test in the tree. A review on 2026-12-20 read the code and the tests, and `just test` passes.

- Follow-up: tests for the start notice with a policy and `builtin_tools`, and for the notice after a model or agent switch.

## References

- `crates/buu-agent/src/driver.rs`: `base_tools`, `build_agent` and `NO_APPROVAL_TOOLS`.
- [RFC-0002](0002-web-fetch-tool.md): the `web_fetch` tool and the `sandbox_offline` rule.
- [RFC-0005](0005-fallback-model.md): the fallback model.
- [`docs/findings.md`](../findings.md): what was verified about the Strands crates.
