//! Context-cost gate (task 11.5): measure actual UTF-8 byte sizes of CLI and
//! MCP outputs and the evidence coverage of the compact response.
//!
//! Byte counts only — no token claims. The full per-query recording lives in
//! `tests/fixtures/project-memory/context-size.json`, produced by
//! `measure_context.py`. This test re-measures a representative subset live
//! and asserts the evidence-preserving invariants:
//! - median evidence coverage of compact find is high;
//! - MCP compact wire bytes are lower than MCP full wire bytes.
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
    assert_eq!(cases.len(), QUERY_IDS.len(), "all representative queries found");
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

fn median(values: &[usize]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted[mid] as f64
    } else {
        (sorted[mid - 1] + sorted[mid]) as f64 / 2.0
    }
}

/// Minimal raw stdio MCP client that returns full response-line byte lengths.
fn mcp_wire_bytes(dir: &Path, queries: &[String], full: bool) -> Vec<usize> {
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

    let mut sizes = Vec::new();
    for query in queries {
        let script = if full {
            format!("find {query} --full")
        } else {
            format!("find {query}")
        };
        let response = send_line(
            &mut stdin,
            &mut reader,
            &json!({
                "jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": "kg", "arguments": {"graph": GRAPH_NAME, "script": script}}
            }),
        );
        sizes.push(response.len());
    }

    drop(stdin);
    let _ = child.wait();
    sizes
}

#[test]
fn compact_evidence_coverage_is_high_on_representative_queries() {
    let (dir, cases) = setup_workspace();
    let mut coverages = Vec::new();
    for (query, expected) in &cases {
        let stdout = run_cli(
            dir.path(),
            &[
                "graph",
                GRAPH_NAME,
                "node",
                "find",
                query,
                "--mode",
                "hybrid",
                "--json",
            ],
        );
        let doc: Value = serde_json::from_slice(&stdout).expect("cli json parses");
        let nodes = doc["queries"][0]["nodes"]
            .as_array()
            .expect("nodes array");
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
fn mcp_compact_wire_bytes_are_lower_than_full() {
    let (dir, cases) = setup_workspace();
    let queries: Vec<String> = cases.into_iter().map(|(q, _)| q).collect();
    let compact = mcp_wire_bytes(dir.path(), &queries, false);
    let full = mcp_wire_bytes(dir.path(), &queries, true);
    let (compact_med, full_med) = (median(&compact), median(&full));
    assert!(
        compact_med < full_med,
        "MCP compact median wire bytes {compact_med} not below full {full_med}"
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
            &["graph", GRAPH_NAME, "node", "find", query, "--mode", "hybrid"],
        );
        let full = run_cli(
            dir.path(),
            &[
                "graph", GRAPH_NAME, "node", "find", query, "--mode", "hybrid", "--full",
            ],
        );
        assert!(!compact.is_empty(), "compact output empty for {query}");
        assert!(!full.is_empty(), "full output empty for {query}");
        assert!(compact.len() < 64 * 1024, "compact output unbounded for {query}");
        assert!(full.len() < 64 * 1024, "full output unbounded for {query}");
    }
}
