#!/usr/bin/env python3
"""Measure real CLI and MCP find latency on fixed synthetic graphs.

Usage:
  measure_cli_mcp.py --kg <path-to-kg> --mcp <path-to-kg-mcp> \
      --graphs-dir <dir with g1000.json g10000.json g20000.json> \
      --samples 30 --out <output.json> [--skip-cli] [--skip-mcp]
"""
import argparse
import json
import os
import statistics
import subprocess
import sys
import threading
import time

QUERIES = ["cache", "storage index"]
MODES = ["fuzzy", "bm25", "hybrid"]
SIZES = [1000, 10000, 20000]


def pct(samples, q):
    if not samples:
        return None
    s = sorted(samples)
    idx = min(len(s) - 1, max(0, int(round(q * (len(s) - 1)))))
    return s[idx]


def summarize(samples_ms):
    return {
        "n": len(samples_ms),
        "median_ms": round(statistics.median(samples_ms), 3) if samples_ms else None,
        "p95_ms": round(pct(samples_ms, 0.95), 3) if samples_ms else None,
        "min_ms": round(min(samples_ms), 3) if samples_ms else None,
        "max_ms": round(max(samples_ms), 3) if samples_ms else None,
    }


def measure_cli(kg, graphs_dir, samples):
    results = {}
    env = dict(os.environ)
    env["HOME"] = graphs_dir
    for size in SIZES:
        graph_path = os.path.join(graphs_dir, f"g{size}.json")
        results[str(size)] = {}
        for mode in MODES:
            for query in QUERIES:
                key = f"{mode}:{query}"
                times_ms = []
                out_bytes = None
                rss_samples = []
                for i in range(samples):
                    args = [
                        kg, "graph", graph_path, "node", "find", query,
                        "--mode", mode, "--limit", "5", "--json",
                    ]
                    start = time.perf_counter()
                    proc = subprocess.run(args, capture_output=True, env=env, cwd=graphs_dir)
                    elapsed_ms = (time.perf_counter() - start) * 1000.0
                    if proc.returncode != 0:
                        print(f"CLI failed size={size} {key}: {proc.stderr[:300]!r}", file=sys.stderr)
                        continue
                    times_ms.append(elapsed_ms)
                    out_bytes = len(proc.stdout)
                    # Sample RSS on the first 5 warm runs via /usr/bin/time -l equivalent:
                    # use resource module cumulative max instead (cheap approximation).
                    if i == 0:
                        import resource
                        rss_samples.append(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)
                results[str(size)][key] = {
                    **summarize(times_ms[1:] if len(times_ms) > 1 else times_ms),
                    "first_run_ms": round(times_ms[0], 3) if times_ms else None,
                    "cold_definition": "first invocation after binary start (process spawn + graph load + query)",
                    "output_bytes": out_bytes,
                    "peak_child_rss_kb": rss_samples[0] if rss_samples else None,
                }
                print(f"CLI size={size} mode={mode} q={query!r} median={results[str(size)][key]['median_ms']}ms p95={results[str(size)][key]['p95_ms']}ms bytes={out_bytes}", file=sys.stderr)
    return results


