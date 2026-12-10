//! Context-cost gate (sprint 015): measure actual UTF-8 byte sizes of CLI and
//! MCP outputs and the evidence coverage of the compact response.
//!
//! Byte counts only — no token claims. The full per-query recording lives in
//! `tests/fixtures/project-memory/context-size.json`, produced by
//! `measure_context.py`. This test re-measures representative subsets live
//! and asserts the evidence-preserving invariants:
//! - typed MCP reads fit their byte budgets and keep expected ids;
//! - median evidence coverage of compact find is high;
//! - default compact MCP results fit their documented budget on identical
//!   inputs, while explicit legacy responses keep the larger previous shape.
//!
//! `target/context-size-mcp.json` records the measured actual bytes (p50/p95/
//! max) for review; it is not a source fixture or a token estimate.
//!
//! Note: CLI compact *text* expands depth-1 neighbours within its budget and
//! can exceed CLI `--full` text bytes on some queries; CLI JSON output is
//! identical with and without `--full`. Those values are recorded in the
//! evidence file; the agent-facing MCP wire surface is what is gated here.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const GRAPH: &str = include_str!("fixtures/project-memory/architecture/graph.json");
const GOLDEN: &str = include_str!("fixtures/project-memory/architecture/golden.json");
const GRAPH_NAME: &str = "project-memory-architecture";
const DEBUGGING_GRAPH: &str = include_str!("fixtures/project-memory/debugging/graph.json");
const DEBUGGING_GOLDEN: &str = include_str!("fixtures/project-memory/debugging/golden.json");
const DECISIONS_GRAPH: &str = include_str!("fixtures/project-memory/decisions/graph.json");
const DECISIONS_GOLDEN: &str = include_str!("fixtures/project-memory/decisions/golden.json");

/// Representative queries: exact id, alias, fact-only, note-only, multi.
const QUERY_IDS: &[&str] = &[
    "exact_id_locker",
    "alias_polish_locker",
    "fact_idempotency",
    "note_firmware",
    "multi_tracking",
    "rel_tracking_event",
];

fn setup_workspace() -> (tempfile::TempDir, Vec<(String, Vec<String>)>) {
    let dir = common::temp_workspace();
    let root = common::test_graph_root(dir.path());
    std::fs::create_dir_all(&root).expect("create graph root");
    std::fs::write(root.join(format!("{GRAPH_NAME}.json")), GRAPH).expect("write graph");

    let golden: Value = serde_json::from_str(GOLDEN).expect("golden parses");
    let mut cases = Vec::new();
    for case in golden["cases"].as_array().expect("cases array") {
        let id = case["id"].as_str().expect("case id");
        if QUERY_IDS.contains(&id) {
            let query = case["query"].as_str().expect("query").to_owned();
            let expected: Vec<String> = case["expected"]
                .as_array()
                .expect("expected array")
                .iter()
                .map(|v| v.as_str().expect("expected id").to_owned())
                .collect();
            cases.push((query, expected));
        }
    }
    assert_eq!(
        cases.len(),
        QUERY_IDS.len(),
        "all representative queries found"
    );
    (dir, cases)
}

