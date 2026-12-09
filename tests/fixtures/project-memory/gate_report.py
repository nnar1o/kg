#!/usr/bin/env python3
"""Generate per-query gate results for the project-memory corpora (11.9).

Runs the built `kg` CLI (ranked find, k=5) for every golden case and every
no-match query in all three corpora x {fuzzy,bm25,hybrid}, plus the
`baseline` aggregate per corpus/mode. Writes gate-results.json next to this
script. Reproduce:

  cargo build --locked
  python3 tests/fixtures/project-memory/gate_report.py [path-to-kg-binary]
"""
import json, os, pathlib, subprocess, sys, tempfile

HERE = pathlib.Path(__file__).resolve().parent
KG = sys.argv[1] if len(sys.argv) > 1 else str(HERE.parent.parent.parent / "target/debug/kg")
MODES = ["fuzzy", "bm25", "hybrid"]


def find_ids(env, cwd, graph, query, mode, limit=5):
    r = subprocess.run([KG, "graph", graph, "node", "find", query,
                        "--mode", mode, "--limit", str(limit), "--json"],
                       cwd=cwd, env=env, capture_output=True, text=True)
    if r.returncode != 0:
        return []
    doc = json.loads(r.stdout)
    nodes = doc.get("queries", [{}])[0].get("nodes", [])
    return [n["node"]["id"] for n in nodes]


def baseline(env, cwd, graph, golden_path, mode):
    r = subprocess.run([KG, "graph", graph, "baseline", "--golden", golden_path,
                        "--mode", mode, "--find-limit", "5", "--json"],
                       cwd=cwd, env=env, capture_output=True, text=True)
    return json.loads(r.stdout)["golden"]


def main():
    out = {"note": "11.9 gate evidence: per-query ranked-find results (k=5) and baseline aggregates",
           "kg": KG, "corpora": {}}
    with tempfile.TemporaryDirectory() as td:
        env = dict(os.environ, HOME=td)
        root = pathlib.Path(td) / ".kg/graphs"
        root.mkdir(parents=True)
        for corpus in ["architecture", "debugging", "decisions"]:
            d = HERE / corpus
            graph_doc = json.loads((d / "graph.json").read_text())
            name = graph_doc["metadata"]["name"]
            (root / f"{name}.json").write_text((d / "graph.json").read_text())
            golden = json.loads((d / "golden.json").read_text())
            entry = {"aggregate": {}, "per_query": []}
            for mode in MODES:
                entry["aggregate"][mode] = baseline(env, td, name, str(d / "golden.json"), mode)
                for case in golden["cases"]:
                    ids = find_ids(env, td, name, case["query"], mode)
                    exp = case["expected"]
                    rank = next((i + 1 for i, x in enumerate(ids) if x in exp), None)
                    entry["per_query"].append({
                        "case": case["id"], "kind": case["kind"], "query": case["query"],
                        "mode": mode, "expected": exp, "top": ids[:5],
                        "first_expected_rank": rank,
                        "reciprocal_rank": (1.0 / rank if rank else 0.0),
                        "hit_at_5": rank is not None})
                for neg in golden.get("no_match", []):
                    q = neg["query"] if isinstance(neg, dict) else neg
                    case_id = neg.get("id") if isinstance(neg, dict) else None
                    ids = find_ids(env, td, name, q, mode)
                    entry["per_query"].append({
                        "case": case_id, "kind": "no_match", "query": q, "mode": mode,
                        "expected": [], "top": ids[:5], "first_expected_rank": None,
                        "reciprocal_rank": 0.0, "hit_at_5": False})
            out["corpora"][corpus] = entry
    dest = HERE / "gate-results.json"
    dest.write_text(json.dumps(out, ensure_ascii=False, indent=1) + "\n")
    for corpus, e in out["corpora"].items():
        for mode, a in e["aggregate"].items():
            print(f"{corpus}/{mode}: hit={a['hit_rate']:.3f} mrr={a['mrr']:.4f} "
                  f"ndcg={a['ndcg_at_k']:.4f} prec={a['precision_at_k']:.4f} "
                  f"rec={a['recall_at_k']:.4f} fp={a['false_positives']}")
    print(f"wrote {dest}")


if __name__ == "__main__":
    main()
