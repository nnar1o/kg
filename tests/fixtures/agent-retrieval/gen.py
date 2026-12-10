#!/usr/bin/env python3
"""Deterministic generator for the frozen agent-retrieval corpus (sprint-016 task 1.1).

Frozen BEFORE any Agent-mode tuning: run once, commit outputs + manifest
hashes + baseline-ranked.json. Never edit cases/graphs to improve metrics;
regenerate only via this script (deterministic, stdlib only).

Writes beside this file: graph.json (core), graph-noisy.json (core + 2000
distractors), cases.json, manifest.json (FNV-1a hashes of the three files).

Distractor descriptions use a safe lorem pool: single generic terms only,
never a full positive query combination and never a discriminating atom
(zebra/quokka/mangrove/solstice/monsoon/vexed/flintneedle/kubernetes,
BUG-431-style ids, numerics 429/503/430, csv/spreadsheet together, shared
together with cache, invoice/retry together, http/2, c++, snake_case, ...).
"""
import json
import pathlib

HERE = pathlib.Path(__file__).resolve().parent


def fnv1a(b: bytes) -> str:
    h = 0xCBF29CE484222325
    for x in b:
        h ^= x
        h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return format(h, "016x")


def node(id, type_, name, desc="", facts=None, alias=None):
    return {
        "id": id,
        "type": type_,
        "name": name,
        "properties": {
            "description": desc,
            "domain_area": "",
            "provenance": "",
            "created_at": "",
            "importance": 0.5,
            "key_facts": facts or [],
            "alias": alias or [],
            "valid_from": "",
            "valid_to": "",
        },
        "source_files": [],
    }


