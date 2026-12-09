# Shared lexical search contract

Normative implementation detail. Use src/search/{mod.rs,terms.rs,filters.rs,session.rs,explain.rs}; re-export public API under kg::search. Reuse output::{FindMode,FindTune,ScoreBreakdownResult}, GraphFile/Node/Edge/Note, existing AppError/AppResult (re-export, not second error hierarchy), sprint 7 LoadedGraph. No vector implementation in this API. Existing ordinary ranked find stays compatible.

## 1. Types

Rust fields/signatures below are authoritative; add necessary derives/imports/private helpers. Wire enum names kebab-case for match/sort, snake_case for origin/status, lowercase algorithms.

```rust
pub enum MatchMode { Ranked, Any, All, Phrase, ExactId }
pub enum SortKey { Score, Importance, Confidence, CreatedAt, Connections }
pub enum ExplainLevel { None, Summary, Full }
pub enum ScoreOrigin { Lexical, RuleOnly, ExactId }
pub struct SearchFilters {
    pub types: Vec<String>,
    pub domain: Option<String>,
    pub provenance: Option<String>,
    pub min_importance: Option<f64>,
    pub min_confidence: Option<f64>,
    pub valid_at: Option<String>,
}
pub struct SearchOptions {
    pub mode: FindMode,
    pub tune: Option<FindTune>,
    pub explicit_vector_weight: bool, // true only when vector key was supplied
    pub match_mode: MatchMode,
    pub exclude: Vec<String>,
    pub filters: SearchFilters,
    pub sort: SortKey,
    pub limit: usize,
    pub include_features: bool,
    pub include_metadata: bool,
    pub explain: ExplainLevel,
}
pub struct QuerySpec { pub text: String, pub offset: usize }
pub struct SearchRequest {
    pub queries: Vec<QuerySpec>,
    pub options: SearchOptions,
}
pub struct SnapshotId {
    pub canonical_path: PathBuf,
    pub source_fingerprint: String,
    pub build_fingerprint: String,
}
pub struct TermGroup {
    pub key: String,
    pub originals: Vec<String>,
}
pub struct Coverage {
    pub matched_group_indices: Vec<usize>,
    pub neighbor_group_indices: Vec<usize>,
    pub total_groups: usize,
}
pub struct SearchWarning { pub code: String, pub message: String }
pub struct ScoreSummary {
    pub origin: ScoreOrigin,
    pub breakdown: ScoreBreakdownResult,
    pub coverage: Coverage,
    pub trace: ModeTrace,
}
pub enum ExplanationStatus { NotRequested, Available, OmittedByBudget, NotApplicable }
pub struct SearchHit {
    pub id: String,
    pub score: Option<i64>, // None only for Browse
    pub origin: Option<ScoreOrigin>, // Some for every find hit, None for Browse
    pub summary: Option<ScoreSummary>,
    pub explanation: Option<HitExplanation>,
    pub explanation_status: ExplanationStatus,
}
pub struct SearchPage {
    pub query: QuerySpec,
    pub matched_total: usize,
    pub total: usize,
    pub returned: usize,
    pub hits: Vec<SearchHit>,
    pub groups: Vec<TermGroup>,
    pub weights: Option<WeightConfig>, // Summary or Full only
    // private session/options/trace binding
}
pub struct SearchResponse {
    pub snapshot: SnapshotId,
    pub pages: Vec<SearchPage>,
    pub warnings: Vec<SearchWarning>, // {code: String, message: String}
}
impl SearchSession {
    pub fn open(cwd: &Path, graph: &str, force_legacy_json: bool) -> AppResult<Self>;
    pub fn snapshot(&self) -> Arc<SnapshotView>;
    pub fn search(&mut self, request: &SearchRequest) -> AppResult<SearchResponse>;
    pub fn browse(&self, options: &SearchOptions, offset: usize) -> AppResult<SearchResponse>; // one page
    pub fn explain_hit(&self, page: &SearchPage, node_id: &str) -> AppResult<HitExplanation>;
}
impl SnapshotView {
    pub fn id(&self) -> &SnapshotId;
    pub fn graph(&self) -> &GraphFile;
    pub fn node(&self, id: &str) -> Option<&Node>;
    pub fn incident_edges(&self, id: &str) -> &[usize];
    pub fn note_indices(&self, id: &str) -> &[usize];
}
```

