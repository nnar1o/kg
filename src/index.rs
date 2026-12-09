//! BM25 retrieval index.
//!
//! The index stores the exact token sequence each node contributes to BM25
//! scoring, interned as term ids. Scoring therefore never re-tokenizes a node
//! and never depends on hash iteration order: the cached and uncached paths run
//! the same code over the same tokens, so ordering and scores are equivalent.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use anyhow::{Context, Result, bail};
use redb::Database;
use serde::{Deserialize, Serialize};

use crate::graph::{GraphFile, Node, Note};
use crate::text_norm;

const REDB_META_TABLE: redb::TableDefinition<&str, &[u8]> = redb::TableDefinition::new("bm25_meta");
const LEGACY_TERMS_TABLE: redb::TableDefinition<&str, &[u8]> =
    redb::TableDefinition::new("bm25_terms");
const INDEX_BODY_KEY: &str = "body";
const SOURCE_FINGERPRINT_KEY: &str = "source_fingerprint";
const INDEXED_FINGERPRINT_KEY: &str = "indexed_fingerprint";
const BUILD_FINGERPRINT_KEY: &str = "build_fingerprint";
const NORMALIZATION_FINGERPRINT_KEY: &str = "normalization_fingerprint";
const FORMAT_VERSION_KEY: &str = "format_version";
pub const INDEX_FORMAT_VERSION: u32 = 4;
/// Revision of the index construction/scoring inputs. Bump together with any
/// change to token weighting, parameters or document composition.
const INDEX_BUILD_REVISION: u32 = 1;

/// Id used for a query term that appears in no indexed document.
const ABSENT_TERM: u32 = u32::MAX;

pub(crate) const BM25_ID_WEIGHT: usize = 5;
pub(crate) const BM25_NAME_WEIGHT: usize = 4;
pub(crate) const BM25_ALIAS_WEIGHT: usize = 4;
pub(crate) const BM25_DESCRIPTION_WEIGHT: usize = 2;
pub(crate) const BM25_FACT_WEIGHT: usize = 2;
pub(crate) const BM25_NOTE_BODY_WEIGHT: usize = 1;
pub(crate) const BM25_NOTE_TAG_WEIGHT: usize = 1;

/// Nodes excluded from retrieval unless explicitly requested.
pub(crate) fn node_is_searchable(
    node_type: &str,
    include_features: bool,
    include_metadata: bool,
) -> bool {
    (include_features || node_type != "Feature") && (include_metadata || node_type != "^")
}

/// One node's indexed document: weighted tokens plus per-field tokens.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct DocEntry {
    id: String,
    node_type: String,
    /// Weighted BM25 tokens as interned term ids, in scoring order.
    terms: Vec<u32>,
    /// Per-field normalized tokens as interned term ids (for proximity).
    field_tokens: Vec<u32>,
    /// Exclusive end offsets into `field_tokens`.
    field_ends: Vec<u32>,
    /// Length of the id/name/description/alias prefix used for neighbor context.
    neighbor_end: u32,
}

#[derive(Debug, Serialize, Deserialize)]
struct PersistedIndex {
    format_version: u32,
    k1: f32,
    b: f32,
    indexed_fingerprint: String,
    build_fingerprint: String,
    normalization_fingerprint: String,
    terms: Vec<String>,
    docs: Vec<DocEntry>,
}

#[derive(Debug, Clone)]
pub struct Bm25Index {
    /// Mean document length across every indexed node.
    pub avg_doc_len: f32,
    pub doc_count: usize,
    pub k1: f32,
    pub b: f32,
    /// Persisted layout version; an index from another version is ignored.
    pub format_version: u32,
    /// Fingerprint of the graph bytes this index was built from.
    pub source_fingerprint: String,
    indexed_fingerprint: String,
    /// Exact build inputs (normalization, weights, scorer revision).
    pub build_fingerprint: String,
    /// Effective normalization configuration used for this build.
    pub normalization_fingerprint: String,
    terms: Vec<String>,
    term_index: BTreeMap<String, u32>,
    docs: Vec<DocEntry>,
    doc_index: BTreeMap<String, u32>,
    postings: Vec<Vec<u32>>,
    /// (visible doc count, visible doc-length sum) per
    /// (include_features, include_metadata) combo; derived, not persisted.
    visibility_stats: [(usize, usize); 4],
    /// Per-term visible document frequencies per visibility combo; derived.
    term_df: Vec<[u32; 4]>,
}

/// Stored identity of a persisted index, read without parsing the token body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredIndexIdentity {
    pub source_fingerprint: String,
    pub indexed_fingerprint: String,
    pub build_fingerprint: String,
    pub normalization_fingerprint: String,
    pub format_version: u32,
}

/// A query prepared against this index: interned terms with their IDF.
#[derive(Debug, Clone)]
pub(crate) struct CorpusStats {
    avgdl: f64,
    /// One entry per query term, in query order; parallel to `idf`.
    ids: Vec<u32>,
    idf: Vec<f64>,
    /// Distinct present query term ids, in first-appearance order.
    query_vocab: Vec<u32>,
    include_features: bool,
    include_metadata: bool,
}

/// Visibility combo index for (include_features, include_metadata).
fn visibility_combo(include_features: bool, include_metadata: bool) -> usize {
    (include_features as usize) * 2 + (include_metadata as usize)
}

