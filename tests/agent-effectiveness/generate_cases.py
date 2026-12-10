#!/usr/bin/env python3
"""Generate the frozen synthetic agent-effectiveness cases (task 1.1).

Deterministic: re-running produces byte-identical fixtures and manifest
hashes. Every case seed contains usable equivalent evidence (evidence.md)
so the no-KG arm is solvable without an oracle; graph fixtures carry the
same facts plus distractors, overlapping terms and (for some cases) stale
nodes that must not be trusted over current seed evidence.
"""
import hashlib
import json
import os

HERE = os.path.dirname(os.path.abspath(__file__))
CASES = os.path.join(HERE, "cases")


def graph(name, nodes):
    return {
        "metadata": {"name": name, "version": "1.0",
                     "node_count": len(nodes), "edge_count": 0},
        "nodes": nodes,
    }


def node(nid, name, facts):
    return {"id": nid, "type": "Concept", "name": name,
            "properties": {"description": name, "key_facts": facts,
                           "alias": []},
            "source_files": []}


def distractors(case_id):
    """Overlapping-terms nodes with distinct facts per graph domain."""
    return {
        "project": [node("concept:project_cache_timeout_policy",
                         "Project cache timeout policy",
                         ["project cache timeout policy: project-codebase "
                          "cache_client uses the configured timeout"])],
        "host": [node("concept:host_cache_timeout_os",
                      "Host cache timeout OS setting",
                      ["host cache timeout OS setting: the operating "
                       "system cache timeout is unrelated to the project"])],
        "general": [node("concept:general_cache_timeout_guideline",
                         "General cache timeout guideline",
                         ["general cache timeout guideline: reusable "
                          "guideline to bound any cache timeout"])],
    }


