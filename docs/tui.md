# kg-tui — interactive graph explorer

`kg-tui` is a read-only, terminal explorer for knowledge graphs. It uses the
same backend-aware snapshot and search session as the CLI (`SearchSession`
over `.kg`, JSON, or redb graphs), so results, scores, and filters match the
CLI for the same options. The TUI never writes the graph, never writes an
access log, and never edits nodes; a reload that fails keeps the last snapshot
visible but marks it `STALE`.

## Usage

```
kg-tui <graph> [--limit N] [--mode fuzzy|bm25|hybrid] [--match ranked|any|all|agent|phrase|exact-id]
              [--include-features | --exclude-features] [--include-metadata]
              [--query TEXT]...
```

| Flag | Default | Meaning |
|---|---|---|
| `--limit N` | `20` | Rows per page, `1..=1000` (TUI-only bound) |
| `--mode` | `hybrid` | `hybrid`, `bm25`, or `fuzzy` (matches the CLI default) |
| `--match` | `ranked` | `ranked`, `any`, `all`, `agent`, `phrase`, `exact-id` |
| `--include-features` | off | Include nodes of type `Feature` (hidden by default) |
| `--exclude-features` | off | Explicitly exclude `Feature` nodes; conflicts with `--include-features` |
| `--include-metadata` | off | Show the `^:graph_info` node and metadata sections |
| `--query TEXT` | — | Initial query group (repeatable, up to 10 groups, ≤4096 bytes each) |

Invalid startup options (out-of-range limit, conflicting feature flags,
over-long queries) are rejected before the terminal is touched.

## Keys

Global: `Ctrl+C` / `Ctrl+Q` quit, `F1` help (toggle), `Esc` closes a modal or
returns to the search field (in the search field, `Esc` clears the draft).
`Tab` / `Shift+Tab` cycle Search → Results → Details (modals trap `Tab`).
`F2` cycles the algorithm Hybrid → BM25 → Fuzzy, `F3` opens filters, `F4`
opens Details on the Score tab, `F5` forces a full reload, `F6` cycles the
match mode Ranked → Any → All → Phrase → ExactId, `F7` adds a query group,
`F8` removes the active group (the last group is cleared instead),
`Ctrl+R` opens history. Outside text fields, `q` quits, `/` focuses search,
and `?` opens help.

- **Search**: printable characters (including `q`, `/`, `?`, `[`, `]`) are
  text. `Left`/`Right`/`Home`/`End`/`Backspace`/`Delete` edit by grapheme,
  with a horizontal viewport that follows the cursor. `Enter` submits
  immediately and records the query in history; `Up`/`Down` recall history
  drafts (no submit until debounce/`Enter`). Pasted text inserts literally
  (`CR`/`LF` become spaces) and is never interpreted as a command.
- **Results**: `Up`/`Down` select, `Home`/`End` first/last row of the page,
  `Enter` opens Details, `PgUp`/`PgDn` move one page, `Alt+Left`/`Right`
  switch query group.
- **Details**: `[` / `]` move across the seven tabs (Overview, Facts,
  Relations, Notes, Sources, Metadata, Score). `Up`/`Down` scroll (or select
  a relation on the Relations tab), `PgUp`/`PgDn` scroll a viewport,
  `Home`/`End` jump to top/bottom, `Enter` follows the selected relation,
  `Backspace`/`Alt+Left` go back, `Alt+Right` go forward.
- **Filters modal**: fields in order — types, domain, provenance, min
  importance, min confidence, valid-at (UTC), exclusions, include features,
  include metadata, sort, page size, Apply, Cancel, Reset. `Tab` moves
  between fields, `Space`/`Left`/`Right` toggle/select, type list uses
  `Up`/`Down` + `Space`, exclusions use `Insert` (add item) and `Ctrl+D`
  (remove item), `Enter` activates Apply/Cancel/Reset. Invalid Apply keeps
  the modal open with a per-field error and leaves current options intact.
- **History modal**: `Up`/`Down` select, `Enter` fills the active query and
  submits, `Esc` cancels. History is in-memory only (newest-first, deduped,
  max 50 explicit submissions); nothing is written to disk.

## Search semantics

- Editing debounces for 200 ms per group; `Enter` bypasses the debounce.
  Each group keeps its own draft, revision, page, and selection. Switching
  back to an unchanged group reuses its page with zero re-evaluation;
  changing shared options or the snapshot invalidates all groups lazily and
  evaluates only the active group.
- One page per group (`--limit` rows). Page movement uses
  `offset ± limit` clamped to the first/last page derived from `total`;
  the header shows the visible range, `total`, and `matched_total` when
  filters are active. There is no total-result cap.
- An empty sole query uses the shared Browse mode (score-less); additional
  blank groups show `Empty` and are not searched.
- Bounds: ≤10 groups, drafts ≤4096 UTF-8 bytes, ≤20 exclusions of ≤256
  bytes each, history ≤50, relation history ≤100.

## Scores

The ranked score is an integer relevance score from the shared engine — it
is **not** a probability or a confidence value. The header and Score tab show
the actual score, its origin (`lexical`, `rule_only`, `exact_id`), normalized
and raw relevance, importance/authority components, group coverage, and the
mode trace (BM25/fuzzy/hybrid) from the shared Summary explanation, plus a
separate configuration panel with the configured/effective Hybrid weights
and field weights read from the engine. Confidence is node metadata only.

Detailed evidence is lazy: opening the Score tab on a scored hit requests
evidence for that hit only (via `SearchSession::explain_hit`, never a new
ranking); the summary is available immediately, evidence loads
asynchronously, and only the current explanation is retained. Changing
group, page, selection, or snapshot invalidates pending evidence. Browse
results and nodes reached by following relations show **Score: N/A**.

## Freshness

A background worker checks cheap metadata hints (canonical path, length,
modified time, file identity) at most once per second, runs a full
fingerprint verification at least every 30 s (this catches same-size,
coarse-mtime edits), and `F5` always forces a full check. Hints alone never
trigger per-second full reads. If the fingerprint is unchanged, the current
session and pages are reused. If a reload fails, the previous snapshot is
retained and marked `STALE` (relation traversal from it is disabled) and
`F5` retries. Auto-freshness is best effort, not a real-time guarantee.
The worker holds no database handle between jobs, uses one coalescing
mailbox (Reload > Search > Explain), and can be restarted with `F5` after
a failure.

## Terminal behavior

Setup is staged (raw mode, alternate screen, bracketed paste) behind an RAII
guard that restores completed steps in reverse order on normal exit, partial
initialization failure, render/worker errors, and unwind — every cleanup
step is attempted even if one fails. Redraws are dirty-flagged (no busy
spin), events poll at ≤20 ms while work is pending, and a 20×8 terminal
remains usable for input, help, and quit. All terminal work runs on the UI
thread; search/reload work runs on the worker.

## Layout

At ≥80 columns the Results and Details panes sit side by side; below that
they stack. Narrow screens hide optional columns (type, then importance)
before score/coverage, which always remain in the selected-hit summary and
the Score tab.

## Known limits

- Read-only: no graph editing, feedback, source launching, or clipboard
  integration (deferred; no non-functional shortcuts are advertised).
- Detail text is wrapped/scrolled per viewport; very wide content scrolls
  horizontally only in the search input.
- Windows and macOS run the automated reducer/TestBackend/build tests; the
  real-binary PTY smoke (`tests/tui_pty_smoke.py`) is a required Linux CI
  gate (`tui-pty-smoke` job) and is run manually elsewhere.