/// Precompute per-combo visible corpus stats and per-term document
/// frequencies so `prepare_query` never rescans documents or postings.
/// Values are identical to computing them per query: integer sums and
/// posting counts over the same visibility predicate.
fn compute_visibility_stats(
    docs: &[DocEntry],
    postings: &[Vec<u32>],
) -> ([(usize, usize); 4], Vec<[u32; 4]>) {
    let mut stats = [(0usize, 0usize); 4];
    let mut doc_mask = vec![0u8; docs.len()];
    for (idx, doc) in docs.iter().enumerate() {
        for (combo, slot) in stats.iter_mut().enumerate() {
            let include_features = combo >= 2;
            let include_metadata = combo % 2 == 1;
            if node_is_searchable(&doc.node_type, include_features, include_metadata) {
                doc_mask[idx] |= 1 << combo;
                slot.0 += 1;
                slot.1 += doc.terms.len();
            }
        }
    }
    let mut term_df = vec![[0u32; 4]; postings.len()];
    for (term_id, posting) in postings.iter().enumerate() {
        for &doc_idx in posting {
            let mask = doc_mask[doc_idx as usize];
            for (combo, count) in term_df[term_id].iter_mut().enumerate() {
                if mask & (1 << combo) != 0 {
                    *count += 1;
                }
            }
        }
    }
    (stats, term_df)
}

impl Bm25Index {
    pub fn new() -> Self {
        Self {
            avg_doc_len: 0.0,
            doc_count: 0,
            k1: 1.5,
            b: 0.75,
            format_version: INDEX_FORMAT_VERSION,
            source_fingerprint: String::new(),
            indexed_fingerprint: String::new(),
            build_fingerprint: Self::build_fingerprint(),
            normalization_fingerprint: text_norm::normalization_fingerprint(),
            terms: Vec::new(),
            term_index: BTreeMap::new(),
            docs: Vec::new(),
            doc_index: BTreeMap::new(),
            postings: Vec::new(),
            visibility_stats: [(0, 0); 4],
            term_df: Vec::new(),
        }
    }

    pub fn build(graph: &GraphFile) -> Self {
        let notes = notes_by_node(graph);
        let mut terms: Vec<String> = Vec::new();
        let mut term_index: BTreeMap<String, u32> = BTreeMap::new();
        let mut docs = Vec::with_capacity(graph.nodes.len());
        let mut postings: Vec<Vec<u32>> = Vec::new();
        let mut doc_length_sum = 0usize;

        for (doc_idx, node) in graph.nodes.iter().enumerate() {
            let doc_idx = doc_idx as u32;
            let parts = document_parts(node, notes.get(node.id.as_str()));
            let weighted: Vec<u32> = parts
                .weighted
                .iter()
                .map(|term| intern(term, &mut terms, &mut term_index, &mut postings))
                .collect();
            let mut field_tokens = Vec::new();
            let mut field_ends = Vec::with_capacity(parts.fields.len());
            for field in &parts.fields {
                for term in field {
                    field_tokens.push(intern(term, &mut terms, &mut term_index, &mut postings));
                }
                field_ends.push(field_tokens.len() as u32);
            }
            doc_length_sum += weighted.len();
            for &term_id in &weighted {
                let posting_docs = &mut postings[term_id as usize];
                if posting_docs.last() != Some(&doc_idx) {
                    posting_docs.push(doc_idx);
                }
            }
            let neighbor_end = parts.neighbor_tokens as u32;
            docs.push(DocEntry {
                id: node.id.clone(),
                node_type: node.r#type.clone(),
                terms: weighted,
                field_tokens,
                field_ends,
                neighbor_end,
            });
        }

        let doc_count = docs.len();
        let avg_doc_len = if doc_count > 0 {
            doc_length_sum as f32 / doc_count as f32
        } else {
            0.0
        };
        let doc_index = docs
            .iter()
            .enumerate()
            .map(|(idx, doc)| (doc.id.clone(), idx as u32))
            .collect();
        let (visibility_stats, term_df) = compute_visibility_stats(&docs, &postings);

        Self {
            avg_doc_len,
            doc_count,
            k1: 1.5,
            b: 0.75,
            format_version: INDEX_FORMAT_VERSION,
            source_fingerprint: String::new(),
            indexed_fingerprint: indexed_content_fingerprint(graph),
            build_fingerprint: Self::build_fingerprint(),
            normalization_fingerprint: text_norm::normalization_fingerprint(),
            terms,
            term_index,
            docs,
            doc_index,
            postings,
            visibility_stats,
            term_df,
        }
    }

    /// Fingerprint of exactly the fields a BM25 document is built from.
    pub fn indexed_content_fingerprint(graph: &GraphFile) -> String {
        indexed_content_fingerprint(graph)
    }

    /// Identity of the persisted index without parsing its token body.
    pub fn stored_identity(db_path: &Path) -> Option<StoredIndexIdentity> {
        if !db_path.exists() {
            return None;
        }
        let db = Database::open(db_path).ok()?;
        let read_txn = db.begin_read().ok()?;
        let table = read_txn.open_table(REDB_META_TABLE).ok()?;
        let read = |key: &str| -> Option<String> {
            table
                .get(key)
                .ok()
                .flatten()
                .and_then(|value| std::str::from_utf8(value.value()).ok().map(str::to_owned))
        };
        Some(StoredIndexIdentity {
            source_fingerprint: read(SOURCE_FINGERPRINT_KEY)?,
            indexed_fingerprint: read(INDEXED_FINGERPRINT_KEY)?,
            build_fingerprint: read(BUILD_FINGERPRINT_KEY)?,
            normalization_fingerprint: read(NORMALIZATION_FINGERPRINT_KEY)?,
            format_version: read(FORMAT_VERSION_KEY)?.parse().ok()?,
        })
    }

