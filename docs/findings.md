# Phase 0 findings (strands-harness 0.1.0, strands 0.1.0)

Source: crate source in the cargo registry (`strands-harness-0.1.0/src/agent.rs`,
`types.rs`, `config.rs`). Build checked with Rust 1.99.1; `buu` compiles with both
crates pinned to `=0.1.0`. Not yet run against a model (no credentials in the
environment).

## Verified

| Question                   | Answer                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Built-in tools             | `shell`, `read`, `write`, `edit`, `web_fetch`, `web_search`, `programmatic_tool_caller`, `subagent` (`BuiltinToolName`). Pi's four are all present.                                                                                                                                                                                                                                                                                                     |
| `web_fetch` transport      | `BuiltinToolsConfig.web_fetch` takes a `WebFetchConfig`. `WebFetchTransport::Direct` fetches inside the process. The default `Curl` needs `curl`. Intervention handlers run in registration order, a deny stops the chain, and helper agents share them.                                                                                                                                                                                                |
| `web_search` modes         | Native for `anthropic/`, `openai/` and GPT on `bedrock-mantle/`, with no harness tool. AgentCore (IAM `bedrock-agentcore:InvokeWebSearch`) for other Bedrock models. A model instance or router has none, and a mapping key that names the tool makes the build fail for such a model. `supports_web_search` is public. The Anthropic stream only logs the `server_tool_use` blocks.                                                                    |
| ChatGPT subscription       | `OpenAIModel` of `strands` reaches the subscription backend with `base_url`, `default_headers` and an `ApiKey::setter`. A stateless Responses request already has `stream: true`, `store: false` and the encrypted reasoning. It sends `max_output_tokens` and `temperature` only when set, and the backend rejects both. `params` gives the default `instructions` and the `reasoning` field. The harness does not apply `effort` to a model instance. |
| Turn built-ins off or trim | `builtin_tools`: a list pins exactly those tools (an empty list disables all), and a `BuiltinToolsConfig` edits the defaults.                                                                                                                                                                                                                                                                                                                           |
| Replace a built-in         | Drop it via `builtin_tools`, then add the replacement with `tools(..)`. A name collision fails at construction.                                                                                                                                                                                                                                                                                                                                         |
| System prompt              | `system_prompt` replaces the harness prompt and `instructions`. `instructions` appends a block after the harness contract.                                                                                                                                                                                                                                                                                                                              |
| `AGENTS.md`                | Loaded by the default `environment` builtin plugin, which injects platform, date, cwd and the project `AGENTS.md` before each user turn.                                                                                                                                                                                                                                                                                                                |
| Skills                     | `skills` option. The default is `./.agent/skills` if it exists. A consumer `AgentSkills` plugin overrides it.                                                                                                                                                                                                                                                                                                                                           |
| Sessions                   | On by default, random 8-hex id under `./.agent/sessions`. `session` option or `session_manager` overrides.                                                                                                                                                                                                                                                                                                                                              |
| Memory                     | On by default under `./.agent/memory`. Call `Agent::shutdown` to persist pending extraction.                                                                                                                                                                                                                                                                                                                                                            |
| MCP                        | `mcp_servers`: path to a JSON file or inline map. Needs the `mcp` feature. Tools are prefixed with the server name.                                                                                                                                                                                                                                                                                                                                     |
| Approval                   | `interventions` accepts the presets `"ask"` and `"smart"`, a natural-language policy, a `.cedar` file, or a handler. Off by default. Subagents inherit it.                                                                                                                                                                                                                                                                                              |
| Model strings              | `"provider/name"` or a bare Bedrock id. The default is Bedrock Opus 5.5. The `effort` option controls reasoning. buu sets it with `model_effort`.                                                                                                                                                                                                                                                                                                       |
| To-do list                 | The SDK's `Todos` plugin: a `todo_write` tool and a reminder every ten model calls. Off unless passed in `plugins`. A session saves the list.                                                                                                                                                                                                                                                                                                           |
| Tool hooks                 | `BeforeToolCallEvent` and `AfterToolCallEvent` both give `tool_use()`, with `name`, `tool_use_id` and `input`. `result_mut()` of the after event adds a text block. The syntax extension keys its before-state by `tool_use_id`.                                                                                                                                                                                                                        |
| Extension points           | `plugins(..)` (SDK `Plugin` trait), `tools(..)`, `sandbox`, `storage`, `conversation_manager`, `retry_strategy`, `tool_executor`.                                                                                                                                                                                                                                                                                                                       |

## Subagents, Monty and Cedar

Checked with a scripted model and a plugin that logs every hook.

- The harness always runs `subagent` as a background task. The call's result in the
  stream is `Background task dispatched`, the stream never shows the call's end, and the
  helper's answer reaches the parent later as an injected turn. `agent.stream` keeps
  going until that turn is done.
- The app state of the agent (`Agent::app_state`) is part of the session snapshot
  (`strands-0.1.0/src/agent/snapshot.rs`), so a value that buu stores there comes back with
  `/resume`. buu keeps the ponytail level there under `ponytail`. `set_system_prompt` works
  between two runs and reaches the next model call. A test covers a level that is set before
  the first run.
