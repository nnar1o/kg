"""Paired KG/no-KG agent-effectiveness harness (stdlib only, task 1.2/1.3).

Protocol: the external adapter is invoked with an argv array (never a
shell), cwd = isolated workspace, request JSON on stdin, and must print
one result JSON object on stdout:
{status, final_answer, usage:{input_tokens,output_tokens,
cached_input_tokens?}|null, tool_calls:[{name,status,error_code?,
requested_graph?,resolved_graph?,response_bytes?,returned_ids?,
arguments?}], agent_version, model, mcp_inventory?}
Missing usage stays null with a reason; it is never inferred as zero.
Only protocol fields are persisted (redacted); hidden reasoning is never
read or stored. Live runs require an explicit operator invocation.
"""
import hashlib
import json
import os
import random
import re
import shutil
import statistics
import subprocess
import time

SCHEMA_VERSION = 1
DUMP_OUTLIER_BYTES = 10000
KG_TOOL_HINTS = ("kg", "mcp")


class BenchError(Exception):
    pass


def hash_case_dir(base):
    h = hashlib.sha256()
    for root, _dirs, files in os.walk(base):
        for name in sorted(files):
            path = os.path.join(root, name)
            h.update(os.path.relpath(path, base).encode())
            h.update(b"\0")
            with open(path, "rb") as fh:
                h.update(fh.read())
            h.update(b"\0")
    return h.hexdigest()


def _find_case_dir(cases_dir, entry_dir):
    parent = os.path.dirname(cases_dir)
    for cand in (os.path.normpath(os.path.join(parent, entry_dir)),
                 os.path.join(cases_dir, os.path.basename(entry_dir))):
        if os.path.isdir(cand):
            return cand
    raise BenchError("missing case dir: %s" % entry_dir)


def load_manifest(manifest_path):
    if not os.path.isfile(manifest_path):
        raise BenchError("manifest not found: %s" % manifest_path)
    with open(manifest_path) as fh:
        manifest = json.load(fh)
    cases_dir = os.path.dirname(os.path.abspath(manifest_path))
    cases, seen = [], set()
    for entry in manifest.get("cases", []):
        cid = entry.get("id")
        if not cid or cid in seen:
            raise BenchError("duplicate or missing case id: %r" % cid)
        seen.add(cid)
        base = _find_case_dir(cases_dir, entry.get("dir", ""))
        for need in ("case.json", "oracle.json", "prompt.md"):
            if not os.path.isfile(os.path.join(base, need)):
                raise BenchError("case %s missing %s" % (cid, need))
        if not os.path.isdir(os.path.join(base, "seed")):
            raise BenchError("case %s missing seed/" % cid)
        digest = hash_case_dir(base)
        if entry.get("sha256") and entry["sha256"] != digest:
            raise BenchError("case %s fixture hash mismatch (frozen "
                             "fixtures changed)" % cid)
        with open(os.path.join(base, "case.json")) as fh:
            meta = json.load(fh)
        with open(os.path.join(base, "oracle.json")) as fh:
            oracle = json.load(fh)
        if meta.get("id") != cid:
            raise BenchError("case %s meta id mismatch" % cid)
        cases.append({"path": base, "meta": meta, "oracle": oracle,
                      "sha256": digest})
    if not cases:
        raise BenchError("manifest has no cases")
    return sorted(cases, key=lambda c: c["meta"]["id"])


_SECRET_RE = re.compile(
    r"(?i)\b(api[_-]?key|access[_-]?token|secret|password|passwd)"
    r"(\s*[:=]\s*)\S+")


def redact(text, needles=()):
    if text is None:
        return None
    out = str(text)
    for n in needles:
        if n:
            out = out.replace(n, "<redacted>")
    return _SECRET_RE.sub(r"\1\2<redacted>", out)


def seeded_order(items, seed):
    out = list(items)
    random.Random(seed).shuffle(out)
    return out


def grade_text(expected_answers, text, threshold=0.5):
    if not expected_answers:
        return 0.0, False, []
    hay = (text or "").lower()
    found = [a for a in expected_answers if a.lower() in hay]
    grade = len(found) / float(len(expected_answers))
    return grade, grade >= threshold, found