CORE = [
    node("concept:invoice_retry", "Concept", "Invoice Retry Worker",
         "Retries failed payment invoices with backoff",
         ["BUG-431", "owner payments team"], ["BillRetry"]),
    node("bug:gateway_timeout", "Bug", "Gateway Timeout",
         "Payment gateway timed out", ["BUG-432"]),
    node("bug:ledger_mismatch", "Bug", "Ledger Mismatch", "ledger totals differ",
         ["BUG-4310"]),
    node("interface:payment_gateway", "Interface", "Payment Gateway",
         "gateway endpoint", ["com.example.PaymentGateway"]),
    node("concept:rate_limit_error", "Concept", "Rate Limit Error", "too many calls",
         ["HTTP 429"]),
    node("concept:service_unavailable", "Concept", "Service Unavailable",
         "backend down", ["HTTP 503"]),
    node("process:invoice_settlement", "Process", "Invoice Settlement",
         "settles invoices nightly"),
    node("concept:payment_ledger", "Concept", "Payment Ledger",
         "ledger of payments"),
    node("concept:worker_class", "Concept", "Worker Class", "worker implementation",
         ["InvoiceRetryWorker"]),
    node("concept:model_xz230", "Concept", "Model XZ230", "sensor model",
         ["XZ-230V device"]),
    node("decision:retry_policy", "Decision", "Retry Policy",
         "exponential backoff policy", ["jitter added"]),
    node("datastore:payment_store", "DataStore", "Payment Store", "primary store",
         ["sqlite", "payments.db"]),
    node("concept:zebra_quokka_audit", "Concept", "Zebra Quokka Audit",
         "zebra stripe audit", ["quokka ledger entry"]),
    node("concept:zebra_partial_report", "Concept", "Zebra Partial Report",
         "zebra quokka summary", ["plain summary"]),
    node("concept:neighbor_source_a", "Concept", "Neighbor Source A",
         "solstice harbor logistics"),
    node("concept:neighbor_source_b", "Concept", "Neighbor Source B",
         "monsoon kettle logistics"),
    node("concept:logistics_hub", "Concept", "Logistics Hub",
         "logistics overview coordination"),
    node("concept:mangrove_exact", "Concept", "Mangrove", "mangrove ecology note"),
    node("concept:mangrove_repeats", "Concept", "Mangrove Repeats",
         "mangrove mangrove mangrove mangrove dense repetition study"),
    node("concept:shared_cache_a", "Concept", "Shared Cache", "cache layer alpha"),
    node("concept:shared_cache_b", "Concept", "Shared Cache", "cache layer beta"),
    node("feature:csv_export", "Feature", "CSV Export",
         "csv spreadsheet export feature"),
    node("feature:pdf_export", "Feature", "PDF Export",
         "pdf document export feature"),
    node("bug:export_crash", "Bug", "Export Crash",
         "export crash during spreadsheet generation"),
    node("concept:unicode_zolc", "Concept", "Żółć",
         "unicode diacritics sample moth"),
    node("concept:unicode_plain", "Concept", "Unicode Plain", "ascii plain sample"),
    node("concept:cpp_parser", "Concept", "C++ Parser", "", ["C++ parser implementation"]),
    node("concept:csharp_parser", "Concept", "C# Parser", "", ["C# parser implementation"]),
    node("concept:http2_server", "Concept", "HTTP/2 Server", "second generation server"),
    node("concept:http3_server", "Concept", "HTTP/3 Server", "third generation server"),
    node("concept:snake_case_model", "Concept", "snake_case", "naming model"),
    node("concept:snake_words", "Concept", "snake case", "separate words naming"),
    node("concept:version_123", "Concept", "Version One", "", ["v1.2.3"]),
    node("concept:version_124", "Concept", "Version Two", "", ["v1.2.4"]),
    node("concept:auth_login_handler", "Concept", "Auth Login Handler",
         "handles login flow"),
    node("concept:auth_token_service", "Concept", "Token Service", "token issuing",
         ["authentication tokens"]),
    node("concept:auth_history_museum", "Concept", "Auth History Museum",
         "authentication museum exhibit"),
    node("concept:note_only_term", "Concept", "Meeting Notes Archive",
         "misc meeting notes"),
    node("concept:ledger_sync", "Concept", "Ledger Sync", "nightly sync",
         ["mirrors concept:invoice_retry nightly"]),
    node("concept:meeting_time", "Concept", "Meeting Time", "daily standup",
         ["daily at 12:30"]),
    node("concept:cold_archive_a", "Concept", "Cold Archive A",
         "cold storage archive tier alpha"),
    node("concept:cold_archive_b", "Concept", "Cold Archive B",
         "cold storage archive tier beta"),
    node("concept:cold_archive_c", "Concept", "Cold Archive C",
         "cold storage archive tier gamma"),
]

EDGES = [
    {"source_id": "concept:neighbor_source_a", "relation": "USES",
     "target_id": "concept:logistics_hub",
     "properties": {"detail": "", "valid_from": "", "valid_to": "",
                    "bidirectional": False, "score_components": {}}},
    {"source_id": "concept:neighbor_source_b", "relation": "USES",
     "target_id": "concept:logistics_hub",
     "properties": {"detail": "", "valid_from": "", "valid_to": "",
                    "bidirectional": False, "score_components": {}}},
    {"source_id": "concept:invoice_retry", "relation": "USES",
     "target_id": "interface:payment_gateway",
     "properties": {"detail": "", "valid_from": "", "valid_to": "",
                    "bidirectional": False, "score_components": {}}},
]

NOTES = [
    {"id": "note:zebra_audit", "node_id": "concept:zebra_quokka_audit",
     "body": "vexed details recorded", "tags": ["audit"], "author": "",
     "created_at": "", "provenance": "", "source_files": []},
    {"id": "note:flint", "node_id": "concept:note_only_term",
     "body": "quarterly flintneedle review notes", "tags": ["quarterly"],
     "author": "", "created_at": "", "provenance": "", "source_files": []},
]

NOISE_POOL = ["gamma", "delta", "epsilon", "zeta", "lorem", "ipsum", "vector",
              "matrix", "harborview", "kettlebell", "ledgerline", "cachet",
              "storageful", "exportable", "httpx", "paymentsx", "workforce",
              "invoiced", "retried", "separate", "archivex", "coldsnap"]
