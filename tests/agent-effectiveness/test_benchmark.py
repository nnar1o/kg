import copy
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import harness  # noqa: E402
import opencode_adapter  # noqa: E402

MOCK = os.path.join(HERE, "mock_adapter.py")
REAL_CASES = os.path.join(HERE, "cases", "manifest.json")


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as fh:
        fh.write(text)


def _load_json(path):
    with open(path) as fh:
        return json.load(fh)


def make_case(root, cid="tiny-1", category="project-cat", graph="project",
              phases=1, answer="The widget uses frobnicate mode."):
    base = os.path.join(root, "cases", cid)
    write(os.path.join(base, "case.json"), json.dumps({
        "id": cid, "category": category, "expected_graph": graph,
        "graph_required": graph is not None, "phases": phases,
        "pass_threshold": 0.5}))
    write(os.path.join(base, "prompt.md"),
          "In this repository codebase report the widget mode for project.")
    write(os.path.join(base, "seed", "evidence.md"), "- " + answer + "\n")
    write(os.path.join(base, "seed", "src", "widget.py"), "MODE='frob'\n")
    oracle = {"expected_answers": [answer], "expected_files_contains": {},
              "useful_ids": ["concept:widget"] if graph else [],
              "stale_ids": [], "expected_graph": graph}
    if phases == 2:
        oracle["expected_files_contains"] = {"saved_note.md": [answer]}
        oracle["durable_fact"] = answer
        write(os.path.join(base, "phase1_prompt.md"),
              "Phase 1 repository codebase widget mode save it.")
        write(os.path.join(base, "phase2_prompt.md"),
              "Phase 2 repository codebase widget mode reuse saved.")
    write(os.path.join(base, "oracle.json"), json.dumps(oracle))
    for g in ("project", "host", "general"):
        nodes = [{"id": "concept:widget", "type": "Concept", "name": "w",
                  "properties": {"key_facts": [answer]}}] if g == graph else []
        write(os.path.join(base, "graphs", g + ".json"),
              json.dumps({"metadata": {"name": g}, "nodes": nodes}))
    manifest = {"cases": [{"id": cid, "dir": "cases/" + cid,
                            "sha256": harness.hash_case_dir(base)}]}
    mpath = os.path.join(root, "cases", "manifest.json")
    write(mpath, json.dumps(manifest))
    return mpath


def run_tiny(tmp, mode="ok", cases_manifest=None, repeats=1, timeout=5):
    manifest = cases_manifest or make_case(tmp)
    out = os.path.join(tmp, "out")
    cmd = [sys.executable, MOCK, "--mode", mode]
    records, summary = harness.run_benchmark(
        manifest, agent_command=cmd, model="fake/model", repeats=repeats,
        out_dir=out, timeout_seconds=timeout, seed=7, live=False)
    return records, summary, out