    /// Read the stored source and indexed fingerprints without parsing the
    /// index body. Kept for compatibility with callers that need the pair.
    pub fn stored_fingerprints(db_path: &Path) -> Option<(String, String)> {
        let identity = Self::stored_identity(db_path)?;
        Some((identity.source_fingerprint, identity.indexed_fingerprint))
    }

    /// Refresh only the graph-bytes fingerprint after a save whose indexed
    /// content and build inputs are unchanged; the token body is untouched.
    pub fn update_source_fingerprint(db_path: &Path, fingerprint: &str) -> Result<()> {
        let db = Database::open(db_path).context("failed to open index db")?;
        let write_txn = db
            .begin_write()
            .context("failed to start write transaction")?;
        {
            let mut table = write_txn.open_table(REDB_META_TABLE)?;
            table.insert(SOURCE_FINGERPRINT_KEY, fingerprint.as_bytes())?;
        }
        write_txn.commit().context("failed to commit index")?;
        Ok(())
    }

    /// Exact build identity for the current process: effective normalization,
    /// BM25 weights/parameters and this index build revision.
    pub fn build_fingerprint() -> String {
        let mut canonical = Vec::new();
        text_norm::push_len_prefixed(&mut canonical, b"index-build");
        text_norm::push_u32(&mut canonical, INDEX_BUILD_REVISION);
        text_norm::push_u32(&mut canonical, INDEX_FORMAT_VERSION);
        text_norm::push_len_prefixed(
            &mut canonical,
            text_norm::normalization_fingerprint().as_bytes(),
        );
        for weight in [
            BM25_ID_WEIGHT,
            BM25_NAME_WEIGHT,
            BM25_ALIAS_WEIGHT,
            BM25_DESCRIPTION_WEIGHT,
            BM25_FACT_WEIGHT,
            BM25_NOTE_BODY_WEIGHT,
            BM25_NOTE_TAG_WEIGHT,
        ] {
            text_norm::push_u32(&mut canonical, weight as u32);
        }
        text_norm::push_u32(&mut canonical, 1_500_000); // k1 = 1.5
        text_norm::push_u32(&mut canonical, 750_000); // b = 0.75
        crate::fingerprint::content_fingerprint(&canonical)
    }

    /// True only when this index was built for exactly this graph snapshot and
    /// the current process's build identity, not merely the same node count.
    pub fn matches_graph(&self, graph: &GraphFile) -> bool {
        self.format_version == INDEX_FORMAT_VERSION
            && self.build_fingerprint == Self::build_fingerprint()
            && self.normalization_fingerprint == text_norm::normalization_fingerprint()
            && self.indexed_fingerprint == indexed_content_fingerprint(graph)
    }

    /// Best-effort guard for callers holding an index from elsewhere.
    pub fn matches_node_count(&self, graph: &GraphFile) -> bool {
        self.matches_graph(graph)
    }

    /// Load only when every identity component matches the expected snapshot.
    pub fn load_verified(
        db_path: &Path,
        expected_source_fingerprint: &str,
        expected_indexed_fingerprint: &str,
        expected_build_fingerprint: &str,
    ) -> Result<Option<Self>> {
        // Identity is read first: a missing, malformed, older-format or
        // mismatching cache is a miss, never primary corruption.
        let Some(identity) = Self::stored_identity(db_path) else {
            return Ok(None);
        };
        if identity.format_version != INDEX_FORMAT_VERSION
            || identity.source_fingerprint != expected_source_fingerprint
            || identity.indexed_fingerprint != expected_indexed_fingerprint
            || identity.build_fingerprint != expected_build_fingerprint
        {
            return Ok(None);
        }
        let index = match Self::load(db_path) {
            Ok(index) => index,
            Err(_) => return Ok(None),
        };
        Ok(Some(index))
    }

    pub fn save(&self, db_path: &Path) -> Result<()> {
        let body = PersistedIndex {
            format_version: self.format_version,
            k1: self.k1,
            b: self.b,
            indexed_fingerprint: self.indexed_fingerprint.clone(),
            build_fingerprint: self.build_fingerprint.clone(),
            normalization_fingerprint: self.normalization_fingerprint.clone(),
            terms: self.terms.clone(),
            docs: self.docs.clone(),
        };
        let encoded = serde_json::to_vec(&body).context("failed to serialize index")?;

        let db = open_index_db(db_path)?;
        let write_txn = db
            .begin_write()
            .context("failed to start write transaction")?;
        // Replace derived tables so stale keys from older formats cannot linger.
        if write_txn.open_table(REDB_META_TABLE).is_ok() {
            write_txn.delete_table(REDB_META_TABLE)?;
        }
        if write_txn.open_table(LEGACY_TERMS_TABLE).is_ok() {
            write_txn.delete_table(LEGACY_TERMS_TABLE)?;
        }
        {
            let mut table = write_txn.open_table(REDB_META_TABLE)?;
            table.insert(INDEX_BODY_KEY, encoded.as_slice())?;
            table.insert(SOURCE_FINGERPRINT_KEY, self.source_fingerprint.as_bytes())?;
            table.insert(INDEXED_FINGERPRINT_KEY, self.indexed_fingerprint.as_bytes())?;
            table.insert(BUILD_FINGERPRINT_KEY, self.build_fingerprint.as_bytes())?;
            table.insert(
                NORMALIZATION_FINGERPRINT_KEY,
                self.normalization_fingerprint.as_bytes(),
            )?;
            table.insert(
                FORMAT_VERSION_KEY,
                self.format_version.to_string().as_bytes(),
            )?;
        }
        write_txn.commit().context("failed to commit index")?;
        Ok(())
    }

