#!/usr/bin/env python3
"""Read-only analyzer for a user-supplied derived KG usage database.

Stdlib only. Input opened SQLite mode=ro + query_only; mapping JSON is
validated against introspected schema (identifiers whitelisted, quoted,
no SQL expressions from config). See docs/usage-analysis.md.
"""
import argparse
import hashlib
import json
import re
import sqlite3
import sys
from collections import Counter, defaultdict
from datetime import date, datetime, timezone
from pathlib import Path
from urllib.parse import quote

KNOWN_VIEWS = ("v_kg", "v_session_kg", "v_errors", "v_kg_first")
VKG_REQUIRED = ("call_id", "session_id", "timestamp", "tool", "outcome")
VKG_OPTIONAL = ("operation", "error_class", "error_code", "arg_hash", "graph",
                "bucket", "all_tool_position", "all_tool_count", "is_top_level",
                "output_length", "output_unit", "result_count", "returned_ids",
                "committed_ids", "client", "server", "model", "version")
SESSION_OPTIONAL = ("all_tool_count", "kg_first_rank", "is_top_level", "bucket", "timestamp")
TOP_FIELDS = {
    "v_kg": set(VKG_REQUIRED) | {"sequence"},
    "v_session_kg": {"session_id"},
    "v_errors": {"timestamp", "call_id", "session_id"},
    "v_kg_first": {"session_id", "timestamp"},
}
OPTIONAL_BY_VIEW = {
    "v_kg": set(VKG_OPTIONAL),
    "v_session_kg": set(SESSION_OPTIONAL),
    "v_errors": {"call_id", "session_id"},
    "v_kg_first": set(),
}
DEFAULT_OUTCOME = {"ok": ["ok", "success"], "error": ["error", "failed"],
                   "unknown": ["unknown", ""]}
DEFAULT_OPERATION = {"read": ["read", "find", "get"],
                     "write": ["write", "add", "create"],
                     "meta": ["meta", "help", "schema"],
                     "legacy": ["legacy", "kg_command", "kg_node_add"],
                     "other": ["other"]}
OPERATION_KEYS = ("read", "write", "meta", "legacy", "other", "unknown")
STRATA_FIELDS = ("client", "server", "model", "version")
LABEL_RE = re.compile(r"^[A-Za-z0-9._-]{1,64}$")
UNIT_RE = re.compile(r"^[a-z0-9_-]{1,16}$")
BUCKETS = {"project", "host", "general", "other", "unknown"}


class SchemaError(Exception):
    pass


def qident(name):
    return '"' + str(name).replace('"', '""') + '"'


def r6(x):
    return None if x is None else round(float(x), 6)


def sanitize_label(v, fallback="other"):
    if v is None:
        return fallback
    s = str(v).strip()
    return s if LABEL_RE.match(s) else fallback


def sanitize_unit(v):
    if v is None:
        return "unknown"
    s = str(v).strip().lower()
    return s if UNIT_RE.match(s) else "unknown"


def opaque_session(sid):
    h = hashlib.sha256(("usage-report-v1:" + str(sid)).encode("utf-8")).hexdigest()
    return "sess_" + h[:12]


def parse_ts(value, encoding):
    if value is None or (isinstance(value, str) and not value.strip()):
        return None
    try:
        if encoding in ("unix_seconds", "unix_millis"):
            if isinstance(value, bool):
                return None
            num = float(value)
            if encoding == "unix_millis":
                num /= 1000.0
            return datetime.fromtimestamp(num, tz=timezone.utc)
        if not isinstance(value, str):
            return None
        s = value.strip()
        if s.endswith("Z"):
            s = s[:-1] + "+00:00"
        dt = datetime.fromisoformat(s)
        if dt.tzinfo is None:
            dt = dt.replace(tzinfo=timezone.utc)
        return dt.astimezone(timezone.utc)
    except (ValueError, OverflowError, OSError):
        return None


def parse_number(v):
    if v is None or isinstance(v, bool):
        return None
    try:
        f = float(v)
    except (TypeError, ValueError):
        return None
    return f if f >= 0 else None


def parse_int(v):
    f = parse_number(v)
    return None if f is None else int(f)


def parse_top(v):
    if v is None:
        return None
    if isinstance(v, bool):
        return v
    if isinstance(v, (int, float)):
        return True if v == 1 else (False if v == 0 else None)
    s = str(v).strip().lower()
    if s in ("1", "true", "yes", "y", "t"):
        return True
    if s in ("0", "false", "no", "n", "f", ""):
        return False if s else None
    return None


def seq_sort(v):
    if v is None or (isinstance(v, str) and not v.strip()):
        return (1, 0.0, "")
    if isinstance(v, bool):
        return (0, float(v), "")
    if isinstance(v, (int, float)):
        return (0, float(v), "")
    try:
        return (0, float(str(v).strip()), "")
    except ValueError:
        return (1, 0.0, str(v))


def parse_ids(v):
    """Return (ids, malformed). Accepts JSON array text or a scalar id."""
    if v is None or (isinstance(v, str) and not v.strip()):
        return [], False
    if isinstance(v, bytes):
        try:
            v = v.decode("utf-8")
        except UnicodeDecodeError:
            return [], True
    if isinstance(v, list):
        items = v
    elif isinstance(v, str):
        s = v.strip()
        if s.startswith("["):
            try:
                items = json.loads(s)
            except ValueError:
                return [], True
            if not isinstance(items, list):
                return [], True
        else:
            items = [s]
    else:
        items = [v]
    out = []
    for it in items:
        if isinstance(it, (str, int)) and str(it).strip():
            out.append(str(it).strip())
        else:
            return [], True
    return out, False


