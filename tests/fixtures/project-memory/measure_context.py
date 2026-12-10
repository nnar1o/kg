#!/usr/bin/env python3
"""Measure actual CLI/MCP output UTF-8 byte sizes (task 11.5).

For every positive golden query in the three project-memory corpora, run:
- CLI compact text  (kg graph <g> node find <q>)
- CLI full text     (--full)
- CLI compact json  (--json)
- CLI full json     (--full --json)
- MCP compact wire  (tools/call kg, script "find <q>")
- MCP full wire     (script "find <q> --full")
- typed MCP kg_find limit 5 detail compact, default 1200 byte budget
- typed MCP kg_find limit 5 detail full, default 1200 byte budget
- typed MCP kg_find limit 5 detail compact, unbudgeted 16384 reference page

Records actual UTF-8 byte lengths (never token estimates) and evidence
coverage. Typed rows separate the complete `result` object (the budget unit,
text + structuredContent + isError) from the full JSON-RPC wire line; the
serialized result bytes are not token counts and no tokenizer is used.

Writes context-size.json next to this file.
"""
import json, os, shutil, statistics, subprocess, tempfile, pathlib

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent.parent
KG = str(ROOT / "target/debug/kg")
KGM = str(ROOT / "target/debug/kg-mcp")
CORPORA = ["architecture", "debugging", "decisions"]


def median(xs):
    return statistics.median(xs) if xs else 0


def percentile(xs, p):
    xs = sorted(xs)
    return xs[min(len(xs) - 1, round(p / 100 * (len(xs) - 1)))] if xs else 0


def result_bytes(result):
    return len(json.dumps(result, separators=(",", ":"), ensure_ascii=False).encode("utf-8"))


def hit_ids(result):
    hits = result.get("structuredContent", {}).get("hits", [])
    return [h.get("id") for h in hits if h.get("id")]


def run_mcp(graph_name, queries, home):
    env = dict(os.environ); env["HOME"] = home
    p = subprocess.Popen([KGM], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=env)

    def send(obj):
        p.stdin.write(json.dumps(obj) + "\n"); p.stdin.flush()
        return p.stdout.readline()

    send({"jsonrpc": "2.0", "id": 1, "method": "initialize",
          "params": {"protocolVersion": "2024-11-05", "capabilities": {},
                     "clientInfo": {"name": "measure", "version": "0"}}})
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
    p.stdin.flush()
    out = {}
    for q in queries:
        entry = {}
        for label, script in [("compact", f"find {q}"), ("full", f"find {q} --full")]:
            r = send({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                      "params": {"name": "kg", "arguments": {"graph": graph_name, "script": script}}})
            entry[label] = len(r.encode("utf-8"))
        for label, detail, budget in [("typed_compact", "compact", None),
                                      ("typed_full", "full", None),
                                      ("typed_reference", "compact", 16384)]:
            arguments = {"graph": graph_name, "query": q, "limit": 5, "detail": detail}
            if budget is not None:
                arguments["budget_bytes"] = budget
            r = send({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                      "params": {"name": "kg_find", "arguments": arguments}})
            doc = json.loads(r)
            entry[label + "_wire_bytes"] = len(r.encode("utf-8"))
            entry[label + "_result_bytes"] = result_bytes(doc["result"])
            entry[label + "_ids"] = hit_ids(doc["result"])
        out[q] = entry
    p.stdin.close()
    p.wait(timeout=10)
    return out


def cli_bytes(home, graph_name, query, extra):
    env = dict(os.environ); env["HOME"] = home
    args = [KG, "graph", graph_name, "node", "find", query, "--limit", "5"] + extra
    r = subprocess.run(args, cwd=home, env=env, capture_output=True)
    return r.stdout


results = {}
all_cli_compact, all_cli_full = [], []
all_cli_compact_json, all_cli_full_json = [], []
all_mcp_compact, all_mcp_full = [], []
all_typed_compact, all_typed_full = [], []
all_typed_compact_wire, all_typed_full_wire = [], []
typed_qualifying = typed_covered = typed_hit5 = typed_cases = 0

