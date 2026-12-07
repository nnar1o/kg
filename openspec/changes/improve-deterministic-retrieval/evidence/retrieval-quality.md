# Retrieval quality and performance evidence

Change: `improve-deterministic-retrieval` (sprint 4)

Host: macOS arm64 (Apple silicon), rustc stable, Criterion 0.5.
Baseline commit: `6073f70` (master before this change). Rebased onto master
`8dc5300`, which merged sprint 2 (`harden-graph-persistence`); the persisted
index now uses sprint 2's atomic publish and `load_verified` contract with
index format version 3.
Candidate: branch `change/improve-deterministic-retrieval`.

Timing on a shared machine is noisy. Criterion numbers below use short runs
(`--warm-up-time 0.5 --measurement-time 2 --sample-size 10`) on the same host;
gaps under ~20% are treated as noise, and anything above 20% is listed under
"reviewed regressions".

## Quality: golden fixtures

Fixture graph: `tests/fixtures/retrieval/graph.json` (fixed ids, 16 nodes, 18
edges, 2 notes). Golden sets: `golden-bm25.json`, `golden-fuzzy.json`,
`golden-features.json`, version `retrieval-golden/v1`.

Command (repeated before and after the change):

```sh
kg retrieval-golden baseline --golden tests/fixtures/retrieval/golden-bm25.json \
  --mode bm25 --find-limit 5 --json
kg retrieval-golden baseline --golden tests/fixtures/retrieval/golden-fuzzy.json \
  --mode fuzzy --find-limit 5 --json
```

| Metric | bm25 before | bm25 after | fuzzy before | fuzzy after |
| --- | --- | --- | --- | --- |
| cases | 9 | 9 | 11 | 11 |
| hit_rate | 1.0 | 1.0 | 1.0 | 1.0 |
| top1_rate | 1.0 | 1.0 | 1.0 | 1.0 |
| mrr | 1.0 | 1.0 | 1.0 | 1.0 |
| ndcg@5 | 1.0 | 1.0 | 1.0 | 1.0 |
| false_positives | 0/2 | 0/3 | 0/2 | 0/2 |
| duplicate_returns | 0 | 0 | 0 | 0 |

No ranking regression; no expected id was changed to pass. The `bm25` golden
set gained the `filtr wody` no-match check (Feature document must stay hidden
without `--include-features`).

### Scoring-path alignment

Before this change the indexed and uncached BM25 paths computed the same formula
over different data: the index used unweighted unique terms without notes,
whole-graph IDF/avgdl and an untied hash-order listing, while the uncached path
used weighted tokens with notes and visible-document statistics. This change
keeps the uncached algorithm as the reference and makes the index store exactly
those tokens, so both paths now call one implementation. Visible changes:

- neighbour-context scores use visible-document IDF/avgdl instead of whole-graph
  values (matches the uncached path),
- lexical boost iterates unique query terms in query order instead of hash
  order, removing a cross-process tie source,
- equal final scores break ties by canonical node id.

Measured effect on the fixtures: unchanged (table above). Existing
`graph_query`, `scl`, `mcp_integration` and `retrieval_quality` suites pass.

The metric denominator fix is covered end to end by
`incomplete_retrieval_uses_ideal_relevant_count`: k=3, two expected ids, one
returned, nDCG = 1 / (1 + 1/log2(3)).

Determinism checks (`tests/retrieval_quality.rs`):

- `indexed_and_uncached_find_return_identical_results` — a persisted redb index
  and an in-memory rebuild produce byte-identical JSON.
- `find_results_are_stable_across_processes` — two processes, same bytes.
- `unchanged_indexed_content_reuses_the_index` — importance-only mutation keeps
  the index bytes; a description change rewrites them.
- `src/app/graph_node_edge.rs` unit tests — exactly one evaluation per query for
  JSON, compact, full and explicit `--output-size` output.

## Performance: in-process find (Criterion `benches/large_graph.rs`)

Command: `KG_BENCH_SIZES=<n> KG_BENCH_EDGES_PER_NODE=4 cargo bench --bench large_graph -- --warm-up-time 0.5 --measurement-time 2 --sample-size 10`
(3 queries per iteration: `cache`, `storage index`, `concept:19999`).

| Bench | Nodes | Before | After | Change |
| --- | --- | --- | --- | --- |
| find_bm25_with_index | 1000 | 122 ms | 11.7 ms | -90% |
| find_bm25_no_index | 1000 | 159 ms | 44.8 ms | -72% |
| find_bm25_cache_miss (new) | 1000 | — | 22.8 ms | — |
| find_bm25_with_index | 10000 | 1.46 s | 293 ms | -78% |
| find_bm25_no_index | 10000 | 1.51 s | 620 ms | -67% |
| find_bm25_cache_miss (new) | 10000 | — | 421 ms | — |
| find_fuzzy | 10000 | 465 ms | 444 ms | noise |
| render_find_adaptive | 10000 | 189 ms | 209 ms | +10.5% |
| serialize_pretty / parse_json / node_by_id | 1000/10000 | — | — | -6%…+10.6%, noise |