Defaults Hybrid, tune None, explicit_vector_weight=false, Ranked, no exclusions/filters, Score, limit 5, Feature included, metadata excluded, explain None, offset 0. TUI limit=20, explain=Summary. Session owns immutable Arc<SnapshotView> (GraphFile and owned lookup indices; self-loop once) and optional verified index; no live DB handle, unsafe or self-referential struct. Crate-private constructor accepts LoadedGraph/verified index from app dispatch, no second disk read. Legacy in-memory output wrappers use same borrowed evaluator, validate indexed/build identity, avoid cloning whole graph. Existing FindEvaluation/ScoredNodeResult and FindResult/FindHit are compatibility projections, not independent result sources. Resolve old CLI node JSON from same view. SearchHit stores compact IDs/scores/optional trace, not Node clones. Session read-only, no access logging; existing CLI/MCP diagnostics remain outside session. explain_hit verifies private page binding and membership, requires scored Summary/Full trace; invalid_argument for stale/unknown page/hit or invalid options, not_found for missing graph, io/validation for failed reads. Unknown well-formed exact ID yields empty page. UI only shares immutable view; worker owns mutable session.

## 2. CLI/SCL

Quoted "rust database migration" = one query, unquoted = three independent positional queries. SCL find accepts one quoted query per line; multiple lines/canonical fallback preserve independent results. New explicit flags: --match ranked|any|all|phrase|exact-id; repeatable --exclude <word-or-phrase>; repeatable --type <canonical type or known code>; --domain; --provenance; --min-importance; --min-confidence; --valid-at; --sort score|importance|confidence|created-at|connections; --offset N (same offset for each CLI query); --exclude-features; --include-metadata; --debug-score; --explain. Keep old --mode, --tune, --json, --full, --output-size and vector syntax. CanonicalLine::NodeFind forwards applicable flags, preserving quoting; no secondary parser. Raw query text never implicitly interprets AND/OR/NOT, minus, semicolon or colon as operators. --debug-score=Summary, --explain=Full. Reject explicitly supplied new lexical flags on vector mode, keep legacy vector behavior. New shared request requires >=1 query, positive limit, checked offset+limit; characterize legacy ranked empty argv/zero-limit and retain behavior via narrow adapter. Reject empty/punctuation-only explicit text, blank exclusions, unknown options, invalid type syntax, invalid/nonfinite thresholds, invalid dates and conflicts. Keep legacy finite tune clamp semantics; reject nonfinite values and zero BM25+fuzzy sum (document tightening). Preserve explicit_vector_weight from the parsed --tune key (do not infer it from numeric value); Rust API callers set it when providing explicit vector weight. Warn vector_weight_unused only for that explicit key in lexical Hybrid, not default vector=0.10. Full wins if both diagnostics flags supplied. Effective weights 0.55/0.90 and 0.35/0.90. No ranking sliders in TUI.

## 3. Strict token and predicate contract

Keep existing ranked text_norm unchanged. Strict maximal atom = Unicode alphanumeric run (combining marks allowed after base), zero or more single internal connectors from [_ . / : -] each followed by another run, then maximal trailing '+'/'#' run. Other punctuation/whitespace separate atoms. Thus C++, C#, C, HTTP/2, HTTP/3, v1.2.3, snake_case and snake-case are different atoms; a+b becomes a+ and b. Compound atoms are atomic (snake does not match snake_case); document tradeoff. Equality NFC then Unicode lowercase then NFC; preserve accents, no locale-dependent collation or full ß/ss folding. Use minimal unicode-normalization dependency for NFC/combining marks. Keep original UTF-8 start/end offsets; never reuse normalized offsets against original bytes.

ANY/ALL: each pure alphabetic atom (allow attached marks) gets key from existing effective normalizer (stem then synonym; if stopword dropped, literal NFC-lower key). Apply same one-step key to document atoms; numeric/mixed/technical tokens literal, no recursive aliases. Group identical keys in first occurrence order, retain unique original spellings. auth/login/authentication become one group with default map. PHRASE compares contiguous literal normalized atoms within one field, no stemming/synonyms/stopword removal; repetitions/order significant. EXACT-ID uses existing canonicalize_node_id_for_type/normalize_node_id validation. Prefer exact stored ID (as resolve_existing_node_id in app/graph_node_edge.rs), then compare normalized known code/legacy prefix representations of query and stored IDs case-sensitively; e.g. K:alpha and concept:alpha equivalent, suffix case is not folded. Valid custom/generated type IDs compare literally; use existing type/suffix validator, no bare suffix. If multiple normalized equivalents and no literal match, report conflict rather than choosing an arbitrary node. Preserve stored ID; unknown well-formed ID empty, malformed ID invalid_argument. Feature/metadata visibility applies first.

