#!/usr/bin/env python3
"""A minimal MCP server over stdio (newline-delimited JSON-RPC) for tests."""

import json
import sys

TOOLS = [
    {
        "name": "shout",
        "description": "Upper-case the given text.",
        "inputSchema": {
            "type": "object",
            "properties": {"text": {"type": "string"}},
            "required": ["text"],
        },
    }
]


def reply(msg_id, result):
    """Writes one JSON-RPC result line to stdout."""
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": msg_id, "result": result}) + "\n")
    sys.stdout.flush()


for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    method, msg_id = msg.get("method"), msg.get("id")
    if msg_id is None:
        continue  # notification
    if method == "initialize":
        reply(
            msg_id,
            {
                "protocolVersion": msg["params"].get("protocolVersion", "2025-03-26"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "fake", "version": "0.0.1"},
            },
        )
    elif method == "tools/list":
        reply(msg_id, {"tools": TOOLS})
    elif method == "tools/call":
        text = msg["params"]["arguments"].get("text", "")
        reply(
            msg_id,
            {"content": [{"type": "text", "text": "SHOUT:" + text.upper()}], "isError": False},
        )
    else:
        reply(msg_id, {})
