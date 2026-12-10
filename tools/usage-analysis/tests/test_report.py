"""Black-box tests for tools/usage-analysis/report.py (synthetic fixtures only).

Frozen main fixture (hand-calculated, see docs/usage-analysis.md):
window [2026-01-01, 2026-04-01), 16 valid calls: Jan 9 / Feb 0 / Mar 7,
12 ok / 3 error / 1 unknown-outcome, errors NOT_FOUND x2 + GRAPH_REQUIRED x1,
retries 3 (2 same-arg, 1 changed-arg), reuse 1/3 unique committed pairs,
KG-first: early 2, late 0, no-KG 1, subordinate excluded.
"""
import copy
import hashlib
import json
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve()
TOOL_DIR = HERE.parents[1]
REPORT = TOOL_DIR / "report.py"
EXAMPLE_MAPPING = TOOL_DIR / "example-mapping.json"

EVENT_COLS = ["call_uid", "sess", "seq", "ts_value", "tool", "result_status",
              "op", "err_class", "err_code", "arg_sha", "graph_name", "bucket",
              "all_pos", "all_count", "is_top", "out_len", "out_unit",
              "result_count", "returned_ids_json", "committed_ids_json",
              "client", "server", "model", "version"]


def ev(call, sess, seq, ts, tool="kg_find", status="ok", op="read", **kw):
    d = dict(call_uid=call, sess=sess, seq=seq, ts_value=ts, tool=tool,
             result_status=status, op=op, err_class=None, err_code=None,
             arg_sha=None, graph_name=None, bucket=None, all_pos=None,
             all_count=None, is_top=1, out_len=None, out_unit="chars",
             result_count=None, returned_ids_json=None,
             committed_ids_json=None, client=None, server=None, model=None,
             version=None)
    for k, v in kw.items():
        if k in ("returned_ids", "committed_ids"):
            d[k + "_json"] = json.dumps(v) if v is not None else None
        else:
            d[k] = v
    return d


def make_db(path, events, sessions=(), errors=(), firsts=()):
    Path(path).unlink(missing_ok=True)
    con = sqlite3.connect(str(path))
    con.execute("CREATE TABLE base_events (%s)" %
                ", ".join("%s" % c for c in EVENT_COLS))
    for e in events:
        con.execute("INSERT INTO base_events VALUES (%s)" %
                    ",".join("?" * len(EVENT_COLS)),
                    [e.get(c) for c in EVENT_COLS])
    con.execute("CREATE VIEW v_kg AS SELECT * FROM base_events")
    con.execute("CREATE TABLE base_sessions (sess, all_count_s, first_rank_s, is_top_s, bucket_s)")
    con.executemany("INSERT INTO base_sessions VALUES (?,?,?,?,?)", list(sessions))
    con.execute("CREATE VIEW v_session_kg AS SELECT * FROM base_sessions")
    con.execute("CREATE TABLE base_errors (call_uid, ts_value)")
    con.executemany("INSERT INTO base_errors VALUES (?,?)", list(errors))
    con.execute("CREATE VIEW v_errors AS SELECT * FROM base_errors")
    con.execute("CREATE TABLE base_firsts (sess, ts_value)")
    con.executemany("INSERT INTO base_firsts VALUES (?,?)", list(firsts))
    con.execute("CREATE VIEW v_kg_first AS SELECT * FROM base_firsts")
    con.commit()
    con.close()


