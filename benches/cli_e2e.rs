#![allow(clippy::field_reassign_with_default)]

use std::cell::Cell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use criterion::{BenchmarkId, Criterion, black_box, criterion_group, criterion_main};
use tempfile::TempDir;

use kg::{Bm25Index, GraphFile, Node, NodeProperties};

fn env_usize(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(default)
}

fn kg_bin() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        if let Some(p) = std::env::var_os("CARGO_BIN_EXE_kg") {
            return PathBuf::from(p);
        }
        assert_cmd::cargo::cargo_bin("kg")
    })
    .as_path()
}

fn make_graph(name: &str, nodes: usize, edges_per_node: usize, notes_per_node: usize) -> GraphFile {
    let mut graph = GraphFile::new(name);

    let types = [
        "Concept",
        "Process",
        "DataStore",
        "Interface",
        "Rule",
        "Feature",
        "Decision",
    ];
    let relations = ["HAS", "DEPENDS_ON", "USES", "READS_FROM", "AVAILABLE_IN"];

    graph.nodes.reserve(nodes);
    graph.edges.reserve(nodes.saturating_mul(edges_per_node));
    graph.notes.reserve(nodes.saturating_mul(notes_per_node));

    for i in 0..nodes {
        let t = types[i % types.len()];
        let id = format!("{}:node{i}", t.to_lowercase());
        let name = format!("{t} {i}");

        let mut props = NodeProperties::default();
        props.description = format!(
            "{t} {i} provides query and cache behavior; uses storage index; part of system alpha beta"
        );
        props.domain_area = if i % 2 == 0 { "core" } else { "infra" }.to_string();
        props.provenance = "synthetic".to_string();
        props.created_at = "2026-01-01".to_string();
        props.key_facts = vec![
            format!("fact: node {i} touches cache"),
            format!("fact: node {i} uses index"),
            format!("fact: node {i} reads storage"),
        ];
        props.alias = vec![format!("alias-{i}"), format!("alias-{t}-{i}")];

        graph.nodes.push(Node {
            id: id.clone(),
            r#type: t.to_string(),
            name,
            properties: props,
            source_files: Vec::new(),
        });

        for n in 0..notes_per_node {
            graph.notes.push(kg::Note {
                id: format!("note:{i}:{n}"),
                node_id: id.clone(),
                body: "note mentions cache index query storage".to_string(),
                tags: vec!["bench".to_string(), "synthetic".to_string()],
                author: "bench".to_string(),
                created_at: "2026-01-01".to_string(),
                provenance: "synthetic".to_string(),
                source_files: Vec::new(),
            });
        }
    }

    for i in 0..nodes {
        let src_type = types[i % types.len()];
        let src = format!("{}:node{i}", src_type.to_lowercase());
        for e in 0..edges_per_node {
            let rel = relations[(i + e) % relations.len()];
            let offset = 1 + (e * 97) % nodes.max(1);
            let j = (i + offset) % nodes.max(1);
            let tgt_type = types[j % types.len()];
            let tgt = format!("{}:node{j}", tgt_type.to_lowercase());
            if src != tgt {
                graph.edges.push(kg::Edge {
                    source_id: src.clone(),
                    relation: rel.to_string(),
                    target_id: tgt,
                    properties: kg::EdgeProperties::default(),
                });
            }
        }
    }

    graph.refresh_counts();
    graph
}

fn write_json(path: &Path, graph: &GraphFile) {
    let raw = serde_json::to_string_pretty(graph).expect("serialize graph");
    std::fs::write(path, raw.as_bytes()).expect("write graph json");
}

