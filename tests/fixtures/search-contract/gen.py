#!/usr/bin/env python3
"""Generate the frozen explicit-search corpus (task 11.7).

Every oracle row of openspec/changes/archive/2026-12-09-complete-typed-api/
search-contract.md section 6 plus the extra cases listed there (invalid
inputs, exclude phrase vs split fields, repeated PHRASE term, Unicode,
metadata-hidden exact ID, zero hits, offset>=total, independent groups are
covered by the runner, equal-score tie, explain parity inputs).

Schema per case: {id, graph, query, options, expected_ids, expected_total,
expected_returned, expected_order?, categories, ...}
- expected_ids: FULL eligible set after exclusions/filters, before paging.
- expected_total: page.total (after filters, before offset/limit).
- expected_returned: hits on the configured page.
- expected_order: only where order is algorithm-independent (documented
  sort/tie rule); for paging cases it is the expected page slice.

Run: python3 gen.py   (rewrites graph-*.json and cases.json deterministically)
"""
import json, pathlib

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent.parent


def fnv1a(b: bytes) -> str:
    h = 0xCBF29CE484222325
    for x in b:
        h = ((h ^ x) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return format(h, "016x")


def N(i, name, type="Concept", desc="", facts=None, alias=None, conf=None,
      imp=0.5, created="", vf="", vt="", domain="", prov=""):
    p = {"description": desc, "domain_area": domain, "provenance": prov,
         "created_at": created, "importance": imp,
         "key_facts": facts or [], "alias": alias or [],
         "valid_from": vf, "valid_to": vt}
    if conf is not None:
        p["confidence"] = conf
    return {"id": i, "type": type, "name": name, "properties": p, "source_files": []}


def G(name, nodes, edges=None, notes=None):
    return {"metadata": {"name": name, "schema_version": 1, "version": "1.0",
                         "description": f"search-contract fixture {name}",
                         "node_count": len(nodes), "edge_count": len(edges or [])},
            "nodes": nodes, "edges": edges or [], "notes": notes or []}


def E(s, r, t):
    return {"source_id": s, "relation": r, "target_id": t,
            "properties": {"detail": "", "valid_from": "", "valid_to": "",
                           "bidirectional": False, "score_components": {}}}


GRAPHS = {
    "http": G("sc-http", [
        N("concept:a", "HTTP 401 Unauthorized"), N("concept:b", "HTTP 403 Forbidden"),
        N("concept:c", "HTTP authentication"), N("concept:d", "Error 401")]),
    "db": G("sc-db", [
        N("concept:a", "db", facts=["migration"]), N("concept:b", "database"),
        N("concept:c", "migration"), N("concept:d", "unrelated")],
        edges=[E("concept:d", "LINKED_TO", "concept:a")]),
    "auth": G("sc-auth", [
        N("concept:a", "login"), N("concept:b", "auth"),
        N("concept:c", "authentication"), N("concept:d", "unrelated")]),
    "tech": G("sc-tech", [
        N("concept:cpp", "C++"), N("concept:csharp", "C#"), N("concept:c", "C"),
        N("concept:cppp", "C+++"), N("concept:http2", "HTTP/2"), N("concept:http3", "HTTP/3"),
        N("concept:http_2", "HTTP 2"), N("concept:http", "HTTP"),
        N("concept:v123", "v1.2.3"), N("concept:v124", "v1.2.4"), N("concept:v_1_2_3", "v1 2 3"),
        N("concept:snake_case", "snake_case"), N("concept:snake-case", "snake-case"),
        N("concept:snake_case_words", "snake case")]),
    "unicode": G("sc-unicode", [
        N("concept:a", "ŻÓŁĆ"), N("concept:b", "zolc"),
        N("concept:c", "Z\u0307O\u0301\u0141C\u0301")]),
    "phrase": G("sc-phrase", [
        N("concept:a", "a not b"), N("concept:b", "a b"), N("concept:c", "a then not b"),
        N("concept:dm", "database migration"), N("concept:md", "migration database"),
        N("concept:dsm", "database slow migration"),
        N("concept:split", "database", facts=["unrelated words here"])]),
    "note": G("sc-note", [
        N("concept:a", "Alpha"), N("concept:b", "Beta")],
        edges=[E("concept:b", "LINKED_TO", "concept:a")],
        notes=[{"id": "note:mig", "node_id": "concept:a", "body": "migration playbook notes",
                "tags": ["ops"], "author": "", "created_at": "", "provenance": "",
                "source_files": []}]),
    "exact": G("sc-exact", [
        N("concept:alpha", "Alpha"), N("concept:alphabet", "Alphabet"),
        N("feature:hiddenmatch", "Hiddenmatch", type="Feature")]),
    "meta": G("sc-meta", [
        N("concept:conf_missing", "matchterm"),
        N("concept:conf_zero", "matchterm", conf=0.0),
        N("concept:conf_high", "matchterm", conf=0.9),
        N("concept:valid_a", "validmatch", vt="2026-01-02"),
        N("concept:valid_b", "validmatch", vt="2026-01-01"),
        N("concept:valid_c", "validmatch", vt="not-a-date"),
        N("concept:high", "matchterm"),
        N("bug:low", "matchterm", type="Bug"),
        N("concept:page_a", "sharedterm"), N("concept:page_b", "sharedterm"),
        N("concept:page_c", "sharedterm"),
        N("concept:imp_low", "impterm", imp=0.2), N("concept:imp_high", "impterm", imp=0.9),
        N("concept:dom_ops", "domterm", domain="ops"),
        N("concept:dom_sales", "domterm", domain="sales")]),
}
# phrase graph needs the split-fields node also carrying a note.
GRAPHS["phrase"]["notes"] = [
    {"id": "note:split", "node_id": "concept:split", "body": "migration happens here",
     "tags": [], "author": "", "created_at": "", "provenance": "", "source_files": []}]


ORACLE_META = ("expected_score", "expected_origin", "expected_error_contains",
               "expected_warning_codes", "expected_groups")


def C(i, g, q, match, exp, total=None, cats=None, order=None, returned=None,
      limit=50, offset=0, **kw):
    meta = {k: kw.pop(k) for k in list(kw) if k in ORACLE_META}
    c = {"id": i, "graph": g, "query": q,
         "options": {"match": match, "limit": limit, "offset": offset, **kw},
         "expected_ids": exp,
         "expected_total": len(exp) if total is None else total,
         "expected_returned": len(exp) if returned is None else returned,
         "categories": cats or []}
    if order is not None:
        c["expected_order"] = order
    c.update(meta)
    return c


CASES = [
    # --- oracle rows: HTTP numeric discrimination ---
    C("http_any", "http", "HTTP 401", "any", ["concept:a", "concept:b", "concept:c", "concept:d"], cats=["any", "numeric"]),
    C("http_all", "http", "HTTP 401", "all", ["concept:a"], cats=["all", "numeric"]),
    C("http_phrase", "http", "HTTP 401", "phrase", ["concept:a"], cats=["phrase", "numeric"]),
    C("http_403_all", "http", "403", "all", ["concept:b"], cats=["all", "numeric"]),
    C("http_any_exclude", "http", "HTTP 401", "any", ["concept:a", "concept:c", "concept:d"], cats=["any", "exclusion", "negative"], exclude=["HTTP 403"]),
    C("numeric_401_all_both", "http", "401", "all", ["concept:a", "concept:d"], cats=["all", "numeric"]),
    # --- oracle rows: cross-field ALL / PHRASE ---
    C("db_all_cross_field", "db", "database migration", "all", ["concept:a"], cats=["all", "cross-field"]),
    C("db_phrase_none", "db", "database migration", "phrase", [], cats=["phrase", "negative"]),
    C("db_exclude_split_fields", "db", "database migration", "all", ["concept:a"], cats=["all", "exclusion", "cross-field"], exclude=["db migration"]),
    C("db_neighbor_not_eligible", "db", "migration", "all", ["concept:a", "concept:c"], cats=["all", "neighbor-negative", "negative"]),
    # --- oracle rows: synonyms one group ---
    C("auth_synonym_all_one_group", "auth", "auth login auth", "all", ["concept:a", "concept:b", "concept:c"], cats=["all", "synonym"], expected_groups=1),
    # --- oracle rows: technical atoms ---
    C("cpp_all", "tech", "C++", "all", ["concept:cpp"], cats=["all", "technical"]),
    C("csharp_phrase", "tech", "C#", "phrase", ["concept:csharp"], cats=["phrase", "technical"]),
    C("http2_all", "tech", "HTTP/2", "all", ["concept:http2"], cats=["all", "technical"]),
    C("v123_phrase", "tech", "v1.2.3", "phrase", ["concept:v123"], cats=["phrase", "technical", "numeric"]),
    C("snake_case_all", "tech", "snake_case", "all", ["concept:snake_case"], cats=["all", "technical"]),
    C("snake_matches_words_only", "tech", "snake", "all", ["concept:snake_case_words"], cats=["all", "technical"]),
    # --- oracle rows: Unicode NFC ---
    C("unicode_all_nfc", "unicode", "żółć", "all", ["concept:a", "concept:c"], cats=["all", "unicode"]),
    C("unicode_explain_full", "unicode", "żółć", "all", ["concept:a", "concept:c"], cats=["all", "unicode", "explain"], explain="full"),
    # --- oracle rows: phrase / stopwords / repeated terms ---
    C("stopword_phrase", "phrase", "a not b", "phrase", ["concept:a"], cats=["phrase", "stopword"]),
    C("phrase_contiguous", "phrase", "database migration", "phrase", ["concept:dm"], cats=["phrase"]),
    C("phrase_repeated_term_none", "phrase", "migration migration", "phrase", [], cats=["phrase", "negative", "repeated-term"]),
    C("phrase_cross_field_none", "phrase", "database migration happens", "phrase", [], cats=["phrase", "negative", "cross-field"]),
    # --- oracle rows: note-only terms ---
    C("note_only_all", "note", "migration", "all", ["concept:a"], cats=["all", "note", "neighbor-negative"]),
    # --- oracle rows: exact IDs ---
    C("exact_concept_alpha", "exact", "concept:alpha", "exact-id", ["concept:alpha"], cats=["exact-id"], order=["concept:alpha"], expected_score=1000, expected_origin="exact_id"),
    C("exact_legacy_alpha", "exact", "K:alpha", "exact-id", ["concept:alpha"], cats=["exact-id"], order=["concept:alpha"]),
    C("exact_unknown_empty", "exact", "concept:missing", "exact-id", [], cats=["exact-id", "negative"]),
    C("exact_malformed_error", "exact", "concept:", "exact-id", [], cats=["exact-id", "negative", "invalid"], expected_error_contains="malformed"),
    C("exact_hidden_by_metadata", "exact", "feature:hiddenmatch", "exact-id", [], cats=["exact-id", "negative", "metadata"]),
    C("exact_hidden_included", "exact", "feature:hiddenmatch", "exact-id", ["feature:hiddenmatch"], cats=["exact-id", "metadata"], include_features=True),
    # --- oracle rows: metadata filters / paging / validity ---
    C("min_confidence_missing_fails", "meta", "matchterm", "any", ["concept:conf_zero", "concept:conf_high"], cats=["any", "filter", "negative"], filters={"min_confidence": 0.0}),
    C("valid_at_inclusive_and_warning", "meta", "validmatch", "any", ["concept:valid_a"], cats=["any", "filter", "validity"], filters={"valid_at": "2026-01-02T00:00:00Z"}, expected_warning_codes=["invalid_validity"]),
    C("type_filter_before_limit", "meta", "matchterm", "any", ["bug:low"], cats=["any", "filter"], limit=1, filters={"types": ["Bug"]}),
    C("paging_equal_tie_offset", "meta", "sharedterm", "any", ["concept:page_a", "concept:page_b", "concept:page_c"], total=3, returned=1, limit=1, offset=1, cats=["any", "paging"], order=["concept:page_b"]),
    C("offset_beyond_total_empty", "meta", "sharedterm", "any", ["concept:page_a", "concept:page_b", "concept:page_c"], total=3, returned=0, limit=1, offset=3, cats=["any", "paging", "negative"]),
    C("min_importance_filter", "meta", "impterm", "any", ["concept:imp_high"], cats=["any", "filter"], filters={"min_importance": 0.5}),
    C("sort_importance_order", "meta", "impterm", "any", ["concept:imp_low", "concept:imp_high"], cats=["any", "sort"], sort="importance", order=["concept:imp_high", "concept:imp_low"]),
    C("domain_filter", "meta", "domterm", "any", ["concept:dom_ops"], cats=["any", "filter"], filters={"domain": "ops"}),
    C("zero_hits_no_match", "http", "qqqzzzunknown", "any", [], cats=["any", "negative"]),
]


def main():
    oracle = ROOT / "openspec/changes/archive/2026-12-09-complete-typed-api/search-contract.md"
    files = {}
    for key, g in GRAPHS.items():
        fn = f"graph-{key}.json"
        (HERE / fn).write_text(json.dumps(g, ensure_ascii=False, indent=1) + "\n")
        files[key] = fn
    doc = {"version": "search-corpus/v1",
           "oracle": "openspec/changes/archive/2026-12-09-complete-typed-api/search-contract.md",
           "oracle_fnv1a": fnv1a(oracle.read_bytes()),
           "graphs": files, "cases": CASES}
    (HERE / "cases.json").write_text(json.dumps(doc, ensure_ascii=False, indent=1) + "\n")
    print(f"graphs={len(files)} cases={len(CASES)}")


if __name__ == "__main__":
    main()