def frozen_events():
    """Main frozen fixture. Secret-looking ids must never appear in outputs."""
    A, B, C = "sess-alpha-SECRET", "sess-beta-SECRET", "sess-child-SECRET"
    P, H = "proj-graph-secret", "host-graph-secret"
    D, X, E = "concept:secret-d", "concept:secret-x", "concept:secret-e"
    rows = [
        # Jan, session A (top-level, project, all_count=10, first pos 1)
        ev("c01", A, 1, "2026-01-01T00:00:00Z", out_len=100, arg_sha="h1",
           graph_name=P, bucket="project", all_pos=1, all_count=10,
           result_count=2, returned_ids=["concept:secret-a", "concept:secret-b"],
           client="opencode", version="v2"),
        ev("c02", A, 2, "2026-01-02T00:00:00Z", status="error", err_class="NOT_FOUND",
           out_len=8, arg_sha="h2", graph_name=P, bucket="project", all_pos=2,
           all_count=10, client="opencode", version="v2"),
        ev("c03", A, 3, "2026-01-03T00:00:00Z", status="error", err_class="NOT_FOUND",
           out_len=8, arg_sha="h2", graph_name=P, bucket="project", all_pos=3,
           all_count=10, client="opencode", version="v2"),
        ev("c04", A, 4, "2026-01-04T00:00:00Z", out_len=200, arg_sha="h3",
           graph_name=P, bucket="project", all_pos=4, all_count=10,
           result_count=1, returned_ids=["concept:secret-c"],
           client="opencode", version="v2"),
        ev("c05", A, 5, "2026-01-05T00:00:00Z", tool="kg_schema", op="meta",
           out_len=400, graph_name=P, bucket="project", all_pos=5, all_count=10,
           client="opencode", version="v2"),
        ev("c06", A, 6, "2026-01-06T00:00:00Z", tool="kg_node_add", op="write",
           out_len=30, graph_name=P, bucket="project", all_pos=6, all_count=10,
           committed_ids=[D], client="opencode", version="v2"),
        ev("c07", A, 7, "2026-01-07T00:00:00Z", tool="kg_node_add", op="write",
           out_len=30, graph_name=P, bucket="project", all_pos=7, all_count=10,
           committed_ids=[X], client="opencode", version="v2"),
        # Jan, session B reads: d on same graph (reuse), x on other graph (no)
        ev("c08", B, 1, "2026-01-20T00:00:00Z", out_len=70, graph_name=P,
           bucket="host", all_pos=2, all_count=6, result_count=1,
           returned_ids=[D], client="opencode", version="v1"),
        ev("c09", B, 2, "2026-01-21T00:00:00Z", out_len=60, graph_name=H,
           bucket="host", all_pos=3, all_count=6, result_count=1,
           returned_ids=[X], client="opencode", version="v1"),
        # Mar, session A: meta help + same-session read of d (excluded from reuse)
        ev("c10", A, 8, "2026-03-02T00:00:00Z", tool="kg_help", op="meta",
           out_len=600, graph_name=P, bucket="project", all_pos=7, all_count=10,
           client="opencode", version="v2"),
        ev("c11", A, 9, "2026-03-03T00:00:00Z", out_len=40, graph_name=P,
           bucket="project", all_pos=8, all_count=10, result_count=1,
           returned_ids=[D], client="opencode", version="v2"),
        # Mar, session B: graph_required error, unknown outcome, read, write e
        ev("c12", B, 3, "2026-03-10T00:00:00Z", status="error",
           err_class="GRAPH_REQUIRED", out_len=12, arg_sha="h9", graph_name=H,
           bucket="host", all_pos=4, all_count=6, client="opencode", version="v1"),
        ev("c13", B, 4, "2026-03-11T00:00:00Z", status="weird", arg_sha="h9",
           graph_name=H, bucket="host", all_pos=5, all_count=6,
           client="opencode", version="v1"),
        ev("c14", B, 5, "2026-03-12T00:00:00Z", out_len=90, graph_name=P,
           bucket="host", all_pos=6, all_count=6, result_count=1,
           returned_ids=["concept:secret-a"], client="opencode", version="v1"),
        ev("c15", B, 6, "2026-03-13T00:00:00Z", tool="kg_node_add", op="write",
           out_len=25, graph_name=H, bucket="host", all_pos=7, all_count=6,
           committed_ids=[E], client="opencode", version="v1"),
        # Mar, subordinate session C: excluded from KG-first eligibility
        ev("c16", C, 1, "2026-03-15T00:00:00Z", out_len=50, graph_name=P,
           bucket="project", all_pos=1, all_count=9, is_top=0, result_count=0,
           returned_ids=[], client="opencode", version=None),
        # duplicate of c01 (later ts) and out-of-window rows: must be excluded
        ev("c01", A, 99, "2026-01-15T00:00:00Z", out_len=999, graph_name=P,
           bucket="project", all_pos=9, all_count=10),
        ev("c17", A, 10, "2025-12-31T23:59:59Z", out_len=1, graph_name=P,
           bucket="project", all_pos=10, all_count=10),
        ev("c18", A, 11, "2026-04-01T00:00:00Z", out_len=1, graph_name=P,
           bucket="project", all_pos=11, all_count=10),
    ]
    sessions = [(A, 10, 1, 1, "project"), (B, 6, 2, 1, "host"),
                (C, 9, 1, 0, "project"), ("sess-nokg-SECRET", 8, None, 1, "general")]
    errors = [("c02", "2026-01-02T00:00:00Z"), ("c03", "2026-01-03T00:00:00Z"),
              ("c12", "2026-03-10T00:00:00Z")]
    firsts = [(A, "2026-01-01T00:00:00Z"), (B, "2026-01-20T00:00:00Z"),
              (C, "2026-03-15T00:00:00Z")]
    return rows, sessions, errors, firsts


class ReportCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.mapping = json.loads(EXAMPLE_MAPPING.read_text())
        self.map_path = self.root / "map.json"
        self.map_path.write_text(json.dumps(self.mapping))
        self.db = self.root / "kg_usage.db"
        self.out = self.root / "out"

    def run_report(self, expect_ok=True, mapping=None, db=None, out=None,
                   frm="2026-01-01", to="2026-04-01"):
        if mapping is not None:
            self.map_path.write_text(json.dumps(mapping))
        cmd = [sys.executable, "-I", str(REPORT), "--db", str(db or self.db),
               "--mapping", str(self.map_path), "--from", frm, "--to", to,
               "--out", str(out or self.out)]
        proc = subprocess.run(cmd, capture_output=True, text=True)
        if expect_ok:
            self.assertEqual(proc.returncode, 0, proc.stderr)
            data = json.loads((self.out / "usage-summary.json").read_text())
            md = (self.out / "usage-report.md").read_text()
            return data, md, proc
        return None, None, proc

    def frozen(self):
        rows, sessions, errors, firsts = frozen_events()
        make_db(self.db, rows, sessions, errors, firsts)


class FrozenFixtureTest(ReportCase):
    def test_exact_counts(self):
        self.frozen()
        data, md, _ = self.run_report()
        m = data["metrics"]
        calls = m["calls"]
        self.assertEqual(calls["total"], 16)
        self.assertEqual((calls["ok"], calls["error"], calls["unknown"]), (12, 3, 1))
        self.assertEqual(calls["ok_rate"], 0.75)
        self.assertEqual(calls["error_rate"], 0.1875)
        self.assertEqual(calls["by_tool"],
                         {"kg_find": 11, "kg_help": 1, "kg_node_add": 3, "kg_schema": 1})
        self.assertEqual(calls["by_operation"],
                         {"read": 11, "write": 3, "meta": 2, "legacy": 0, "other": 0, "unknown": 0})
        self.assertEqual(calls["error_classes"], {"GRAPH_REQUIRED": 1, "NOT_FOUND": 2})
        self.assertEqual(calls["by_bucket"], {"host": 6, "project": 10})
        months = {x["month"]: x for x in data["monthly"]}
        self.assertEqual([x["month"] for x in data["monthly"]],
                         ["2026-01", "2026-02", "2026-03"])
        self.assertEqual(months["2026-01"]["calls"]["total"], 9)
        self.assertEqual(months["2026-02"]["calls"]["total"], 0)
        self.assertEqual(months["2026-03"]["calls"]["total"], 7)
        # output (chars): lengths sum 1723, n=15 observed (c13 missing)
        out = m["output"]["by_unit"]["chars"]
        self.assertEqual(out["calls_with_length"], 15)
        self.assertEqual(out["coverage"], 15 / 16)
        self.assertEqual(out["total_length"], 1723)
        self.assertEqual((out["p50"], out["p95"], out["max"]), (50, 600, 600))
        self.assertEqual(out["top_session_share"], round(1416 / 1723, 6))
        self.assertEqual(out["meta_share"], round(1000 / 1723, 6))
        self.assertEqual(m["output"]["nonempty_output_rate"],
                         {"status": "ok", "numerator": 12, "denominator": 12, "rate": 1.0})
        self.assertEqual(m["output"]["nonempty_read_rate"]["numerator"], 6)
        self.assertEqual(m["output"]["nonempty_read_rate"]["denominator"], 7)
        # retries
        r = m["retries"]
        self.assertEqual(r["retry_events"], 3)
        self.assertEqual(r["eligible_denominator"], 3)
        self.assertEqual(r["same_arg"], 2)
        self.assertEqual(r["changed_arg"], 1)
        self.assertEqual(r["unknown_arg"], 0)
        self.assertEqual(r["sessions_with_retries"], 2)
        self.assertEqual(r["sessions_with_3plus_retries"], 0)
        self.assertEqual(r["max_chain_calls"], 3)
        # kg-first
        k = m["kg_first"]
        self.assertEqual(k["eligible_sessions"], 2)
        self.assertEqual(k["early"], 2)
        self.assertEqual(k["late"], 0)
        self.assertEqual(k["no_kg"], {"status": "ok", "count": 1})
        self.assertEqual(k["by_bucket"]["general"]["no_kg"], 1)
        self.assertEqual(k["subordinate_sessions"], 1)
        # reuse
        u = m["reuse"]
        self.assertEqual(u["status"], "ok")
        self.assertEqual(u["unique_pairs"]["denominator"], 3)
        self.assertEqual(u["unique_pairs"]["numerator"], 1)
        self.assertEqual(u["records"]["denominator"], 3)
        self.assertEqual(u["records"]["numerator"], 1)
        self.assertEqual(u["same_session_reads_excluded"], 1)
        self.assertEqual(u["graph_mismatch_reads_excluded"], 1)
        # diagnostics / cross-checks / strata
        self.assertEqual(data["diagnostics"]["duplicate_call_ids_excluded"], 1)
        self.assertEqual(data["diagnostics"]["rows_outside_window"], 2)
        self.assertEqual(data["real_input_verification"], "NOT_RUN")
        cc = {c["view"]: c for c in data["cross_checks"]}
        self.assertTrue(cc["v_errors"]["match"], cc)
        self.assertTrue(cc["v_kg_first"]["match"], cc)
        self.assertEqual(m["calls"]["strata"]["version"]["counts"], {"v1": 6, "v2": 9, "unknown": 1})
        alerts = {a["name"]: a["status"] for a in data["alerts"]}
        self.assertEqual(alerts["error_rate_ge_2pct"], "triggered")
        self.assertEqual(alerts["graph_required_present"], "triggered")
        self.assertEqual(alerts["meta_share_gt_10pct"], "triggered")
        self.assertEqual(alerts["top_session_share_gt_25pct"], "triggered")
        self.assertEqual(alerts["same_arg_chain_3plus"], "not_triggered")
        self.assertIn("2026-02", md)

    def test_privacy_and_readonly_and_determinism(self):
        self.frozen()
        before = hashlib.sha256(self.db.read_bytes()).hexdigest()
        data, md, _ = self.run_report()
        after = hashlib.sha256(self.db.read_bytes()).hexdigest()
        self.assertEqual(before, after)
        blob = json.dumps(data) + md
        for secret in ("SECRET", "secret-d", "secret-x", "secret-e", "secret-a",
                       "proj-graph-secret", "host-graph-secret", str(self.db), "h9"):
            self.assertNotIn(secret, blob)
        out2 = self.root / "out2"
        self.run_report(out=out2)
        for name in ("usage-summary.json", "usage-report.md"):
            self.assertEqual((self.out / name).read_bytes(), (out2 / name).read_bytes(), name)