NOISE_TEMPLATES = [
    "generic filler record about {a} and {b} topics",
    "routine documentation mentioning {a} only",
    "archival listing tagged {a} with {b} undertones",
    "plain catalog entry covering {a} matters",
    "boilerplate summary referencing {b} themes",
    "everyday record concerning {a} affairs and {b} notes",
]


def distractors(count=2000):
    out = []
    for i in range(count):
        a = NOISE_POOL[i % len(NOISE_POOL)]
        b = NOISE_POOL[(i * 7 + 3) % len(NOISE_POOL)]
        desc = NOISE_TEMPLATES[i % len(NOISE_TEMPLATES)].format(a=a, b=b)
        out.append(node(f"concept:noise_{i:04d}", "Concept",
                        f"Noise {a.title()} {b.title()}", desc,
                        [f"filler {a}"]))
    return out


def graph(name, nodes):
    return {
        "metadata": {"name": name, "schema_version": 1, "version": "1.0",
                     "description": f"agent-retrieval fixture {name}",
                     "node_count": len(nodes), "edge_count": len(EDGES)},
        "nodes": nodes,
        "edges": EDGES,
        "notes": NOTES,
    }


CASES = [
    # (id, kind, query, expected, exact_top1)
    ("canonical_id", "canonical_id", "concept:invoice_retry",
     ["concept:invoice_retry"], True),
    ("legacy_id", "legacy_id", "K:invoice_retry",
     ["concept:invoice_retry"], True),
    ("canonical_feature", "canonical_id", "feature:csv_export",
     ["feature:csv_export"], True),
    ("exact_name", "exact_name", "Invoice Retry Worker",
     ["concept:invoice_retry"], True),
    ("exact_alias", "exact_alias", "BillRetry",
     ["concept:invoice_retry"], True),
    ("external_ticket", "external_id", "BUG-431",
     ["concept:invoice_retry"], False),
    ("class_id", "class_id", "com.example.PaymentGateway",
     ["interface:payment_gateway"], False),
    ("component_id", "class_id", "InvoiceRetryWorker",
     ["concept:worker_class"], False),
    ("numeric_429", "numeric", "429", ["concept:rate_limit_error"], False),
    ("numeric_503", "numeric", "503", ["concept:service_unavailable"], False),
    ("split_desc_fact_note", "split_multi", "zebra quokka vexed",
     ["concept:zebra_quokka_audit"], False),
    ("exact_vs_repeats", "exact_name", "Mangrove",
     ["concept:mangrove_exact", "concept:mangrove_repeats"], True),
    ("equal_names_tie", "multi", "Shared Cache",
     ["concept:shared_cache_a", "concept:shared_cache_b"], False),
    ("feature_exact_name", "feature", "CSV Export",
     ["feature:csv_export"], True),
    ("feature_desc", "feature", "csv spreadsheet",
     ["feature:csv_export"], False),
    ("unicode_exact", "unicode", "ŻÓŁĆ", ["concept:unicode_zolc"], True),
    ("cpp_atom", "technical", "C++", ["concept:cpp_parser"], False),
    ("csharp_atom", "technical", "C#", ["concept:csharp_parser"], False),
    ("http2_atom", "technical", "HTTP/2", ["concept:http2_server"], False),
    ("snake_case_atom", "technical", "snake_case",
     ["concept:snake_case_model"], True),
    ("version_atom", "technical", "v1.2.3", ["concept:version_123"], False),
    ("model_atom", "technical", "XZ-230V", ["concept:model_xz230"], False),
    ("synonym_group", "multi", "auth login authentication",
     ["concept:auth_login_handler", "concept:auth_token_service",
      "concept:auth_history_museum"], False),
    ("note_only", "note", "flintneedle", ["concept:note_only_term"], False),
    ("note_multi", "note", "quarterly flintneedle",
     ["concept:note_only_term"], False),
    ("time_atom", "technical", "12:30", ["concept:meeting_time"], False),
    ("split_fact_file", "split_multi", "sqlite payments.db",
     ["datastore:payment_store"], False),
    ("split_desc_fact", "split_multi", "exponential jitter",
     ["decision:retry_policy"], False),
    ("neighbor_source_direct", "direct", "solstice harbor",
     ["concept:neighbor_source_a"], False),
    ("cold_multi", "multi", "cold storage archive",
     ["concept:cold_archive_a", "concept:cold_archive_b",
      "concept:cold_archive_c"], False),
    ("mixed_stopword", "multi", "the quokka",
     ["concept:zebra_quokka_audit", "concept:zebra_partial_report"], False),
    ("zebra_quokka_pair", "multi", "zebra quokka",
     ["concept:zebra_quokka_audit", "concept:zebra_partial_report"], False),
    ("invoice_retry_pair", "exact_name", "invoice retry",
     ["concept:invoice_retry"], False),
]