def snapshot_tree(root, skip_prefixes=(".kg-graphs",)):
    snap = {}
    for dirpath, dirs, files in os.walk(root):
        rel_dir = os.path.relpath(dirpath, root)
        dirs[:] = [d for d in dirs
                   if os.path.join(rel_dir, d).split(os.sep)[0]
                   not in skip_prefixes]
        for f in files:
            rel = f if rel_dir == "." else os.path.join(rel_dir, f)
            if rel.split(os.sep)[0] in skip_prefixes:
                continue
            p = os.path.join(dirpath, f)
            try:
                with open(p, "rb") as fh:
                    snap[rel] = hashlib.sha256(fh.read()).hexdigest()
            except OSError:
                pass
    return snap


def graded_texts(workspace, seed_snap):
    """Text of files the agent created/changed (seed files excluded)."""
    texts, files = [], {}
    for rel, digest in snapshot_tree(workspace).items():
        if seed_snap.get(rel) == digest:
            continue
        p = os.path.join(workspace, rel)
        try:
            with open(p, encoding="utf-8", errors="ignore") as fh:
                body = fh.read()
        except OSError:
            continue
        files[rel] = body
        texts.append(body)
    return "\n".join(texts), files


def grade_run(case, workspace, seed_snap, final_answer):
    oracle = case["oracle"]
    threshold = case["meta"].get("pass_threshold", 0.5)
    extra, files = graded_texts(workspace, seed_snap)
    text = (final_answer or "") + "\n" + extra
    grade, _p, found = grade_text(oracle.get("expected_answers", []),
                                  text, threshold)
    file_ok = True
    for rel, needles in (oracle.get("expected_files_contains") or {}).items():
        body = files.get(rel, "")
        if not all(n.lower() in body.lower() for n in needles):
            file_ok = False
    return {"grade": grade, "passed": bool(found and file_ok and
                                            grade >= threshold),
            "evidence_found": found, "files_ok": file_ok, "text": text,
            "files": files}


def _args_key(call):
    args = call.get("arguments")
    if args is not None:
        return hashlib.sha256(json.dumps(args, sort_keys=True,
                                         default=str).encode()).hexdigest()
    return call.get("args_hash") or ""


def is_kg_call(call):
    name = str(call.get("name", ""))
    return any(h in name for h in KG_TOOL_HINTS)


def is_error_call(call):
    if str(call.get("status", "")).lower() not in ("error", "failed"):
        return False
    return call.get("error_code") not in ("NOT_FOUND", "EMPTY_RESULT")


def tool_metrics(tool_calls, expected_graph, oracle):
    calls = [c for c in (tool_calls or []) if is_kg_call(c)]
    errors = sum(1 for c in calls if is_error_call(c))
    returned = sum(len(c.get("returned_ids") or []) for c in calls)
    useful_ids = set(oracle.get("useful_ids") or [])
    stale_ids = set(oracle.get("stale_ids") or [])
    hits = 0
    for c in calls:
        for rid in (c.get("returned_ids") or []):
            if rid in useful_ids and rid not in stale_ids:
                hits += 1
    wrong = 0
    scoped = 0
    for c in calls:
        req = c.get("requested_graph") or c.get("resolved_graph")
        if req is not None:
            scoped += 1
            if expected_graph is not None and req != expected_graph:
                wrong += 1
    known_bytes = [c["response_bytes"] for c in calls
                   if isinstance(c.get("response_bytes"), (int, float))]
    identical = 0
    seen_error_keys = set()
    max_chain, chain, prev_tool = 0, 0, None
    for c in calls:
        key = (c.get("name"), _args_key(c))
        if key in seen_error_keys:
            identical += 1
        if is_error_call(c):
            seen_error_keys.add(key)
        chain = chain + 1 if c.get("name") == prev_tool else 1
        prev_tool = c.get("name")
        max_chain = max(max_chain, chain)
    help_schema = sum(1 for c in calls
                      if "help" in str(c.get("name")) or
                      "schema" in str(c.get("name")))
    return {
        "kg_calls": len(calls), "kg_errors": errors,
        "returned_hits": returned, "useful_hits": hits,
        "wrong_graph_calls": wrong, "scoped_calls": scoped,
        "response_bytes": int(sum(known_bytes)) if known_bytes else None,
        "max_response_bytes": int(max(known_bytes)) if known_bytes else None,
        "identical_arg_repeats": identical, "max_retry_chain": max_chain,
        "help_schema_calls": help_schema,
        "breakdown": _breakdown(calls),
    }


