//! Explicit search corpus oracle runner (tasks 11.7 + 11.8).
//!
//! Loads frozen cases from `tests/fixtures/search-contract/cases.json`
//! (39 cases, 9 graphs, every oracle row of the archived search-contract.md)
//! and runs them through `SearchSession::from_graph` — the same session the
//! CLI and MCP paths use. Asserts expected_ids/total/returned, documented
//! order, exact-id score/origin, group counts, warnings, and malformed-id
//! errors. Also checks algorithm invariance (bm25/fuzzy/hybrid), CLI/MCP
//! parity on representative cases, Full-explain parity, and the MCP wire
//! evidence budget on the ranked path.

mod common;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use common::mcp::{McpClient, run_kg_with_graph};
use common::{exec_ok, temp_workspace, test_graph_root, write_graph};
use kg::graph::GraphFile;
use kg::output::FindMode;
use kg::search::{
    ExplainLevel, MatchMode, QuerySpec, ScoreOrigin, SearchOptions, SearchPage, SearchRequest,
    SearchResponse, SearchSession, SortKey,
};
use serde_json::Value;

const CORPUS_DIR: &str = "tests/fixtures/search-contract";

fn load_cases() -> (Value, BTreeMap<String, GraphFile>) {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join(CORPUS_DIR);
    let cases: Value =
        serde_json::from_slice(&std::fs::read(corpus.join("cases.json")).expect("cases.json"))
            .expect("json");
    let mut graphs = BTreeMap::new();
    for (key, fname) in cases["graphs"].as_object().expect("graphs object") {
        let path = corpus.join(fname.as_str().expect("fname"));
        let g = GraphFile::load(&path).unwrap_or_else(|e| panic!("load {fname}: {e}"));
        graphs.insert(key.clone(), g);
    }
    (cases, graphs)
}

fn match_mode(s: &str) -> MatchMode {
    match s {
        "any" => MatchMode::Any,
        "all" => MatchMode::All,
        "phrase" => MatchMode::Phrase,
        "exact-id" => MatchMode::ExactId,
        _ => MatchMode::Ranked,
    }
}

/// (options, query offset) for a case, optionally overriding the FindMode.
fn options_from_case(case: &Value, find_mode: Option<FindMode>) -> (SearchOptions, usize) {
    let opts = &case["options"];
    let mut o = SearchOptions {
        match_mode: match_mode(opts["match"].as_str().unwrap_or("ranked")),
        limit: opts["limit"].as_u64().unwrap_or(50) as usize,
        ..Default::default()
    };
    if let Some(m) = find_mode {
        o.mode = m;
    }
    if let Some(m) = find_mode {
        o.mode = m;
    }
    if let Some(s) = opts["sort"].as_str() {
        o.sort = match s {
            "importance" => SortKey::Importance,
            "confidence" => SortKey::Confidence,
            "created-at" => SortKey::CreatedAt,
            "connections" => SortKey::Connections,
            _ => SortKey::Score,
        };
    }
    if let Some(v) = opts.get("exclude").and_then(|x| x.as_array()) {
        o.exclude = v
            .iter()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect();
    }
    if let Some(f) = opts["filters"].as_object() {
        if let Some(v) = f.get("min_confidence").and_then(|x| x.as_f64()) {
            o.filters.min_confidence = Some(v);
        }
        if let Some(v) = f.get("min_importance").and_then(|x| x.as_f64()) {
            o.filters.min_importance = Some(v);
        }
        if let Some(v) = f.get("domain").and_then(|x| x.as_str()) {
            o.filters.domain = Some(v.to_owned());
        }
        if let Some(v) = f.get("provenance").and_then(|x| x.as_str()) {
            o.filters.provenance = Some(v.to_owned());
        }
        if let Some(v) = f.get("valid_at").and_then(|x| x.as_str()) {
            o.filters.valid_at = Some(v.to_owned());
        }
        if let Some(v) = f.get("types").and_then(|x| x.as_array()) {
            o.filters.types = v
                .iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect();
        }
    }
    if let Some(v) = opts.get("include_features").and_then(|x| x.as_bool()) {
        o.include_features = v;
    }
    if let Some(v) = opts.get("include_metadata").and_then(|x| x.as_bool()) {
        o.include_metadata = v;
    }
    if let Some(v) = opts.get("explain").and_then(|x| x.as_str()) {
        o.explain = match v {
            "summary" => ExplainLevel::Summary,
            "full" => ExplainLevel::Full,
            _ => ExplainLevel::None,
        };
    }
    let offset = opts["offset"].as_u64().unwrap_or(0) as usize;
    (o, offset)
}

