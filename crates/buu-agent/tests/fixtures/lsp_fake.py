#!/usr/bin/env python3
"""A fake language server for tests.

Usage: lsp_fake.py MODE
MODE is `error` (report one error for each change), `clean` (report none) or `die`
(exit after the handshake).
"""

import json
import sys


def read_message() -> dict | None:
    """Reads one framed message from stdin. `None` at the end of the stream."""
    length = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        line = line.strip()
        if not line:
            if length is not None:
                break
            continue
        name, _, value = line.partition(b":")
        if name.lower() == b"content-length":
            length = int(value)
    return json.loads(sys.stdin.buffer.read(length))


def send(message: dict) -> None:
    """Writes one framed message to stdout."""
    data = json.dumps(message).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(data) + data)
    sys.stdout.buffer.flush()


def main() -> int:
    """Runs the server until `exit`."""
    mode = sys.argv[1] if len(sys.argv) > 1 else "error"
    while (message := read_message()) is not None:
        method = message.get("method")
        if method == "initialize":
            send({"jsonrpc": "2.0", "id": message["id"], "result": {"capabilities": {}}})
            if mode == "die":
                return 0
        elif method == "shutdown":
            send({"jsonrpc": "2.0", "id": message["id"], "result": None})
        elif method == "exit":
            return 0
        elif method in ("textDocument/didOpen", "textDocument/didChange"):
            found = []
            if mode == "error":
                found = [
                    {
                        "range": {
                            "start": {"line": 0, "character": 0},
                            "end": {"line": 0, "character": 3},
                        },
                        "severity": 1,
                        "code": "E1",
                        "message": "bad name",
                    }
                ]
            uri = message["params"]["textDocument"]["uri"]
            send(
                {
                    "jsonrpc": "2.0",
                    "method": "textDocument/publishDiagnostics",
                    "params": {"uri": uri, "diagnostics": found},
                }
            )
    return 0


if __name__ == "__main__":
    sys.exit(main())
