---
id: "0022"
title: "Load Dogwood policies"
status: approved
date: "2026-12-22"
updated: "2026-12-23"
authors: ["thimslugga"]
reviewers: ["thimslugga"]
adr: ["0004"]
outcome: "Built as the `.dw` files of the policy option, with ADR-0004 for the engine."
tags: ["driver", "security", "policy"]
---

<!-- rumdl-disable-next-line MD025 -->
# RFC-0022: load Dogwood policies

## Summary

Let `--policy` and the `policy` key take a [Dogwood](https://github.com/dogwood-policy/dogwood)
file (`.dw`). Dogwood is Cedar plus conditions over earlier calls. The pinned `strands`
0.1.0 has a handler for it behind the `dogwood` feature. It adds 21 crates, and
the release binary is about 12% larger. One license
needed an exception.

## Context and problem statement

A Cedar policy sees one call at a time. It cannot state rules such as these:

- Edit a file only after a read of the same file.
- Run at most 20 shell commands in an hour.
- Commit only after `cargo test` ran and no file changed since.

`contrib/policies` has a `.dw` example of each rule, and buu did not load them. Before this change, buu
stopped at the start with a Cedar parse error:

```text
buu: policy file contrib/policies/read-before-edit.dw: Invalid Cedar policy: failed to
parse policies from string: unexpected token `temporal`
```

## Goals and non-goals

Goals:

- `--policy FILE.dw` works in each mode, with the built-in tools, the extension tools and
  the MCP tools.
- A mistake in the policy, such as a wrong tool name, stops buu at the start.
- A model switch does not clear the history of calls.
- Cedar policies behave as they do now.

Non-goals:

- A security boundary. The Dogwood project says that its interpreter is not for production
  enforcement, and Strands runs that engine. The sandbox, `protect` and the approvals keep
  that role.
- A history that is kept after a restart of buu.
- Rules on the output or the exit code of a call. Strands does not record them.
- Several policy files at once.

## Proposed solution

### Behavior

The file extension picks the engine. Dogwood reads `.dw`, and Cedar reads the rest. The
policy combines with the approvals as a Cedar policy does. `web_search` stays off, as it
does with a Cedar policy.

| Event                                             | History of calls |
| ------------------------------------------------- | ---------------- |
| `/model`, `/effort`, `/fork`                      | Kept             |
| `/config` for `todos`, `monty` or `subagent`      | Cleared          |
| `/new`, `/resume`                                 | Cleared          |
| `/agent` with the same policy and the same tools  | Kept             |
| `/agent` with another policy or other tools       | Cleared          |
| buu starts again, also with `--continue`          | Empty            |

A cleared history makes a budget start again. It also makes the model read a file again
before an edit.

### Design

Dogwood checks a policy against a schema of the tools. buu knows the whole tool list only
after the plugins and the MCP servers have started. The handler is registered before that.

1. `Guard` in `crates/buu-agent/src/dogwood.rs` is an intervention handler that starts
   empty and denies each call while it is empty.
2. `build_agent` registers the guard, creates the agent and calls `initialize`.
3. `build_agent` then fills the guard with the policy and the specs from
   `agent.tool_registry()`.

To keep the history, `AgentDriver` holds the loaded policy: its text, the tool specs and
the engine. A rebuild makes a new guard, and it gets the old policy when the text and the
specs are the same. In the other case the history starts empty, and the service sends a
notice. `resume` and `new_session` clear it with `DogwoodAuthorization::reset`. A rebuild
that fails leaves the old agent and its history.

Strands offers the model a `_background_execution` option on its tools, and the tool specs
do not have it. Dogwood denies a call with an unknown input. `dogwood.rs` adds the option
to the specs that it gives to Dogwood.

### Acceptance checks

- Each sample policy loads. An edit is denied before a read and allowed after it.
- A budget keeps its count after `/model`, and starts again after `/new`.
- A wrong tool name, a missing file and a parse error stop the start with exit code 3.
- An MCP tool can be named in a policy.
- `just check` passes.

## Impact and migration

A setup without a `.dw` policy works as before. With one, buu starts the plugins and
the MCP servers before the first prompt. A slow MCP server then delays the start.

To roll back, remove the feature from `crates/buu-agent/Cargo.toml` and the guard. A `.dw`
file then fails at the start, as it does today.

## Drawbacks

- The build gets 21 more crates, among them the `rhai` script engine.
- `smartstring`, a dependency of `rhai`, has the license `MPL-2.0+`. `deny.toml` has an
  exception for this crate only.
- A budget has to count requests. The calls of one model turn are all decided before one
  of them ends, and a budget of responses lets them go over. A budget of requests also
  counts the denied ones.
- A policy that has a rule for `todo_write` does not load with `todos = false`. Cedar
  accepts a rule for a tool that is off.
- The history grows for the whole session. Strands never prunes it.
- The denial says `Access denied by Dogwood policy` and does not name the rule. The model
  may need several attempts to find what is missing.
- A rule that compares paths compares text. A read of `./a.rs` does not match an edit of
  `/project/a.rs`.

## Alternatives considered

- **Keep Cedar only.** No cost, and no rules over earlier calls.
- **Refuse a `.dw` policy together with MCP servers.** This was the first idea, because the
  tool list seemed hard to get. The late fill makes it unnecessary.
- **Write the rules in Rust.** Read-before-edit and a shell budget are small hooks. Each new
  rule then needs a change to buu.
- **A cargo feature of buu, off by default.** The default binary keeps its size. Both builds
  need tests, and most users would not find the feature.

## Supporting materials

Measured on 2026-12-22 on the author's Linux machine:

| Measurement                               | Without Dogwood | With Dogwood |
| ----------------------------------------- | --------------- | ------------ |
| Release binary, in bytes                  | 59,169,952      | 66,225,888   |
| Start of the agent with a sample policy   | not measured    | about 30 ms  |

The tests in `crates/buu-agent/tests/dogwood.rs` show that:

- the three sample policies load
- a policy can name a tool of an MCP server
- a call from a Monty program is checked, and it counts in the history
- parallel calls stay in a budget of requests
- a helper agent shares the history of its parent
- a background call counts when it ends
- a rebuild keeps the history, and another session starts with an empty one

## Open questions

None.

## Decision

The proposal is approved and built. [ADR-0004](../decisions/0004-dogwood-policies.md)
records the choice of the engine, the feature in every build and the license exception.

- The maintainer accepted the larger binary and the license of `smartstring`.
- Change from the plan: `shell-budget.dw` counts requests in place of responses.
- Follow-up: a test for `/agent` with another policy is missing.

## References

- [Cedar policy in the security guide](../SECURITY.md#cedar-policy)
- [What was verified about the Strands crates](../findings.md)
- `contrib/policies/*.dw`
- [Dogwood guide](https://dogwood-policy.github.io/dogwood/index.html)