fn run_session_resp(
    g: &GraphFile,
    case: &Value,
    find_mode: Option<FindMode>,
) -> Result<SearchResponse, String> {
    let mut session = SearchSession::from_graph(PathBuf::from("oracle.kg"), g.clone());
    let (options, offset) = options_from_case(case, find_mode);
    let request = SearchRequest {
        queries: vec![QuerySpec {
            text: case["query"].as_str().unwrap().to_owned(),
            offset,
        }],
        options,
    };
    session.search(&request).map_err(|e| e.to_string())
}

fn page(resp: &SearchResponse) -> &SearchPage {
    &resp.pages[0]
}

fn hit_ids(p: &SearchPage) -> Vec<String> {
    p.hits.iter().map(|h| h.id.clone()).collect()
}

fn hit_set(p: &SearchPage) -> HashSet<String> {
    hit_ids(p).into_iter().collect()
}

#[test]
fn corpus_all_cases_match_oracle() {
    let (cases_val, graphs) = load_cases();
    let cases = cases_val["cases"].as_array().expect("cases array");
    assert!(
        cases.len() >= 32,
        "corpus must have >=32 cases, got {}",
        cases.len()
    );
    assert_eq!(
        cases_val["graphs"].as_object().unwrap().len(),
        9,
        "9 graphs"
    );

    let mut fails = Vec::new();
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let g = graphs
            .get(case["graph"].as_str().unwrap())
            .unwrap_or_else(|| panic!("graph for {id}"));

        // Error cases: malformed exact-id.
        if let Some(want) = case.get("expected_error_contains").and_then(|x| x.as_str()) {
            match run_session_resp(g, case, None) {
                Ok(_) => fails.push(format!("{id}: expected error containing '{want}', got Ok")),
                Err(e) => {
                    if !e.contains(want) {
                        fails.push(format!("{id}: error '{e}' lacks '{want}'"));
                    }
                }
            }
            continue;
        }

        let resp = match run_session_resp(g, case, None) {
            Ok(r) => r,
            Err(e) => {
                fails.push(format!("{id}: unexpected error {e}"));
                continue;
            }
        };
        let p = page(&resp);
        let exp: HashSet<String> = case["expected_ids"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect();
        let exp_total = case["expected_total"].as_u64().unwrap() as usize;
        let exp_returned = case["expected_returned"].as_u64().unwrap() as usize;

        if p.total != exp_total {
            fails.push(format!("{id}: total {} != exp {exp_total}", p.total));
        }
        if p.returned != exp_returned {
            fails.push(format!(
                "{id}: returned {} != exp {exp_returned}",
                p.returned
            ));
        }
        // Full eligible set only comparable when the page covers every hit.
        if exp_returned == exp_total {
            let got = hit_set(p);
            if got != exp {
                fails.push(format!(
                    "{id}: ids mismatch exp {:?} got {:?}",
                    exp.iter().collect::<Vec<_>>(),
                    got.iter().collect::<Vec<_>>()
                ));
            }
        }
        if let Some(order) = case.get("expected_order").and_then(|o| o.as_array()) {
            let exp_order: Vec<String> = order
                .iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect();
            if hit_ids(p) != exp_order {
                fails.push(format!(
                    "{id}: order mismatch exp {exp_order:?} got {:?}",
                    hit_ids(p)
                ));
            }
        }
        if let Some(exp_groups) = case.get("expected_groups").and_then(|x| x.as_u64())
            && p.groups.len() as u64 != exp_groups
        {
            fails.push(format!(
                "{id}: groups {} != exp {exp_groups}",
                p.groups.len()
            ));
        }
        if let Some(exp_score) = case.get("expected_score").and_then(|x| x.as_i64()) {
            match p.hits.first() {
                Some(h) if h.score == Some(exp_score) => {}
                other => fails.push(format!(
                    "{id}: score {:?} != exp {exp_score}",
                    other.and_then(|h| h.score)
                )),
            }
        }
        if let Some(exp_origin) = case.get("expected_origin").and_then(|x| x.as_str()) {
            let want = match exp_origin {
                "exact_id" => Some(ScoreOrigin::ExactId),
                "rule_only" => Some(ScoreOrigin::RuleOnly),
                _ => Some(ScoreOrigin::Lexical),
            };
            match p.hits.first() {
                Some(h) if h.origin == want => {}
                other => fails.push(format!(
                    "{id}: origin {:?} != exp {exp_origin}",
                    other.and_then(|h| h.origin)
                )),
            }
        }
        if let Some(codes) = case
            .get("expected_warning_codes")
            .and_then(|x| x.as_array())
        {
            for c in codes {
                let code = c.as_str().unwrap();
                if !resp.warnings.iter().any(|w| w.code == code) {
                    fails.push(format!(
                        "{id}: missing warning '{code}', got {:?}",
                        resp.warnings.iter().map(|w| &w.code).collect::<Vec<_>>()
                    ));
                }
            }
        }
    }
    if !fails.is_empty() {
        eprintln!("\n=== SEARCH CORPUS FAILURES ===");
        for f in &fails {
            eprintln!("{f}");
        }
    }
    assert!(fails.is_empty(), "{} case failures", fails.len());
}