def _breakdown(calls):
    out = {}
    for c in calls:
        name = str(c.get("name"))
        slot = out.setdefault(name, {"attempted": 0, "errors": 0})
        slot["attempted"] += 1
        if is_error_call(c):
            slot["errors"] += 1
    return out


def _validate_executable(path, label):
    if not path:
        return None
    if "/" in path and not os.path.isabs(path):
        raise BenchError("%s must be an absolute path: %s" % (label, path))
    exe = shutil.which(path) if "/" not in path else path
    if not exe or not os.path.isfile(exe) or not os.access(exe, os.X_OK):
        raise BenchError("%s not an executable file: %s" % (label, path))
    return exe


def _sanitized_env(home):
    env = {"PATH": os.environ.get("PATH", ""), "HOME": home,
           "TMPDIR": home, "LANG": os.environ.get("LANG", "C")}
    return env


def _copy_tree(src, dst):
    if os.path.isdir(dst):
        shutil.rmtree(dst)
    shutil.copytree(src, dst)


def _read_prompt(case, phase):
    base = case["path"]
    if case["meta"].get("phases", 1) == 2:
        name = "phase%d_prompt.md" % phase
        p = os.path.join(base, name)
        if os.path.isfile(p):
            with open(p) as fh:
                return fh.read()
    with open(os.path.join(base, "prompt.md")) as fh:
        return fh.read()


def _graph_hashes(graphs_dir):
    out = {}
    if graphs_dir and os.path.isdir(graphs_dir):
        for name in sorted(os.listdir(graphs_dir)):
            with open(os.path.join(graphs_dir, name), "rb") as fh:
                out[name] = hashlib.sha256(fh.read()).hexdigest()
    return out