`find_bm25_no_index` is the cold path: the request builds the index once and
reuses it for all queries of that request. Output bytes for the three queries
(adaptive rendering) are measured by `render_find_adaptive` (`rendered.len()`).

Output bytes on the golden fixture, two queries (`smart api`, `drzwi`, bm25,
limit 5): 8082 bytes JSON, 6758 bytes adaptive text. Both formats render the
same evaluated rows, so the counts in the JSON `nodes` arrays and the access
log agree (`multi_query_find_logs_one_count_per_query_matching_json`).

## Performance: index build/save/load (Criterion `benches/persistence.rs`)

Command: `KG_BENCH_NODES=<n> KG_BENCH_EDGES_PER_NODE=4 cargo bench --bench persistence -- --warm-up-time 0.5 --measurement-time 2 --sample-size 10`

| Bench | Nodes | Before | After | Change |
| --- | --- | --- | --- | --- |
| bm25_build | 1000 | 2.90 ms | 6.39 ms | +131% (reviewed) |
| bm25_build | 10000 | 27.7 ms | 66.2 ms | +139% (reviewed) |
| bm25_save_fresh | 1000 | 49.0 ms | 36.2 ms | -26% |
| bm25_save_fresh | 10000 | 69.1 ms | 44.0 ms | -37% |
| bm25_load | 10000 | 27.2 ms | 26.4 ms | -2.5% |
| index_reuse_decision (new) | 1000 | — | 14.8 ms | — |
| index_reuse_decision (new) | 10000 | — | 12.6 ms | — |

Reviewed regression: the index build now stores interned weighted document
tokens and per-field tokens. Build costs ~2.3x more once, but removes all
per-query tokenization; find is 67-90% faster and the save-time reuse decision
(12.6 ms) is cheaper than rebuilding (63 ms) when content is unchanged.

Two fingerprints keep sprint 2's cache contract and reuse independent:

- `source_fingerprint` — fingerprint of the graph bytes, required by
  `load_verified` before a persisted index is trusted (any graph change is
  detected);
- `indexed_fingerprint` — fingerprint of only ids, types, names, descriptions,
  aliases, facts and notes. When it matches, a save refreshes just the source
  fingerprint (one small redb write) instead of rebuilding, so edge, importance,
  feedback and validity changes do not re-tokenize the graph.

## Performance: CLI end to end (Criterion `benches/cli_e2e.rs`)

Command: `KG_BENCH_NODES=1000 KG_BENCH_EDGES_PER_NODE=4 KG_BENCH_MUTATION_NODES=<n> cargo bench --bench cli_e2e`
(baseline measured from a worktree at `6073f70` with the same bench file).

| Bench | Before | After |
| --- | --- | --- |
| json_find_bm25_no_index | 111 ms | 26.5 ms |
| json_find_bm25_with_index | 133 ms | 42.2 ms |
| redb_find_bm25_with_index | 142 ms | 41.5 ms |
| redb_find_fuzzy | 49.9 ms | 36.6 ms |

The baseline `json_find_bm25_with_index` bench wrote its index to a path the CLI
never reads; that path is now the real cache path, so the "after" number is the
first honest warm-index measurement.

Index reuse on save, direct wall clock (`/usr/bin/time -p`, 10k nodes, redb):

| Command | Time |
| --- | --- |
| `node modify --importance 0.6` (index reused, source fingerprint refreshed) | 0.15 s |
| `edge add ...` (index reused) | 0.03 s |
| `node modify --description "gen N"` (index rebuilt) | 0.31 s |
| warm `find cache --mode bm25` after the save | 0.17 s |

The Criterion mutation benches at 10k report ~180 ms for both paths because
process start, graph load and graph validation dominate; the direct wall-clock
runs above show the reuse gain (0.10 s vs 0.29 s). Recorded as a known
measurement limit rather than hidden.

## Reproducible commands

```sh
cargo test --test retrieval_quality --test baseline --test graph_query --test mcp_integration
cargo bench --no-run
KG_BENCH_SIZES=1000,10000 cargo bench --bench large_graph
KG_BENCH_NODES=1000,10000 cargo bench --bench persistence
KG_BENCH_MUTATION_NODES=1000 cargo bench --bench cli_e2e
```

## Known limits

- Golden sets cover one fixed graph; they are regression evidence, not a
  population estimate.
- Fuzzy matching is subsequence-based, so fuzzy no-match checks use queries with
  no usable subsequence; looser queries (for example `filtr wody`) legitimately
  match unrelated documents and are not used as no-match expectations.
- The optional 100k-node size was not measured on this host; the 1k/10k sizes
  are recorded and reproducible with `KG_BENCH_SIZES`.
- Save-time reuse needs `stored_fingerprints` to read the cache metadata
  (12.6 ms at 10k, mostly opening the redb file). Below roughly 2k nodes the
  rebuild is comparable, so reuse mainly helps large graphs.
- `find` still builds an in-memory index per request on the JSON backend, which
  never persisted an index; only the redb backend publishes one.
- `cargo clippy --all-targets -- -D warnings` fails on master (before this
  change) with `clippy::collapsible_if` under the local toolchain in ~30
  pre-existing spots. The changed files are clean:
  `cargo clippy --all-targets -- -A clippy::collapsible_if -D warnings` passes.