Direct fields = id, name, each alias, description, each key_fact, attached note body and each note tag. ANY >=1 original group; ALL every group, terms can span direct fields of same node; neighbors never satisfy direct eligibility. PHRASE cannot cross fields. Exclusions use literal PHRASE rule, OR across excluded values; direct fields only. PHRASE coverage groups are distinct literal atoms for display; full phrase sequence governs eligibility. EXACT-ID coverage=1/1; Ranked coverage uses strict groups, so fuzzy-only score may have 0/N direct coverage.

## 4. Pipeline and counts

1. Resolve immutable snapshot, visible corpus, validate and normalize. Run original raw scorer once on visible corpus (Hybrid component normalization uses existing visible-corpus raw maps and effective weights). Ranked keeps positive raw candidates; ANY/ALL/PHRASE choose every direct eligible node including those missing in legacy raw scorer. EXACT-ID bypasses lexical scorer. Preserve normalized case-insensitive ID dedupe and existing tie semantics.
2. Compose positive raw scores with existing ln(1+raw) normalization (max among eligible positive raw scores, zero if none), then current importance/cap. Ranked default preserves old compose/sort/dedupe order and bytes. Strict eligible node without positive raw: raw_relevance=0, normalized_relevance=0, origin=rule_only, lexical boost=0, existing authority cap at normalized=0. No invented positive floor. EXACT-ID: origin=exact_id, raw_relevance=0, normalized_relevance=1000 as explicit rule score, lexical boost=0, existing authority cap. Rule trace algorithm components N/A. Signed score valid; final=normalized_relevance+authority_applied. Lexical/proximity already feed raw; never double-add. No score comparison across independent queries, algorithms or snapshots.
3. Apply metadata and exclusions AFTER normalization to all eligible rows. Changing only filter, sort, offset, limit or explanation never changes retained scores. Type OR, other filters AND. Resolve exact built-in type name or actual stored custom/generated type first, then unambiguous known type code (D/F are existing literal types; use DataStore/Feature explicitly), then syntactically valid custom type using is_valid_node_type (absent type gives zero hits; malformed type invalid_argument). No case-fold of type codes. Domain/provenance NFC-lower exact. Importance uses shared existing normalized importance mapping; missing confidence fails explicit minimum including 0; nonfinite/invalid values fail corresponding filters. valid-at validated YYYY-MM-DDTHH:MM:SSZ; stored date-only uses time_util::normalize_validity_timestamp (midnight UTC for both endpoints), inclusive bounds, empty=open. Invalid/inverted range fails predicate with bounded warning invalid_validity (count + first 10 IDs). Reuse actual validation. Connection count distinct incident edge records (self-loop once).
4. Sort score descending then stored canonical ID ascending; alternate sorts descending typed value, missing/invalid last, then score descending then ID. matched_total unique before filters; total after filters before offset/limit; returned=hits.len(). Offset>=total empty page. Existing CLI JSON count/total and MCP shown retain their semantics (shown=returned, not adaptive text count). New fields matched_total,total,returned,offset when new flags/diagnostics requested; adaptive text header reports actual rendered count separately. Default JSON/wire shape unchanged.
5. Collect summary for returned hits only; Full bounded by §5. Explain on/off same IDs/order/scores/counts. Browse separately applies visibility + metadata/exclusion filters, no textual scorer. Score sort=ID ascending, other sorts use metadata comparator with ID ties; matched_total is visible node count before filters; same counts/paging and warnings, one SearchResponse page, no scores/origin/summary. Empty TUI draft Browse, never reinterpret empty CLI ranked query as Browse.

## 5. Two-level diagnostics

Summary captures fixed-size actual numeric trace during original scoring, direct/neighbor term coverage for returned hits only, term groups once per page; no excerpt list per candidate, full graph clone or second ranking. Existing ScoreBreakdownResult fields retained. ModeTrace variants:
- Fuzzy: id,name,aliases,description,facts_after_volume,notes,neighbor_after_cap_and_divisor (integer scores before final no-primary divisor), primary_hits,no_primary_divisor (1 or 3),raw_total, optional actual winning neighbor ID/field kind+index. Sum primary plus integer-divided contextual subtotal reproduces raw_total.
- BM25: self_score,best_neighbor_score,winning_neighbor_id (ties canonical ID),fact_volume_factor,lexical_boost,proximity_boost,raw_total. Formula (3*self+1*neighbor)*factor*100+lexical+proximity. Weighted tokens, not direct field-score multiplication.
- Hybrid: actual present/positive component traces, normalized_fuzzy,normalized_bm25,effective_fuzzy_weight,effective_bm25_weight,combined_raw; absent component contributes 0, no vector. Rule variant reason rule_only/exact_id; algorithm components N/A. Expose rule origin even without full explanation.
- Configuration separate from measured score: expose configured/effective hybrid weights and actual field weight table from engine constants (Fuzzy/BM25 ID 5/5, name 4/4, alias 4/4, description 2/2, fact 2/2, note body 1/1, tag 2/1 at baseline; no duplicated TUI constants). Importance/confidence metadata, confidence not score.