    pub fn load(db_path: &Path) -> Result<Self> {
        let db = open_index_db(db_path)?;
        let read_txn = db
            .begin_read()
            .context("failed to start read transaction")?;
        let table = read_txn
            .open_table(REDB_META_TABLE)
            .context("index metadata table missing")?;
        let read = |key: &str| -> Option<String> {
            table
                .get(key)
                .ok()
                .flatten()
                .and_then(|value| std::str::from_utf8(value.value()).ok().map(str::to_owned))
        };
        let meta_format: u32 = read(FORMAT_VERSION_KEY)
            .context("index format version missing")?
            .parse()
            .context("invalid index format version")?;
        if meta_format != INDEX_FORMAT_VERSION {
            bail!(
                "unsupported index format version {meta_format} (expected {INDEX_FORMAT_VERSION})"
            );
        }
        let source_fingerprint =
            read(SOURCE_FINGERPRINT_KEY).context("index source fingerprint missing")?;
        let indexed_fingerprint =
            read(INDEXED_FINGERPRINT_KEY).context("index content fingerprint missing")?;
        let build_fingerprint =
            read(BUILD_FINGERPRINT_KEY).context("index build fingerprint missing")?;
        let normalization_fingerprint = read(NORMALIZATION_FINGERPRINT_KEY)
            .context("index normalization fingerprint missing")?;
        let encoded = table
            .get(INDEX_BODY_KEY)
            .ok()
            .flatten()
            .map(|value| value.value().to_vec())
            .context("index body missing")?;
        drop(table);
        drop(read_txn);
        drop(db);

        let body: PersistedIndex =
            serde_json::from_slice(&encoded).context("invalid index body")?;
        if body.format_version != INDEX_FORMAT_VERSION {
            bail!(
                "unsupported index format version {} (expected {INDEX_FORMAT_VERSION})",
                body.format_version
            );
        }
        if body.indexed_fingerprint != indexed_fingerprint
            || body.build_fingerprint != build_fingerprint
            || body.normalization_fingerprint != normalization_fingerprint
        {
            bail!("index identity metadata is incoherent with its body");
        }
        if !body.k1.is_finite() || body.k1 <= 0.0 {
            bail!("invalid index k1 parameter: {}", body.k1);
        }
        if !body.b.is_finite() || !(0.0..=1.0).contains(&body.b) {
            bail!("invalid index b parameter: {}", body.b);
        }

        let mut postings: Vec<Vec<u32>> = vec![Vec::new(); body.terms.len()];
        let mut doc_index: BTreeMap<String, u32> = BTreeMap::new();
        let mut doc_length_sum = 0usize;
        for (doc_idx, doc) in body.docs.iter().enumerate() {
            doc_index.insert(doc.id.clone(), doc_idx as u32);
            doc_length_sum += doc.terms.len();
            for &term_id in &doc.terms {
                let Some(docs) = postings.get_mut(term_id as usize) else {
                    bail!("index term id {term_id} out of range");
                };
                if docs.last() != Some(&(doc_idx as u32)) {
                    docs.push(doc_idx as u32);
                }
            }
            let mut previous = 0u32;
            for &end in &doc.field_ends {
                if end < previous || end as usize > doc.field_tokens.len() {
                    bail!("index field offsets are out of bounds");
                }
                previous = end;
            }
            if doc.neighbor_end as usize > doc.field_tokens.len() {
                bail!("index neighbor offset is out of bounds");
            }
            for &term_id in &doc.field_tokens {
                if term_id as usize >= body.terms.len() {
                    bail!("index field term id {term_id} out of range");
                }
            }
        }
        let term_index = body
            .terms
            .iter()
            .enumerate()
            .map(|(idx, term)| (term.clone(), idx as u32))
            .collect();
        let doc_count = body.docs.len();
        let avg_doc_len = if doc_count > 0 {
            doc_length_sum as f32 / doc_count as f32
        } else {
            0.0
        };
        let (visibility_stats, term_df) = compute_visibility_stats(&body.docs, &postings);

        Ok(Self {
            avg_doc_len,
            doc_count,
            k1: body.k1,
            b: body.b,
            format_version: body.format_version,
            source_fingerprint,
            indexed_fingerprint,
            build_fingerprint,
            normalization_fingerprint,
            terms: body.terms,
            term_index,
            docs: body.docs,
            doc_index,
            postings,
            visibility_stats,
            term_df,
        })
    }

    /// Ranked node ids and scores for annotate/facts candidate selection.
    ///
    /// Uses every indexed document; find applies visibility filters separately.
    pub fn search(&self, query_terms: &[String], _graph: &GraphFile) -> Vec<(String, f32)> {
        let Some(stats) = self.prepare_query(query_terms, true, true) else {
            return Vec::new();
        };
        let mut results: Vec<(String, f32)> = self
            .candidates(&stats)
            .into_iter()
            .filter_map(|doc_idx| {
                let doc = &self.docs[doc_idx];
                let score = self.self_score(&doc.id, &stats);
                (score > 0.0).then(|| (doc.id.clone(), score as f32))
            })
            .collect();
        results.sort_by(|left, right| {
            right
                .1
                .partial_cmp(&left.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.0.cmp(&right.0))
        });
        results
    }

