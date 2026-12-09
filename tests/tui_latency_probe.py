#!/usr/bin/env python3
"""Measure kg-tui event -> next-frame latency on a 20k-node graph.

Not a CI gate (timing is host-dependent). Spawns the real kg-tui binary
on a pty, sends >=30 navigation/edit events, and times the arrival of the
first output chunk after each event. Prints p50/p95 and peak RSS of the
child. Target: p95 <= 100 ms on the measurement host.
"""

import argparse
import json
import os
import resource
import select
import statistics
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from tui_pty_smoke import PtySession  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kg", required=True)
    parser.add_argument("--tui", required=True)
    parser.add_argument("--nodes", type=int, default=20000)
    args = parser.parse_args()
    kg = os.path.abspath(args.kg)
    tui = os.path.abspath(args.tui)

    tmp = tempfile.mkdtemp(prefix="kg-tui-latency-")
    home = os.path.join(tmp, "home")
    work = os.path.join(tmp, "work")
    os.makedirs(home)
    os.makedirs(work)
    env = dict(os.environ)
    env["HOME"] = home
    env["TERM"] = "xterm-256color"

    nodes = []
    for i in range(args.nodes):
        nodes.append({
            "id": f"concept:n{i}",
            "type": "Concept",
            "name": f"node {i} queryterm",
            "properties": {
                "description": f"description {i} queryterm body",
                "domain_area": "probe",
                "provenance": "U",
                "confidence": 0.8,
                "created_at": "2026-01-01T00:00:00Z",
                "importance": 0.5,
                "key_facts": [f"fact {i} queryterm"],
                "alias": [],
                "valid_from": "",
                "valid_to": "",
            },
            "source_files": ["probe"],
        })
    payload = {
        "metadata": {
            "name": "big",
            "schema_version": 2,
            "version": "1.0",
            "description": "probe",
            "node_count": len(nodes),
            "edge_count": 0,
        },
        "nodes": nodes,
        "edges": [],
        "notes": [],
    }
    payload_path = os.path.join(work, "big.json")
    with open(payload_path, "w") as fh:
        json.dump(payload, fh)
    subprocess.run([kg, "create", "big"], env=env, cwd=work, check=True,
                   capture_output=True, timeout=60)
    subprocess.run([kg, "graph", "big", "import-json", "--input", payload_path],
                   env=env, cwd=work, check=True, capture_output=True, timeout=120)

    session = PtySession([tui, "big"], env, work, rows=40, cols=120)
    samples = []
    try:
        session.wait_for("kg-tui", "initial frame")
        session.send(b"queryterm\r")
        session.wait_for("concept:n1", "first results")
        session.drain_until_quiet()
        # Keep the worker busy with a broad search submit + immediate nav keys.
        keys = [b"\x1b[B", b"\x1b[A", b"\x09", b"\x1b[B", b"\x1b[A", b"\x1b[5~", b"\x1b[6~"]
        for _ in range(5):
            for key in keys:
                before = len(session.buffer)
                t0 = time.monotonic()
                os.write(session.master, key)
                end = t0 + 5.0
                got = None
                while time.monotonic() < end:
                    ready, _, _ = select.select([session.master], [], [], 0.05)
                    if ready:
                        chunk = os.read(session.master, 65536)
                        if chunk:
                            session.buffer.extend(chunk)
                            if len(session.buffer) > before:
                                got = (time.monotonic() - t0) * 1000.0
                                break
                if got is not None:
                    samples.append(got)
        rss_kb = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
    finally:
        session.send(b"\x11")
        try:
            session.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            pass
        session.finish()

    if len(samples) < 30:
        print(f"only {len(samples)} samples collected", file=sys.stderr)
        return 1
    samples.sort()
    p50 = statistics.median(samples)
    p95 = samples[min(len(samples) - 1, int(0.95 * len(samples)))]
    print(f"events={len(samples)} p50_ms={p50:.1f} p95_ms={p95:.1f} max_ms={samples[-1]:.1f}")
    print(f"child_peak_rss_kb={rss_kb}")
    print("target_p95_le_100ms=" + ("PASS" if p95 <= 100 else "MISS"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
