---
id: "0002"
title: "sign in to a ChatGPT subscription with rig"
status: accepted
date: "2026-12-14"
deciders: ["thimslugga"]
tags: ["driver", "security"]
supersedes: []
superseded_by: []
---

<!-- rumdl-disable-next-line MD025 -->
# ADR-0002: sign in to a ChatGPT subscription with rig

## Context

Some users have a ChatGPT subscription and no API key, and buu cannot use the subscription. The
subscription backend is the Responses API at another address. It takes a token from an
OAuth sign-in and the id of the account. The token expires and needs a refresh.

`strands` 0.1.0 has no sign-in. `rig` 0.47.2 has one in `rig_core::providers::chatgpt`:
a browser flow and a device code flow. It also keeps the tokens in a file that only
the owner reads, and it refreshes them.

## Decision

buu uses `rig` for the sign-in and the tokens, and the `OpenAIModel` of `strands` for
the requests. `crates/buu-agent/src/chatgpt.rs` builds that model for a `chatgpt/NAME`
model string and gives it to the harness as a model instance. The model asks `rig` for
the token before each request. `buu login chatgpt` and `buu logout chatgpt` run the
sign-in. The tokens are in `auth/chatgpt.json` in the configuration directory.

The reason is size. The model of `strands` already sends the request that the backend
takes, and buu adds only the address, three headers and two request fields.

## Alternatives considered

- A `strands` model over the completion stream of `rig`. `rig` then handles each rule
  of the backend. buu needs an adapter for messages, tool calls, reasoning and token
  counts in both directions, which is several hundred lines that can drift.
- A sign-in of buu's own. It does not add a crate. buu then maintains an OAuth flow, a
  loopback listener and a token store.
- The access token in an environment variable. It is the smallest change. The user
  has to get a token by hand, and the token expires in a short time.

## Consequences

### Positive

- A user with a subscription and no API key can use buu.
- The sign-in, the refresh and the file permissions are code that `rig` tests.

### Negative

- buu now stores a credential in a file. The API keys remain in the environment.
- `rig` 0.47.2 needs Rust 1.97.1, and `rust-version` rises from 1.96 to that.
- The lock file gets 21 packages.
- The backend is not a public API. It can change with no notice.
- buu repeats three rules of the backend that `rig` also has: the headers, the default
  instructions and the reasoning field.

### Neutral

- A `chatgpt/` model is a model instance for the harness. `web_search` is off for it,
  and buu sets the reasoning effort on the model.
- `/models` shows a built-in list for `chatgpt`, not the list of the account.

## Compliance and verification

The tests in `chatgpt.rs` send a request to a local server and check the address, the
headers and the body. No test signs in or calls the backend. A person has to check the
sign-in and one prompt against the real backend. The user did so on 2026-12-20 and
reported that the sign-in and a prompt worked.

## Revisit when

- `strands` gets a sign-in for this backend, or the harness accepts the `chatgpt/` prefix.
- The backend starts to reject the request that `strands` sends.