    /// Intern query terms and compute IDF/avgdl over the visible documents.
    ///
    /// Returns `None` when no document is visible, in which case no BM25 match
    /// can exist.
    pub(crate) fn prepare_query(
        &self,
        query_terms: &[String],
        include_features: bool,
        include_metadata: bool,
    ) -> Option<CorpusStats> {
        let combo = visibility_combo(include_features, include_metadata);
        let (doc_count, doc_length_sum) = self.visibility_stats[combo];
        if doc_count == 0 {
            return None;
        }
        let avgdl = doc_length_sum as f64 / doc_count as f64;
        let total_docs = doc_count as f64;

        let mut ids = Vec::with_capacity(query_terms.len());
        let mut idf = Vec::with_capacity(query_terms.len());
        let mut query_vocab: Vec<u32> = Vec::new();
        for term in query_terms {
            let id = self.term_index.get(term).copied().unwrap_or(ABSENT_TERM);
            let doc_freq = if id == ABSENT_TERM {
                0.0
            } else {
                self.term_df[id as usize][combo] as f64
            };
            if id != ABSENT_TERM && !query_vocab.contains(&id) {
                query_vocab.push(id);
            }
            ids.push(id);
            idf.push((1.0 + (total_docs - doc_freq + 0.5) / (doc_freq + 0.5)).ln());
        }

        Some(CorpusStats {
            avgdl,
            ids,
            idf,
            query_vocab,
            include_features,
            include_metadata,
        })
    }

    /// Visible document indices containing at least one query term, ascending.
    pub(crate) fn candidates(&self, stats: &CorpusStats) -> Vec<usize> {
        let mut seen = BTreeSet::new();
        for id in &stats.ids {
            if *id == ABSENT_TERM {
                continue;
            }
            for &doc_idx in &self.postings[*id as usize] {
                seen.insert(doc_idx as usize);
            }
        }
        seen.into_iter()
            .filter(|doc_idx| {
                node_is_searchable(
                    &self.docs[*doc_idx].node_type,
                    stats.include_features,
                    stats.include_metadata,
                )
            })
            .collect()
    }

    /// Node id for a document index returned by `candidates`.
    pub(crate) fn doc_id(&self, doc_idx: usize) -> &str {
        &self.docs[doc_idx].id
    }

    fn doc(&self, node_id: &str) -> Option<&DocEntry> {
        self.doc_index
            .get(node_id)
            .map(|doc_idx| &self.docs[*doc_idx as usize])
    }

    /// BM25 self score for a node.
    pub(crate) fn self_score(&self, node_id: &str, stats: &CorpusStats) -> f64 {
        let Some(doc) = self.doc(node_id) else {
            return 0.0;
        };
        self.score_tokens(&doc.terms, stats)
    }

    /// BM25 score of a node's neighbor context (id, name, description, aliases).
    pub(crate) fn neighbor_score(&self, node_id: &str, stats: &CorpusStats) -> f64 {
        let Some(doc) = self.doc(node_id) else {
            return 0.0;
        };
        let tokens = &doc.field_tokens[..doc.neighbor_end as usize];
        self.score_tokens(tokens, stats)
    }

    fn score_tokens(&self, tokens: &[u32], stats: &CorpusStats) -> f64 {
        if tokens.is_empty() || stats.ids.is_empty() {
            return 0.0;
        }
        let dl = tokens.len() as f64;
        let k1 = self.k1 as f64;
        let b = self.b as f64;
        let mut score = 0.0;
        for (index, term_id) in stats.ids.iter().enumerate() {
            if *term_id == ABSENT_TERM {
                continue;
            }
            let tf = count_term(tokens, *term_id) as f64;
            if tf <= 0.0 {
                continue;
            }
            let idf = stats.idf[index];
            if idf <= 0.0 {
                continue;
            }
            let denom = tf + k1 * (1.0 - b + b * (dl / stats.avgdl.max(1.0)));
            score += idf * (tf * (k1 + 1.0) / denom);
        }
        score
    }

    /// Phrase/term-overlap boost over the stored weighted tokens.
    pub(crate) fn lexical_boost(&self, node_id: &str, stats: &CorpusStats) -> i64 {
        const PHRASE_MATCH_BOOST: i64 = 120;
        const TOKEN_MATCH_BOOST: i64 = 45;

        let Some(doc) = self.doc(node_id) else {
            return 0;
        };
        if doc.terms.is_empty() || stats.ids.is_empty() {
            return 0;
        }
        if stats.ids.len() > 1 && contains_phrase(&doc.terms, &stats.ids) {
            return PHRASE_MATCH_BOOST;
        }

        let mut total_idf = 0.0;
        let mut matched_idf = 0.0;
        let mut matched_terms = 0i64;
        let mut counted: Vec<u32> = Vec::with_capacity(stats.ids.len());
        for (index, term_id) in stats.ids.iter().enumerate() {
            if counted.contains(term_id) {
                continue;
            }
            counted.push(*term_id);
            let idf = stats.idf[index];
            let weight = if idf > 0.0 { idf } else { 1.0 };
            total_idf += weight;
            if *term_id != ABSENT_TERM && doc.terms.contains(term_id) {
                matched_terms += 1;
                matched_idf += weight;
            }
        }
        if matched_terms == 0 {
            return 0;
        }
        ((matched_idf / total_idf.max(1.0)) * TOKEN_MATCH_BOOST as f64).round() as i64
    }