Concrete trace shapes (all floating values finite; Serialize names snake_case, ModeTrace tagged with kind):

```rust
pub struct FieldRef {
    pub field: FieldKind, // Id, Name, Alias, Description, Fact, NoteBody, NoteTag
    pub node_id: String,
    pub note_id: Option<String>,
    pub field_index: Option<usize>,
}
pub struct FuzzyTrace {
    pub id: u32, pub name: u32, pub aliases: u32,
    pub description: u32, pub facts_after_volume: u32, pub notes: u32,
    pub neighbor_after_cap_and_divisor: u32,
    pub primary_hits: u32, pub no_primary_divisor: u32, pub raw_total: u32,
    pub winning_neighbor_id: Option<String>,
    pub approximate_fields: Vec<FieldRef>, // <= 1 actual field per category, <= 7
}
pub struct Bm25Trace {
    pub self_score: f64, pub best_neighbor_score: f64,
    pub winning_neighbor_id: Option<String>,
    pub fact_volume_factor: f64, pub lexical_boost: i64,
    pub proximity_boost: i64, pub raw_total: f64,
}
pub struct HybridTrace {
    pub fuzzy: Option<FuzzyTrace>, pub bm25: Option<Bm25Trace>,
    pub normalized_fuzzy: f64, pub normalized_bm25: f64,
    pub effective_fuzzy_weight: f64, pub effective_bm25_weight: f64,
    pub combined_raw: f64,
}
pub enum ModeTrace {
    Fuzzy(FuzzyTrace), Bm25(Bm25Trace), Hybrid(HybridTrace),
    Rule { reason: ScoreOrigin },
}
pub struct FieldWeights {
    pub id: u32, pub name: u32, pub alias: u32, pub description: u32,
    pub fact: u32, pub note_body: u32, pub note_tag: u32,
}
pub struct WeightConfig {
    pub configured_bm25: Option<f64>, pub configured_fuzzy: Option<f64>,
    pub effective_bm25: Option<f64>, pub effective_fuzzy: Option<f64>,
    pub bm25_fields: Option<FieldWeights>, pub fuzzy_fields: Option<FieldWeights>,
}
```

Approximate field refs retain only actual positive field contributions, tie by field index/ID, no per-field score invented. If only aggregate evidence is available, expose aggregate in trace, not fake excerpt. Summary/Full weights read from actual engine; non-participating modes use None. SearchHit.origin is present independently of summary. NotRequested for None/Summary, Available only for actual attached Full, OmittedByBudget only when Full exceeded, NotApplicable for Browse. On-demand evidence returned separately does not mutate page. 

Full: HitExplanation { evidence: Vec<Evidence>, omitted_count: usize }; Evidence { kind: literal|normalized|approximate, scope: direct|neighbor, field: id|name|alias|description|fact|note_body|note_tag, node_id: String, note_id: Option<String>, field_index: Option<usize>, group_indices: Vec<usize>, excerpt: String, spans: Vec<ByteRange> }. ByteRange {start,end}, half-open relative to excerpt UTF-8, validate char boundaries. Literal/normalized evidence verifies actual tokens; approximate only when scoring trace recorded actual matched field/category, no invented exact span. Separate eligibility evidence from measured aggregates, no fake per-excerpt contribution. Order direct before neighbor, kind, stable field enum, node/note ID, field index, offset; max 20 entries/hit, excerpt <=200 Unicode scalar values, accurate omitted_count. Inspect only selected node/notes and recorded winning neighbor(s), no graph-wide scan, rescoring or source reads. Coverage restricted to direct and winning scored neighbors, not total causal score. CLI/MCP Full budget max 100 detailed hits/request, query order then returned order; later hits retain summary/score, omitted_by_budget. TUI Summary on page, Full on selected hit via explain_hit, cache at most one detail explanation; no second search. Selection changes invalidate old explanation. Missing/inapplicable components absent/null. Default compact no new optional data.