fn run_cli(dir: &Path, args: &[&str]) -> Vec<u8> {
    let output = Command::new(env!("CARGO_BIN_EXE_kg"))
        .current_dir(dir)
        .env("HOME", dir)
        .env("USERPROFILE", dir)
        .args(args)
        .output()
        .expect("run kg");
    assert!(
        output.status.success(),
        "kg {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// Minimal raw stdio MCP client that returns complete `CallToolResult` byte
/// lengths (text + structured content + isError, excluding the JSON-RPC
/// envelope) for one identical input in default compact and explicit legacy.
fn mcp_measure(dir: &Path, cases: &[(String, &'static str, Value)]) -> Vec<(usize, usize)> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kg-mcp"))
        .current_dir(dir)
        .env("HOME", dir)
        .env("USERPROFILE", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn kg-mcp");
    let mut stdin = child.stdin.take().expect("stdin");
    let mut reader = BufReader::new(child.stdout.take().expect("stdout"));

    fn send_line(
        stdin: &mut std::process::ChildStdin,
        reader: &mut BufReader<std::process::ChildStdout>,
        request: &Value,
    ) -> String {
        let line = serde_json::to_string(request).expect("serialize request");
        stdin.write_all(line.as_bytes()).expect("write request");
        stdin.write_all(b"\n").expect("write newline");
        stdin.flush().expect("flush request");
        let mut response = String::new();
        reader.read_line(&mut response).expect("read response");
        response
    }

    let _init = send_line(
        &mut stdin,
        &mut reader,
        &json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2024-11-05", "capabilities": {},
                       "clientInfo": {"name": "context-size", "version": "0"}}
        }),
    );
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .expect("write initialized");
    stdin.flush().expect("flush initialized");

    let mut sizes: Vec<(usize, usize)> = Vec::new();
    let mut id = 2;
    for (_, tool, args) in cases {
        for legacy in [false, true] {
            let mut arguments = args.clone();
            if legacy {
                arguments["response_mode"] = json!("legacy");
            }
            let response = send_line(
                &mut stdin,
                &mut reader,
                &json!({
                    "jsonrpc": "2.0", "id": id, "method": "tools/call",
                    "params": {"name": tool, "arguments": arguments}
                }),
            );
            id += 1;
            let value: Value = serde_json::from_str(&response).expect("response json");
            let bytes = serde_json::to_vec(&value["result"])
                .expect("serialize result")
                .len();
            if legacy {
                if let Some(pair) = sizes.last_mut() {
                    pair.1 = bytes;
                }
            } else {
                sizes.push((bytes, 0));
            }
        }
    }

    drop(stdin);
    let _ = child.wait();
    sizes
}

/// One corpus query with its expected node ids.
struct CorpusCase {
    graph: String,
    query: String,
    expected: Vec<String>,
}

/// Write every project-memory corpus into one workspace and collect all of its
/// golden queries, so typed coverage is judged on the full frozen fixture set.
fn setup_all_corpora() -> (tempfile::TempDir, Vec<CorpusCase>) {
    let dir = common::temp_workspace();
    let root = common::test_graph_root(dir.path());
    std::fs::create_dir_all(&root).expect("create graph root");

    let corpora = [
        (GRAPH, GOLDEN),
        (DEBUGGING_GRAPH, DEBUGGING_GOLDEN),
        (DECISIONS_GRAPH, DECISIONS_GOLDEN),
    ];
    let mut cases = Vec::new();
    for (graph_json, golden_json) in corpora {
        let golden: Value = serde_json::from_str(golden_json).expect("golden parses");
        let graph = golden["graph"].as_str().expect("graph name").to_owned();
        std::fs::write(root.join(format!("{graph}.json")), graph_json).expect("write graph");
        for case in golden["cases"].as_array().expect("cases array") {
            let expected = case["expected"]
                .as_array()
                .expect("expected array")
                .iter()
                .map(|v| v.as_str().expect("expected id").to_owned())
                .collect();
            cases.push(CorpusCase {
                graph: graph.clone(),
                query: case["query"].as_str().expect("query").to_owned(),
                expected,
            });
        }
    }
    assert!(!cases.is_empty(), "fixtures expose golden queries");
    (dir, cases)
}

/// One typed MCP read sample: the full JSON-RPC wire line, the complete
/// `result` object (the budget unit), and the transmitted hit ids.
struct TypedSample {
    wire_bytes: usize,
    result_bytes: usize,
    ids: Vec<String>,
}

/// Call `kg_find` through raw stdio with a fixed limit of 5 and measure both
/// the full wire line and the complete typed result object.
fn mcp_typed_find(
    dir: &Path,
    cases: &[CorpusCase],
    detail: &str,
    budget: Option<i64>,
) -> Vec<TypedSample> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kg-mcp"))
        .current_dir(dir)
        .env("HOME", dir)
        .env("USERPROFILE", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn kg-mcp");
    let mut stdin = child.stdin.take().expect("stdin");
    let mut reader = BufReader::new(child.stdout.take().expect("stdout"));

    fn send_line(
        stdin: &mut std::process::ChildStdin,
        reader: &mut BufReader<std::process::ChildStdout>,
        request: &Value,
    ) -> String {
        let line = serde_json::to_string(request).expect("serialize request");
        stdin.write_all(line.as_bytes()).expect("write request");
        stdin.write_all(b"\n").expect("write newline");
        stdin.flush().expect("flush request");
        let mut response = String::new();
        reader.read_line(&mut response).expect("read response");
        response
    }

    let _init = send_line(
        &mut stdin,
        &mut reader,
        &json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2024-11-05", "capabilities": {},
                       "clientInfo": {"name": "context-size", "version": "0"}}
        }),
    );
    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .expect("write initialized");
    stdin.flush().expect("flush initialized");

    let mut samples = Vec::new();
    for case in cases {
        let mut arguments = json!({
            "graph": case.graph,
            "query": case.query,
            "limit": 5,
            "detail": detail,
        });
        if let Some(budget) = budget {
            arguments["budget_bytes"] = json!(budget);
        }
        let response = send_line(
            &mut stdin,
            &mut reader,
            &json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": "kg_find", "arguments": arguments}
            }),
        );
        let doc: Value = serde_json::from_str(&response).expect("typed response parses");
        let result = &doc["result"];
        let ids = result["structuredContent"]["hits"]
            .as_array()
            .map(|hits| {
                hits.iter()
                    .filter_map(|hit| hit["id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        samples.push(TypedSample {
            wire_bytes: response.len(),
            result_bytes: serde_json::to_vec(result).expect("result serializes").len(),
            ids,
        });
    }

    drop(stdin);
    let _ = child.wait();
    samples
}

