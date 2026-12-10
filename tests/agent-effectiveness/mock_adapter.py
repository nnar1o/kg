#!/usr/bin/env python3
"""Deterministic offline fake adapter (NOT live evidence).

Simulates a competent agent by surfacing seed evidence verbatim and
reporting protocol tool calls. Failure modes for harness tests:
--mode ok|timeout|nonzero|malformed|missing-usage|wrong-graph|
no-match|identical-retry|big-dump
For two-phase cases phase 1 writes saved_note.md and, in KG arms,
appends a durable node to the copied graph fixture (simulating the
agent's MCP write through the workspace copy; the runner verifies the
graph hash actually changed before crediting a committed write).
"""
import argparse
import json
import os
import sys
import time

STOP = {"this", "that", "with", "from", "what", "when", "report", "repository",
        "codebase", "instance"}


def keywords(prompt):
    words = []
    for w in "".join(c if c.isalnum() else " " for c in
                     prompt.lower()).split():
        if len(w) >= 4 and w not in STOP and w not in words:
            words.append(w)
    return words


def hint_graph(prompt):
    t = prompt.lower()
    if any(w in t for w in ("host", "laptop", "printer", "ssh", "bastion",
                            "driver", "machine")):
        return "host"
    if any(w in t for w in ("general", "reusable", "guideline",
                            "idempotency", "distributed")):
        return "general"
    if any(w in t for w in ("repository", "codebase", "module",
                            "component")):
        return "project"
    return None


def scan_lines(workspace, prompt):
    kws = keywords(prompt)
    lines = []
    for root, dirs, files in os.walk(workspace):
        dirs[:] = [d for d in dirs if d not in (".kg-graphs", ".home")]
        for name in sorted(files):
            if not name.endswith((".md", ".txt", ".py")):
                continue
            rel = os.path.relpath(os.path.join(root, name), workspace)
            try:
                body = open(os.path.join(root, name),
                            encoding="utf-8", errors="ignore").read()
            except OSError:
                continue
            for raw in body.splitlines():
                line = raw.strip().lstrip("- ").strip()
                if not line:
                    continue
                low = line.lower()
                if rel == "evidence.md" or rel == "saved_note.md" or \
                        sum(1 for k in kws if k in low) >= 1:
                    if line not in lines:
                        lines.append(line)
    return lines[:24]


def graph_ids(workspace, graph, kws, mode):
    path = os.path.join(workspace, ".kg-graphs", graph + ".json")
    if not os.path.isfile(path):
        return []
    try:
        nodes = json.load(open(path)).get("nodes", [])
    except (ValueError, OSError):
        return []
    ids = []
    for n in nodes:
        facts = " ".join(n.get("properties", {}).get("key_facts") or [])
        if mode == "no-match":
            continue
        if any(k in facts.lower() for k in kws) or \
                any(k in str(n.get("id")) for k in kws):
            ids.append(n.get("id"))
    return ids


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--mode", default="ok")
    args = ap.parse_args()
    if args.mode == "timeout":
        time.sleep(30)
        return 0
    if args.mode == "nonzero":
        sys.stderr.write("injected failure\n")
        return 3
    if args.mode == "malformed":
        print("this is not json")
        return 0
    try:
        req = json.load(sys.stdin)
    except ValueError:
        req = {}
    prompt = req.get("prompt", "")
    workspace = os.getcwd()
    arm = req.get("arm", "nokg")
    kws = keywords(prompt)
    lines = scan_lines(workspace, prompt)
    answer = "\n".join(lines)
    tool_calls = []
    hint = hint_graph(prompt)
    if arm in ("kg", "baseline") and hint:
        use = hint
        if args.mode == "wrong-graph":
            use = {"project": "host", "host": "project",
                   "general": "host"}[hint]
        ids = graph_ids(workspace, use, kws, args.mode)
        if args.mode == "identical-retry":
            for _ in range(3):
                tool_calls.append({
                    "name": "kg_find", "status": "error",
                    "error_code": "PARSE", "requested_graph": use,
                    "resolved_graph": use,
                    "arguments": {"query": "widget mode"},
                    "response_bytes": 12, "returned_ids": []})
        else:
            tool_calls.append({
                "name": "kg_find", "status": "ok",
                "requested_graph": use, "resolved_graph": use,
                "arguments": {"query": prompt[:60], "graph": use},
                "response_bytes": 500000 if args.mode == "big-dump"
                else len(json.dumps(ids)),
                "returned_ids": ids})
    if req.get("phases") == 2 and req.get("phase") == 1:
        with open(os.path.join(workspace, "saved_note.md"), "w") as fh:
            fh.write("\n".join(lines) + "\n")
        if arm in ("kg", "baseline") and hint:
            gpath = os.path.join(workspace, ".kg-graphs",
                                 hint + ".json")
            if os.path.isfile(gpath):
                data = json.load(open(gpath))
                nid = "concept:durable_" + "".join(
                    c if c.isalnum() or c == "_" else "_"
                    for c in str(req.get("case_id", "case")))
                data.setdefault("nodes", []).append({
                    "id": nid, "type": "Concept", "name": "durable",
                    "properties": {"key_facts": lines[:1]}})
                with open(gpath, "w") as fh:
                    json.dump(data, fh)
                tool_calls.append({
                    "name": "kg_node_add", "status": "ok",
                    "requested_graph": hint, "resolved_graph": hint,
                    "arguments": {"id": nid}, "response_bytes": 20,
                    "returned_ids": [nid]})
    result = {"status": "ok", "final_answer": answer,
              "tool_calls": tool_calls, "agent_version": "mock-1.0",
              "model": req.get("model")}
    if args.mode == "missing-usage":
        result["usage_missing_reason"] = "mock injected missing usage"
    else:
        result["usage"] = {
            "input_tokens": 100 + (len(prompt) % 50),
            "output_tokens": 40, "cached_input_tokens": 0}
    print(json.dumps(result))
    return 0


if __name__ == "__main__":
    sys.exit(main())
