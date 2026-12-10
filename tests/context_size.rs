//! Context-cost gate (sprint 015): measure actual UTF-8 byte sizes of CLI and
//! MCP outputs and the evidence coverage of the compact response.
//!
//! Byte counts only — no token claims. The full per-query recording lives in
//! `tests/fixtures/project-memory/context-size.json`, produced by
//! `measure_context.py`. This test re-measures a representative subset live
//! and asserts the evidence-preserving invariants:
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

fn percentile(values: &[usize], percent: f64) -> f64 {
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

    let compact_p50 = percentile(&compact, 50.0);
    let compact_p95 = percentile(&compact, 95.0);
    let compact_max = *compact.iter().max().expect("sizes");
    let legacy_p50 = percentile(&legacy, 50.0);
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
        "legacy": {"p50": legacy_p50, "p95": percentile(&legacy, 95.0), "max": legacy.iter().max()},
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