    /// Proximity boost over stored per-field tokens.
    pub(crate) fn proximity_boost(&self, node_id: &str, stats: &CorpusStats) -> i64 {
        const WINDOW_TOKENS: usize = 6;
        const PROXIMITY_MATCH_BOOST: i64 = 80;

        let Some(doc) = self.doc(node_id) else {
            return 0;
        };
        if stats.ids.len() < 2 || stats.query_vocab.len() < 2 {
            return 0;
        }

        let mut best_span_hits = 0usize;
        let mut start = 0usize;
        for &end in &doc.field_ends {
            let end = end as usize;
            let tokens = &doc.field_tokens[start..end];
            if tokens.len() >= 2 {
                for window_start in 0..tokens.len() {
                    let window_end = (window_start + WINDOW_TOKENS).min(tokens.len());
                    let mut seen = [0u32; WINDOW_TOKENS];
                    let mut seen_len = 0usize;
                    for &token in &tokens[window_start..window_end] {
                        if stats.query_vocab.contains(&token) && !seen[..seen_len].contains(&token)
                        {
                            seen[seen_len] = token;
                            seen_len += 1;
                        }
                    }
                    best_span_hits = best_span_hits.max(seen_len);
                    if best_span_hits == stats.query_vocab.len() {
                        return PROXIMITY_MATCH_BOOST + (best_span_hits as i64 - 2) * 20;
                    }
                }
            }
            start = end;
        }

        if best_span_hits < 2 {
            0
        } else {
            PROXIMITY_MATCH_BOOST + (best_span_hits as i64 - 2) * 20
        }
    }
}

impl Default for Bm25Index {
    fn default() -> Self {
        Self::new()
    }
}

fn intern(
    term: &str,
    terms: &mut Vec<String>,
    term_index: &mut BTreeMap<String, u32>,
    postings: &mut Vec<Vec<u32>>,
) -> u32 {
    if let Some(id) = term_index.get(term) {
        return *id;
    }
    let id = terms.len() as u32;
    terms.push(term.to_owned());
    term_index.insert(term.to_owned(), id);
    postings.push(Vec::new());
    id
}

fn count_term(tokens: &[u32], term_id: u32) -> usize {
    tokens.iter().filter(|token| **token == term_id).count()
}

fn contains_phrase(document: &[u32], query: &[u32]) -> bool {
    if query.is_empty() || query.len() > document.len() {
        return false;
    }
    document.windows(query.len()).any(|window| window == query)
}

/// Per-node tokens split for scoring, proximity and neighbor context.
struct DocumentParts {
    /// Weighted BM25 tokens, one block per field occurrence.
    weighted: Vec<String>,
    /// Unweighted token lists per field, in proximity evaluation order.
    fields: Vec<Vec<String>>,
    /// Number of unweighted tokens in the neighbor-context prefix
    /// (id, name, description and aliases).
    neighbor_tokens: usize,
}

fn document_parts(node: &Node, notes: Option<&Vec<&Note>>) -> DocumentParts {
    let mut weighted = Vec::new();
    let mut fields: Vec<Vec<String>> = Vec::new();
    let mut neighbor_tokens = 0usize;

    let push = |value: &str,
                weight: usize,
                weighted: &mut Vec<String>,
                fields: &mut Vec<Vec<String>>|
     -> usize {
        if value.is_empty() {
            return 0;
        }
        let tokens = text_norm::tokenize(value);
        if tokens.is_empty() {
            return 0;
        }
        for _ in 0..weight {
            weighted.extend(tokens.iter().cloned());
        }
        let len = tokens.len();
        fields.push(tokens);
        len
    };

    neighbor_tokens += push(&node.id, BM25_ID_WEIGHT, &mut weighted, &mut fields);
    neighbor_tokens += push(&node.name, BM25_NAME_WEIGHT, &mut weighted, &mut fields);
    neighbor_tokens += push(
        &node.properties.description,
        BM25_DESCRIPTION_WEIGHT,
        &mut weighted,
        &mut fields,
    );
    for alias in &node.properties.alias {
        neighbor_tokens += push(alias, BM25_ALIAS_WEIGHT, &mut weighted, &mut fields);
    }
    for fact in &node.properties.key_facts {
        push(fact, BM25_FACT_WEIGHT, &mut weighted, &mut fields);
    }
    if let Some(notes) = notes {
        for note in notes {
            push(
                &note.body,
                BM25_NOTE_BODY_WEIGHT,
                &mut weighted,
                &mut fields,
            );
            for tag in &note.tags {
                push(tag, BM25_NOTE_TAG_WEIGHT, &mut weighted, &mut fields);
            }
        }
    }

    DocumentParts {
        weighted,
        fields,
        neighbor_tokens,
    }
}