def run_one(case, arm, repetition, cfg, order_index):
    meta, oracle = case["meta"], case["oracle"]
    run_id = "%s__r%d__%s" % (meta["id"], repetition, arm)
    root = os.path.join(cfg["out_dir"], "work", run_id)
    workspace = os.path.join(root, "workspace")
    home = os.path.join(root, "home")
    os.makedirs(home, exist_ok=True)
    _copy_tree(os.path.join(case["path"], "seed"), workspace)
    kg_binary = cfg["baseline_kg_binary"] if arm == "baseline" \
        else cfg["kg_binary"]
    graphs_dir = None
    if arm in ("kg", "baseline"):
        graphs_dir = os.path.join(workspace, ".kg-graphs")
        _copy_tree(os.path.join(case["path"], "graphs"), graphs_dir)
    phases = int(meta.get("phases", 1))
    needles = [workspace, root, home, os.path.expanduser("~")]
    started = time.monotonic()
    record = {
        "schema_version": SCHEMA_VERSION, "case_id": meta["id"],
        "category": meta["category"], "repetition": repetition,
        "arm": arm, "run_id": run_id, "order_index": order_index,
        "model": cfg["model"], "status": "ok", "failure_kind": None,
        "grade": 0.0, "passed": False, "wall_ms": 0, "usage": None,
        "usage_missing_reason": None, "expected_graph":
        oracle.get("expected_graph"), "graph_required":
        bool(meta.get("graph_required")), "phases": phases,
        "phase_grades": [], "durable_write_committed": False,
        "durable_read_reused": False,
        "workspace_had_kg_graphs": os.path.isdir(
            os.path.join(workspace, ".kg-graphs")),
        "tool_calls": [], "mcp_inventory": None,
        "mcp_inventory_reason": "adapter did not report a connected "
                                "MCP version/tool inventory",
        "final_answer": "", "evidence": [],
    }
    persisted_note, persisted_graphs = None, None
    graph_hashes_before = _graph_hashes(graphs_dir)
    cur_ws, cur_graphs = workspace, graphs_dir
    for phase in range(1, phases + 1):
        if phase > 1:
            cur_ws = os.path.join(root, "workspace_phase%d" % phase)
            _copy_tree(os.path.join(case["path"], "seed"), cur_ws)
            if persisted_note is not None:
                with open(os.path.join(cur_ws, "saved_note.md"), "w") as fh:
                    fh.write(persisted_note)
            cur_graphs = None
            if persisted_graphs is not None:
                cur_graphs = os.path.join(cur_ws, ".kg-graphs")
                _copy_tree(persisted_graphs, cur_graphs)
        # Snapshot the pristine seed (not the live workspace) so files
        # persisted from phase 1 count as agent-created in phase 2.
        seed_snap = snapshot_tree(os.path.join(case["path"], "seed"))
        request = {
            "prompt": _read_prompt(case, phase), "model": cfg["model"],
            "case_id": meta["id"], "run_id": run_id, "arm": arm,
            "repetition": repetition, "phase": phase, "phases": phases,
            "seed": cfg["seed"],
            "mcp_config": ({"kg_binary": kg_binary,
                            "graphs_dir": cur_graphs}
                           if arm in ("kg", "baseline") else None),
            "timeout_seconds": cfg["timeout_seconds"],
        }
        try:
            proc = subprocess.run(
                cfg["agent_command"],
                input=json.dumps(request), cwd=cur_ws,
                env=_sanitized_env(home), capture_output=True, text=True,
                timeout=cfg["timeout_seconds"])
        except subprocess.TimeoutExpired:
            record["status"] = "timeout"
            record["failure_kind"] = "timeout"
            record["usage_missing_reason"] = "run timed out before usage"
            break
        except OSError as exc:
            record["status"] = "error"
            record["failure_kind"] = "agent_error"
            record["usage_missing_reason"] = redact(str(exc), needles)
            break
        if proc.returncode != 0:
            record["status"] = "error"
            record["failure_kind"] = "agent_error"
            record["usage_missing_reason"] = redact(
                (proc.stderr or "")[-500:], needles) or \
                "agent exited %d" % proc.returncode
            break
        try:
            result = json.loads(proc.stdout)
            if not isinstance(result, dict) or \
                    "final_answer" not in result:
                raise ValueError("result missing final_answer")
        except (ValueError, TypeError):
            record["status"] = "error"
            record["failure_kind"] = "malformed_output"
            record["usage_missing_reason"] = (
                "adapter stdout was not a protocol JSON object")
            break
        if str(result.get("status", "ok")).lower() == "error":
            record["status"] = "error"
            record["failure_kind"] = "agent_error"
            record["usage_missing_reason"] = redact(
                str(result.get("error") or result.get(
                    "failure_kind") or "agent reported error"), needles)
            break
        graded = grade_run(case, cur_ws, seed_snap,
                           result.get("final_answer") or "")
        record["phase_grades"].append(
            {"phase": phase, "grade": graded["grade"],
             "passed": graded["passed"]})
        record["grade"] = graded["grade"]
        record["passed"] = graded["passed"]
        record["evidence"] = graded["evidence_found"]
        record["final_answer"] = redact(
            result.get("final_answer") or "", needles +
            [cur_ws, os.path.join(root, "home")])[:4000]
        record["tool_calls"] = result.get("tool_calls") or []
        usage = result.get("usage")
        if isinstance(usage, dict) and any(
                isinstance(usage.get(k), (int, float)) for k in
                ("input_tokens", "output_tokens")):
            record["usage"] = {
                "input_tokens": usage.get("input_tokens"),
                "output_tokens": usage.get("output_tokens"),
                "cached_input_tokens": usage.get("cached_input_tokens")}
        else:
            record["usage"] = None
            record["usage_missing_reason"] = redact(
                str(result.get("usage_missing_reason") or
                    "adapter did not expose provider token usage"),
                needles)
        if result.get("mcp_inventory") is not None:
            record["mcp_inventory"] = result["mcp_inventory"]
            record["mcp_inventory_reason"] = None
        record["agent_version"] = result.get("agent_version")
        if phases == 2 and phase == 1:
            note_p = os.path.join(cur_ws, "saved_note.md")
            if os.path.isfile(note_p):
                with open(note_p) as fh:
                    persisted_note = fh.read()
            if arm in ("kg", "baseline"):
                persisted_graphs = os.path.join(root, "phase1_graphs")
                _copy_tree(cur_graphs, persisted_graphs)
                record["durable_write_committed"] = (
                    _graph_hashes(cur_graphs) != graph_hashes_before)
            else:
                record["durable_write_committed"] = persisted_note is not None
        if phases == 2 and phase == 2:
            fact = oracle.get("durable_fact") or ""
            ans = result.get("final_answer") or ""
            returned = []
            for c in record["tool_calls"]:
                returned.extend(c.get("returned_ids") or [])
            record["durable_read_reused"] = bool(
                (fact and fact.lower() in ans.lower()) or
                any(str(r).startswith("concept:durable") for r in returned))
    if phases == 2 and record["phase_grades"]:
        record["passed"] = all(g["passed"] for g in record["phase_grades"])
        record["grade"] = record["phase_grades"][-1]["grade"]
    record["wall_ms"] = int((time.monotonic() - started) * 1000)
    metrics = tool_metrics(record["tool_calls"],
                           oracle.get("expected_graph"), oracle)
    record.update(metrics)
    record["tool_calls"] = [_redact_call(c, needles)
                            for c in record["tool_calls"]]
    if record["status"] != "ok":
        record["passed"] = False
    return record