def validate_value_map(raw, allowed, defaults, name, errors):
    result = {k: list(v) for k, v in defaults.items()}
    if raw is None:
        return result
    if not isinstance(raw, dict):
        errors.append("value_mappings.%s must be an object" % name)
        return result
    seen = {}
    for canon, vals in raw.items():
        if canon not in allowed:
            errors.append("value_mappings.%s: unknown category %r" % (name, canon))
            continue
        if not isinstance(vals, list) or not all(isinstance(x, str) for x in vals):
            errors.append("value_mappings.%s.%s must be a list of strings" % (name, canon))
            continue
        result[canon] = vals
        for x in vals:
            k = x.strip().lower()
            if k in seen and seen[k] != canon:
                errors.append("value_mappings.%s: %r maps to both %s and %s"
                              % (name, x, seen[k], canon))
            seen[k] = canon
    return result


def load_mapping(path):
    try:
        cfg = json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise SchemaError("cannot read mapping %s: %s" % (path, exc))
    errors = []
    if not isinstance(cfg, dict):
        raise SchemaError("mapping must be a JSON object")
    if not isinstance(cfg.get("mapping_version"), str) or not cfg["mapping_version"]:
        errors.append("mapping_version is required")
    enc = cfg.get("timestamp_encoding")
    if enc not in ("iso_utc", "unix_seconds", "unix_millis"):
        errors.append("timestamp_encoding must be iso_utc|unix_seconds|unix_millis")
    views = cfg.get("views")
    if not isinstance(views, dict) or "v_kg" not in views:
        errors.append("views.v_kg is required (event-level view)")
        views = views if isinstance(views, dict) else {}
    for vname in views:
        if vname not in KNOWN_VIEWS:
            errors.append("unknown view %r (allowed: %s)" % (vname, ", ".join(KNOWN_VIEWS)))
    norm_views = {}
    for vname, vspec in views.items():
        if vname not in KNOWN_VIEWS:
            continue
        if not isinstance(vspec, dict):
            errors.append("views.%s must be an object" % vname)
            continue
        fields = {}
        for fname, col in vspec.items():
            if fname == "optional":
                continue
            if fname not in TOP_FIELDS[vname]:
                errors.append("views.%s: unknown field %r" % (vname, fname))
                continue
            if not isinstance(col, str) or not col:
                errors.append("views.%s.%s must be a non-empty column name" % (vname, fname))
                continue
            fields[fname] = col
        opt = vspec.get("optional", {})
        if not isinstance(opt, dict):
            errors.append("views.%s.optional must be an object" % vname)
            opt = {}
        for fname, col in opt.items():
            if fname not in OPTIONAL_BY_VIEW[vname]:
                errors.append("views.%s.optional: unknown field %r" % (vname, fname))
                continue
            if not isinstance(col, str) or not col:
                errors.append("views.%s.optional.%s must be a non-empty column name"
                              % (vname, fname))
                continue
            fields[fname] = col
        if vname == "v_kg":
            for req in VKG_REQUIRED:
                if req not in fields:
                    errors.append("views.v_kg: required field %r not mapped" % req)
        if vname == "v_session_kg" and "session_id" not in fields:
            errors.append("views.v_session_kg: field 'session_id' not mapped")
        norm_views[vname] = fields
    vm = cfg.get("value_mappings", {})
    if not isinstance(vm, dict):
        errors.append("value_mappings must be an object")
        vm = {}
    outcome_map = validate_value_map(vm.get("outcome"), ("ok", "error", "unknown"),
                                     DEFAULT_OUTCOME, "outcome", errors)
    operation_map = validate_value_map(
        vm.get("operation"), ("read", "write", "meta", "legacy", "other"),
        DEFAULT_OPERATION, "operation", errors)
    buck_map = cfg.get("graph_bucket_map", {}) or {}
    if not isinstance(buck_map, dict) or not all(
            isinstance(k, str) and v in BUCKETS for k, v in buck_map.items()):
        errors.append("graph_bucket_map values must be in %s" % sorted(BUCKETS))
        buck_map = {}
    cross = cfg.get("cross_check_views", []) or []
    if not isinstance(cross, list) or any(c not in KNOWN_VIEWS or c == "v_kg" for c in cross):
        errors.append("cross_check_views must be a subset of v_session_kg|v_errors|v_kg_first")
        cross = []
    for c in cross:
        if c not in norm_views:
            errors.append("cross_check_views: %s not mapped under views" % c)
    unit_default = cfg.get("output_unit_default")
    if unit_default is not None and unit_default != sanitize_unit(unit_default):
        errors.append("output_unit_default is not a valid unit label")
        unit_default = None
    pos_base = cfg.get("all_tool_position_base", 1)
    if pos_base not in (0, 1):
        errors.append("all_tool_position_base must be 0 or 1")
        pos_base = 1
    id_source = cfg.get("reuse_id_source", "observed")
    if id_source not in ("observed", "inferred", None):
        errors.append("reuse_id_source must be observed|inferred|null")
        id_source = "observed"
    bucket_allowlist = cfg.get("bucket_allowlist", []) or []
    if not isinstance(bucket_allowlist, list) or not all(
            isinstance(x, str) and LABEL_RE.match(x) for x in bucket_allowlist):
        errors.append("bucket_allowlist must be a list of safe labels")
        bucket_allowlist = []
    includes_no_kg = cfg.get("session_view_includes_no_kg", False)
    if not isinstance(includes_no_kg, bool):
        errors.append("session_view_includes_no_kg must be boolean")
        includes_no_kg = False
    if errors:
        raise SchemaError("invalid mapping:\n- " + "\n- ".join(errors))
    return {
        "mapping_version": cfg["mapping_version"], "timestamp_encoding": enc,
        "views": norm_views, "outcome_map": outcome_map,
        "operation_map": operation_map, "graph_bucket_map": buck_map,
        "cross_check_views": cross, "output_unit_default": unit_default,
        "all_tool_position_base": pos_base, "reuse_id_source": id_source,
        "session_view_includes_no_kg": includes_no_kg,
        "bucket_allowlist": set(bucket_allowlist),
    }


def reverse_map(mapping):
    rev = {}
    for canon, vals in mapping.items():
        for v in vals:
            rev[str(v).strip().lower()] = canon
    return rev


def introspect(con):
    schema = {}
    names = [r[0] for r in con.execute(
        "SELECT name FROM sqlite_master WHERE type IN ('view','table') ORDER BY name")]
    for name in names:
        if name in KNOWN_VIEWS:
            cols = [r[1] for r in con.execute("PRAGMA table_info(%s)" % qident(name))]
            if cols:
                schema[name] = cols
    return schema


