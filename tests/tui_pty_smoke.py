#!/usr/bin/env python3
"""Real-binary PTY smoke for kg-tui (Linux CI gate).

Uses only the Python standard library (pty/termios/select/subprocess).
Spawns the built kg-tui binary on a pty, types a query containing 'q',
checks the expected (CLI-derived) hit/score, opens Score (F4), mutates
the fixture through the real CLI while the TUI is open, forces a reload
(F5), then quits with Ctrl+Q and verifies termios restoration.

Deadlines: 10s per step, 60s overall. On failure a bounded transcript is
printed. No sleeps are used as a correctness oracle; all waits poll the
pty with select() against an accumulated buffer.
"""

import argparse
import fcntl
import hashlib
import json
import os
import pty
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time

STEP_DEADLINE = 10.0
OVERALL_DEADLINE = 60.0
TRANSCRIPT_LIMIT = 200_000


def set_winsize(fd, rows, cols):
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))


def run_cli(kg, env, cwd, *args):
    result = subprocess.run(
        [kg, "graph", "smoke", *args],
        env=env,
        cwd=cwd,
        capture_output=True,
        text=True,
        timeout=30,
    )
    if result.returncode != 0:
        raise RuntimeError(f"kg {' '.join(args)} failed: {result.stdout} {result.stderr}")
    return result.stdout


def expected_hit(kg, env, cwd, query):
    out = run_cli(kg, env, cwd, "node", "find", query, "--limit", "20", "--json")
    data = json.loads(out)
    node = data["queries"][0]["nodes"][0]["node"]
    score = data["queries"][0]["nodes"][0]["score"]
    return node["id"], score