for corpus in CORPORA:
    d = ROOT / "tests/fixtures/project-memory" / corpus
    graph = json.load(open(d / "graph.json"))
    golden = json.load(open(d / "golden.json"))
    name = graph["metadata"]["name"]
    tmp = tempfile.mkdtemp()
    os.makedirs(os.path.join(tmp, ".kg", "graphs"))
    shutil.copy(d / "graph.json", os.path.join(tmp, ".kg", "graphs", name + ".json"))

    queries = [c["query"] for c in golden["cases"]]
    mcp = run_mcp(name, queries, tmp)

    rows = []
    for c in golden["cases"]:
        q = c["query"]
        compact = cli_bytes(tmp, name, q, ["--mode", "hybrid"])
        full = cli_bytes(tmp, name, q, ["--mode", "hybrid", "--full"])
        cj = cli_bytes(tmp, name, q, ["--mode", "hybrid", "--json"])
        fj = cli_bytes(tmp, name, q, ["--mode", "hybrid", "--full", "--json"])
        # evidence coverage from compact json
        try:
            doc = json.loads(cj.decode("utf-8"))
            returned = []
            for node in doc.get("queries", [{}])[0].get("nodes", []):
                returned.append(node.get("node", {}).get("id", ""))
            returned = [r for r in returned if r]
        except Exception:
            returned = []
        expected = c["expected"]
        covered = sum(1 for e in expected if e in returned)
        coverage = covered / len(expected) if expected else 1.0
        typed_compact_ids = mcp[q]["typed_compact_ids"]
        typed_reference_ids = mcp[q]["typed_reference_ids"]
        reference_has_expected = any(e in typed_reference_ids for e in expected)
        typed_has_expected = any(e in typed_compact_ids for e in expected)
        typed_cases += 1
        typed_hit5 += 1 if typed_has_expected else 0
        if reference_has_expected:
            typed_qualifying += 1
            typed_covered += 1 if typed_has_expected else 0
        row = {
            "query": q, "expected_count": len(expected), "returned_count": len(returned),
            "evidence_coverage": round(coverage, 4),
            "cli_compact_bytes": len(compact), "cli_full_bytes": len(full),
            "cli_compact_json_bytes": len(cj), "cli_full_json_bytes": len(fj),
            "mcp_compact_wire_bytes": mcp[q]["compact"], "mcp_full_wire_bytes": mcp[q]["full"],
            "typed_compact_result_bytes": mcp[q]["typed_compact_result_bytes"],
            "typed_full_result_bytes": mcp[q]["typed_full_result_bytes"],
            "typed_compact_wire_bytes": mcp[q]["typed_compact_wire_bytes"],
            "typed_full_wire_bytes": mcp[q]["typed_full_wire_bytes"],
            "typed_reference_requests_expected": reference_has_expected,
            "typed_compact_transmits_expected": typed_has_expected,
        }
        rows.append(row)
        all_cli_compact.append(len(compact)); all_cli_full.append(len(full))
        all_cli_compact_json.append(len(cj)); all_cli_full_json.append(len(fj))
        all_mcp_compact.append(mcp[q]["compact"]); all_mcp_full.append(mcp[q]["full"])
        all_typed_compact.append(mcp[q]["typed_compact_result_bytes"])
        all_typed_full.append(mcp[q]["typed_full_result_bytes"])
        all_typed_compact_wire.append(mcp[q]["typed_compact_wire_bytes"])
        all_typed_full_wire.append(mcp[q]["typed_full_wire_bytes"])

    def med(key):
        return median([r[key] for r in rows])

    results[corpus] = {
        "graph": name, "queries": len(rows),
        "cli_compact_median_bytes": med("cli_compact_bytes"),
        "cli_full_median_bytes": med("cli_full_bytes"),
        "cli_compact_json_median_bytes": med("cli_compact_json_bytes"),
        "cli_full_json_median_bytes": med("cli_full_json_bytes"),
        "mcp_compact_median_wire_bytes": med("mcp_compact_wire_bytes"),
        "mcp_full_median_wire_bytes": med("mcp_full_wire_bytes"),
        "typed_compact_median_result_bytes": med("typed_compact_result_bytes"),
        "typed_full_median_result_bytes": med("typed_full_result_bytes"),
        "typed_compact_median_wire_bytes": med("typed_compact_wire_bytes"),
        "typed_full_median_wire_bytes": med("typed_full_wire_bytes"),
        "median_evidence_coverage": round(median([r["evidence_coverage"] for r in rows]), 4),
        "rows": rows,
    }
    shutil.rmtree(tmp)

out = {
    "note": "Actual UTF-8 byte counts only; no token claims and no tokenizer dependency. MCP wire bytes are full JSON-RPC response lines. Typed result bytes are the complete tools/call result object (text mirror + structuredContent + isError), the unit bounded by budget_bytes.",
    "byte_metric": "utf8_bytes",
    "corpora": results,
    "overall": {
        "cli_compact_median_bytes": median(all_cli_compact),
        "cli_full_median_bytes": median(all_cli_full),
        "cli_compact_lt_full": median(all_cli_compact) < median(all_cli_full),
        "cli_compact_json_median_bytes": median(all_cli_compact_json),
        "cli_full_json_median_bytes": median(all_cli_full_json),
        "cli_compact_json_lt_full": median(all_cli_compact_json) < median(all_cli_full_json),
        "mcp_compact_median_wire_bytes": median(all_mcp_compact),
        "mcp_full_median_wire_bytes": median(all_mcp_full),
        "mcp_compact_lt_full": median(all_mcp_compact) < median(all_mcp_full),
        "typed_compact_result_median_bytes": median(all_typed_compact),
        "typed_compact_result_p95_bytes": percentile(all_typed_compact, 95),
        "typed_compact_result_max_bytes": max(all_typed_compact) if all_typed_compact else 0,
        "typed_full_result_median_bytes": median(all_typed_full),
        "typed_full_result_p95_bytes": percentile(all_typed_full, 95),
        "typed_full_result_max_bytes": max(all_typed_full) if all_typed_full else 0,
        "typed_compact_wire_median_bytes": median(all_typed_compact_wire),
        "typed_full_wire_median_bytes": median(all_typed_full_wire),
        "typed_default_result_cap_bytes": 1200,
        "typed_conditional_identity_coverage": round(typed_covered / typed_qualifying, 4) if typed_qualifying else None,
        "typed_conditional_cases": typed_qualifying,
        "typed_hit_at_5": round(typed_hit5 / typed_cases, 4) if typed_cases else None,
        "typed_cases": typed_cases,
        "tokens_measured": False,
    },
}
path = ROOT / "tests/fixtures/project-memory/context-size.json"
path.write_text(json.dumps(out, indent=2) + "\n")
print("overall:", out["overall"])
for c, v in results.items():
    print(c, "cli compact/full medians:", v["cli_compact_median_bytes"], v["cli_full_median_bytes"], "coverage:", v["median_evidence_coverage"])
    print(c, "typed result medians compact/full:", v["typed_compact_median_result_bytes"], v["typed_full_median_result_bytes"])