#[test]
fn corpus_invariant_across_algorithms() {
    let (cases_val, graphs) = load_cases();
    let cases = cases_val["cases"].as_array().expect("cases array");
    let mut fails = Vec::new();
    for case in cases {
        let m = case["options"]["match"].as_str().unwrap_or("ranked");
        if m != "any" && m != "all" {
            continue;
        }
        if case.get("expected_error_contains").is_some() {
            continue;
        }
        let id = case["id"].as_str().unwrap();
        let g = graphs.get(case["graph"].as_str().unwrap()).unwrap();
        let base = run_session_resp(g, case, Some(FindMode::Hybrid))
            .unwrap_or_else(|e| panic!("{id} hybrid: {e}"));
        let (base_total, base_returned, base_ids) = {
            let p = page(&base);
            (p.total, p.returned, hit_set(p))
        };
        for mode in [FindMode::Bm25, FindMode::Fuzzy] {
            let resp = run_session_resp(g, case, Some(mode))
                .unwrap_or_else(|e| panic!("{id} {mode:?}: {e}"));
            let p = page(&resp);
            if p.total != base_total || p.returned != base_returned || hit_set(p) != base_ids {
                fails.push(format!(
                    "{id}: {mode:?} total={} returned={} ids={:?} != hybrid total={base_total} returned={base_returned} ids={base_ids:?}",
                    p.total,
                    p.returned,
                    hit_ids(p)
                ));
            }
        }
    }
    if !fails.is_empty() {
        eprintln!("\n=== INVARIANCE FAILURES ===");
        for f in &fails {
            eprintln!("{f}");
        }
    }
    assert!(fails.is_empty(), "algorithm invariance failures");
}