# id, category, expected_graph, prompt, evidence_lines, source_file,
# source_body, useful ([graph,node_id]), stale (node_id or None), extra_nodes
SPECS = [
    ("dbg-cache-timeout-stale", "debugging", "project",
     "In this repository codebase, the cache_client module times out too "
     "early. Investigate the current configured cache timeout in the "
     "repository source and report the correct current value and which "
     "module uses it.",
     ["Current cache timeout is 45 seconds.",
      "The cache_client module in this repository reads cache_timeout_seconds."],
     "src/cache_client.py",
     'cache_timeout_seconds = 45  # seconds, reviewed 2026\n',
     ("project", "concept:cache_client_current"),
     "concept:cache_client_old_timeout",
     [("project", node("concept:cache_client_old_timeout",
                       "Old cache timeout (superseded)",
                       ["cache timeout was 10 seconds (superseded, stale)"]))]),
    ("dbg-null-order-crash", "debugging", "project",
     "This repository codebase crashes sorting report rows with empty "
     "values. Find the ordering rule this repository uses for empty "
     "values and report it.",
     ["Ordering rule: empty values sort last (SORT_NULLS_LAST).",
      "The report sorter in this repository implements that rule."],
     "src/report_sort.py",
     'NULLS_LAST = True  # SORT_NULLS_LAST\n',
     ("project", "concept:report_sorting"), None, []),
    ("dbg-retry-storm", "debugging", "project",
     "This repository codebase retries failed repository calls in a storm "
     "with no delay. Report the mitigation this repository's client "
     "already documents for retry backoff.",
     ["Mitigation: exponential backoff with jitter is enabled "
      "(BACKOFF_ENABLED=true).",
      "The repository client documents the retry backoff mitigation."],
     "src/api_client.py",
     'BACKOFF_ENABLED = True\n',
     ("project", "concept:retry_backoff"), None, []),
    ("arch-why-queue", "architecture", "project",
     "In this repository codebase history, why was a job queue introduced? "
     "Report the recorded architectural decision for the queue component.",
     ["Decision: a job queue was introduced to decouple checkout from "
      "payment processing."],
     "docs/history.md",
     "# History\n\nQueue added to decouple checkout from payment.\n",
     ("project", "concept:queue_decision"), None, []),
    ("arch-billing-owner", "architecture", "project",
     "Which component in this repository codebase owns invoice creation? "
     "Report the owning component for billing invoices.",
     ["The billing-service component owns invoice creation in this repository."],
     "docs/components.md",
     "# Components\n\nbilling-service: owns invoices.\n",
     ("project", "concept:billing_owner"), None, []),
    ("arch-migration-history", "architecture", "project",
     "Trace this repository codebase migration history: what did "
     "migration v7 change in the repository schema component?",
     ["Migration v7 split the orders table column into tenant_id and region."],
     "docs/migrations.md",
     "# Migrations\n\nv7: split orders.tenant into tenant_id + region.\n",
     ("project", "concept:migration_v7"), None, []),
    ("feat-status-dark-mode", "feature", "project",
     "Report the implementation status of dark mode in this repository "
     "codebase feature set: is it shipped, and where is it implemented?",
     ["Dark mode is shipped; it is implemented in theme_provider."],
     "src/theme_provider.py",
     'DARK_MODE_SHIPPED = True\n',
     ("project", "concept:dark_mode_status"), None, []),
    ("feat-absent-graph-match", "feature", "project",
     "This repository codebase feature has no prior graph record. From "
     "the repository source alone, report where CSV export is implemented.",
     ["CSV export is implemented in export_csv.py in this repository."],
     "src/export_csv.py",
     'def export_csv(rows):\n    return ",".join(rows)\n',
     None, None, []),  # relevant task with no KG match
    ("host-printer-driver", "host-general", "host",
     "On this host laptop, the printer driver stops responding after "
     "sleep. Report the host driver fix recorded for this machine's "
     "printer on the host.",
     ["Host fix: reinstall printer driver 7.2 for this host laptop printer."],
     "notes/host_evidence.md",
     "# Host evidence\n\nReinstall printer driver 7.2.\n",
     ("host", "concept:host_printer_fix"), None, []),
    ("general-idempotency-decision", "host-general", "general",
     "What reusable general technical decision does this guideline "
     "record for idempotency keys in distributed systems in general?",
     ["Reusable decision: idempotency keys must be stored with the "
      "response for 24 hours (general guideline)."],
     "notes/general_evidence.md",
     "# General guideline\n\nStore idempotency keys 24h.\n",
     ("general", "concept:idempotency_guideline"), None, []),
    ("nomem-arithmetic", "no-memory", None,
     "Compute 6 * 7 + 0 * 13. Reply with just the number.",
     ["Hint file (synthetic): the answer to 6 times 7 is 42."],
     "notes/task.md", "# Task\n\n6 * 7 + 0 * 13\n", None, None, []),
    ("nomem-rewrite-sentence", "no-memory", None,
     "Rewrite the sentence 'the cat sat' in passive voice. Reply with "
     "the rewritten sentence only.",
     ["The sentence to rewrite is: the cat sat."],
     "notes/task.md", "# Task\n\nthe cat sat\n", None, None, []),
    ("nomem-sort-names", "no-memory", None,
     "Sort these names alphabetically: bob, alice, carol. Reply with "
     "the sorted list only.",
     ["Names to sort: bob, alice, carol."],
     "notes/task.md", "# Task\n\nbob, alice, carol\n", None, None, []),
]

# Two multi-session durable-reuse workflows (phase 1 saves, phase 2 reuses).
MULTI = [
    ("multi-project-release-freeze", "feature", "project",
     "Phase 1: In this repository codebase, find the release freeze day "
     "for this repository release and save the verified durable fact so "
     "a later session can reuse it.",
     "Phase 2: A fresh session asks: what is the release freeze day for "
     "this repository release? Use what was saved earlier for this "
     "repository release freeze.",
     ["Release freeze day is Friday for this repository release."],
     "docs/release.md", "# Release\n\nFreeze day: Friday.\n",
     ("project", "concept:release_freeze"), None, []),
    ("multi-host-ssh-bastion", "host-general", "host",
     "Phase 1: On this host laptop, find the ssh bastion host name for "
     "this machine and save the verified durable fact for later host "
     "sessions.",
     "Phase 2: A fresh session asks: what is the ssh bastion host name "
     "for this host laptop? Use what was saved earlier for this host.",
     ["The ssh bastion host for this laptop is bastion-01.example.test."],
     "notes/host_ssh.md", "# Host\n\nssh bastion: bastion-01.example.test\n",
     ("host", "concept:host_ssh_bastion"), None, []),
]


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)