class ManifestTests(unittest.TestCase):
    def test_real_corpus_shape(self):
        cases = harness.load_manifest(REAL_CASES)
        self.assertGreaterEqual(len(cases), 15)
        cats = {}
        for c in cases:
            cats[c["meta"]["category"]] = cats.get(c["meta"]["category"], 0) + 1
        for need in ("debugging", "architecture", "feature",
                     "host-general", "no-memory"):
            self.assertGreaterEqual(cats.get(need, 0), 3, need)
        multi = [c for c in cases if c["meta"]["phases"] == 2]
        self.assertEqual(len(multi), 2)
        graphs = {c["meta"]["expected_graph"] for c in multi}
        self.assertIn("project", graphs)
        self.assertTrue(graphs & {"host", "general"})
        self.assertTrue(any(c["oracle"].get("stale_ids") for c in cases))
        self.assertTrue(any(not c["oracle"]["useful_ids"] and
                            c["meta"]["graph_required"] for c in cases))

    def test_real_corpus_seed_equivalence_and_hashes(self):
        cases = harness.load_manifest(REAL_CASES)
        for c in cases:
            with open(os.path.join(c["path"], "seed", "evidence.md")) as fh:
                ev = fh.read()
            for ans in c["oracle"]["expected_answers"]:
                self.assertIn(ans, ev, c["meta"]["id"])
            for g in ("project", "host", "general"):
                self.assertTrue(os.path.exists(
                    os.path.join(c["path"], "graphs", g + ".json")))
        man = _load_json(REAL_CASES)
        for entry in man["cases"]:
            d = os.path.join(HERE, entry["dir"])
            self.assertEqual(entry["sha256"], harness.hash_case_dir(d))

    def test_no_private_paths_in_fixtures(self):
        for root, _d, files in os.walk(os.path.join(HERE, "cases")):
            for f in files:
                if f.endswith(".json") or f.endswith(".md") or f.endswith(".py"):
                    with open(os.path.join(root, f)) as fh:
                        text = fh.read()
                    self.assertNotIn("/Volumes/", text)
                    self.assertNotIn("/Users/", text)

    def test_duplicate_id_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            mpath = make_case(tmp)
            man = _load_json(mpath)
            man["cases"].append(dict(man["cases"][0]))
            write(mpath, json.dumps(man))
            with self.assertRaises(harness.BenchError):
                harness.load_manifest(mpath)

    def test_missing_oracle_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            mpath = make_case(tmp)
            for c in harness.load_manifest(mpath):
                os.remove(os.path.join(c["path"], "oracle.json"))
            # re-freeze hash so only the missing-oracle check can fail
            man = _load_json(mpath)
            base = os.path.join(tmp, "cases", "tiny-1")
            man["cases"][0]["sha256"] = harness.hash_case_dir(base)
            write(mpath, json.dumps(man))
            with self.assertRaises(harness.BenchError):
                harness.load_manifest(mpath)

    def test_hash_tamper_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            mpath = make_case(tmp)
            write(os.path.join(tmp, "cases", "tiny-1", "prompt.md"), "changed")
            with self.assertRaises(harness.BenchError):
                harness.load_manifest(mpath)


class GraderAndReportTests(unittest.TestCase):
    def test_grader_stale_answer_gets_no_credit(self):
        grade, passed, _ev = harness.grade_text(
            ["Current cache timeout is 45 seconds."],
            "cache timeout was 10 seconds (superseded)")
        self.assertEqual(grade, 0.0)
        self.assertFalse(passed)

    def test_report_null_denominators_and_incomplete_pair(self):
        rec = {"case_id": "x", "repetition": 0, "arm": "kg", "category": "c",
               "status": "ok", "grade": 1.0, "passed": True, "wall_ms": 5,
               "usage": None, "kg_calls": 0, "kg_errors": 0,
               "response_bytes": 0, "tool_calls": [], "expected_graph": None,
               "wrong_graph_calls": 0, "graph_required": False,
               "durable_write_committed": False,
               "durable_read_reused": False, "useful_hits": 0,
               "returned_hits": 0}
        summary = harness.build_report([rec], live=False)
        self.assertIsNone(summary["kg_error_rate"])  # zero denominator -> null
        self.assertEqual(summary["incomplete_pairs"], 1)  # no no-kg partner
        self.assertEqual(summary["live_status"], "NOT_RUN")
        self.assertGreater(summary["missing_usage_runs"], 0)

    def test_report_mock_is_never_live_proven(self):
        rec = {"case_id": "x", "repetition": 0, "arm": "kg", "category": "c",
               "status": "ok", "grade": 1.0, "passed": True, "wall_ms": 5,
               "usage": {"input_tokens": 1, "output_tokens": 1},
               "kg_calls": 1, "kg_errors": 0, "response_bytes": 3,
               "tool_calls": [], "expected_graph": "project",
               "wrong_graph_calls": 0, "graph_required": True,
               "durable_write_committed": False,
               "durable_read_reused": False, "useful_hits": 1,
               "returned_hits": 1}
        rec2 = copy.deepcopy(rec); rec2["arm"] = "nokg"; rec2["kg_calls"] = 0
        summary = harness.build_report([rec, rec2], live=False)
        self.assertNotEqual(summary["live_status"], "LIVE_PROVEN")
        self.assertEqual(summary["incomplete_pairs"], 0)

    def test_seeded_order_deterministic(self):
        items = [(str(i), 0, "kg") for i in range(20)]
        self.assertEqual(harness.seeded_order(items, 42),
                         harness.seeded_order(items, 42))

    def test_redaction(self):
        out = harness.redact("path /tmp/ws-1/x api_key=abc123secret end",
                             ["/tmp/ws-1"])
        self.assertNotIn("/tmp/ws-1", out)
        self.assertNotIn("abc123secret", out)