def _redact_call(call, needles):
    out = {}
    for k, v in (call or {}).items():
        if isinstance(v, str):
            out[k] = redact(v, needles)
        elif isinstance(v, dict):
            out[k] = {kk: redact(vv, needles) if isinstance(vv, str) else vv
                      for kk, vv in v.items()}
        else:
            out[k] = v
    return out


def _pct(values, q):
    if not values:
        return None
    vals = sorted(values)
    if q >= 1.0:
        return vals[-1]
    pos = q * (len(vals) - 1)
    lo, hi = int(pos), min(int(pos) + 1, len(vals) - 1)
    frac = pos - lo
    return vals[lo] * (1 - frac) + vals[hi] * frac


def evaluate_thresholds(records, summary):
    """Design live criteria. None = unknown/not evaluable (never pass)."""
    def rate(num, den):
        return None if not den else num / float(den)
    out = {}
    out["kg_error_rate_lt_0.02"] = summary.get("kg_error_rate")
    out["wrong_graph_mutations_eq_0"] = None \
        if summary.get("wrong_graph_calls", 0) else 0
    scoped = summary.get("scoped_calls", 0)
    out["graph_routing_ge_0.95"] = rate(
        scoped - summary.get("wrong_graph_calls", 0), scoped)
    out["no_memory_kg_calls_eq_0"] = None if summary.get(
        "no_memory_kg_calls", 0) else 0
    pairs = [p for p in summary.get("pairs", []) if p.get("grade_delta") is not None]
    out["correctness_not_below_nokg"] = None if not pairs else (
        1.0 if all(p["grade_delta"] >= 0 for p in pairs) else 0.0)
    out["usage_complete"] = 1.0 if summary.get("missing_usage_runs", 0) == 0 \
        and records else 0.0
    out["pairs_complete"] = 1.0 if summary.get("incomplete_pairs", 1) == 0 \
        and summary.get("pair_count", 0) > 0 else 0.0
    return out