fn run_kg(cwd: &Path, args: &[OsString]) -> Vec<u8> {
    let mut command = Command::new(kg_bin());
    command.current_dir(cwd).env("HOME", cwd);
    #[cfg(windows)]
    command.env("USERPROFILE", cwd);

    let out = command.args(args).output().unwrap_or_else(|err| {
        panic!(
            "failed to run kg: executable={:?}, cwd={}, args={args:?}: {err}",
            kg_bin(),
            cwd.display()
        )
    });
    assert!(
        out.status.success(),
        "kg failed\nexecutable: {:?}\ncwd: {}\nargs: {:?}\nstatus: {}\nstdout:\n{}\nstderr:\n{}",
        kg_bin(),
        cwd.display(),
        args,
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    out.stdout
}

/// A graph whose nodes and ids satisfy the write-time node contract, so the
/// mutation and index-reuse paths can be benchmarked.
fn make_valid_graph(name: &str, nodes: usize, edges_per_node: usize) -> GraphFile {
    let mut graph = GraphFile::new(name);

    let types = [
        "Concept",
        "Process",
        "DataStore",
        "Interface",
        "Rule",
        "Feature",
        "Decision",
    ];
    let relations = ["HAS", "DEPENDS_ON", "USES", "READS_FROM", "AVAILABLE_IN"];

    for i in 0..nodes {
        let node_type = types[i % types.len()];
        let mut props = NodeProperties::default();
        props.description = format!(
            "{node_type} {i} provides query and cache behavior; uses storage index; part of system alpha beta"
        );
        props.domain_area = if i % 2 == 0 { "core" } else { "infra" }.to_string();
        props.provenance = "U".to_string();
        props.confidence = Some(0.9);
        props.created_at = "2026-01-01T00:00:00Z".to_string();
        props.key_facts = vec![
            format!("fact: node {i} touches cache"),
            format!("fact: node {i} uses index"),
            format!("fact: node {i} reads storage"),
        ];
        props.alias = vec![format!("alias-{i}"), format!("alias-{node_type}-{i}")];

        graph.nodes.push(Node {
            id: format!("{}:node{i}", node_type.to_lowercase()),
            r#type: node_type.to_string(),
            name: format!("{node_type} {i}"),
            properties: props,
            source_files: vec!["docs/bench.md".to_string()],
        });
    }

    for i in 0..nodes {
        let src = format!("{}:node{i}", types[i % types.len()].to_lowercase());
        for e in 0..edges_per_node {
            let relation = relations[(i + e) % relations.len()];
            let target_index = (i + 1 + (e * 97) % nodes.max(1)) % nodes.max(1);
            let target = format!(
                "{}:node{target_index}",
                types[target_index % types.len()].to_lowercase()
            );
            if src != target {
                graph.edges.push(kg::Edge {
                    source_id: src.clone(),
                    relation: relation.to_string(),
                    target_id: target,
                    properties: kg::EdgeProperties::default(),
                });
            }
        }
    }

    graph.refresh_counts();
    graph
}

fn bench_cli_e2e(c: &mut Criterion) {
    let nodes = env_usize("KG_BENCH_NODES", 20_000);
    let edges_per_node = env_usize("KG_BENCH_EDGES_PER_NODE", 5);
    let notes_per_node = env_usize("KG_BENCH_NOTES_PER_NODE", 0);

    let graph = make_graph("bench", nodes, edges_per_node, notes_per_node);

    // ---------------------------------------------------------------------
    // JSON backend (graph path points to a .json file)
    // ---------------------------------------------------------------------
    let json_dir = TempDir::new().expect("tempdir");
    let graph_no_index = json_dir.path().join("graph_no_index.json");
    let graph_with_index = json_dir.path().join("graph_with_index.json");

    write_json(&graph_no_index, &graph);
    write_json(&graph_with_index, &graph);

    // Create a persisted BM25 index for the 'with_index' variant at the cache
    // location the CLI actually reads (`<cache root>/<stem>.<ext>.index.db`).
    let index = Bm25Index::build(&graph);
    let cache_dir = json_dir.path().join(".kg").join("cache");
    std::fs::create_dir_all(&cache_dir).expect("cache dir");
    let index_path = cache_dir.join("graph_with_index.json.index.db");
    index.save(&index_path).expect("save index");

    // ---------------------------------------------------------------------
    // redb backend (requires .kg.toml backend = "redb")
    // ---------------------------------------------------------------------
    let redb_dir = TempDir::new().expect("tempdir");
    std::fs::write(redb_dir.path().join(".kg.toml"), "backend = \"redb\"\n")
        .expect("write .kg.toml");

    let import_json = redb_dir.path().join("import.json");
    write_json(&import_json, &graph);

    // Create and import into a redb graph named 'g'.
    black_box(run_kg(
        redb_dir.path(),
        &[OsString::from("create"), OsString::from("g")],
    ));
    black_box(run_kg(
        redb_dir.path(),
        &[
            OsString::from("g"),
            OsString::from("import-json"),
            OsString::from("--input"),
            import_json.into_os_string(),
        ],
    ));

    let mut group = c.benchmark_group("cli_e2e");
    group.measurement_time(Duration::from_secs(10));
    group.warm_up_time(Duration::from_secs(2));

    group.bench_with_input(
        BenchmarkId::new("json_find_fuzzy", nodes),
        &graph_no_index,
        |b, path| {
            let cwd = json_dir.path();
            let path = path.to_owned();
            b.iter(|| {
                let out = run_kg(
                    cwd,
                    &[
                        OsString::from("graph"),
                        path.clone().into_os_string(),
                        OsString::from("node"),
                        OsString::from("find"),
                        OsString::from("cache"),
                        OsString::from("--mode"),
                        OsString::from("fuzzy"),
                        OsString::from("--limit"),
                        OsString::from("5"),
                        OsString::from("--json"),
                    ],
                );
                black_box(out.len());
            })
        },
    );

    group.bench_with_input(
        BenchmarkId::new("json_find_bm25_no_index", nodes),
        &graph_no_index,
        |b, path| {
            let cwd = json_dir.path();
            let path = path.to_owned();
            b.iter(|| {
                let out = run_kg(
                    cwd,
                    &[
                        OsString::from("graph"),
                        path.clone().into_os_string(),
                        OsString::from("node"),
                        OsString::from("find"),
                        OsString::from("cache"),
                        OsString::from("--mode"),
                        OsString::from("bm25"),
                        OsString::from("--limit"),
                        OsString::from("5"),
                        OsString::from("--json"),
                    ],
                );
                black_box(out.len());
            })
        },
    );

    group.bench_with_input(
        BenchmarkId::new("json_find_bm25_with_index", nodes),
        &graph_with_index,
        |b, path| {
            let cwd = json_dir.path();
            let path = path.to_owned();
            b.iter(|| {
                let out = run_kg(
                    cwd,
                    &[
                        OsString::from("graph"),
                        path.clone().into_os_string(),
                        OsString::from("node"),
                        OsString::from("find"),
                        OsString::from("cache"),
                        OsString::from("--mode"),
                        OsString::from("bm25"),
                        OsString::from("--limit"),
                        OsString::from("5"),
                        OsString::from("--json"),
                    ],
                );
                black_box(out.len());
            })
        },
    );

    group.bench_function(BenchmarkId::new("redb_find_fuzzy", nodes), |b| {
        let cwd = redb_dir.path();
        b.iter(|| {
            let out = run_kg(
                cwd,
                &[
                    OsString::from("g"),
                    OsString::from("node"),
                    OsString::from("find"),
                    OsString::from("cache"),
                    OsString::from("--mode"),
                    OsString::from("fuzzy"),
                    OsString::from("--limit"),
                    OsString::from("5"),
                    OsString::from("--json"),
                ],
            );
            black_box(out.len());
        })
    });

    group.bench_function(BenchmarkId::new("redb_find_bm25_with_index", nodes), |b| {
        let cwd = redb_dir.path();
        b.iter(|| {
            let out = run_kg(
                cwd,
                &[
                    OsString::from("g"),
                    OsString::from("node"),
                    OsString::from("find"),
                    OsString::from("cache"),
                    OsString::from("--mode"),
                    OsString::from("bm25"),
                    OsString::from("--limit"),
                    OsString::from("5"),
                    OsString::from("--json"),
                ],
            );
            black_box(out.len());
        })
    });

    group.finish();

    bench_index_reuse(c);
}

/// Measure the save path for an unchanged index versus a changed one.
fn bench_index_reuse(c: &mut Criterion) {
    let nodes = env_usize("KG_BENCH_MUTATION_NODES", 1_000);
    let edges_per_node = env_usize("KG_BENCH_EDGES_PER_NODE", 5);
    let graph = make_valid_graph("mutation-bench", nodes, edges_per_node);

    let dir = TempDir::new().expect("tempdir");
    std::fs::write(dir.path().join(".kg.toml"), "backend = \"redb\"\n").expect("write .kg.toml");
    let import_json = dir.path().join("import.json");
    write_json(&import_json, &graph);
    black_box(run_kg(
        dir.path(),
        &[OsString::from("create"), OsString::from("m")],
    ));
    black_box(run_kg(
        dir.path(),
        &[
            OsString::from("m"),
            OsString::from("import-json"),
            OsString::from("--input"),
            import_json.into_os_string(),
        ],
    ));

    // Node 0 is a Concept, so its id uses the canonical type prefix.
    let target = "concept:node0".to_owned();

    let mut group = c.benchmark_group("cli_e2e_index_reuse");
    group.measurement_time(Duration::from_secs(10));
    group.warm_up_time(Duration::from_secs(2));

    group.bench_function(BenchmarkId::new("modify_importance_reuse", nodes), |b| {
        let cwd = dir.path();
        let target = target.clone();
        b.iter(|| {
            let out = run_kg(
                cwd,
                &[
                    OsString::from("m"),
                    OsString::from("node"),
                    OsString::from("modify"),
                    OsString::from(&target),
                    OsString::from("--importance"),
                    OsString::from("0.6"),
                ],
            );
            black_box(out.len());
        })
    });

    group.bench_function(BenchmarkId::new("modify_description_rebuild", nodes), |b| {
        let cwd = dir.path();
        let target = target.clone();
        let counter = Cell::new(0usize);
        b.iter(|| {
            let generation = counter.get() + 1;
            counter.set(generation);
            let out = run_kg(
                cwd,
                &[
                    OsString::from("m"),
                    OsString::from("node"),
                    OsString::from("modify"),
                    OsString::from(&target),
                    OsString::from("--description"),
                    OsString::from(format!("description generation {generation}")),
                ],
            );
            black_box(out.len());
        })
    });

    group.finish();
}

criterion_group!(benches, bench_cli_e2e);
criterion_main!(benches);