def file_digest(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        h.update(fh.read())
    return h.hexdigest()


class PtySession:
    def __init__(self, argv, env, cwd, rows=40, cols=120):
        self.master, self.slave = pty.openpty()
        set_winsize(self.slave, rows, cols)
        self.termios_before = termios.tcgetattr(self.slave)
        self.proc = subprocess.Popen(
            argv,
            stdin=self.slave,
            stdout=self.slave,
            stderr=self.slave,
            env=env,
            cwd=cwd,
            close_fds=True,
        )
        self.buffer = bytearray()
        self.deadline = time.monotonic() + OVERALL_DEADLINE

    def text(self):
        return bytes(self.buffer).decode("utf-8", errors="replace")

    def wait_for(self, needles, what, step_deadline=STEP_DEADLINE):
        if isinstance(needles, str):
            needles = [needles]
        end = min(time.monotonic() + step_deadline, self.deadline)
        while time.monotonic() < end:
            text = self.text()
            if all(n in text for n in needles):
                return text
            remaining = end - time.monotonic()
            ready, _, _ = select.select([self.master], [], [], min(0.2, max(0.0, remaining)))
            if ready:
                try:
                    chunk = os.read(self.master, 65536)
                except OSError:
                    chunk = b""
                if chunk:
                    self.buffer.extend(chunk)
                    if len(self.buffer) > TRANSCRIPT_LIMIT:
                        del self.buffer[: len(self.buffer) - TRANSCRIPT_LIMIT]
                elif self.proc.poll() is not None:
                    break
        raise TimeoutError(
            f"timed out waiting for {what}: {needles!r}\n--- bounded transcript (tail) ---\n"
            + self.text()[-4000:]
        )

    def send(self, data: bytes):
        os.write(self.master, data)

    def drain_until_quiet(self, quiet=0.5, max_wait=STEP_DEADLINE):
        end = time.monotonic() + max_wait
        last = time.monotonic()
        while time.monotonic() < end:
            ready, _, _ = select.select([self.master], [], [], 0.1)
            if ready:
                try:
                    chunk = os.read(self.master, 65536)
                except OSError:
                    chunk = b""
                if chunk:
                    self.buffer.extend(chunk)
                    last = time.monotonic()
                    continue
            if time.monotonic() - last >= quiet:
                return

    def finish(self):
        try:
            if self.proc.poll() is None:
                self.proc.send_signal(signal.SIGTERM)
                try:
                    self.proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    self.proc.kill()
                    self.proc.wait(timeout=5)
        finally:
            for fd in (self.master, self.slave):
                try:
                    os.close(fd)
                except OSError:
                    pass


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kg", required=True, help="path to built kg binary")
    parser.add_argument("--tui", required=True, help="path to built kg-tui binary")
    args = parser.parse_args()
    kg = os.path.abspath(args.kg)
    tui = os.path.abspath(args.tui)

    tmp = tempfile.mkdtemp(prefix="kg-tui-pty-")
    home = os.path.join(tmp, "home")
    work = os.path.join(tmp, "work")
    os.makedirs(home)
    os.makedirs(work)
    env = dict(os.environ)
    env["HOME"] = home
    env["TERM"] = "xterm-256color"
    env.pop("NO_COLOR", None)

    subprocess.run([kg, "create", "smoke"], env=env, cwd=work, check=True,
                   capture_output=True, text=True, timeout=30)
    run_cli(kg, env, work, "node", "add", "--type", "Concept", "--name", "query node",
            "--description", "query term alpha", "concept:alpha")
    run_cli(kg, env, work, "node", "add", "--type", "Concept", "--name", "distractor thing",
            "--description", "unrelated beta", "concept:beta")
    run_cli(kg, env, work, "edge", "add", "concept:alpha", "RELATED_TO", "concept:beta")

    expected_id, expected_score = expected_hit(kg, env, work, "query")
    assert expected_id == "concept:alpha", expected_id

    graphs_dir = os.path.join(home, ".kg", "graphs")
    graph_files = [os.path.join(graphs_dir, n) for n in os.listdir(graphs_dir)
                   if n.startswith("smoke.")]
    assert len(graph_files) == 1, graph_files
    graph_path = graph_files[0]
    digest_before = file_digest(graph_path)

    session = PtySession([tui, "smoke"], env, work)
    try:
        session.wait_for("kg-tui", "initial frame")
        # Type 'q' first: must be inserted as text, process must survive.
        session.send(b"q")
        session.drain_until_quiet()
        assert session.proc.poll() is None, "process exited after typing q"
        session.send(b"uery\r")
        session.wait_for([expected_id, str(expected_score)], "expected hit and score")
        assert session.proc.poll() is None
        # TUI itself must not modify primary bytes.
        assert file_digest(graph_path) == digest_before, "TUI modified the graph file"

        # Tab to Results, Enter to Details, F4 to Score.
        session.send(b"\t")
        session.drain_until_quiet()
        session.send(b"\r")
        session.wait_for("Detail", "details pane")
        session.send(b"\x1bOS")  # F4 in SS3 encoding
        session.wait_for(["Score", str(expected_score)], "score tab summary")

        # External writer while TUI is open, then F5 forces a full reload.
        run_cli(kg, env, work, "node", "add", "--type", "Concept", "--name", "query updated",
                "--description", "query term gamma", "concept:gamma")
        updated_id, _ = expected_hit(kg, env, work, "query")
        before_len = len(session.buffer)
        session.send(b"\x1b[15~")  # F5
        session.wait_for(updated_id if updated_id != expected_id else "concept:gamma",
                         "reloaded results after F5")

        session.send(b"\x11")  # Ctrl+Q
        rc = session.proc.wait(timeout=STEP_DEADLINE)
        session.drain_until_quiet(quiet=0.3, max_wait=2.0)
        assert rc == 0, f"exit code {rc}"
        text = session.text()
        assert "\x1b[?1049l" in text, "leave-alternate-screen sequence missing"
        termios_after = termios.tcgetattr(session.slave)
        assert termios_after == session.termios_before, (
            f"termios not restored:\nbefore={session.termios_before}\nafter={termios_after}"
        )
        _ = before_len
    finally:
        session.finish()
    print("kg-tui PTY smoke: PASS")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:  # noqa: BLE001 - smoke harness reports any failure
        print(f"kg-tui PTY smoke: FAIL: {exc}", file=sys.stderr)
        sys.exit(1)