/// CLI flag strings (after `node find <query>`) equivalent to the case options.
fn case_flags(case: &Value) -> Vec<String> {
    let opts = &case["options"];
    let mut flags = vec![
        "--match".into(),
        opts["match"].as_str().unwrap_or("ranked").to_owned(),
        "--mode".into(),
        "bm25".into(),
        "--limit".into(),
        opts["limit"].as_u64().unwrap_or(50).to_string(),
    ];
    let offset = opts["offset"].as_u64().unwrap_or(0);
    if offset != 0 {
        flags.push("--offset".into());
        flags.push(offset.to_string());
    }
    if let Some(v) = opts.get("exclude").and_then(|x| x.as_array()) {
        for x in v {
            flags.push("--exclude".into());
            flags.push(x.as_str().unwrap().to_owned());
        }
    }
    if let Some(f) = opts["filters"].as_object() {
        if let Some(v) = f.get("min_confidence").and_then(|x| x.as_f64()) {
            flags.push("--min-confidence".into());
            flags.push(v.to_string());
        }
        if let Some(v) = f.get("min_importance").and_then(|x| x.as_f64()) {
            flags.push("--min-importance".into());
            flags.push(v.to_string());
        }
        if let Some(v) = f.get("domain").and_then(|x| x.as_str()) {
            flags.push("--domain".into());
            flags.push(v.to_owned());
        }
        if let Some(v) = f.get("valid_at").and_then(|x| x.as_str()) {
            flags.push("--valid-at".into());
            flags.push(v.to_owned());
        }
        if let Some(v) = f.get("types").and_then(|x| x.as_array()) {
            for x in v {
                flags.push("--type".into());
                flags.push(x.as_str().unwrap().to_owned());
            }
        }
    }
    if let Some(s) = opts["sort"].as_str() {
        flags.push("--sort".into());
        flags.push(s.to_owned());
    }
    if let Some(v) = opts.get("explain").and_then(|x| x.as_str()) {
        flags.push("--explain".into());
        flags.push(v.to_owned());
    }
    // CLI defaults to including Feature nodes; session defaults exclude them.
    let include_features = opts
        .get("include_features")
        .and_then(|x| x.as_bool())
        .unwrap_or(false);
    if !include_features {
        flags.push("--exclude-features".into());
    }
    if opts
        .get("include_metadata")
        .and_then(|x| x.as_bool())
        .unwrap_or(false)
    {
        flags.push("--include-metadata".into());
    }
    flags
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn script_for(case: &Value) -> String {
    let mut tokens = vec![format!(
        "node find {}",
        quote(case["query"].as_str().unwrap())
    )];
    let flags = case_flags(case);
    for (i, f) in flags.iter().enumerate() {
        if f.starts_with("--") {
            tokens.push(f.clone());
        } else {
            tokens.push(quote(f));
            let _ = i;
        }
    }
    tokens.push("--json".into());
    tokens.join(" ")
}

fn parse_first_json(text: &str) -> Option<Value> {
    let start = text.find('{')?;
    serde_json::from_str(&text[start..]).ok()
}

#[test]
fn cli_mcp_parity_representative() {
    let (cases_val, graphs) = load_cases();
    let cases = cases_val["cases"].as_array().unwrap();
    let rep = [
        "http_any",
        "http_all",
        "http_phrase",
        "http_any_exclude",
        "db_all_cross_field",
        "db_exclude_split_fields",
        "db_neighbor_not_eligible",
        "cpp_all",
        "snake_case_all",
        "http2_all",
        "unicode_all_nfc",
        "phrase_contiguous",
        "stopword_phrase",
        "note_only_all",
        "exact_concept_alpha",
        "exact_unknown_empty",
        "exact_hidden_by_metadata",
        "min_confidence_missing_fails",
        "valid_at_inclusive_and_warning",
        "type_filter_before_limit",
        "paging_equal_tie_offset",
        "offset_beyond_total_empty",
        "min_importance_filter",
        "sort_importance_order",
        "domain_filter",
    ];
    let mut fails = Vec::new();
    let mut checked = 0usize;
    for case in cases {
        let id = case["id"].as_str().unwrap();
        if !rep.contains(&id) {
            continue;
        }
        checked += 1;
        let g = graphs.get(case["graph"].as_str().unwrap()).unwrap();
        let name = g.metadata.name.clone();
        let dir = temp_workspace();
        let root = test_graph_root(dir.path());
        std::fs::create_dir_all(&root).unwrap();
        write_graph(&root.join(format!("{name}.json")), g);

        let resp = run_session_resp(g, case, Some(FindMode::Bm25))
            .unwrap_or_else(|e| panic!("{id} session bm25: {e}"));
        let (s_total, s_returned, s_ids) = {
            let p = page(&resp);
            (p.total, p.returned, hit_ids(p))
        };

        // CLI
        let mut cli_args: Vec<String> = vec![
            "kg".into(),
            "graph".into(),
            name.clone(),
            "node".into(),
            "find".into(),
            case["query"].as_str().unwrap().to_owned(),
        ];
        cli_args.extend(case_flags(case));
        cli_args.push("--json".into());
        let cli_refs: Vec<&str> = cli_args.iter().map(String::as_str).collect();
        let out = exec_ok(&cli_refs, dir.path());
        let cli: Value =
            serde_json::from_str(&out).unwrap_or_else(|e| panic!("{id} cli json: {e}\n{out}"));
        let cp = &cli["pages"][0];
        let c_ids: Vec<String> = cp["hits"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|h| h["id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        if cp["total"].as_u64() != Some(s_total as u64)
            || cp["returned"].as_u64() != Some(s_returned as u64)
            || c_ids != s_ids
        {
            fails.push(format!(
                "{id}: CLI total={} returned={} ids={c_ids:?} != session total={s_total} returned={s_returned} ids={s_ids:?}",
                cp["total"], cp["returned"]
            ));
        }

        // MCP (stdio)
        let mut client = McpClient::spawn(dir.path());
        let script = script_for(case);
        let mcp_resp = run_kg_with_graph(&mut client, &name, &script);
        if McpClient::tool_is_error(&mcp_resp) {
            fails.push(format!(
                "{id}: MCP error for script '{script}': {}",
                McpClient::tool_text(&mcp_resp)
            ));
            continue;
        }
        let text = McpClient::tool_text(&mcp_resp);
        let Some(mcp) = parse_first_json(&text) else {
            fails.push(format!(
                "{id}: MCP text not JSON: {}",
                &text[..text.len().min(200)]
            ));
            continue;
        };
        let mp = &mcp["pages"][0];
        let m_ids: Vec<String> = mp["hits"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|h| h["id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        if mp["total"].as_u64() != Some(s_total as u64)
            || mp["returned"].as_u64() != Some(s_returned as u64)
            || m_ids != s_ids
        {
            fails.push(format!(
                "{id}: MCP total={} returned={} ids={m_ids:?} != session total={s_total} returned={s_returned} ids={s_ids:?}",
                mp["total"], mp["returned"]
            ));
        }
        if c_ids != m_ids {
            fails.push(format!("{id}: CLI ids {c_ids:?} != MCP ids {m_ids:?}"));
        }
    }
    assert!(checked >= 20, "parity checked only {checked} cases");
    if !fails.is_empty() {
        eprintln!("\n=== CLI/MCP PARITY FAILURES ===");
        for f in &fails {
            eprintln!("{f}");
        }
    }
    assert!(fails.is_empty(), "CLI/MCP parity failures");
}

#[test]
fn explain_full_parity_session_cli_mcp() {
    let (cases_val, graphs) = load_cases();
    let cases = cases_val["cases"].as_array().unwrap();
    let case = cases
        .iter()
        .find(|c| c["options"].get("explain").and_then(|x| x.as_str()) == Some("full"))
        .expect("explain full case");
    let id = case["id"].as_str().unwrap();
    let g = graphs.get(case["graph"].as_str().unwrap()).unwrap();
    let name = g.metadata.name.clone();
    let dir = temp_workspace();
    let root = test_graph_root(dir.path());
    std::fs::create_dir_all(&root).unwrap();
    write_graph(&root.join(format!("{name}.json")), g);

    let resp = run_session_resp(g, case, Some(FindMode::Hybrid)).expect("session");
    let p = page(&resp);
    assert!(!p.hits.is_empty(), "{id}: no hits");
    for h in &p.hits {
        assert!(
            h.summary.is_some(),
            "{id}: hit {} missing summary under Full",
            h.id
        );
    }
    let session_summary_bytes: Vec<usize> = p
        .hits
        .iter()
        .map(|h| {
            serde_json::to_string(h.summary.as_ref().unwrap())
                .unwrap()
                .len()
        })
        .collect();
    // Bounded evidence: Full explanation via explain_hit must exist for page hits.
    {
        let mut session = SearchSession::from_graph(PathBuf::from("oracle.kg"), g.clone());
        let (options, offset) = options_from_case(case, Some(FindMode::Hybrid));
        let req = SearchRequest {
            queries: vec![QuerySpec {
                text: case["query"].as_str().unwrap().to_owned(),
                offset,
            }],
            options,
        };
        let resp2 = session.search(&req).expect("search2");
        let page2 = resp2.pages.into_iter().next().unwrap();
        for h in &page2.hits {
            let expl = session
                .explain_hit(&page2, &h.id)
                .unwrap_or_else(|e| panic!("{id} explain_hit {}: {e}", h.id));
            assert!(
                !expl.evidence.is_empty(),
                "{id}: empty evidence for {}",
                h.id
            );
        }
    }

    // CLI
    let mut cli_args: Vec<String> = vec![
        "kg".into(),
        "graph".into(),
        name.clone(),
        "node".into(),
        "find".into(),
        case["query"].as_str().unwrap().to_owned(),
    ];
    cli_args.extend(case_flags(case));
    cli_args.push("--json".into());
    let out = exec_ok(
        &cli_args.iter().map(String::as_str).collect::<Vec<_>>(),
        dir.path(),
    );
    let cli: Value = serde_json::from_str(&out).expect("cli json");
    let cli_summary_bytes: Vec<usize> = cli["pages"][0]["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| serde_json::to_string(&h["summary"]).unwrap().len())
        .collect();

    // MCP
    let mut client = McpClient::spawn(dir.path());
    let mcp_resp = run_kg_with_graph(&mut client, &name, &script_for(case));
    assert!(!McpClient::tool_is_error(&mcp_resp), "MCP explain error");
    let mcp = parse_first_json(&McpClient::tool_text(&mcp_resp)).expect("mcp json");
    let mcp_summary_bytes: Vec<usize> = mcp["pages"][0]["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| serde_json::to_string(&h["summary"]).unwrap().len())
        .collect();

    assert_eq!(
        cli_summary_bytes, mcp_summary_bytes,
        "{id}: CLI vs MCP summary bytes"
    );
    assert_eq!(
        session_summary_bytes.len(),
        cli_summary_bytes.len(),
        "{id}: session vs CLI hit count"
    );
    for (i, (s, c)) in session_summary_bytes
        .iter()
        .zip(&cli_summary_bytes)
        .enumerate()
    {
        assert_eq!(s, c, "{id} hit {i}: session {s}B != CLI {c}B summary bytes");
    }
}

#[test]
fn evidence_budget_mcp_compact_lt_full_ranked() {
    // Ranked path (no explicit-match flags): compact MCP wire < full MCP wire.
    // (Explicit-search JSON is identical with/without --full by design; the
    // budget invariant was established on the ranked path in task 11.5.)
    let (_cases_val, graphs) = load_cases();
    let g = graphs.get("http").unwrap();
    let name = g.metadata.name.clone();
    let dir = temp_workspace();
    let root = test_graph_root(dir.path());
    std::fs::create_dir_all(&root).unwrap();
    write_graph(&root.join(format!("{name}.json")), g);
    let mut client = McpClient::spawn(dir.path());
    let compact = run_kg_with_graph(&mut client, &name, "node find HTTP --mode bm25");
    let full = run_kg_with_graph(&mut client, &name, "node find HTTP --mode bm25 --full");
    let cb = McpClient::tool_text(&compact).len();
    let fb = McpClient::tool_text(&full).len();
    assert!(cb < fb, "MCP compact text {cb}B must be < full text {fb}B");
}