class McpSession:
    def __init__(self, mcp_bin, cwd):
        env = dict(os.environ)
        env["HOME"] = cwd
        env["USERPROFILE"] = cwd
        self.proc = subprocess.Popen(
            [mcp_bin], cwd=cwd, env=env,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            text=True, bufsize=1,
        )
        self.next_id = 1
        self._reader_lines = []
        self._lock = threading.Lock()
        self._thread = threading.Thread(target=self._read_loop, daemon=True)
        self._thread.start()
        self.request("initialize", {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "kg-perf-measure", "version": "1.0.0"},
        })
        self.notify("notifications/initialized", None)

    def _read_loop(self):
        for line in self.proc.stdout:
            with self._lock:
                self._reader_lines.append(line)

    def _pop_response(self, want_id, timeout_s=120.0):
        deadline = time.time() + timeout_s
        while time.time() < deadline:
            with self._lock:
                for idx, line in enumerate(self._reader_lines):
                    line = line.strip()
                    if not line:
                        continue
                    try:
                        msg = json.loads(line)
                    except json.JSONDecodeError:
                        continue
                    if msg.get("id") == want_id and "result" in msg or (msg.get("id") == want_id and "error" in msg):
                        del self._reader_lines[idx]
                        return msg
            time.sleep(0.002)
        raise TimeoutError(f"no response for id={want_id}")

    def _send(self, payload):
        line = json.dumps(payload) + "\n"
        self.proc.stdin.write(line)
        self.proc.stdin.flush()

    def request(self, method, params=None):
        rid = self.next_id
        self.next_id += 1
        req = {"jsonrpc": "2.0", "id": rid, "method": method}
        if params is not None:
            req["params"] = params
        self._send(req)
        return self._pop_response(rid)

    def notify(self, method, params=None):
        req = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            req["params"] = params
        self._send(req)

    def call_kg(self, graph, script):
        return self.request("tools/call", {
            "name": "kg",
            "arguments": {"graph": graph, "script": script},
        })

    def rss_kb(self):
        try:
            out = subprocess.run(["ps", "-o", "rss=", "-p", str(self.proc.pid)],
                                 capture_output=True, text=True, timeout=5)
            return int(out.stdout.strip())
        except Exception:
            return None

    def close(self):
        try:
            self.proc.stdin.close()
        except Exception:
            pass
        try:
            self.proc.wait(timeout=5)
        except Exception:
            self.proc.kill()


def measure_mcp(mcp_bin, graphs_dir, samples):
    results = {}
    for size in SIZES:
        graph_path = os.path.join(graphs_dir, f"g{size}.json")
        results[str(size)] = {}
        session = McpSession(mcp_bin, graphs_dir)
        try:
            for mode in MODES:
                for query in QUERIES:
                    key = f"{mode}:{query}"
                    script = f"node find {query} --mode {mode} --limit 5 --json"
                    times_ms = []
                    resp_bytes = None
                    errors = 0
                    for _ in range(samples):
                        start = time.perf_counter()
                        resp = session.call_kg(graph_path, script)
                        elapsed_ms = (time.perf_counter() - start) * 1000.0
                        text = ""
                        try:
                            text = resp["result"]["content"][0]["text"]
                        except Exception:
                            errors += 1
                        times_ms.append(elapsed_ms)
                        resp_bytes = len(text.encode("utf-8")) if text else resp_bytes
                    results[str(size)][key] = {
                        **summarize(times_ms[1:] if len(times_ms) > 1 else times_ms),
                        "first_request_ms": round(times_ms[0], 3) if times_ms else None,
                        "cold_definition": "first tools/call after spawn (includes any graph load/index build)",
                        "output_bytes": resp_bytes,
                        "errors": errors,
                    }
                    print(f"MCP size={size} mode={mode} q={query!r} median={results[str(size)][key]['median_ms']}ms p95={results[str(size)][key]['p95_ms']}ms bytes={resp_bytes}", file=sys.stderr)
            results[str(size)]["_server_rss_kb"] = session.rss_kb()
        finally:
            session.close()
    return results


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kg", required=True)
    ap.add_argument("--mcp", required=True)
    ap.add_argument("--graphs-dir", required=True)
    ap.add_argument("--samples", type=int, default=30)
    ap.add_argument("--out", required=True)
    ap.add_argument("--skip-cli", action="store_true")
    ap.add_argument("--skip-mcp", action="store_true")
    args = ap.parse_args()

    report = {
        "samples_per_query": args.samples,
        "queries": QUERIES,
        "modes": MODES,
        "sizes": SIZES,
        "edges_per_node": 5,
        "notes_per_node": 0,
        "limit": 5,
    }
    if not args.skip_cli:
        report["cli"] = measure_cli(args.kg, args.graphs_dir, args.samples)
    if not args.skip_mcp:
        report["mcp"] = measure_mcp(args.mcp, args.graphs_dir, args.samples)

    with open(args.out, "w") as fh:
        json.dump(report, fh, indent=2)
    print(f"wrote {args.out}", file=sys.stderr)


if __name__ == "__main__":
    main()
