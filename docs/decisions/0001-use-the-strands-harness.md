---
id: "0001"
title: "build buu on the agent harness"
status: accepted
date: "2026-12-02"
deciders: ["thimslugga"]
tags: ["driver"]
supersedes: []
superseded_by: []
---

<!-- rumdl-disable-next-line MD025 -->
# ADR-0001: build buu on the agent harness

## Context

buu needs streaming model output, saved sessions, and four built-in tools.
The Phase 0 spike tested whether the harness could supply them while buu kept
control of its system prompt and tool list. This record captures the choice
already approved in the [plan](../PLAN.md#decisions-to-make-early).

## Decision

Build the agent with `strands-harness`. Set buu's system prompt and select
`read`, `write`, `edit`, and `shell` when constructing it.
[Driver](../../crates/buu-agent/src/driver.rs)

## Alternatives considered

Using the bare `strands` SDK would give buu direct control of agent assembly.
The spike showed that the harness already offered the required overrides.
[Spike findings](../findings.md)

## Consequences

### Positive

buu can reuse session storage and tool implementations across its front ends.

### Negative

The driver depends on preview APIs. A crate upgrade can require driver changes
and another check of the harness defaults.

### Neutral

The driver translates harness events into `UiEvent` for the front ends.

## Compliance and verification

Run `cargo test --test driver` to exercise tool calls and session resume with a
scripted model. Review changes to tool selection in the driver.

## Revisit when

Reopen this choice if buu loses control of its prompt or the tools the model receives.
