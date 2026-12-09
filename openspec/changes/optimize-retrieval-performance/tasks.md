## 1. Profile
- [ ] 10.1 Capture baseline for 1k/10k/20k fixed graphs and representative queries on same host; measure Criterion, CLI and real MCP release latency, cache cold/warm, output bytes/RSS. Identify hot functions with profiler or scoped timing; save evidence.
## 2. Query execution
- [ ] 10.2 Reuse snapshot context/adjacency/ID lookup across multi-query requests. Add test counter for one construction, one scoring pass/query; preserve all semantic results.
- [ ] 10.3 Optimize BM25 stats, postings and neighbor evaluation based on profile. Add parity and high-degree hub tests with uncached/indexed and concurrent writer. No candidate loss or ranking drift.
- [ ] 10.4 Optimize render_neighbor_layers/compact/full/JSON output, avoid repeated graph scans and unnecessary clones. Verify exact semantic output and limit/total; preserve ordering and metadata.
- [ ] 10.5 If profile supports it, implement bounded verified snapshot reuse in MCP; otherwise record measured reason to defer. Test external process mutation, memory bound and fingerprint invalidation if added.
## 3. Read-only search session (after query context interface)
- [ ] 10.6 Extend SearchSession with snapshot-owned ID/edge/note context and lazy reusable verified BM25 index; test ten sequential searches, query/mode/filter changes, reload and same-count external edit; no primary writes or repeated index build. Expose read-only node/relations/notes lookup for TUI. Benchmark warm sessions with explain on/off, p50/p95/RSS on same 1k/10k/20k workloads.
## 4. Evidence and gate
- [ ] 10.7 Repeat baseline workload on same host; compare median/p95/RSS/output bytes and quality. Meet targets or record unresolved performance objective without falsely closing it. Run retrieval_quality, graph_query, mcp_integration, persistence_hardening and common gate; publish benchmark evidence in change directory and validate.