class SchemaAndMissingTest(ReportCase):
    def test_missing_mapped_column_fails_closed(self):
        self.frozen()
        bad = copy.deepcopy(self.mapping)
        bad["views"]["v_kg"]["optional"]["operation"] = "no_such_col"
        _, _, proc = self.run_report(expect_ok=False, mapping=bad)
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("no_such_col", proc.stderr)
        self.assertFalse((self.out / "usage-summary.json").exists())

    def test_missing_required_field_fails_closed(self):
        self.frozen()
        bad = copy.deepcopy(self.mapping)
        del bad["views"]["v_kg"]["tool"]
        _, _, proc = self.run_report(expect_ok=False, mapping=bad)
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("tool", proc.stderr)

    def test_unknown_view_name_fails_closed(self):
        self.frozen()
        bad = copy.deepcopy(self.mapping)
        bad["views"]["v_evil"] = {"call_id": "call_uid"}
        _, _, proc = self.run_report(expect_ok=False, mapping=bad)
        self.assertNotEqual(proc.returncode, 0)

    def test_optional_metrics_unavailable_not_fabricated(self):
        rows, sessions, errors, firsts = frozen_events()
        make_db(self.db, rows, sessions, errors, firsts)
        m = copy.deepcopy(self.mapping)
        for f in ("operation", "output_length", "output_unit", "result_count",
                  "returned_ids", "committed_ids", "graph", "bucket",
                  "all_tool_position", "all_tool_count", "is_top_level"):
            m["views"]["v_kg"]["optional"].pop(f, None)
        del m["views"]["v_session_kg"]
        m["cross_check_views"] = []
        data, _, _ = self.run_report(mapping=m)
        met = data["metrics"]
        self.assertEqual(met["reuse"]["status"], "unavailable")
        self.assertEqual(met["output"]["by_unit"], {})
        self.assertEqual(met["output"]["nonempty_read_rate"]["status"], "unavailable")
        self.assertEqual(met["calls"]["operation_status"], "unavailable")
        self.assertTrue(any("reuse" in x for x in data["missing_fields"]))

    def test_no_kg_unavailable_without_session_coverage(self):
        self.frozen()
        m = copy.deepcopy(self.mapping)
        m["session_view_includes_no_kg"] = False
        data, _, _ = self.run_report(mapping=m)
        self.assertEqual(data["metrics"]["kg_first"]["no_kg"]["status"], "unavailable")
        self.assertEqual(data["metrics"]["kg_first"]["eligible_sessions"], 2)