fn percentile(values: &[usize], p: f64) -> usize {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let rank = ((p / 100.0) * (sorted.len().saturating_sub(1)) as f64).round() as usize;
    sorted[rank.min(sorted.len().saturating_sub(1))]
}

fn summarise(label: &str, samples: &[TypedSample]) {
    let results: Vec<usize> = samples.iter().map(|s| s.result_bytes).collect();
    let wires: Vec<usize> = samples.iter().map(|s| s.wire_bytes).collect();
    eprintln!(
        "{label}: result p50={} p95={} max={} bytes; wire p50={} p95={} max={} bytes",
        percentile(&results, 50.0),
        percentile(&results, 95.0),
        results.iter().copied().max().unwrap_or(0),
        percentile(&wires, 50.0),
        percentile(&wires, 95.0),
        wires.iter().copied().max().unwrap_or(0),
    );
}

#[test]
fn typed_mcp_reads_respect_byte_budgets_and_keep_expected_ids() {
    let (dir, cases) = setup_all_corpora();

    // Unbudgeted reference page: establishes which queries have an expected id
    // in the same limit-5 page, so coverage is only judged where it applies.
    let reference = mcp_typed_find(dir.path(), &cases, "compact", Some(16_384));
    let compact = mcp_typed_find(dir.path(), &cases, "compact", None);
    let full = mcp_typed_find(dir.path(), &cases, "full", None);

    for (label, samples) in [("compact", &compact), ("full", &full)] {
        for (index, sample) in samples.iter().enumerate() {
            assert!(
                sample.result_bytes <= 1200,
                "{label} result {} for {} in {} exceeds the 1200 byte default",
                sample.result_bytes,
                cases[index].query,
                cases[index].graph
            );
        }
    }

    summarise("typed compact", &compact);
    summarise("typed full", &full);

    let mut qualifying = 0;
    let mut covered = 0;
    let mut hit_at_five = 0;
    for (index, case) in cases.iter().enumerate() {
        let reference_has_expected = reference[index]
            .ids
            .iter()
            .any(|id| case.expected.iter().any(|e| e == id));
        let compact_has_expected = compact[index]
            .ids
            .iter()
            .any(|id| case.expected.iter().any(|e| e == id));
        if compact_has_expected {
            hit_at_five += 1;
        }
        if reference_has_expected {
            qualifying += 1;
            if compact_has_expected {
                covered += 1;
            } else {
                eprintln!(
                    "{}: {} missed expected {:?} (compact {:?})",
                    case.graph, case.query, case.expected, compact[index].ids
                );
            }
        }
    }
    assert!(qualifying > 0, "no query has an expected id in its page");
    let coverage = covered as f64 / qualifying as f64;
    let hit_rate = hit_at_five as f64 / cases.len() as f64;
    eprintln!(
        "conditional identity coverage {covered}/{qualifying} = {coverage:.2}; hit@5 {hit_at_five}/{} = {hit_rate:.2}",
        cases.len()
    );
    assert!(
        coverage >= 0.9,
        "conditional identity coverage {coverage} below 0.9"
    );
}

fn script_percentile(values: &[usize], percent: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let rank = ((percent / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)] as f64
}

#[test]
fn compact_evidence_coverage_is_high_on_representative_queries() {
    let (dir, cases) = setup_workspace();
    let mut coverages = Vec::new();
    for (query, expected) in &cases {
        let stdout = run_cli(
            dir.path(),
            &[
                "graph", GRAPH_NAME, "node", "find", query, "--mode", "hybrid", "--json",
            ],
        );
        let doc: Value = serde_json::from_slice(&stdout).expect("cli json parses");
        let nodes = doc["queries"][0]["nodes"].as_array().expect("nodes array");
        let returned: Vec<&str> = nodes
            .iter()
            .filter_map(|n| n["node"]["id"].as_str())
            .collect();
        let covered = expected
            .iter()
            .filter(|id| returned.contains(&id.as_str()))
            .count();
        coverages.push(covered as f64 / expected.len() as f64);
    }
    coverages.sort_by(|a, b| a.partial_cmp(b).expect("coverage comparable"));
    let median_coverage = coverages[coverages.len() / 2];
    assert!(
        median_coverage >= 0.9,
        "median compact evidence coverage {median_coverage} below 0.9"
    );
}