- The harness maps `effort` to the request fields of each provider and fails the build for a level that
  the provider does not support. It ignores `effort` for a model instance. buu builds `chatgpt/` models
  itself and maps the level to the `reasoning` field, and it refuses `max`.
- A helper has its own stream. The parent's stream shows none of the helper's events.
- A helper inherits the parent's plugins, interventions, tools and sandbox. The parent's
  hooks run in the helper too. It doesn't inherit the system prompt or the session.
- A plugin's `init_agent` runs again for each helper, on the same plugin instance. The
  main agent and a helper both report the agent id `agent`.
- The `AfterToolCall` hook of a background call runs when the work is really done, with
  the real result.
- The inner calls of `programmatic_tool_caller` appear in no stream. They run the hooks
  and the interventions, and their ids are `<id of the outer call>:call:<n>`.
- An approval asked through a callback works inside a Monty program. A refused call
  raises `RuntimeError` in the program.
- Without a `monty` worker binary the interpreter runs in-process.
- `CedarAuthorization` denies each call unless a policy permits it. The request is
  `Action::"<tool>"` on `Resource::"agent"` with the tool input in `context.input`.
- Background tasks are on for every tool by default: the model can choose to run `shell`
  in the background too. buu leaves that as it is.

`ActivityPlugin` in `crates/buu-agent/src/driver.rs` builds on these. It reports every call's end, and the
start of each nested call, from hooks.

## Parent instructions

- The `environment` plugin reads only the `AGENTS.md` of the working directory. It lists
  other `AGENTS.md` files up to two levels below as links, and it never looks above.
- It injects the file into the user turn, not into the system prompt. buu puts the files
  from the repository root down to the parent directory into the system prompt, which
  comes first in the request.

## Compaction

Checked for the `/compact` command, in the `strands` 0.1.0 source.

- `SummarizingConversationManager` cannot do an explicit compaction that keeps the
  recent turns. It summarizes a share of the oldest messages, at most 80%, and the
  functions that pick its split point are private to the crate.
- `Model::summarize` accepts a reply that stopped at the output limit, and its result leaves
  out the stop reason. A caller cannot tell a truncated summary from a whole one.
- `Model::stream_aggregated` is public. It ends with the stop reason, and it returns
  `Error::MaxTokens` for a reply that was cut off. `AgentDriver::compact` calls it directly.
- The summary request needs the agent's tool specifications. The older messages hold tool
  calls, and providers reject those in a request without tools.
- A `ContentBlock::Summary` in the history reaches the model as text.
- A history replaced through `Agent::messages_mut` is saved with the session on the next
  turn. A test resumes a compacted session and finds the compacted history.

## Still open

- Session branching and tree navigation: no API seen yet. Treat as stretch.
- Exact hook events a plugin can intercept (read the SDK `Plugin` trait).
- Whether the `mcp` feature is on by default.
- Size and tone of the default harness prompt (needs a run, or read `prompt.rs`).

## Effect on the plan

- Decision 1 holds: build on `strands-harness`. No custom read, write, edit or
  bash tools are needed in Phase 1; configure the built-ins instead.
- Use `system_prompt` for a short pi-style prompt, and `builtin_tools` to
  start with `[shell, read, write, edit]` only.
- Approval policy (Phase 6) can use `interventions` rather than custom code.

## Spike result

Ran `buu` (quickstart with `anthropic/claude-opus-5-5`) with `ANTHROPIC_API_KEY`
loaded from `~/.config/buu/env`. It streamed a reply and called the `shell` tool
successfully. Phase 0 exit check met. Creates `.agent/` in the working directory
(sessions, memory). Keep it out of git.

## Injected blocks and context

Read from `strands` 0.1.0, and checked with a scripted model.

- `ContextInjector` writes at most one `InjectedBlock` into a user message. Its render
  callback runs once for each user message, and the block stays in the conversation and
  the session.
- The block does not stay in the input of later model calls. A model with
  `temporaryMessages: true`, such as `claude-opus-5-5`, reads the block as a system
  message until the next user message, and a tool result is a user message. Any other
  model gets only the injected text of the latest user message. In both cases the block
  reaches one model call.
- A `BeforeModelCallEvent` hook can push a normal `Text` block into the latest user
  message with `event.agent_mut().messages_mut()`. The block reaches the request of that
  call and of each call after it, and the session saves it. buu no longer uses this.
- A plugin's `init_agent` runs for each agent, helper agents included. The first call is
  the main agent.

## Side questions

Checked for `/btw` with a scripted model.

- `LocalAgent` exposes `messages()`, `system_prompt()`, `model()` and
  `tool_registry()` to a `BeforeModelCallEvent` hook through `event.agent()`. A hook can
  copy them, and the copy does not need the agent that the run uses.
- `agent.model()` is an `Arc<dyn Model>`. A clone makes a request while the agent streams.
  The scripted model gives its turns in the order of the requests, so a question during a
  run takes the next turn. A real provider has no such shared script. A provider limit on
  parallel requests was not tested.
- The request keeps the tool list of the agent. A provider can refuse a history with tool
  calls when the request defines no tools, so an empty list is not safe. The line
  `Answer briefly. Do not call tools.` asks the model to answer with text, and a stop
  reason other than the end of the turn gives an error in the panel.
- A saved session with `user_note` blocks from the removed feature was not tried. The blocks
  are text in the history, and no code reads them.
