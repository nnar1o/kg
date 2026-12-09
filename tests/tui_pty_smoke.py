#!/usr/bin/env python3
"""Real-terminal PTY smoke for kg-tui (sprint 13, task 13.5; sprint 12 owns CI job).

Drives the staged kg-tui binary in a real pseudo-terminal: types a query,
waits for real search results and the detail pane, checks for a displayed
score, mutates the graph externally and presses F5 to reload, then quits
with q and verifies clean exit plus terminal restoration (alternate screen
left, termios canonical mode restored).

Checks are reported individually. Core checks (search, detail, quit,
terminal restoration) must pass on any candidate. Sprint-12 checks (real
score display, F5 reload of external changes) reflect the modernized TUI
contract; their failure means the candidate is not release-ready.

Usage:
  python3 tests/tui_pty_smoke.py --kg <kg-binary> --tui <kg-tui-binary>
         [--transcript <path>] [--timeout <seconds>]
"""
import argparse
import fcntl
import os
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time

ANSI = re.compile(rb"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07]*\x07|\x1b[@-Z\\-_]")

F5 = b"\x1b[15~"  # xterm F5


def strip_ansi(data: bytes) -> str:
    return ANSI.sub(b"", data).decode("utf-8", "replace")


class PtySession:
    def __init__(self, argv, env, cols=100, rows=30):
        self.master, self.slave = pty.openpty()
        self.slave_termios_before = termios.tcgetattr(self.slave)
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ,
                    struct.pack("HHHH", rows, cols, 0, 0))
        self.proc = subprocess.Popen(
            argv, stdin=self.slave, stdout=self.slave, stderr=self.slave,
            env=env, start_new_session=True, close_fds=True)
        os.close(self.slave)
        self.raw = b""

    def drain(self, seconds):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            r, _, _ = select.select([self.master], [], [], 0.1)
            if not r:
                continue
            try:
                chunk = os.read(self.master, 65536)
            except OSError:
                break
            if not chunk:
                break
            self.raw += chunk

    def text(self):
        return strip_ansi(self.raw)

    def wait_for(self, needle, timeout):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            self.drain(0.25)
            if needle in self.text():
                return True
        return needle in self.text()

    def wait_for_squash(self, needle, timeout):
        # ratatui draws per-cell; ANSI stripping collapses spaces, so
        # compare with whitespace removed on both sides.
        squash = lambda s: "".join(s.split())  # noqa: E731
        want = squash(needle)
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            self.drain(0.25)
            if want in squash(self.text()):
                return True
        return want in squash(self.text())

    def send(self, data: bytes):
        os.write(self.master, data)

    def finish(self):
        try:
            os.killpg(self.proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        self.proc.wait(timeout=5)
        os.close(self.master)


def run_kg(kg, home, *args):
    r = subprocess.run([kg, *args], env={**os.environ, "HOME": home},
                       capture_output=True, text=True, timeout=30)
    if r.returncode != 0:
        raise RuntimeError(f"kg {' '.join(args)} failed: {r.stdout} {r.stderr}")
    return r


def main():
    ap = argparse.ArgumentParser(description="kg-tui real PTY smoke")
    ap.add_argument("--kg", required=True)
    ap.add_argument("--tui", required=True)
    ap.add_argument("--transcript", default=None)
    ap.add_argument("--timeout", type=float, default=30.0)
    args = ap.parse_args()

    results = []

    def check(name, ok, detail=""):
        results.append((name, ok))
        print(f"{'PASS' if ok else 'FAIL'}: {name}" + (f" ({detail})" if detail else ""), flush=True)

    home = tempfile.mkdtemp(prefix="kg-pty-home-")
    transcript_path = args.transcript or os.path.join(home, "transcript.raw")
    session = None
    try:
        run_kg(args.kg, home, "create", "smoke")
        run_kg(args.kg, home, "graph", "smoke", "node", "add",
               "concept:refrigerator", "--type", "Concept",
               "--name", "Refrigerator",
               "--description", "Keeps food cold and fresh",
               "--fact", "Holds milk", "--source", "pty-smoke")
        run_kg(args.kg, home, "graph", "smoke", "node", "add",
               "concept:milk", "--type", "Concept", "--name", "Milk",
               "--description", "Dairy stored in the refrigerator",
               "--source", "pty-smoke")
        run_kg(args.kg, home, "graph", "smoke", "edge", "add",
               "concept:refrigerator", "HAS", "concept:milk")

        env = {**os.environ, "HOME": home, "TERM": "xterm-256color"}
        session = PtySession([args.tui, "smoke"], env)
        check("startup frame renders", session.wait_for("kg-tui", 10))

        for ch in "refrig":
            session.send(ch.encode())
            session.drain(0.05)
        check("search shows real result",
              session.wait_for("concept:refrigerator", args.timeout))
        check("detail pane shows description",
              session.wait_for_squash("Keeps food cold", 10))
        check("detail pane shows connections",
              session.wait_for("concept:milk", 10))

        # Sprint-12 contract: real score inspectable in the TUI.
        scoreish = re.search(r"(?i)score\D{0,12}\d|\b\d{3,4}\b", session.text())
        check("sprint12: real score displayed", scoreish is not None,
              scoreish.group(0) if scoreish else "no score token in transcript")

        # Sprint-12 contract: F5 reloads after an external writer.
        run_kg(args.kg, home, "graph", "smoke", "node", "add",
               "concept:freezer", "--type", "Concept", "--name", "Freezer",
               "--description", "Freezes food solid", "--source", "pty-smoke")
        session.send(b"\x1b")  # Esc clears query in current TUI
        session.drain(0.3)
        for ch in "freezer":
            session.send(ch.encode())
            session.drain(0.05)
        session.send(F5)
        check("sprint12: F5 reload shows external node",
              session.wait_for("concept:freezer", 10))

        session.send(b"q")
        # Drain concurrently while waiting: some platforms discard unread
        # pty output once the slave closes, so post-exit reads can miss
        # the final cleanup sequences.
        deadline = time.monotonic() + 5
        rc = None
        while time.monotonic() < deadline:
            session.drain(0.2)
            if session.proc.poll() is not None:
                rc = session.proc.returncode
                break
        session.drain(1.0)
        check("q quits with exit 0", rc == 0,
              f"rc={rc}" if rc is not None else "still running after 5s")
        check("terminal restoration: leave alternate screen",
              b"\x1b[?1049l" in session.raw)
        # Terminal line discipline (same pty pair via master fd) must be
        # back to canonical+echo after raw mode is disabled on exit.
        try:
            m = termios.tcgetattr(session.master)
            canon = bool(m[3] & termios.ICANON) and bool(m[3] & termios.ECHO)
            check("terminal restoration: termios canonical+echo", canon)
        except Exception as e:  # noqa: BLE001
            check("terminal restoration: termios canonical+echo", False, str(e))
    finally:
        if session is not None:
            with open(transcript_path, "wb") as f:
                f.write(session.raw)
            summary = [ln.strip() for ln in session.text().splitlines() if ln.strip()]
            print(f"transcript: {transcript_path} ({len(session.raw)} bytes)")
            print(f"transcript lines (last 15): {summary[-15:]}")
            session.finish()

    failed = [n for n, ok in results if not ok]
    print(f"RESULT: {len(results) - len(failed)}/{len(results)} checks pass"
          + (f"; FAILED: {failed}" if failed else ""))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