def validate_against_schema(mapping, schema):
    errors = []
    for vname, fields in mapping["views"].items():
        if vname not in schema:
            errors.append("view %s not found in database (found: %s)"
                          % (vname, ", ".join(sorted(schema)) or "none"))
            continue
        for fname, col in fields.items():
            if col not in schema[vname]:
                errors.append("view %s field %r maps to missing column %r "
                              "(available: %s)" % (vname, fname, col,
                                                   ", ".join(schema[vname])))
    if errors:
        raise SchemaError("schema does not match mapping:\n- " + "\n- ".join(errors))


def fetch(con, vname, fields):
    cols = list(fields.items())
    sql = "SELECT %s FROM %s" % (
        ", ".join("%s AS %s" % (qident(c), qident(f)) for f, c in cols),
        qident(vname))
    return [dict(zip([f for f, _ in cols], row)) for row in con.execute(sql)]


def safe_bucket(v, allowlist):
    if v is None:
        return None
    s = str(v).strip()
    if not s:
        return None
    if s in BUCKETS:
        return s
    if s in allowlist and LABEL_RE.match(s):
        return s
    return "other"


def month_labels(start, end):
    labels = []
    y, m = start.year, start.month
    while True:
        cur = datetime(y, m, 1, tzinfo=timezone.utc)
        if cur >= end:
            break
        labels.append("%04d-%02d" % (y, m))
        m += 1
        if m > 12:
            m, y = 1, y + 1
    return labels