/// Fingerprint of the indexed fields only: ids, types, names, descriptions,
/// aliases, facts and notes. Edges, importance and validity dates do not feed
/// a BM25 document, so changing them must not rebuild the index. Every value is
/// length-prefixed so field boundaries cannot collide.
fn indexed_content_fingerprint(graph: &GraphFile) -> String {
    let mut canonical = Vec::new();
    for node in &graph.nodes {
        text_norm::push_len_prefixed(&mut canonical, node.id.as_bytes());
        text_norm::push_len_prefixed(&mut canonical, node.r#type.as_bytes());
        text_norm::push_len_prefixed(&mut canonical, node.name.as_bytes());
        text_norm::push_len_prefixed(&mut canonical, node.properties.description.as_bytes());
        for alias in &node.properties.alias {
            text_norm::push_len_prefixed(&mut canonical, alias.as_bytes());
        }
        text_norm::push_u32(&mut canonical, node.properties.alias.len() as u32);
        for fact in &node.properties.key_facts {
            text_norm::push_len_prefixed(&mut canonical, fact.as_bytes());
        }
        text_norm::push_u32(&mut canonical, node.properties.key_facts.len() as u32);
    }
    let mut notes: Vec<&Note> = graph.notes.iter().collect();
    notes.sort_by(|left, right| left.id.cmp(&right.id));
    text_norm::push_u32(&mut canonical, notes.len() as u32);
    for note in notes {
        text_norm::push_len_prefixed(&mut canonical, note.id.as_bytes());
        text_norm::push_len_prefixed(&mut canonical, note.node_id.as_bytes());
        text_norm::push_len_prefixed(&mut canonical, note.body.as_bytes());
        for tag in &note.tags {
            text_norm::push_len_prefixed(&mut canonical, tag.as_bytes());
        }
        text_norm::push_u32(&mut canonical, note.tags.len() as u32);
    }
    crate::fingerprint::content_fingerprint(&canonical)
}

fn notes_by_node(graph: &GraphFile) -> HashMap<&str, Vec<&Note>> {
    let mut notes: HashMap<&str, Vec<&Note>> = HashMap::new();
    for note in &graph.notes {
        notes.entry(note.node_id.as_str()).or_default().push(note);
    }
    notes
}

fn open_index_db(db_path: &Path) -> Result<Database> {
    if db_path.exists() {
        Database::open(db_path)
            .with_context(|| format!("failed to open index db: {}", db_path.display()))
    } else {
        Database::create(db_path)
            .with_context(|| format!("failed to create index db: {}", db_path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::NodeProperties;

    fn node(id: &str, name: &str, description: &str) -> Node {
        Node {
            id: id.to_owned(),
            r#type: "Concept".to_owned(),
            name: name.to_owned(),
            properties: NodeProperties {
                description: description.to_owned(),
                ..NodeProperties::default()
            },
            source_files: vec!["docs/test.md".to_owned()],
        }
    }

    fn graph() -> GraphFile {
        let mut graph = GraphFile::new("index-test");
        graph
            .nodes
            .push(node("concept:alpha", "Alpha cache", "alpha cache storage"));
        graph
            .nodes
            .push(node("concept:beta", "Beta", "beta storage index"));
        graph
            .nodes
            .push(node("concept:gamma", "Gamma", "gamma unrelated content"));
        graph.refresh_counts();
        graph
    }

    fn query(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn candidates_are_ordered_by_document_index() {
        let index = Bm25Index::build(&graph());
        let stats = index
            .prepare_query(&query(&["storage"]), true, false)
            .unwrap();

        let ids: Vec<&str> = index
            .candidates(&stats)
            .into_iter()
            .map(|doc_idx| index.docs[doc_idx].id.as_str())
            .collect();

        assert_eq!(ids, vec!["concept:alpha", "concept:beta"]);
    }

    #[test]
    fn equal_scores_break_ties_by_node_id() {
        let mut graph = GraphFile::new("tie");
        graph.nodes.push(node("concept:zeta", "Same", "same words"));
        graph
            .nodes
            .push(node("concept:alpha", "Same", "same words"));
        graph.refresh_counts();
        let index = Bm25Index::build(&graph);
        let results = index.search(&query(&["same"]), &graph);
        let ids: Vec<&str> = results.iter().map(|(id, _)| id.as_str()).collect();

        assert_eq!(ids, vec!["concept:alpha", "concept:zeta"]);
        assert_eq!(results[0].1, results[1].1);
    }

    #[test]
    fn rebuilding_twice_produces_identical_scores() {
        let graph = graph();
        let first = Bm25Index::build(&graph);
        let second = Bm25Index::build(&graph);
        let terms = query(&["storage", "alpha"]);

        let first_stats = first.prepare_query(&terms, true, false).unwrap();
        let second_stats = second.prepare_query(&terms, true, false).unwrap();

        for node_id in ["concept:alpha", "concept:beta", "concept:gamma"] {
            assert_eq!(
                first.self_score(node_id, &first_stats),
                second.self_score(node_id, &second_stats)
            );
            assert_eq!(
                first.lexical_boost(node_id, &first_stats),
                second.lexical_boost(node_id, &second_stats)
            );
            assert_eq!(
                first.proximity_boost(node_id, &first_stats),
                second.proximity_boost(node_id, &second_stats)
            );
        }
    }

    #[test]
    fn metadata_and_feature_documents_respect_visibility_flags() {
        let mut graph = graph();
        graph.nodes.push(Node {
            id: "feature:extra".to_owned(),
            r#type: "Feature".to_owned(),
            name: "Extra".to_owned(),
            properties: NodeProperties::default(),
            source_files: vec!["docs/test.md".to_owned()],
        });
        graph.refresh_counts();
        let index = Bm25Index::build(&graph);

        let without_features = index.prepare_query(&query(&["extra"]), false, false);
        let with_features = index.prepare_query(&query(&["extra"]), true, false);

        let without_features = without_features.expect("stats without features");
        let with_features = with_features.expect("stats with features");
        let candidate_ids = |stats: &CorpusStats| -> Vec<String> {
            index
                .candidates(stats)
                .into_iter()
                .map(|doc_idx| index.docs[doc_idx].id.clone())
                .collect()
        };

        assert!(!candidate_ids(&without_features).contains(&"feature:extra".to_owned()));
        assert!(candidate_ids(&with_features).contains(&"feature:extra".to_owned()));
    }

    #[test]
    fn indexed_fingerprint_ignores_non_indexed_fields() {
        let mut graph = graph();
        let fingerprint = Bm25Index::indexed_content_fingerprint(&graph);

        graph.nodes[0].properties.importance = 0.9;
        graph.nodes[0].properties.domain_area = "other".to_owned();
        assert_eq!(Bm25Index::indexed_content_fingerprint(&graph), fingerprint);

        graph.nodes[0].properties.description.push_str(" changed");
        assert_ne!(Bm25Index::indexed_content_fingerprint(&graph), fingerprint);
    }

    #[test]
    fn indexed_fingerprint_covers_notes_and_aliases() {
        let mut with_alias = graph();
        let fingerprint = Bm25Index::indexed_content_fingerprint(&with_alias);

        with_alias.nodes[0]
            .properties
            .alias
            .push("extra alias".to_owned());
        assert_ne!(
            Bm25Index::indexed_content_fingerprint(&with_alias),
            fingerprint
        );

        let mut with_note = graph();
        with_note.notes.push(crate::graph::Note {
            id: "note:new".to_owned(),
            node_id: "concept:alpha".to_owned(),
            body: "new note body".to_owned(),
            tags: vec!["tag".to_owned()],
            author: "test".to_owned(),
            created_at: "2026-01-01T00:00:00Z".to_owned(),
            provenance: "U".to_owned(),
            source_files: vec!["docs/test.md".to_owned()],
        });
        assert_ne!(
            Bm25Index::indexed_content_fingerprint(&with_note),
            fingerprint
        );
    }

    #[test]
    fn save_and_load_roundtrip_preserves_scores() {
        let graph = graph();
        let index = Bm25Index::build(&graph);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("index.db");

        index.save(&path).expect("save");
        let loaded = Bm25Index::load(&path).expect("load");

        let terms = query(&["storage", "alpha"]);
        let stats = index.prepare_query(&terms, true, false).unwrap();
        let loaded_stats = loaded.prepare_query(&terms, true, false).unwrap();
        assert_eq!(loaded.avg_doc_len, index.avg_doc_len);
        assert_eq!(loaded.doc_count, index.doc_count);
        assert_eq!(loaded.format_version, INDEX_FORMAT_VERSION);
        assert_eq!(loaded.indexed_fingerprint, index.indexed_fingerprint);
        for node_id in ["concept:alpha", "concept:beta"] {
            assert_eq!(
                index.self_score(node_id, &stats),
                loaded.self_score(node_id, &loaded_stats)
            );
        }
    }

    #[test]
    fn legacy_index_without_body_is_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("legacy.db");
        let db = open_index_db(&path).expect("open");
        let write = db.begin_write().expect("write");
        {
            let mut table = write.open_table(LEGACY_TERMS_TABLE).expect("table");
            table
                .insert("cache", b"[\"concept:alpha\"]".as_slice())
                .unwrap();
        }
        write.commit().expect("commit");
        drop(db);

        let error = Bm25Index::load(&path).expect_err("legacy index rejected");

        assert!(
            error.to_string().contains("index body missing")
                || error.to_string().contains("index metadata table missing")
        );
    }

    #[test]
    fn metadata_only_refresh_keeps_the_index_loadable() {
        let graph = graph();
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("index.db");
        let mut index = Bm25Index::build(&graph);
        index.source_fingerprint = "source-a".to_owned();
        index.save(&path).expect("save");

        Bm25Index::update_source_fingerprint(&path, "source-b").expect("refresh");
        let indexed = Bm25Index::indexed_content_fingerprint(&graph);
        let build = Bm25Index::build_fingerprint();
        assert!(
            Bm25Index::load_verified(&path, "source-b", &indexed, &build)
                .expect("load")
                .is_some()
        );
        assert!(
            Bm25Index::load_verified(&path, "source-a", &indexed, &build)
                .expect("load")
                .is_none(),
            "the old source snapshot must no longer match"
        );
    }

    #[test]
    fn mismatching_build_identity_is_a_cache_miss() {
        let graph = graph();
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("index.db");
        let mut index = Bm25Index::build(&graph);
        index.source_fingerprint = "source".to_owned();
        index.save(&path).expect("save");
        let indexed = Bm25Index::indexed_content_fingerprint(&graph);

        assert!(
            Bm25Index::load_verified(&path, "source", &indexed, "different-build")
                .expect("load")
                .is_none()
        );
    }

    #[test]
    fn old_format_identity_is_a_cache_miss_not_primary_corruption() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("old.db");
        let db = open_index_db(&path).expect("open");
        let write = db.begin_write().expect("write");
        {
            let mut table = write.open_table(REDB_META_TABLE).expect("table");
            table.insert(FORMAT_VERSION_KEY, b"3".as_slice()).unwrap();
            table
                .insert(SOURCE_FINGERPRINT_KEY, b"source".as_slice())
                .unwrap();
            table
                .insert(INDEXED_FINGERPRINT_KEY, b"indexed".as_slice())
                .unwrap();
            table
                .insert(BUILD_FINGERPRINT_KEY, b"build".as_slice())
                .unwrap();
            table
                .insert(NORMALIZATION_FINGERPRINT_KEY, b"norm".as_slice())
                .unwrap();
        }
        write.commit().expect("commit");
        drop(db);

        assert!(
            Bm25Index::load_verified(&path, "source", "indexed", "build")
                .expect("old format is a miss")
                .is_none()
        );
    }

    #[test]
    fn supplied_index_is_rejected_when_its_graph_content_differs() {
        let original = graph();
        let mut changed = graph();
        changed.nodes[0].properties.description = "completely different text".to_owned();
        let index = Bm25Index::build(&original);

        assert!(index.matches_graph(&original));
        assert!(
            !index.matches_graph(&changed),
            "same node count and ids must not be enough"
        );
    }
}