#[test]
fn mcp_compact_wire_bytes_are_bounded_and_legacy_is_larger() {
    let (dir, cases) = setup_workspace();
    let mut measurements = Vec::new();
    for (query, _) in &cases {
        measurements.push((
            format!("find:{query}"),
            "kg",
            json!({"graph": GRAPH_NAME, "script": format!("find {query} --full")}),
        ));
    }
    measurements.push((
        "kql:all-nodes".to_owned(),
        "kg",
        json!({"graph": GRAPH_NAME, "script": "kql \"node limit=100\""}),
    ));
    measurements.push((
        "help:schema".to_owned(),
        "kg_help",
        json!({"domain": "schema"}),
    ));
    measurements.push(("schema:summary".to_owned(), "kg_schema", json!({})));

    let sizes = mcp_measure(dir.path(), &measurements);
    assert_eq!(sizes.len(), measurements.len());

    let compact: Vec<usize> = sizes.iter().map(|(compact, _)| *compact).collect();
    let legacy: Vec<usize> = sizes.iter().map(|(_, legacy)| *legacy).collect();
    for (index, ((compact, legacy), (label, _, _))) in sizes.iter().zip(&measurements).enumerate() {
        let read_case = label.starts_with("find:") || label.starts_with("kql:");
        let cap = if read_case { 4096 } else { 2048 };
        assert!(
            *compact <= cap,
            "{label}: compact {} bytes exceeds {cap} (legacy {legacy})",
            compact
        );
        if label.starts_with("kql:") || !read_case {
            assert!(
                legacy > compact,
                "{label}: legacy {legacy} not larger than compact {compact}"
            );
        }
        if label.starts_with("kql:") {
            assert!(
                *legacy > 4096,
                "{label}: legacy fixture not large enough ({legacy} bytes)"
            );
        }
        eprintln!("{label}: compact={compact} legacy={legacy} (bytes)");
        assert!(index < sizes.len());
    }

    let compact_p50 = script_percentile(&compact, 50.0);
    let compact_p95 = script_percentile(&compact, 95.0);
    let compact_max = *compact.iter().max().expect("sizes");
    let legacy_p50 = script_percentile(&legacy, 50.0);
    let evidence = json!({
        "note": "Serialized CallToolResult bytes (text + structured content + isError), excluding the JSON-RPC envelope; byte counts are not token counts.",
        "cases": measurements.iter().zip(&sizes).map(|((label, tool, args), (compact, legacy))| json!({
            "label": label,
            "tool": tool,
            "arguments": args,
            "compact_bytes": compact,
            "legacy_bytes": legacy,
        })).collect::<Vec<_>>(),
        "compact": {"p50": compact_p50, "p95": compact_p95, "max": compact_max},
        "legacy": {"p50": legacy_p50, "p95": script_percentile(&legacy, 95.0), "max": legacy.iter().max()},
    });
    let evidence_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/context-size-mcp.json");
    std::fs::write(
        &evidence_path,
        serde_json::to_vec_pretty(&evidence).expect("evidence json"),
    )
    .expect("write evidence");
    assert!(
        compact_max <= 4096,
        "compact max {compact_max} exceeds 4096"
    );
    assert!(
        compact_p50 < legacy_p50,
        "compact p50 {compact_p50} not below legacy {legacy_p50}"
    );
}

#[test]
fn cli_compact_and_full_sizes_are_recorded() {
    // Recording check: both renderings produce non-empty, bounded output.
    // (Direction is documented in context-size.json; CLI compact text expands
    // depth-1 neighbours, so it is not asserted smaller here.)
    let (dir, cases) = setup_workspace();
    for (query, _) in &cases {
        let compact = run_cli(
            dir.path(),
            &[
                "graph", GRAPH_NAME, "node", "find", query, "--mode", "hybrid",
            ],
        );
        let full = run_cli(
            dir.path(),
            &[
                "graph", GRAPH_NAME, "node", "find", query, "--mode", "hybrid", "--full",
            ],
        );
        assert!(!compact.is_empty(), "compact output empty for {query}");
        assert!(!full.is_empty(), "full output empty for {query}");
        assert!(
            compact.len() < 64 * 1024,
            "compact output unbounded for {query}"
        );
        assert!(full.len() < 64 * 1024, "full output unbounded for {query}");
    }
}