NO_MATCH = [
    ("neg_near_ticket", "near_ticket", "BUG-999"),
    ("neg_ticket_suffix", "near_ticket", "BUG-4311"),
    ("neg_numeric_near", "near_ticket", "430"),
    ("neg_cpp_plus", "technical", "C+++"),
    ("neg_http9", "technical", "HTTP/9"),
    ("neg_version_near", "technical", "v1.2.9"),
    ("neg_neighbor_split", "neighbor_only", "solstice monsoon"),
    ("neg_partial_multi", "weak_partial", "zebra quokka absentword"),
    ("neg_unknown_canonical", "unknown_id", "concept:does_not_exist_xyz"),
    ("neg_unknown_legacy", "unknown_id", "K:does_not_exist_xyz"),
    ("neg_case_canonical", "unknown_id", "concept:Invoice_Retry"),
    ("neg_unrelated", "unrelated", "kubernetes helm ingress"),
    ("neg_all_stopword_en", "all_stopword", "the and of"),
    ("neg_all_stopword_pl", "all_stopword", "i oraz lub"),
    ("neg_compound_substring", "weak_partial", "zebraquokka"),
    ("neg_partial_cache", "weak_partial", "cache kubernetes"),
    ("neg_partial_solstice", "weak_partial", "solstice absentword"),
    ("neg_time_near", "technical", "12:31"),
]


def main():
    noisy = CORE + distractors()
    files = {
        "graph.json": graph("agent-retrieval-core", CORE),
        "graph-noisy.json": graph("agent-retrieval-noisy", noisy),
        "cases.json": {
            "fixture_version": "agent-retrieval/v1",
            "k": 5,
            "cases": [
                {"id": cid, "kind": kind, "query": q, "expected": exp,
                 "exact_top1": top1}
                for cid, kind, q, exp, top1 in CASES
            ],
            "no_match": [
                {"id": nid, "kind": kind, "query": q}
                for nid, kind, q in NO_MATCH
            ],
        },
    }
    hashes = {}
    for fname, payload in files.items():
        text = json.dumps(payload, ensure_ascii=False, indent=1) + "\n"
        path = HERE / fname
        path.write_text(text, encoding="utf-8")
        hashes[fname] = fnv1a(path.read_bytes())
    manifest = {
        "fixture_version": "agent-retrieval/v1",
        "generator": "gen.py",
        "files": hashes,
        "core_nodes": len(CORE),
        "noisy_nodes": len(noisy),
        "distractors": len(noisy) - len(CORE),
        "positive_cases": len(CASES),
        "negative_cases": len(NO_MATCH),
    }
    (HERE / "manifest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"wrote graph.json ({len(CORE)} nodes), graph-noisy.json ({len(noisy)} nodes), "
          f"cases.json ({len(CASES)}+{len(NO_MATCH)}), manifest.json {hashes}")


if __name__ == "__main__":
    main()