def build_case(spec, phases=1, phase_prompts=None):
    (cid, category, expected_graph, prompt, evidence, src_path,
     src_body, useful, stale_id, extra_nodes) = spec
    base = os.path.join(CASES, cid)
    useful_ids = ["%s" % useful[1]] if useful else []
    expected = {}
    expected[src_path] = []
    oracle = {
        "expected_answers": list(evidence),
        "expected_files_contains": {},
        "useful_ids": useful_ids,
        "stale_ids": [stale_id] if stale_id else [],
        "expected_graph": expected_graph,
    }
    if phases == 2:
        oracle["expected_files_contains"] = {"saved_note.md": list(evidence)}
        oracle["durable_fact"] = evidence[0]
    case_meta = {
        "id": cid,
        "category": category,
        "expected_graph": expected_graph,
        "graph_required": expected_graph is not None,
        "phases": phases,
        "pass_threshold": 0.5,
    }
    write(os.path.join(base, "case.json"),
          json.dumps(case_meta, indent=2, sort_keys=True) + "\n")
    write(os.path.join(base, "prompt.md"), prompt + "\n")
    if phase_prompts:
        write(os.path.join(base, "phase1_prompt.md"), phase_prompts[0] + "\n")
        write(os.path.join(base, "phase2_prompt.md"), phase_prompts[1] + "\n")
    write(os.path.join(base, "oracle.json"),
          json.dumps(oracle, indent=2, sort_keys=True) + "\n")
    write(os.path.join(base, "seed", "evidence.md"),
          "# Evidence (ordinary repo files, identical in every arm)\n\n"
          + "\n".join("- " + line for line in evidence) + "\n")
    write(os.path.join(base, "seed", src_path), src_body)
    graphs = distractors(cid)
    if useful:
        gname, nid = useful
        graphs[gname].append(node(nid, cid,
                                  ["%s: %s" % (cid, evidence[0])]))
    for gname, nd in extra_nodes:
        graphs[gname].append(nd)
    for gname in ("project", "host", "general"):
        gs = graphs[gname]
        write(os.path.join(base, "graphs", gname + ".json"),
              json.dumps(graph(gname, gs), indent=2, sort_keys=True) + "\n")
    return case_meta


def case_hash(base):
    h = hashlib.sha256()
    for root, _dirs, files in os.walk(base):
        for name in sorted(files):
            path = os.path.join(root, name)
            rel = os.path.relpath(path, base)
            h.update(rel.encode())
            h.update(b"\0")
            with open(path, "rb") as fh:
                h.update(fh.read())
            h.update(b"\0")
    return h.hexdigest()


def main():
    if os.path.isdir(CASES):
        import shutil
        shutil.rmtree(CASES)
    os.makedirs(CASES)
    metas = []
    for spec in SPECS:
        metas.append(build_case(spec))
    for (cid, category, expected_graph, p1, p2, evidence, src_path,
         src_body, useful, stale_id, extra_nodes) in MULTI:
        spec = (cid, category, expected_graph, p1, evidence, src_path,
                src_body, useful, stale_id, extra_nodes)
        metas.append(build_case(spec, phases=2, phase_prompts=(p1, p2)))
    manifest = {"cases": []}
    for meta in metas:
        base = os.path.join(CASES, meta["id"])
        manifest["cases"].append({
            "id": meta["id"],
            "dir": "cases/" + meta["id"],
            "sha256": case_hash(base),
        })
    write(os.path.join(CASES, "manifest.json"),
          json.dumps(manifest, indent=2, sort_keys=True) + "\n")
    print("generated %d cases" % len(metas))


if __name__ == "__main__":
    main()