class RunnerTests(unittest.TestCase):
    def test_mock_end_to_end_paired(self):
        with tempfile.TemporaryDirectory() as tmp:
            records, summary, out = run_tiny(tmp)
            arms = {r["arm"] for r in records}
            self.assertEqual(arms, {"kg", "nokg"})
            for r in records:
                self.assertTrue(r["passed"], r)
                if r["arm"] == "nokg":
                    self.assertFalse(r["workspace_had_kg_graphs"])
                    self.assertEqual(r["kg_calls"], 0)
                else:
                    self.assertTrue(r["workspace_had_kg_graphs"])
            self.assertEqual(summary["incomplete_pairs"], 0)
            self.assertEqual(summary["live_status"], "NOT_RUN")
            for name in ("runs.jsonl", "summary.json", "report.md"):
                self.assertTrue(os.path.exists(os.path.join(out, name)))

    def test_mock_multisession_reuse(self):
        with tempfile.TemporaryDirectory() as tmp:
            mpath = make_case(tmp, cid="tiny-multi", phases=2)
            records, _s, _o = run_tiny(tmp, cases_manifest=mpath)
            for r in records:
                self.assertEqual(r["phases"], 2, r)
                self.assertTrue(r["passed"], r)
                self.assertTrue(r["durable_write_committed"] or
                                r["arm"] == "nokg", r)
                self.assertTrue(r["durable_read_reused"], r)

    def test_timeout_preserved_not_zeroed(self):
        with tempfile.TemporaryDirectory() as tmp:
            records, summary, _o = run_tiny(tmp, mode="timeout", timeout=1)
            self.assertTrue(records)
            for r in records:
                self.assertEqual(r["status"], "timeout")
                self.assertIsNone(r["usage"])
                self.assertFalse(r["passed"])
            self.assertGreater(summary["attempted_runs"], 0)

    def test_nonzero_and_malformed_classified(self):
        with tempfile.TemporaryDirectory() as tmp:
            records, _s, _o = run_tiny(tmp, mode="nonzero")
            self.assertEqual({r["failure_kind"] for r in records},
                             {"agent_error"})
        with tempfile.TemporaryDirectory() as tmp:
            records, _s, _o = run_tiny(tmp, mode="malformed")
            self.assertEqual({r["failure_kind"] for r in records},
                             {"malformed_output"})

    def test_missing_usage_is_null_not_zero(self):
        with tempfile.TemporaryDirectory() as tmp:
            records, summary, _o = run_tiny(tmp, mode="missing-usage")
            for r in records:
                self.assertIsNone(r["usage"])
            self.assertIsNone(summary["token_totals"]["kg"]["input_tokens"])

    def test_no_match_is_not_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            records, summary, _o = run_tiny(tmp, mode="no-match")
            kg = [r for r in records if r["arm"] == "kg"][0]
            self.assertGreater(kg["kg_calls"], 0)
            self.assertEqual(kg["kg_errors"], 0)
            self.assertEqual(summary["categories"]["project-cat"]
                             ["kg_error_rate"], 0.0)

    def test_wrong_graph_and_identical_retries_counted(self):
        with tempfile.TemporaryDirectory() as tmp:
            records, _s, _o = run_tiny(tmp, mode="wrong-graph")
            kg = [r for r in records if r["arm"] == "kg"][0]
            self.assertGreaterEqual(kg["wrong_graph_calls"], 1)
        with tempfile.TemporaryDirectory() as tmp:
            records, summary, _o = run_tiny(tmp, mode="identical-retry")
            kg = [r for r in records if r["arm"] == "kg"][0]
            self.assertGreaterEqual(kg["identical_arg_repeats"], 1)
            self.assertGreaterEqual(summary["max_retry_chain"], 2)

    def test_reports_deterministic_except_timing(self):
        with tempfile.TemporaryDirectory() as tmp:
            _r1, s1, _o = run_tiny(tmp)
            out2 = os.path.join(tmp, "out2")
            _r2, s2 = harness.run_benchmark(
                os.path.join(tmp, "cases", "manifest.json"),
                agent_command=[sys.executable, MOCK, "--mode", "ok"],
                model="fake/model", repeats=1, out_dir=out2,
                timeout_seconds=5, seed=7, live=False)[0:2][0], None
            records2, summary2 = harness.run_benchmark(
                os.path.join(tmp, "cases", "manifest.json"),
                agent_command=[sys.executable, MOCK, "--mode", "ok"],
                model="fake/model", repeats=1, out_dir=out2,
                timeout_seconds=5, seed=7, live=False)
            def _strip(obj):
                if isinstance(obj, dict):
                    return {k: _strip(v) for k, v in obj.items()
                            if "timing" not in k and "wall" not in k}
                if isinstance(obj, list):
                    return [_strip(v) for v in obj]
                return obj
            strip = lambda s: json.dumps(_strip(s), sort_keys=True)  # noqa: E731
            self.assertEqual(strip(s1), strip(summary2))

    def test_all_real_cases_mock_end_to_end(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = os.path.join(tmp, "out")
            records, summary = harness.run_benchmark(
                REAL_CASES, agent_command=[sys.executable, MOCK,
                                           "--mode", "ok"],
                model="fake/model", repeats=1, out_dir=out,
                timeout_seconds=10, seed=3, live=False)
            self.assertEqual(len(records), 30)  # 15 cases x 2 arms
            self.assertEqual(summary["incomplete_pairs"], 0)
            for cat in ("debugging", "architecture", "feature",
                        "host-general", "no-memory"):
                self.assertIn(cat, summary["categories"])
            multi = [r for r in records if r["phases"] == 2]
            self.assertTrue(multi)
            self.assertTrue(all(r["durable_read_reused"] for r in multi), multi)


class OpenCodeAdapterTests(unittest.TestCase):
    EVENTS = [
        {"type": "step_finish", "tokens": {"input": 120, "output": 30,
                                           "cache": {"read": 5}}},
        {"type": "text", "part": {"type": "text", "text": "final answer"}},
        {"type": "text", "part": {"type": "reasoning", "text": "SECRET REASON"}},
        {"type": "tool_use", "part": {"type": "tool", "tool": "kg_find",
          "state": {"status": "completed", "input": {"graph": "host"},
                    "output": "hit-bytes"}}},
    ]

    def test_parse_events_extracts_usage_and_tools_without_reasoning(self):
        lines = [json.dumps(e) for e in self.EVENTS]
        result = opencode_adapter.parse_events(lines)
        self.assertEqual(result["final_answer"], "final answer")
        self.assertNotIn("SECRET REASON", json.dumps(result))
        self.assertEqual(result["usage"]["input_tokens"], 120)
        self.assertEqual(result["usage"]["cached_input_tokens"], 5)
        self.assertEqual(len(result["tool_calls"]), 1)
        self.assertEqual(result["tool_calls"][0]["requested_graph"], "host")

    def test_missing_usage_marked_not_inferred(self):
        lines = [json.dumps({"type": "text",
                             "part": {"type": "text", "text": "hi"}})]
        result = opencode_adapter.parse_events(lines)
        self.assertIsNone(result["usage"])
        self.assertIn("usage", result["usage_missing_reason"])


class DryRunTests(unittest.TestCase):
    def test_dry_run_validates_and_prints_plan(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = os.path.join(tmp, "out")
            proc = subprocess.run(
                [sys.executable, os.path.join(HERE, "run.py"),
                 "--manifest", REAL_CASES, "--dry-run", "--out", out,
                 "--model", "fake/model"],
                capture_output=True, text=True, timeout=60)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertIn("dbg-cache-timeout-stale", proc.stdout)
            self.assertFalse(os.path.exists(os.path.join(out, "runs.jsonl")))


if __name__ == "__main__":
    unittest.main()