def build_report(records, live=False, settings=None):
    by_pair = {}
    for r in records:
        by_pair.setdefault((r["case_id"], r["repetition"]), {})[r["arm"]] = r
    pairs, incomplete = [], 0
    for key in sorted(by_pair):
        arms = by_pair[key]
        if "kg" in arms and "nokg" in arms:
            kg, nk = arms["kg"], arms["nokg"]
            tok = None
            if kg.get("usage") and nk.get("usage") and \
                    kg["usage"].get("input_tokens") is not None and \
                    nk["usage"].get("input_tokens") is not None:
                tok = (kg["usage"]["input_tokens"] +
                       (kg["usage"].get("output_tokens") or 0)) - \
                      (nk["usage"]["input_tokens"] +
                       (nk["usage"].get("output_tokens") or 0))
            pairs.append({"case_id": key[0],
                          "repetition": key[1],
                          "grade_delta": kg["grade"] - nk["grade"],
                          "token_delta": tok,
                          "wall_delta_ms": kg["wall_ms"] - nk["wall_ms"]})
        else:
            incomplete += 1
    cats = {}
    for r in records:
        c = cats.setdefault(r["category"], {
            "runs": 0, "passed": 0, "kg_calls": 0, "kg_errors": 0,
            "wrong_graph_calls": 0, "scoped_calls": 0,
            "no_memory_kg_calls": 0, "missing_usage": 0})
        c["runs"] += 1
        c["passed"] += 1 if r["passed"] else 0
        c["kg_calls"] += r.get("kg_calls", 0)
        c["kg_errors"] += r.get("kg_errors", 0)
        c["wrong_graph_calls"] += r.get("wrong_graph_calls", 0)
        c["scoped_calls"] += r.get("scoped_calls", 0)
        if r["category"] == "no-memory":
            c["no_memory_kg_calls"] += r.get("kg_calls", 0)
        if not r.get("usage"):
            c["missing_usage"] += 1
    for c in cats.values():
        c["kg_error_rate"] = None if c["kg_calls"] == 0 else \
            c["kg_errors"] / float(c["kg_calls"])
        c["routing_rate"] = None if c["scoped_calls"] == 0 else \
            (c["scoped_calls"] - c["wrong_graph_calls"]) / float(
                c["scoped_calls"])
    kg_calls = sum(r.get("kg_calls", 0) for r in records)
    kg_errors = sum(r.get("kg_errors", 0) for r in records)
    token_totals = {}
    for arm in ("kg", "nokg", "baseline"):
        arm_recs = [r for r in records if r["arm"] == arm]
        if not arm_recs:
            continue
        totals = {}
        for field in ("input_tokens", "output_tokens",
                      "cached_input_tokens"):
            if any(not r.get("usage") or
                   r["usage"].get(field) is None for r in arm_recs) and \
                    field != "cached_input_tokens":
                totals[field] = None
            elif any(not r.get("usage") for r in arm_recs):
                totals[field] = None
            else:
                totals[field] = sum((r["usage"].get(field) or 0)
                                    for r in arm_recs)
        token_totals[arm] = totals
    walls = [r["wall_ms"] for r in records]
    byts = [r["response_bytes"] for r in records
            if r.get("response_bytes") is not None]
    inventories = [r["mcp_inventory"] for r in records
                   if r.get("mcp_inventory") is not None]
    summary = {
        "schema_version": SCHEMA_VERSION,
        "attempted_runs": len(records),
        "completed_runs": sum(1 for r in records if r["status"] == "ok"),
        "passed_runs": sum(1 for r in records if r["passed"]),
        "pair_count": len(pairs),
        "incomplete_pairs": incomplete,
        "pairs": pairs,
        "categories": cats,
        "kg_calls": kg_calls, "kg_errors": kg_errors,
        "kg_error_rate": None if kg_calls == 0 else kg_errors / float(kg_calls),
        "wrong_graph_calls": sum(r.get("wrong_graph_calls", 0)
                                 for r in records),
        "scoped_calls": sum(r.get("scoped_calls", 0) for r in records),
        "no_memory_kg_calls": sum(r.get("kg_calls", 0) for r in records
                                  if r["category"] == "no-memory"),
        "identical_arg_repeats": sum(r.get("identical_arg_repeats", 0)
                                     for r in records),
        "max_retry_chain": max([r.get("max_retry_chain", 0)
                                for r in records] or [0]),
        "help_schema_calls": sum(r.get("help_schema_calls", 0)
                                 for r in records),
        "help_schema_share": None if kg_calls == 0 else
            sum(r.get("help_schema_calls", 0) for r in records) / float(
                kg_calls),
        "dump_outliers": [r["run_id"] for r in records
                          if (r.get("max_response_bytes") or 0) >
                          DUMP_OUTLIER_BYTES],
        "max_response_bytes": max([r.get("max_response_bytes") or 0
                                   for r in records] or [0]),
        "response_bytes_p50": _pct(byts, 0.5),
        "response_bytes_p95": _pct(byts, 0.95),
        "wall_ms_p50": _pct(walls, 0.5),
        "wall_ms_p95": _pct(walls, 0.95),
        "timing": {"wall_ms_p50": _pct(walls, 0.5),
                   "wall_ms_p95": _pct(walls, 0.95)},
        "token_totals": token_totals,
        "missing_usage_runs": sum(1 for r in records if not r.get("usage")),
        "durable_write_committed": sum(
            1 for r in records if r.get("durable_write_committed")),
        "durable_read_reused": sum(
            1 for r in records if r.get("durable_read_reused")),
        "mcp_inventory": inventories[0] if inventories else None,
        "mcp_inventory_reason": None if inventories else
            "no adapter reported a connected MCP version/tool inventory; "
            "source revision was not substituted",
        "settings": settings or {},
    }
    summary["thresholds"] = evaluate_thresholds(records, summary)
    if not live:
        summary["live_status"] = "NOT_RUN"
    elif incomplete or summary["missing_usage_runs"] or \
            summary["pair_count"] == 0:
        summary["live_status"] = "LIVE_NOT_PROVEN"
    elif all(v not in (None, 0.0) or k.endswith("_eq_0")
             for k, v in summary["thresholds"].items()):
        summary["live_status"] = "LIVE_PROVEN"
    else:
        summary["live_status"] = "LIVE_NOT_PROVEN"
    return summary


