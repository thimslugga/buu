---
id: "0004"
title: "check policies over earlier calls with Dogwood"
status: accepted
date: "2026-12-23"
deciders: ["thimslugga"]
tags: ["security", "policy", "dependencies"]
supersedes: []
superseded_by: []
---

<!-- rumdl-disable-next-line MD025 -->
# ADR-0004: check policies over earlier calls with Dogwood

## Context

A Cedar policy sees one tool call at a time. It cannot require a read before an edit, or
limit the shell commands of an hour. [RFC-0022](../rfc/0022-dogwood-policies.md) compares
the ways to add such rules.

## Decision

buu loads a policy file with the extension `.dw` with the Dogwood handler of `strands`
0.1.0, behind the `dogwood` feature of that crate. Cedar reads the other policy files. The
feature is on in every build of buu.

The handler is part of the pinned SDK, and Dogwood keeps the syntax of Cedar. One build for
all users needs one set of tests.

`deny.toml` allows `MPL-2.0` for the crate `smartstring`, and for no other crate.

## Alternatives considered

- Cedar only. It has no rules over earlier calls.
- Hooks in Rust for each rule. Each new rule then needs a change to buu.
- A cargo feature of buu, off by default. The default binary is smaller, and both builds
  need tests.

## Consequences

### Positive

- Users can write rules such as a read before an edit without a change to buu.

### Negative

- The build gets 21 more crates, and the release binary is about 12% larger.
- The Dogwood project says that its engine is not for production enforcement. These
  policies guide the agent, and the sandbox, `protect` and the approvals protect the user.
- The history of calls is in memory, and it grows for the whole session.

### Neutral

- With a `.dw` policy, buu starts the MCP servers before the first prompt.

## Compliance and verification

`crates/buu-agent/tests/dogwood.rs` checks the example policies, the history across a
rebuild and the calls of helper agents. `cargo deny check` checks the license exception.

## Revisit when

- Dogwood has an engine for production enforcement.
- `smartstring` is no longer a dependency. Remove the exception then.
- An update of `strands` changes or removes the handler.
