#!/usr/bin/env python3

"""Time the interactive UI of buu: first frame and first keystroke.

Usage: bench_tui.py [--runs N] [--json] BINARY

Starts the binary in a pseudo-terminal and measures two things:

  frame  from process start to the first complete frame on the screen
  key    from typing a short string to its last character showing in the input box

It types only after the terminal has left echo mode, so the string that comes
back was drawn by buu and not echoed by the terminal. It exits without sending
a prompt, so no model is called.

Each timing is taken for two cases. `fresh` starts every run in a new, empty
directory. `reused` starts every run in one directory, as a project does.
"""

import argparse
import contextlib
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import shutil
import struct
import sys
import tempfile
import termios
import time
from typing import NoReturn

ROWS, COLS = 40, 120
# Letters that the first frame does not hold next to each other.
TYPED = "zqj"
# Escape sequences: CSI (colours, cursor moves) and OSC.
ANSI_RE = re.compile(rb"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07]*\x07|\x1b[=>]")
TIMEOUT = 10.0


def visible(raw: bytes) -> str:
    """The text of `raw` without escape sequences and spaces."""
    text = ANSI_RE.sub(b"", raw).decode("utf-8", "replace")
    return re.sub(r"\s+", "", text)


def give_up(pid: int, message: str) -> NoReturn:
    """Kills buu and exits with `message`."""
    os.kill(pid, 9)
    os.waitpid(pid, 0)
    sys.exit(f"bench_tui: {message}")


def wait_for_raw_mode(pid: int, fd: int) -> None:
    """Waits until the terminal of buu is out of echo mode."""
    deadline = time.perf_counter() + TIMEOUT
    while termios.tcgetattr(fd)[3] & termios.ECHO:
        if time.perf_counter() > deadline:
            give_up(pid, "the terminal never left echo mode")
        time.sleep(0.001)


def quit_buu(pid: int, fd: int) -> int:
    """Quits buu with two Ctrl-C keys and returns its exit code."""
    # Ctrl-C clears the input, and a second one quits.
    os.write(fd, b"\x03\x03")
    deadline = time.perf_counter() + TIMEOUT
    while True:
        done, status = os.waitpid(pid, os.WNOHANG)
        if done:
            break
        if time.perf_counter() > deadline:
            give_up(pid, "buu did not quit")
        if select.select([fd], [], [], 0.01)[0]:
            with contextlib.suppress(OSError):
                os.read(fd, 65536)
    os.close(fd)
    return os.waitstatus_to_exitcode(status)


def run_once(binary: Path, cwd: Path, config_home: Path) -> tuple[float, float]:
    """Runs buu once in `cwd`. Returns the frame and key times in milliseconds."""
    env = dict(os.environ, XDG_CONFIG_HOME=str(config_home), TERM="xterm-256color")
    # No user config and no key: the run must not depend on either.
    for name in ("BUU_HARNESS_MODEL", "BUU_HARNESS_CONFIG_FILE", "ANTHROPIC_API_KEY"):
        env.pop(name, None)

    start = time.perf_counter()
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(cwd)
        os.execve(binary, [str(binary)], env)  # noqa: S606  # runs the binary that the caller named, with no shell
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))

    out = b""

    def read_until(done, what: str) -> float:
        nonlocal out
        deadline = time.perf_counter() + TIMEOUT
        while not done():
            left = deadline - time.perf_counter()
            if left <= 0:
                give_up(pid, f"timed out waiting for {what}")
            if select.select([fd], [], [], left)[0]:
                try:
                    chunk = os.read(fd, 65536)
                except OSError:
                    chunk = b""
                if not chunk:
                    os.waitpid(pid, 0)
                    sys.exit(f"bench_tui: buu exited while waiting for {what}:\n{visible(out)}")
                out += chunk
        return time.perf_counter()

    # The bottom-left corner of the input box is the last cell of the first frame.
    frame_at = read_until(lambda: "└" in visible(out), "the first frame")

    # Raw mode turns echo off. buu sets it before it draws, but check: an echoed
    # string would look like a drawn one.
    wait_for_raw_mode(pid, fd)

    mark = len(out)
    typed_at = time.perf_counter()
    os.write(fd, TYPED.encode())
    # buu redraws only the cells that change, so the letters arrive one cell at a
    # time, in order.
    pattern = re.compile(".*".join(TYPED))
    shown_at = read_until(lambda: pattern.search(visible(out[mark:])), "the typed text")

    code = quit_buu(pid, fd)
    if code != 0:
        sys.exit(f"bench_tui: buu exited with {code}")
    return (frame_at - start) * 1000, (shown_at - typed_at) * 1000


def summary(samples: list[float]) -> dict[str, float]:
    """Median and 95th percentile (nearest rank) of `samples`."""
    s = sorted(samples)
    p95 = s[max(0, -(-len(s) * 95 // 100) - 1)]
    mid = len(s) // 2
    median = s[mid] if len(s) % 2 else (s[mid - 1] + s[mid]) / 2
    return {
        "median_ms": round(median, 2),
        "p95_ms": round(p95, 2),
        "first_ms": round(samples[0], 2),
    }


def main() -> None:
    """Runs both cases and prints the timings as a table or as JSON."""
    ap = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    ap.add_argument("binary", help="path to the buu binary (use a release build)")
    ap.add_argument("--runs", type=int, default=20, help="runs for each case (default 20)")
    ap.add_argument("--json", action="store_true", help="print the results as JSON")
    args = ap.parse_args()
    if args.runs < 1:
        ap.error("--runs must be at least 1")
    binary = Path(args.binary).resolve()
    if not os.access(binary, os.X_OK):
        sys.exit(f"bench_tui: {binary} is not an executable file")

    # Scratch directories go next to the binary: on disk, and never in /tmp.
    root = Path(tempfile.mkdtemp(prefix="bench-tui-", dir=binary.parent))
    try:
        config_home = root / "config"
        config_home.mkdir()
        results = {}
        for case in ("fresh", "reused"):
            frames, keys = [], []
            shared = root / "reused"
            shared.mkdir(exist_ok=True)
            for i in range(args.runs):
                cwd = shared
                if case == "fresh":
                    cwd = root / f"fresh-{i}"
                    cwd.mkdir()
                frame, key = run_once(binary, cwd, config_home)
                frames.append(frame)
                keys.append(key)
            results[case] = {"frame": summary(frames), "key": summary(keys)}
    finally:
        shutil.rmtree(root, ignore_errors=True)

    if args.json:
        print(json.dumps({"runs": args.runs, "terminal": f"{COLS}x{ROWS}", **results}, indent=2))
        return
    print(f"{args.runs} runs for each case, {COLS}x{ROWS} terminal, times in ms")
    print(f"{'case':<8}{'timing':<8}{'median':>9}{'p95':>9}{'first':>9}")
    for case, timings in results.items():
        for name, s in timings.items():
            print(
                f"{case:<8}{name:<8}{s['median_ms']:>9.2f}{s['p95_ms']:>9.2f}{s['first_ms']:>9.2f}"
            )


if __name__ == "__main__":
    main()
