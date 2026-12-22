# Editors

`buu acp` speaks the [Agent Client Protocol](https://agentclientprotocol.com/protocol/overview),
version 1: JSON-RPC over stdin and stdout, one message per line. An editor with ACP
support starts buu as a subprocess. In Zed, add this to `settings.json`:

```json
{
  "agent_servers": {
    "buu": {
      "type": "custom",
      "command": "buu",
      "args": [
        "acp"
      ],
      "env": {}
    }
  }
}
```

buu answers `initialize`, `session/new`, `session/load`, `session/prompt` and
`session/cancel`. During
a prompt it sends text, tool calls and tool results as `session/update` messages. It asks
for approval with `session/request_permission`, with the options to allow or to reject
the call once. `--yolo` turns the requests off. The model's to-do list goes out as a
`plan` update.

Limits:

- buu works in the directory that `session/new` names. One process serves one directory.
- `session/load` takes the id of a session saved in `.agent/sessions` of that directory
  and replays its conversation. A replayed `write` or `edit` has no diff.
- It ignores the MCP servers that the editor passes. Use `--mcp` or the config file.
- A prompt holds text and resource links, and the model gets each link as its URI.