## 6. Wire and oracle

Existing default CLI shape unchanged (node object abbreviated): {"total":1,"queries":[{"query":"database","count":1,"nodes":[{"score":1000,"node":{"id":"K:a","name":"Database"}}]}]}. MCP keeps query,total,shown,nodes:[{id,score}]. New flags/diagnostics add fields to existing shapes, not replace. For explicit rule-only with raw=0, neutral importance and --debug-score (Summary), expected MCP data (snapshot metadata omitted):
```json
{"queries":[{"query":"401","matched_total":1,"total":1,"returned":1,"shown":1,"offset":0,"term_groups":[{"key":"401","originals":["401"]}],"nodes":[{"id":"K:a","score":0,"score_origin":"rule_only","score_breakdown":{"raw_relevance":0.0,"normalized_relevance":0,"lexical_boost":0,"importance_boost":0,"authority_raw":0,"authority_applied":0,"authority_cap":30},"coverage":{"matched_group_indices":[0],"neighbor_group_indices":[],"total_groups":1},"mode_trace":{"kind":"rule","reason":"rule_only"},"explanation_status":"not_requested"}]}]}
```
New options without diagnostics add counts/offset and score_origin, not summaries/evidence. Summary/Full add score_breakdown, coverage, mode_trace, term_groups and weight configuration (weight configuration omitted in example above only for brevity); CLI retains nested node object, MCP id. Same semantic values; retain original --debug-score fields. Do not expose new absolute filesystem paths by default. Numeric raw=0 test injects raw score; don't assume actual BM25 always zero for numeric query.

Freeze independent fixtures (actual valid node types/IDs, neutral importance unless specified, no accidental query text in IDs). Test every row for all lexical algorithms; expected eligible sets independent of scoring; score-order tests use documented comparator and numeric invariants.

| Nodes A/B/C/D | Query / mode | Expected eligible IDs |
|---|---|---|
| A HTTP 401 Unauthorized; B HTTP 403 Forbidden; C HTTP authentication; D Error 401 | HTTP 401 / ANY | A,B,C,D |
| same | HTTP 401 / ALL or PHRASE | A |
| same | 403 / ALL | B |
| same | HTTP 401 / ANY, exclude HTTP 403 | A,C,D |
| A db (name)+migration (fact); B database only; C migration only; D unrelated linked to A | database migration / ALL | A |
| same | database migration / PHRASE | none |
| A login; B auth; C authentication; D unrelated | auth login auth / ALL | A,B,C; one group |
| A C++; B C#; C C; D C+++ | C++ / ALL | A |
| same | C# / PHRASE | B |
| A HTTP/2; B HTTP/3; C HTTP 2; D HTTP | HTTP/2 / ALL | A |
| A v1.2.3; B v1.2.4; C v1 2 3 | v1.2.3 / PHRASE | A |
| A snake_case; B snake-case; C snake case | snake_case / ALL | A |
| A ŻÓŁĆ; B zolc; C same A decomposed Unicode | żółć / ALL | A,C |
| A a not b; B a b; C a then not b | a not b / PHRASE | A |
| A database migration; B migration database; C database slow migration; D database (name), migration (note) | database migration / PHRASE | A |
| A migration (note only); B no term, linked to A | migration / ALL | A |
| A K:alpha; B K:alphabet | concept:alpha / EXACT-ID | A |
| A concept:alpha; B concept:alphabet | K:alpha / EXACT-ID | A |
| A matching, conf missing; B conf=0; C conf=.9 | min-confidence=0 | B,C |
| A valid_to=2026-01-02; B valid_to=2026-01-01; C invalid date | matching query, valid-at=2026-01-02T00:00:00Z | A, warning C |
| A high ranked wrong type; B lower ranked desired type | filter desired type, limit=1 | B |
| A,B,C equal score/metadata in ID order | limit=1, offset=1 | B, total=3, returned=1 |
| A,B eligible, synthetic raw 99/9, neutral importance | filter removing A | B score remains 500, not 1000 |
| A eligible raw=0, importance=.5 | strict ALL | score=0, origin=rule_only |
| A exact ID, importance=.5 | EXACT-ID | score=1000, origin=exact_id, lexical trace N/A |

Also test invalid inputs, exclude phrase vs split fields, repeated PHRASE term, Unicode byte spans, metadata-hidden exact ID, zero hits, offset>=total, independent groups, equal score tie, Full budget, explain on/off and legacy ranked parity. Use canonical Concept type code from repository; no changes to oracle merely to pass.