class EdgeCasesTest(ReportCase):
    def test_unix_seconds_and_millis_and_invalid_ts(self):
        rows = [ev("a1", "s1", 1, 1767225600, out_len=10),      # 2026-01-01Z
                ev("a2", "s1", 2, 1767312000, out_len=20)]     # 2026-01-02Z
        make_db(self.db, rows)
        m = copy.deepcopy(self.mapping)
        m["timestamp_encoding"] = "unix_seconds"
        m["cross_check_views"] = []
        data, _, _ = self.run_report(mapping=m)
        self.assertEqual(data["metrics"]["calls"]["total"], 2)
        # millis variant
        rows = [ev("a1", "s1", 1, 1767225600000, out_len=10)]
        make_db(self.db, rows)
        m["timestamp_encoding"] = "unix_millis"
        data, _, _ = self.run_report(mapping=m)
        self.assertEqual(data["metrics"]["calls"]["total"], 1)

    def test_invalid_timestamp_counted_not_fatal(self):
        rows = [ev("a1", "s1", 1, "not-a-time", out_len=10),
                ev("a2", "s1", 2, "2026-01-02T00:00:00Z", out_len=10)]
        make_db(self.db, rows)
        m = copy.deepcopy(self.mapping)
        m["cross_check_views"] = []
        data, _, _ = self.run_report(mapping=m)
        self.assertEqual(data["metrics"]["calls"]["total"], 1)
        self.assertEqual(data["diagnostics"]["invalid_timestamp_rows"], 1)

    def test_equal_timestamp_retry_uses_sequence_order(self):
        rows = [ev("a1", "s1", 1, "2026-01-01T00:00:00Z", status="error", arg_sha=None),
                ev("a2", "s1", 2, "2026-01-01T00:00:00Z", arg_sha=None),
                ev("a3", "s2", 1, "2026-01-01T00:00:00Z", status="error")]
        make_db(self.db, rows)
        m = copy.deepcopy(self.mapping)
        m["cross_check_views"] = []
        data, _, _ = self.run_report(mapping=m)
        r = data["metrics"]["retries"]
        self.assertEqual(r["retry_events"], 1)          # only same-session a2
        self.assertEqual(r["unknown_arg"], 1)           # arg hash missing
        self.assertEqual(r["eligible_denominator"], 1)  # cross-session never counts

    def test_mixed_output_units_never_converted(self):
        rows = [ev("a1", "s1", 1, "2026-01-01T00:00:00Z", out_len=100, out_unit="chars"),
                ev("a2", "s1", 2, "2026-01-02T00:00:00Z", out_len=5, out_unit="bytes")]
        make_db(self.db, rows)
        m = copy.deepcopy(self.mapping)
        m["cross_check_views"] = []
        data, _, _ = self.run_report(mapping=m)
        by_unit = data["metrics"]["output"]["by_unit"]
        self.assertEqual(by_unit["chars"]["total_length"], 100)
        self.assertEqual(by_unit["bytes"]["total_length"], 5)

    def test_ambiguous_reuse_equal_ts_no_sequence_excluded(self):
        m = copy.deepcopy(self.mapping)
        m["cross_check_views"] = []
        del m["views"]["v_kg"]["sequence"]
        rows = [ev("a1", "s1", None, "2026-01-01T00:00:00Z", tool="kg_node_add",
                   op="write", graph_name="proj-graph-secret", committed_ids=["concept:d"]),
                ev("a2", "s2", None, "2026-01-01T00:00:00Z", graph_name="proj-graph-secret",
                   returned_ids=["concept:d"], result_count=1)]
        make_db(self.db, rows)
        data, _, _ = self.run_report(mapping=m)
        u = data["metrics"]["reuse"]
        self.assertEqual(u["unique_pairs"]["numerator"], 0)
        self.assertEqual(u["ambiguous_order_excluded"], 1)

    def test_cross_check_mismatch_reported_not_hidden(self):
        rows, sessions, errors, firsts = frozen_events()
        make_db(self.db, rows, sessions, errors + [("cx", "2026-01-10T00:00:00Z")], firsts)
        data, _, _ = self.run_report()
        cc = {c["view"]: c for c in data["cross_checks"]}
        self.assertFalse(cc["v_errors"]["match"])
        self.assertEqual(cc["v_errors"]["actual"], 4)

    def test_secret_bucket_redacted_unless_allowlisted(self):
        rows = [ev("a1", "s1", 1, "2026-01-01T00:00:00Z", bucket="TOPSECRETBUCKET")]
        make_db(self.db, rows)
        m = copy.deepcopy(self.mapping)
        m["cross_check_views"] = []
        data, md, _ = self.run_report(mapping=m)
        self.assertEqual(data["metrics"]["calls"]["by_bucket"], {"other": 1})
        self.assertNotIn("TOPSECRETBUCKET", json.dumps(data) + md)
        m["bucket_allowlist"] = ["EYG"]
        rows = [ev("a1", "s1", 1, "2026-01-01T00:00:00Z", bucket="EYG")]
        make_db(self.db, rows)
        data, _, _ = self.run_report(mapping=m)
        self.assertEqual(data["metrics"]["calls"]["by_bucket"], {"EYG": 1})

    def test_empty_window_succeeds_with_zero_month(self):
        self.frozen()
        data, _, _ = self.run_report(frm="2026-02-01", to="2026-03-01")
        self.assertEqual(data["metrics"]["calls"]["total"], 0)
        self.assertEqual([x["month"] for x in data["monthly"]], ["2026-02"])
        self.assertEqual(data["monthly"][0]["calls"]["total"], 0)

    def test_output_collision_with_input_rejected(self):
        rows, sessions, errors, firsts = frozen_events()
        collide = self.root / "usage-summary.json"
        make_db(collide, rows, sessions, errors, firsts)
        _, _, proc = self.run_report(expect_ok=False, db=collide, out=self.root)
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("collide", proc.stderr.lower())


if __name__ == "__main__":
    unittest.main()