def percentile(sorted_vals, pct):
    if not sorted_vals:
        return None
    idx = int(-(-pct * len(sorted_vals) // 100)) - 1  # ceil(p*n/100)-1, pct int
    idx = max(0, min(idx, len(sorted_vals) - 1))
    v = sorted_vals[idx]
    return int(v) if float(v).is_integer() else v


def num_out(v):
    if v is None:
        return None
    return int(v) if float(v).is_integer() else round(float(v), 6)


def normalize_events(rows, mapping, window_start, window_end, diag):
    vf = mapping["views"]["v_kg"]
    outcome_rev = reverse_map(mapping["outcome_map"])
    operation_rev = reverse_map(mapping["operation_map"])
    has = lambda f: f in vf
    records = []
    for raw in rows:
        dt = parse_ts(raw.get("timestamp"), mapping["timestamp_encoding"])
        if dt is None:
            diag["invalid_timestamp_rows"] += 1
            continue
        if dt < window_start or dt >= window_end:
            diag["rows_outside_window"] += 1
            continue
        call_id = raw.get("call_id")
        sid = raw.get("session_id")
        tool = raw.get("tool")
        if call_id is None or str(call_id).strip() == "" or sid is None \
                or str(sid).strip() == "" or tool is None or str(tool).strip() == "":
            diag["invalid_required_rows"] += 1
            continue
        raw_outcome = raw.get("outcome")
        okey = "" if raw_outcome is None else str(raw_outcome).strip().lower()
        outcome = outcome_rev.get(okey, "unknown")
        if okey not in outcome_rev:
            diag["unmapped_outcome_rows"] += 1
        operation = "unknown"
        if has("operation"):
            ver = raw.get("operation")
            operation = operation_rev.get(
                "" if ver is None else str(ver).strip().lower(), "unknown")
        graph_raw = raw.get("graph") if has("graph") else None
        if has("bucket") and raw.get("bucket") is not None and str(raw.get("bucket")).strip():
            bucket = safe_bucket(raw.get("bucket"), mapping["bucket_allowlist"])
        elif graph_raw is not None and str(graph_raw) in mapping["graph_bucket_map"]:
            bucket = mapping["graph_bucket_map"][str(graph_raw)]
        else:
            bucket = "unknown"
        returned, mal1 = ([], False)
        committed, mal2 = ([], False)
        if has("returned_ids"):
            returned, mal1 = parse_ids(raw.get("returned_ids"))
        if has("committed_ids"):
            committed, mal2 = parse_ids(raw.get("committed_ids"))
        if mal1 or mal2:
            diag["malformed_id_rows"] += 1
            returned, committed = [], []
        out_len = parse_number(raw.get("output_length")) if has("output_length") else None
        if has("output_unit") and raw.get("output_unit") is not None:
            unit = sanitize_unit(raw.get("output_unit"))
        elif mapping["output_unit_default"]:
            unit = mapping["output_unit_default"]
        else:
            unit = "unknown"
        err_class = None
        if has("error_class") and raw.get("error_class") is not None and str(raw.get("error_class")).strip():
            err_class = sanitize_label(raw.get("error_class"))
        elif has("error_code") and raw.get("error_code") is not None and str(raw.get("error_code")).strip():
            err_class = sanitize_label(raw.get("error_code"))
        rec = {
            "call_id": str(call_id).strip(), "session_id": str(sid).strip(),
            "sequence_raw": raw.get("sequence") if has("sequence") else None,
            "has_sequence": has("sequence"), "ts": dt,
            "tool": sanitize_label(tool, "unknown"), "outcome": outcome,
            "operation": operation, "error_class": err_class,
            "arg_hash": (str(raw.get("arg_hash")).strip()
                         if has("arg_hash") and raw.get("arg_hash") is not None
                         and str(raw.get("arg_hash")).strip() else None),
            "graph_raw": (str(graph_raw) if graph_raw is not None and str(graph_raw).strip() else None),
            "bucket": bucket, "bucket_available": has("bucket") or bool(mapping["graph_bucket_map"]),
            "all_pos": parse_int(raw.get("all_tool_position")) if has("all_tool_position") else None,
            "all_count": parse_int(raw.get("all_tool_count")) if has("all_tool_count") else None,
            "is_top": parse_top(raw.get("is_top_level")) if has("is_top_level") else None,
            "output_length": out_len, "output_unit": unit,
            "result_count": parse_int(raw.get("result_count")) if has("result_count") else None,
            "returned_ids": returned, "committed_ids": committed,
        }
        for f in STRATA_FIELDS:
            rec[f] = sanitize_label(raw.get(f), "unknown") if has(f) and raw.get(f) is not None \
                and LABEL_RE.match(str(raw.get(f)).strip()) else ("unknown" if has(f) else None)
        records.append(rec)
    records.sort(key=lambda r: (r["ts"], seq_sort(r["sequence_raw"]), r["call_id"]))
    seen, deduped = set(), []
    for r in records:
        if r["call_id"] in seen:
            diag["duplicate_call_ids_excluded"] += 1
            continue
        seen.add(r["call_id"])
        deduped.append(r)
    return deduped


def calls_metrics(records, mapping):
    vf = mapping["views"]["v_kg"]
    total = len(records)
    ok = sum(1 for r in records if r["outcome"] == "ok")
    err = sum(1 for r in records if r["outcome"] == "error")
    unk = total - ok - err
    by_op = Counter(r["operation"] for r in records)
    err_classes = Counter()
    graph_required = 0
    for r in records:
        if r["outcome"] == "error":
            err_classes[r["error_class"] or "unknown"] += 1
            if r["error_class"] and r["error_class"].lower() == "graph_required":
                graph_required += 1
    strata = {}
    for f in STRATA_FIELDS:
        if f in vf:
            strata[f] = {"status": "ok",
                         "counts": dict(sorted(Counter(r[f] for r in records).items()))}
        else:
            strata[f] = {"status": "unavailable", "counts": {}}
    bucket_counts = {}
    if records and records[0]["bucket_available"]:
        bucket_counts = dict(sorted(Counter(r["bucket"] for r in records).items()))
    return {
        "total": total, "ok": ok, "error": err, "unknown": unk,
        "ok_rate": r6(ok / total) if total else None,
        "error_rate": r6(err / total) if total else None,
        "by_tool": dict(sorted(Counter(r["tool"] for r in records).items())),
        "by_operation": {k: by_op.get(k, 0) for k in OPERATION_KEYS},
        "operation_status": "ok" if "operation" in vf else "unavailable",
        "error_classes": dict(sorted(err_classes.items())),
        "error_class_status": "ok" if ("error_class" in vf or "error_code" in vf) else "unavailable",
        "graph_required_count": graph_required if ("error_class" in vf or "error_code" in vf) else None,
        "by_bucket": bucket_counts,
        "bucket_status": "ok" if bucket_counts else "unavailable",
        "strata": strata,
    }


def output_metrics(records, mapping):
    vf = mapping["views"]["v_kg"]
    result = {"by_unit": {}, "by_operation_unit": {}}
    missing = []
    if "output_length" not in vf:
        missing.append("output_metrics_unavailable: output_length not mapped")
        result["nonempty_output_rate"] = {"status": "unavailable", "numerator": None,
                                          "denominator": None, "rate": None}
        result["nonempty_read_rate"] = {"status": "unavailable", "numerator": None,
                                        "denominator": None, "rate": None}
        return result, missing
    by_unit_recs = defaultdict(list)
    for r in records:
        if r["output_length"] is not None:
            by_unit_recs[r["output_unit"]].append(r)
    op_ok = "operation" in vf
    for unit in sorted(by_unit_recs):
        recs = by_unit_recs[unit]
        vals = sorted(r["output_length"] for r in recs)
        total_len = sum(vals)
        per_session = Counter()
        for r in recs:
            per_session[r["session_id"]] += r["output_length"]
        top = sorted(per_session.items(), key=lambda kv: (-kv[1], opaque_session(kv[0])))[:3]
        meta_len = sum(r["output_length"] for r in recs if r["operation"] == "meta") if op_ok else None
        result["by_unit"][unit] = {
            "calls_with_length": len(recs),
            "coverage": r6(len(recs) / len(records)) if records else None,
            "total_length": num_out(total_len),
            "p50": num_out(percentile(vals, 50)),
            "p95": num_out(percentile(vals, 95)),
            "max": num_out(vals[-1]) if vals else None,
            "top_session_share": r6(top[0][1] / total_len) if top and total_len else None,
            "top_sessions": [{"session": opaque_session(s), "length": num_out(v),
                              "share": r6(v / total_len) if total_len else None}
                             for s, v in top],
            "meta_length": num_out(meta_len) if meta_len is not None else None,
            "meta_share": r6(meta_len / total_len) if (meta_len is not None and total_len) else None,
        }
        if op_ok:
            per_op = defaultdict(list)
            for r in recs:
                per_op[r["operation"]].append(r["output_length"])
            result["by_operation_unit"].setdefault(unit, {})
            for op in sorted(per_op):
                v2 = sorted(per_op[op])
                result["by_operation_unit"][unit][op] = {
                    "calls": len(v2), "total_length": num_out(sum(v2)),
                    "p50": num_out(percentile(v2, 50)), "p95": num_out(percentile(v2, 95)),
                    "max": num_out(v2[-1])}
    ok_obs = [r for r in records if r["outcome"] == "ok" and r["output_length"] is not None]
    result["nonempty_output_rate"] = {
        "status": "ok", "numerator": sum(1 for r in ok_obs if r["output_length"] > 0),
        "denominator": len(ok_obs),
        "rate": r6(sum(1 for r in ok_obs if r["output_length"] > 0) / len(ok_obs)) if ok_obs else None}
    if "result_count" in vf and op_ok:
        reads = [r for r in records if r["outcome"] == "ok" and r["operation"] == "read"
                 and r["result_count"] is not None]
        result["nonempty_read_rate"] = {
            "status": "ok", "numerator": sum(1 for r in reads if r["result_count"] > 0),
            "denominator": len(reads),
            "rate": r6(sum(1 for r in reads if r["result_count"] > 0) / len(reads)) if reads else None}
    else:
        result["nonempty_read_rate"] = {"status": "unavailable", "numerator": None,
                                        "denominator": None, "rate": None}
        missing.append("nonempty_read_rate_unavailable: result_count/operation not mapped")
    if not op_ok:
        missing.append("meta_share_unavailable: operation not mapped")
    return result, missing


def retry_metrics(records, mapping):
    has_arg = "arg_hash" in mapping["views"]["v_kg"]
    by_session = defaultdict(list)
    for r in records:
        by_session[r["session_id"]].append(r)
    out = {"retry_events": 0, "eligible_denominator": 0, "same_arg": 0,
           "changed_arg": 0, "unknown_arg": 0, "sessions_with_retries": 0,
           "sessions_with_3plus_retries": 0, "max_chain_calls": 0,
           "max_same_arg_retry_run": 0, "arg_status": "ok" if has_arg else "unavailable"}
    monthly = defaultdict(lambda: {"retry_events": 0, "same_arg": 0,
                                   "changed_arg": 0, "unknown_arg": 0})
    for sid in sorted(by_session):
        recs = by_session[sid]
        prev = None
        in_chain = False
        chain_len = 0
        same_run = 0
        sess_retries = 0
        for r in recs:
            follows_error = prev is not None and prev["outcome"] == "error"
            if follows_error:
                out["eligible_denominator"] += 1
            if follows_error and prev["tool"] == r["tool"]:
                out["retry_events"] += 1
                sess_retries += 1
                chain_len = chain_len + 1 if in_chain else 2
                in_chain = True
                out["max_chain_calls"] = max(out["max_chain_calls"], chain_len)
                mk = "%04d-%02d" % (r["ts"].year, r["ts"].month)
                monthly[mk]["retry_events"] += 1
                if r["arg_hash"] is not None and prev["arg_hash"] is not None:
                    if r["arg_hash"] == prev["arg_hash"]:
                        out["same_arg"] += 1
                        monthly[mk]["same_arg"] += 1
                        same_run += 1
                        out["max_same_arg_retry_run"] = max(out["max_same_arg_retry_run"], same_run)
                    else:
                        out["changed_arg"] += 1
                        monthly[mk]["changed_arg"] += 1
                        same_run = 0
                else:
                    out["unknown_arg"] += 1
                    monthly[mk]["unknown_arg"] += 1
                    same_run = 0
            else:
                in_chain = r["outcome"] == "error"
                chain_len = 1 if in_chain else 0
                same_run = 0
            prev = r
        if sess_retries:
            out["sessions_with_retries"] += 1
        if sess_retries >= 3:
            out["sessions_with_3plus_retries"] += 1
    return out, dict(monthly)


def order_key(r):
    return (r["ts"], seq_sort(r["sequence_raw"]), r["call_id"])


def kg_first_metrics(records, session_rows, mapping):
    vf = mapping["views"]["v_kg"]
    sf = mapping["views"].get("v_session_kg", {})
    by_session = defaultdict(list)
    for r in records:
        by_session[r["session_id"]].append(r)
    sess_bucket = {}
    sess_view = {}
    for raw in (session_rows or []):
        sid = raw.get("session_id")
        if sid is None or str(sid).strip() == "":
            continue
        sid = str(sid).strip()
        if sid in sess_view:
            continue
        sess_view[sid] = raw
        if "bucket" in sf and raw.get("bucket") is not None and str(raw.get("bucket")).strip():
            sess_bucket[sid] = safe_bucket(raw.get("bucket"), mapping["bucket_allowlist"])
    base = mapping["all_tool_position_base"]
    early = late = subordinate = unknown_parent = 0
    by_bucket = defaultdict(lambda: {"eligible": 0, "early": 0, "late": 0, "no_kg": 0})
    monthly = defaultdict(lambda: {"eligible_sessions": 0, "early": 0, "late": 0})
    derived = False
    status = "unavailable"
    if "all_tool_position" in vf and "all_tool_count" in vf:
        derived = True
        status = "ok"
        for sid in sorted(by_session):
            recs = by_session[sid]
            top_vals = [r["is_top"] for r in recs if r["is_top"] is not None]
            is_top = top_vals[0] if top_vals else None
            if is_top is False:
                subordinate += 1
                continue
            if is_top is None:
                unknown_parent += 1
            all_counts = [r["all_count"] for r in recs if r["all_count"] is not None]
            positions = [r["all_pos"] for r in recs if r["all_pos"] is not None]
            if not all_counts or not positions or max(all_counts) < 5:
                continue
            bucket = next((r["bucket"] for r in recs if r["bucket_available"]), None) \
                or sess_bucket.get(sid, "unknown")
            rank = min(positions) - base + 1
            by_bucket[bucket]["eligible"] += 1
            mk = "%04d-%02d" % (recs[0]["ts"].year, recs[0]["ts"].month)
            monthly[mk]["eligible_sessions"] += 1
            if rank <= 3:
                early += 1
                by_bucket[bucket]["early"] += 1
                monthly[mk]["early"] += 1
            else:
                late += 1
                by_bucket[bucket]["late"] += 1
                monthly[mk]["late"] += 1
    elif session_rows and "all_tool_count" in sf and "kg_first_rank" in sf:
        derived = True
        status = "ok"
        for sid in sorted(sess_view):
            if sid not in by_session:
                continue
            raw = sess_view[sid]
            is_top = parse_top(raw.get("is_top_level")) if "is_top_level" in sf else None
            if is_top is False:
                subordinate += 1
                continue
            if is_top is None:
                unknown_parent += 1
            cnt = parse_int(raw.get("all_tool_count"))
            rank = parse_int(raw.get("kg_first_rank"))
            if cnt is None or cnt < 5 or rank is None or rank <= 0:
                continue
            bucket = sess_bucket.get(sid, "unknown")
            recs = by_session[sid]
            by_bucket[bucket]["eligible"] += 1
            mk = "%04d-%02d" % (recs[0]["ts"].year, recs[0]["ts"].month)
            monthly[mk]["eligible_sessions"] += 1
            if rank <= 3:
                early += 1
                by_bucket[bucket]["early"] += 1
                monthly[mk]["early"] += 1
            else:
                late += 1
                by_bucket[bucket]["late"] += 1
                monthly[mk]["late"] += 1
    # no-KG sessions: only from a session view declared to include them
    no_kg = {"status": "unavailable", "count": None}
    if mapping["session_view_includes_no_kg"] and session_rows \
            and "all_tool_count" in sf and "kg_first_rank" in sf:
        cnt_nokg = 0
        for sid in sorted(sess_view):
            if sid in by_session:
                continue
            raw = sess_view[sid]
            if "is_top_level" in sf and parse_top(raw.get("is_top_level")) is False:
                subordinate += 1
                continue
            cnt = parse_int(raw.get("all_tool_count"))
            rank_raw = raw.get("kg_first_rank")
            rank = parse_int(rank_raw)
            if cnt is not None and cnt >= 5 and (rank_raw is None or rank is None or rank <= 0):
                cnt_nokg += 1
                by_bucket[sess_bucket.get(sid, "unknown")]["no_kg"] += 1
        no_kg = {"status": "ok", "count": cnt_nokg}
    if not derived:
        subordinate = 0
        unknown_parent = 0
    out = {"status": status, "eligible_sessions": early + late, "early": early,
           "late": late, "no_kg": no_kg,
           "coverage_denominator": (early + late + no_kg["count"]) if no_kg["count"] is not None else None,
           "by_bucket": {k: dict(by_bucket[k]) for k in sorted(by_bucket)},
           "subordinate_sessions": subordinate,
           "unknown_parent_sessions": unknown_parent}
    return out, dict(monthly)


def reuse_metrics(records, mapping):
    vf = mapping["views"]["v_kg"]
    base = {"status": "unavailable", "id_source": mapping["reuse_id_source"],
            "unique_pairs": {"denominator": None, "numerator": None},
            "records": {"denominator": None, "numerator": None},
            "read_events_matching": None, "ambiguous_order_excluded": 0,
            "same_session_reads_excluded": 0, "graph_mismatch_reads_excluded": 0}
    if not ("returned_ids" in vf and "committed_ids" in vf and "graph" in vf):
        return base, ["reuse_unavailable: returned_ids/committed_ids/graph not mapped"]
    op_ok = "operation" in vf
    commits = {}  # (graph,node,session) -> rec
    commits_by_node = defaultdict(list)
    reads = []
    for r in records:
        if r["outcome"] != "ok" or r["graph_raw"] is None:
            continue
        for node in r["committed_ids"]:
            key = (r["graph_raw"], node, r["session_id"])
            if key not in commits:
                commits[key] = r
                commits_by_node[node].append((r["graph_raw"], r["session_id"], r))
        if (not op_ok) or r["operation"] == "read":
            for node in r["returned_ids"]:
                reads.append((node, r))
    reused_records = set()
    reused_pairs = set()
    read_events = 0
    ambiguous = same_sess = mismatch = 0
    for node, r in reads:
        qualified = False
        any_candidate = False
        for graph, csid, crec in commits_by_node.get(node, []):
            if order_key(r) <= order_key(crec):
                continue
            any_candidate = True
            if r["ts"] == crec["ts"] and (r["sequence_raw"] is None or crec["sequence_raw"] is None):
                ambiguous += 1
                continue
            if csid == r["session_id"]:
                same_sess += 1
                continue
            if graph != r["graph_raw"]:
                mismatch += 1
                continue
            reused_records.add((graph, node, csid))
            reused_pairs.add((graph, node))
            qualified = True
        if qualified:
            read_events += 1
        _ = any_candidate
    pairs = {(g, n) for (g, n, _s) in commits}
    base.update({"status": "ok",
                 "unique_pairs": {"denominator": len(pairs), "numerator": len(reused_pairs)},
                 "records": {"denominator": len(commits), "numerator": len(reused_records)},
                 "read_events_matching": read_events,
                 "ambiguous_order_excluded": ambiguous,
                 "same_session_reads_excluded": same_sess,
                 "graph_mismatch_reads_excluded": mismatch})
    return base, []


def cross_checks(con, mapping, records, window_start, window_end):
    out = []
    errors_expected = sum(1 for r in records if r["outcome"] == "error")
    sessions_expected = len({r["session_id"] for r in records})
    for vname in mapping["cross_check_views"]:
        fields = mapping["views"].get(vname, {})
        if "timestamp" not in fields:
            out.append({"view": vname, "status": "unavailable", "expected": None,
                        "actual": None, "match": None,
                        "reason": "timestamp not mapped for this view"})
            continue
        rows = fetch(con, vname, fields)
        actual = 0
        for raw in rows:
            dt = parse_ts(raw.get("timestamp"), mapping["timestamp_encoding"])
            if dt is not None and window_start <= dt < window_end:
                actual += 1
        expected = errors_expected if vname == "v_errors" else \
            (sessions_expected if vname == "v_kg_first" else None)
        if expected is None:
            out.append({"view": vname, "status": "unavailable", "expected": None,
                        "actual": actual, "match": None,
                        "reason": "no verified semantics for cross-check"})
        else:
            out.append({"view": vname, "status": "ok", "expected": expected,
                        "actual": actual, "match": expected == actual})
    return out


def build_report(db_path, mapping, from_date, to_date):
    start = datetime(from_date.year, from_date.month, from_date.day, tzinfo=timezone.utc)
    end = datetime(to_date.year, to_date.month, to_date.day, tzinfo=timezone.utc)
    uri = "file:" + quote(str(db_path)) + "?mode=ro"
    con = sqlite3.connect(uri, uri=True)
    try:
        con.execute("PRAGMA query_only=ON")
        con.execute("BEGIN")
        schema = introspect(con)
        validate_against_schema(mapping, schema)
        fp_data = {k: schema[k] for k in sorted(schema)}
        fingerprint = "sha256:" + hashlib.sha256(
            json.dumps(fp_data, sort_keys=True).encode("utf-8")).hexdigest()
        diag = Counter()
        vkg_fields = mapping["views"]["v_kg"]
        records = normalize_events(fetch(con, "v_kg", vkg_fields), mapping, start, end, diag)
        session_rows = []
        if "v_session_kg" in mapping["views"]:
            session_rows = fetch(con, "v_session_kg", mapping["views"]["v_session_kg"])
        checks = cross_checks(con, mapping, records, start, end)
    finally:
        con.close()
    missing = []
    calls = calls_metrics(records, mapping)
    if calls["operation_status"] == "unavailable":
        missing.append("operation_breakdown_unavailable: operation not mapped")
    if calls["bucket_status"] == "unavailable":
        missing.append("bucket_breakdown_unavailable: bucket/graph mapping absent")
    if calls["error_class_status"] == "unavailable":
        missing.append("error_classes_unavailable: error_class/error_code not mapped (unknown bucket used)")
    output, omissing = output_metrics(records, mapping)
    missing.extend(omissing)
    retries, retries_monthly = retry_metrics(records, mapping)
    kg_first, kg_monthly = kg_first_metrics(records, session_rows, mapping)
    if kg_first["status"] == "unavailable":
        missing.append("kg_first_unavailable: all_tool_position/all_tool_count or session view not mapped")
    if kg_first["no_kg"]["status"] == "unavailable":
        missing.append("kg_first_no_kg_unavailable: session view does not declare no-KG coverage")
    reuse, rmissing = reuse_metrics(records, mapping)
    missing.extend(rmissing)
    # monthly series (includes zero-call months)
    monthly = []
    for label in month_labels(start, end):
        mrecs = [r for r in records if "%04d-%02d" % (r["ts"].year, r["ts"].month) == label]
        mcalls = calls_metrics(mrecs, mapping)
        out_by_unit = {}
        for r in mrecs:
            if r["output_length"] is not None:
                out_by_unit[r["output_unit"]] = out_by_unit.get(r["output_unit"], 0) + r["output_length"]
        monthly.append({
            "month": label,
            "calls": {k: mcalls[k] for k in ("total", "ok", "error", "unknown",
                                             "ok_rate", "error_rate", "by_tool",
                                             "by_operation", "error_classes")},
            "retries": retries_monthly.get(label, {"retry_events": 0, "same_arg": 0,
                                                   "changed_arg": 0, "unknown_arg": 0}),
            "kg_first": kg_monthly.get(label, {"eligible_sessions": 0, "early": 0, "late": 0}),
            "output_by_unit": {k: num_out(v) for k, v in sorted(out_by_unit.items())},
        })
    comparisons = []
    for i in range(1, len(monthly)):
        prev, cur = monthly[i - 1]["calls"], monthly[i]["calls"]
        comparisons.append({
            "month": monthly[i]["month"],
            "attempts_delta": cur["total"] - prev["total"],
            "error_rate_delta": r6(cur["error_rate"] - prev["error_rate"])
            if cur["error_rate"] is not None and prev["error_rate"] is not None else None,
            "note": "descriptive only; no causal or release claim"})
    alerts = []
    def alert(name, value, triggered, unavailable=False):
        alerts.append({"name": name, "value": value,
                       "status": "unavailable" if unavailable else
                       ("triggered" if triggered else "not_triggered"),
                       "review_only": True})
    alert("error_rate_ge_2pct", calls["error_rate"],
          calls["error_rate"] is not None and calls["error_rate"] >= 0.02,
          unavailable=calls["error_rate"] is None)
    alert("graph_required_present", calls["graph_required_count"],
          bool(calls["graph_required_count"]),
          unavailable=calls["graph_required_count"] is None)
    meta_vals = [v["meta_share"] for v in output["by_unit"].values()
                 if v.get("meta_share") is not None]
    alert("meta_share_gt_10pct", max(meta_vals) if meta_vals else None,
          bool(meta_vals) and max(meta_vals) > 0.10, unavailable=not meta_vals)
    alert("same_arg_chain_3plus", retries["max_same_arg_retry_run"] if retries["arg_status"] == "ok" else None,
          retries["max_same_arg_retry_run"] >= 3,
          unavailable=retries["arg_status"] != "ok")
    top_vals = [v["top_session_share"] for v in output["by_unit"].values()
                if v.get("top_session_share") is not None]
    alert("top_session_share_gt_25pct", max(top_vals) if top_vals else None,
          bool(top_vals) and max(top_vals) > 0.25, unavailable=not top_vals)
    return {
        "schema_version": 1,
        "mapping_version": mapping["mapping_version"],
        "window": {"from": from_date.isoformat(), "to_exclusive": to_date.isoformat(),
                   "timestamp_encoding": mapping["timestamp_encoding"], "bounds": "UTC half-open [from,to)"},
        "source_schema_fingerprint": fingerprint,
        "real_input_verification": "NOT_RUN",
        "real_schema_status": "NOT_VERIFIED",
        "diagnostics": dict(sorted(diag.items())),
        "metrics": {"calls": calls, "output": output, "retries": retries,
                    "kg_first": kg_first, "reuse": reuse},
        "monthly": monthly,
        "comparisons": {"month_over_month": comparisons},
        "alerts": alerts,
        "cross_checks": checks,
        "missing_fields": missing,
        "method_notes": [
            "Percentiles: nearest-rank ceil(p*n/100) over observed lengths only.",
            "Output units reported as measured; chars/bytes/tokens never converted.",
            "Retry: same-session KG call with same tool immediately after an errored KG call (stable order: timestamp, sequence, call id).",
            "KG-first: top-level sessions with >=5 all-tool calls; early if first KG rank <=3, attributed to month of first KG call. No-KG counted only when the session view declares full coverage.",
            "Reuse: confirmed committed (graph,node,session) records later read (ok read, or any ok return when operation unmapped) in a different session on the same graph, strictly later in stable order; window-bounded (right-censored near window end). Proxy only, not effectiveness.",
            "Session outliers use deterministic opaque ids scoped to this report format; no raw session/graph/node/arg identifiers are emitted.",
            "Alerts are proposed human-review diagnostics, not gates.",
            "Real derived-DB schema is NOT_VERIFIED and real-input validation NOT_RUN unless the operator supplies a DB locally; this tool cannot verify provenance.",
        ],
    }


def render_markdown(report):
    m = report["metrics"]
    lines = ["# KG local usage report", "",
             "- Window (UTC half-open): %s to %s (%s)"
             % (report["window"]["from"], report["window"]["to_exclusive"],
                report["window"]["timestamp_encoding"]),
             "- Mapping version: %s" % report["mapping_version"],
             "- Source schema fingerprint: %s" % report["source_schema_fingerprint"],
             "- Real schema status: %s; real-input verification: %s"
             % (report["real_schema_status"], report["real_input_verification"]), ""]
    c = m["calls"]
    lines += ["## Calls", "",
              "| total | ok | error | unknown | ok_rate | error_rate |",
              "|---:|---:|---:|---:|---:|---:|",
              "| %s | %s | %s | %s | %s | %s |" % (c["total"], c["ok"], c["error"],
                                                  c["unknown"], c["ok_rate"], c["error_rate"]), ""]
    lines += ["## Monthly", "", "| month | attempts | ok | error | unknown | ok_rate | retries |",
              "|---|---:|---:|---:|---:|---:|---:|"]
    for mo in report["monthly"]:
        mc = mo["calls"]
        lines.append("| %s | %s | %s | %s | %s | %s | %s |" % (
            mo["month"], mc["total"], mc["ok"], mc["error"], mc["unknown"],
            mc["ok_rate"], mo["retries"]["retry_events"]))
    lines.append("")
    lines += ["## Errors", ""]
    if c["error_classes"]:
        lines += ["| class | count |", "|---|---:|"] + \
                 ["| %s | %s |" % (k, v) for k, v in c["error_classes"].items()]
    else:
        lines.append("No error calls in window.")
    r = m["retries"]
    lines += ["", "## Retries", "",
              "- retry_events=%s eligible=%s same_arg=%s changed_arg=%s unknown_arg=%s "
              "sessions_with_retries=%s max_chain_calls=%s"
              % (r["retry_events"], r["eligible_denominator"], r["same_arg"],
                 r["changed_arg"], r["unknown_arg"], r["sessions_with_retries"],
                 r["max_chain_calls"]), ""]
    k = m["kg_first"]
    lines += ["## KG-first", "",
              "- status=%s eligible_with_kg=%s early=%s late=%s no_kg=%s subordinate=%s"
              % (k["status"], k["eligible_sessions"], k["early"], k["late"],
                 k["no_kg"], k["subordinate_sessions"]), ""]
    u = m["reuse"]
    lines += ["## Cross-session reuse", "",
              "- status=%s unique_pairs=%s records=%s read_events_matching=%s "
              "same_session_excluded=%s graph_mismatch_excluded=%s ambiguous_excluded=%s"
              % (u["status"], u["unique_pairs"], u["records"], u["read_events_matching"],
                 u["same_session_reads_excluded"], u["graph_mismatch_reads_excluded"],
                 u["ambiguous_order_excluded"]), ""]
    lines += ["## Output by unit", ""]
    if m["output"]["by_unit"]:
        lines += ["| unit | observed | coverage | total | p50 | p95 | max | meta_share | top_session_share |",
                  "|---|---:|---:|---:|---:|---:|---:|---:|---:|"]
        for unit, v in m["output"]["by_unit"].items():
            lines.append("| %s | %s | %s | %s | %s | %s | %s | %s | %s |" % (
                unit, v["calls_with_length"], v["coverage"], v["total_length"],
                v["p50"], v["p95"], v["max"], v["meta_share"], v["top_session_share"]))
    else:
        lines.append("Unavailable (see missing fields).")
    lines += ["", "## Alerts (human review only)", "", "| alert | value | status |", "|---|---:|---|"]
    for a in report["alerts"]:
        lines.append("| %s | %s | %s |" % (a["name"], a["value"], a["status"]))
    lines += ["", "## Cross-checks", ""]
    for cc in report["cross_checks"]:
        lines.append("- %s: status=%s expected=%s actual=%s match=%s"
                     % (cc["view"], cc["status"], cc["expected"], cc["actual"], cc["match"]))
    lines += ["", "## Missing / unavailable", ""]
    lines += ["- %s" % x for x in report["missing_fields"]] or ["- none"]
    lines += ["", "## Method notes", ""]
    lines += ["- %s" % x for x in report["method_notes"]]
    lines.append("")
    return "\n".join(lines)


def main(argv=None):
    p = argparse.ArgumentParser(description="Read-only local KG usage analyzer")
    p.add_argument("--db", required=True, help="path to derived usage SQLite DB (read-only)")
    p.add_argument("--mapping", required=True, help="path to mapping JSON")
    p.add_argument("--from", dest="from_date", required=True, help="window start YYYY-MM-DD (UTC, inclusive)")
    p.add_argument("--to", dest="to_date", required=True, help="window end YYYY-MM-DD (UTC, exclusive)")
    p.add_argument("--out", required=True, help="output directory (local)")
    args = p.parse_args(argv)
    try:
        from_date = date.fromisoformat(args.from_date)
        to_date = date.fromisoformat(args.to_date)
    except ValueError:
        print("error: --from/--to must be YYYY-MM-DD", file=sys.stderr)
        return 2
    if not from_date < to_date:
        print("error: --from must be before --to", file=sys.stderr)
        return 2
    db_path = Path(args.db).resolve()
    if not db_path.is_file():
        print("error: database not found: %s" % args.db, file=sys.stderr)
        return 2
    out_dir = Path(args.out).resolve()
    out_json = out_dir / "usage-summary.json"
    out_md = out_dir / "usage-report.md"
    if db_path in (out_json, out_md) or out_dir == db_path:
        print("error: output path collides with input database", file=sys.stderr)
        return 2
    try:
        mapping = load_mapping(args.mapping)
        report = build_report(db_path, mapping, from_date, to_date)
    except SchemaError as exc:
        print("error: %s" % exc, file=sys.stderr)
        return 2
    out_dir.mkdir(parents=True, exist_ok=True)
    out_json.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    out_md.write_text(render_markdown(report), encoding="utf-8")
    print("wrote %s and %s" % (out_json, out_md))
    return 0


if __name__ == "__main__":
    sys.exit(main())