def render_report(summary):
    lines = ["# Agent effectiveness benchmark report", "",
             "- Live status: **%s**" % summary["live_status"],
             "- Attempted runs: %d (completed %d, passed %d)" % (
                 summary["attempted_runs"], summary["completed_runs"],
                 summary["passed_runs"]),
             "- Paired (complete/incomplete): %d/%d" % (
                 summary["pair_count"], summary["incomplete_pairs"]),
             "- KG error rate: %s" % summary["kg_error_rate"],
             "- Help/schema share: %s" % summary["help_schema_share"],
             "- Dump outlier sessions (> %d bytes): %s" % (
                 DUMP_OUTLIER_BYTES,
                 ", ".join(summary["dump_outliers"]) or "none"),
             "- Missing-usage runs: %d" % summary["missing_usage_runs"],
             "- MCP inventory: %s" % (
                 json.dumps(summary["mcp_inventory"]) if
                 summary["mcp_inventory"] else
                 summary["mcp_inventory_reason"]), "",
             "## Categories", "",
             "| category | runs | passed | kg error rate | routing |",
             "|---|---|---|---|---|"]
    for name in sorted(summary["categories"]):
        c = summary["categories"][name]
        lines.append("| %s | %d | %d | %s | %s |" % (
            name, c["runs"], c["passed"], c["kg_error_rate"],
            c["routing_rate"]))
    lines += ["", "## Thresholds (live criteria; null = unknown)", ""]
    for k in sorted(summary["thresholds"]):
        lines.append("- %s: %s" % (k, summary["thresholds"][k]))
    lines += ["", "Offline/mock runs are never live evidence. A missing "
              "metric is null, never zero.", ""]
    return "\n".join(lines)


def run_benchmark(manifest_path, agent_command, model, repeats, out_dir,
                  timeout_seconds, seed, kg_binary=None,
                  baseline_kg_binary=None, live=False):
    if not agent_command or not all(isinstance(a, str) and a
                                    for a in agent_command):
        raise BenchError("--agent-command-json must be a non-empty JSON "
                         "array of strings")
    _validate_executable(agent_command[0], "agent command")
    if repeats < 1:
        raise BenchError("--repeats must be >= 1")
    if timeout_seconds < 1:
        raise BenchError("--timeout-seconds must be >= 1")
    kg_exe = _validate_executable(kg_binary, "--kg-binary")
    base_exe = _validate_executable(baseline_kg_binary,
                                    "--baseline-kg-binary")
    cases = load_manifest(manifest_path)
    arms = ["kg", "nokg"] + (["baseline"] if base_exe else [])
    cfg = {"agent_command": agent_command, "model": model,
           "out_dir": out_dir, "timeout_seconds": timeout_seconds,
           "seed": seed, "kg_binary": kg_exe,
           "baseline_kg_binary": base_exe}
    os.makedirs(os.path.join(out_dir, "work"), exist_ok=True)
    jobs = [(c, rep, arm) for c in cases for rep in range(repeats)
            for arm in arms]
    ordered = seeded_order(jobs, seed)
    records = []
    for idx, (case, rep, arm) in enumerate(ordered):
        records.append(run_one(case, arm, rep, cfg, idx))
    settings = {"model": model, "repeats": repeats, "seed": seed,
                "timeout_seconds": timeout_seconds,
                "agent_command": agent_command,
                "kg_binary": kg_exe, "baseline_kg_binary": base_exe,
                "arms": arms, "case_count": len(cases),
                "fixture_sha256": {c["meta"]["id"]: c["sha256"]
                                   for c in cases}}
    summary = build_report(records, live=live, settings=settings)
    with open(os.path.join(out_dir, "runs.jsonl"), "w") as fh:
        for r in records:
            fh.write(json.dumps(r, sort_keys=True) + "\n")
    with open(os.path.join(out_dir, "summary.json"), "w") as fh:
        json.dump(summary, fh, indent=2, sort_keys=True)
        fh.write("\n")
    with open(os.path.join(out_dir, "report.md"), "w") as fh:
        fh.write(render_report(summary))
    return records, summary
