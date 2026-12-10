use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

const NORMALIZATION_REVISION: u32 = 1;

const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "in", "is", "it", "of", "on",
    "or", "that", "the", "to", "with", "this", "these", "those", "was", "were", "i", "you", "he",
    "she", "we", "they", "them", "our", "your", "their", "not", "no", "w", "z", "za", "oraz",
    "lub", "czy", "ale", "to", "ten", "ta", "te", "jest", "sa", "byc", "na", "do", "od", "po",
    "przez", "dla", "bez", "pod", "nad", "u", "sie", "nie", "tak", "jak", "ktory", "ktora",
    "ktore", "ktorych", "ktorym",
];

const STEM_RULES: &[&str] = &[
    "ing", "edly", "ed", "ly", "es", "s", "owie", "ami", "ach", "ego", "owa", "owe", "owy", "eni",
    "anie", "enia", "eniu", "aniu",
];

/// Effective normalization configuration captured once per process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NormalizationConfig {
    revision: u32,
    synonyms: BTreeMap<String, String>,
    expansions: BTreeMap<String, Vec<String>>,
    stopwords: Vec<String>,
    stem_rules: Vec<String>,
}

impl NormalizationConfig {
    fn default_config() -> Self {
        let mut synonyms: BTreeMap<String, String> = BTreeMap::from([
            ("auth".to_owned(), "authentication".to_owned()),
            ("authenticate".to_owned(), "authentication".to_owned()),
            ("login".to_owned(), "authentication".to_owned()),
            ("refrigerator".to_owned(), "refrigeration".to_owned()),
            ("fridge".to_owned(), "refrigeration".to_owned()),
            ("lodowka".to_owned(), "refrigeration".to_owned()),
            ("chlodziarka".to_owned(), "refrigeration".to_owned()),
            ("db".to_owned(), "data_store".to_owned()),
            ("database".to_owned(), "data_store".to_owned()),
            ("datastore".to_owned(), "data_store".to_owned()),
            ("svc".to_owned(), "service".to_owned()),
            ("ids".to_owned(), "id".to_owned()),
        ]);
        if let Ok(raw) = std::env::var("KG_SCORE_SYNONYMS") {
            for part in raw.split(',') {
                if let Some((from, to)) = part.split_once('=') {
                    let from = sanitize_synonym_atom(from);
                    let to = sanitize_synonym_atom(to);
                    if !from.is_empty() && !to.is_empty() {
                        map_insert_last_wins(&mut synonyms, from, to);
                    }
                }
            }
        }
        let expansions = BTreeMap::from([
            (
                "authentication".to_owned(),
                vec![
                    "auth".to_owned(),
                    "login".to_owned(),
                    "authenticate".to_owned(),
                ],
            ),
            (
                "refrigeration".to_owned(),
                vec![
                    "refrigerator".to_owned(),
                    "fridge".to_owned(),
                    "lodowka".to_owned(),
                    "chlodziarka".to_owned(),
                ],
            ),
            (
                "data_store".to_owned(),
                vec![
                    "db".to_owned(),
                    "database".to_owned(),
                    "datastore".to_owned(),
                ],
            ),
            ("service".to_owned(), vec!["svc".to_owned()]),
        ]);
        Self {
            revision: NORMALIZATION_REVISION,
            synonyms,
            expansions,
            stopwords: STOPWORDS.iter().map(|value| (*value).to_owned()).collect(),
            stem_rules: STEM_RULES.iter().map(|value| (*value).to_owned()).collect(),
        }
    }
}

fn map_insert_last_wins(map: &mut BTreeMap<String, String>, from: String, to: String) {
    map.insert(from, to);
}

pub(crate) fn normalization_config() -> &'static NormalizationConfig {
    static CONFIG: OnceLock<NormalizationConfig> = OnceLock::new();
    CONFIG.get_or_init(NormalizationConfig::default_config)
}

/// Stable identity of the effective normalizer. Length-prefixed canonical
/// serialization keeps values unambiguous, and every map is sorted so
/// equivalent settings in a different order produce the same fingerprint.
pub(crate) fn normalization_fingerprint() -> String {
    normalization_fingerprint_of(normalization_config())
}

pub(crate) fn normalization_fingerprint_of(config: &NormalizationConfig) -> String {
    let mut canonical = Vec::new();
    push_u32(&mut canonical, config.revision);
    push_len_prefixed(&mut canonical, b"synonyms");
    for (from, to) in &config.synonyms {
        push_len_prefixed(&mut canonical, from.as_bytes());
        push_len_prefixed(&mut canonical, to.as_bytes());
    }
    push_len_prefixed(&mut canonical, b"expansions");
    for (from, values) in &config.expansions {
        push_len_prefixed(&mut canonical, from.as_bytes());
        push_u32(&mut canonical, values.len() as u32);
        for value in values {
            push_len_prefixed(&mut canonical, value.as_bytes());
        }
    }
    push_len_prefixed(&mut canonical, b"stopwords");
    push_u32(&mut canonical, config.stopwords.len() as u32);
    for value in &config.stopwords {
        push_len_prefixed(&mut canonical, value.as_bytes());
    }
    push_len_prefixed(&mut canonical, b"stems");
    push_u32(&mut canonical, config.stem_rules.len() as u32);
    for value in &config.stem_rules {
        push_len_prefixed(&mut canonical, value.as_bytes());
    }
    crate::fingerprint::content_fingerprint(&canonical)
}

pub(crate) fn push_len_prefixed(out: &mut Vec<u8>, bytes: &[u8]) {
    push_u32(out, bytes.len() as u32);
    out.extend_from_slice(bytes);
}

pub(crate) fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenSpan {
    pub raw: String,
    pub normalized: String,
    pub start: usize,
    pub end: usize,
}

pub fn normalize_text(raw: &str) -> String {
    let mut out = Vec::new();
    let mut current = String::new();
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                current.push(lower);
            }
        } else if !current.is_empty() {
            if let Some(token) = normalize_token(&current) {
                out.push(token);
            }
            current.clear();
        }
    }
    if !current.is_empty()
        && let Some(token) = normalize_token(&current)
    {
        out.push(token);
    }
    out.join(" ")
}

pub fn tokenize(text: &str) -> Vec<String> {
    normalize_text(text)
        .split_whitespace()
        .map(ToOwned::to_owned)
        .collect()
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn tokenize_spans(raw: &str) -> Vec<TokenSpan> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut start: Option<usize> = None;

    let flush =
        |end: usize, current: &mut String, start: &mut Option<usize>, out: &mut Vec<TokenSpan>| {
            if current.is_empty() {
                return;
            }
            if let Some(normalized) = normalize_token(current)
                && let Some(start) = start.take()
            {
                out.push(TokenSpan {
                    raw: raw[start..end].to_owned(),
                    normalized,
                    start,
                    end,
                });
            }
            current.clear();
            *start = None;
        };

    for (idx, ch) in raw.char_indices() {
        if ch.is_alphanumeric() {
            if start.is_none() {
                start = Some(idx);
            }
            for lower in ch.to_lowercase() {
                current.push(lower);
            }
        } else {
            flush(idx, &mut current, &mut start, &mut out);
        }
    }
    flush(raw.len(), &mut current, &mut start, &mut out);

    out
}

pub fn is_colloquial_filler(token: &str) -> bool {
    const FILLERS: &[&str] = &[
        "uh",
        "um",
        "erm",
        "hmm",
        "eee",
        "yyy",
        "eh",
        "wiesz",
        "jakby",
        "generalnie",
        "właściwie",
        "wlasciwie",
        "czyli",
        "doslownie",
        "literally",
        "actually",
        "basically",
        "well",
    ];
    FILLERS.contains(&token)
}

pub fn expand_query_terms(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for term in tokenize(query) {
        if seen.insert(term.clone()) {
            out.push(term.clone());
        }
        if let Some(expansions) = query_expansion_map().get(term.as_str()) {
            for extra in expansions {
                if seen.insert(extra.clone()) {
                    out.push(extra.clone());
                }
            }
        }
    }
    out
}

/// Effective normalizer key for a strict query/document atom: same
/// stem-then-synonym step as ranked text, but a stopword keeps its literal key
/// instead of being dropped. Used by the shared search ANY/ALL term groups.
pub fn effective_atom_key(literal: &str) -> String {
    if literal.is_empty() {
        return String::new();
    }
    if is_stopword(literal) {
        return literal.to_owned();
    }
    let stemmed = stem_token(literal);
    if stemmed.is_empty() || is_stopword(&stemmed) {
        return literal.to_owned();
    }
    resolve_synonym(&stemmed)
}

fn normalize_token(token: &str) -> Option<String> {
    if token.is_empty() {
        return None;
    }
    if token.chars().all(|ch| ch.is_numeric()) {
        return None;
    }
    if is_stopword(token) {
        return None;
    }
    let stemmed = stem_token(token);
    if stemmed.is_empty() || is_stopword(&stemmed) {
        return None;
    }
    Some(resolve_synonym(&stemmed))
}

fn resolve_synonym(token: &str) -> String {
    normalization_config()
        .synonyms
        .get(token)
        .cloned()
        .unwrap_or_else(|| token.to_owned())
}

fn query_expansion_map() -> &'static BTreeMap<String, Vec<String>> {
    &normalization_config().expansions
}

fn sanitize_synonym_atom(raw: &str) -> String {
    raw.chars()
        .flat_map(char::to_lowercase)
        .filter(|ch| ch.is_alphanumeric() || *ch == '_')
        .collect()
}

pub(crate) fn is_stopword(token: &str) -> bool {
    normalization_config()
        .stopwords
        .iter()
        .any(|value| value == token)
}

fn stem_token(token: &str) -> String {
    let mut out = token.to_owned();
    for suffix in &normalization_config().stem_rules {
        if out.len() > suffix.len() + 2 && out.ends_with(suffix.as_str()) {
            out.truncate(out.len() - suffix.len());
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenize_spans_preserves_offsets_and_filters_stopwords_only() {
        let spans = tokenize_spans("Uh, Refrigerator wiesz login");
        assert_eq!(
            spans
                .iter()
                .map(|span| (
                    span.raw.as_str(),
                    span.normalized.as_str(),
                    span.start,
                    span.end
                ))
                .collect::<Vec<_>>(),
            vec![
                ("Uh", "uh", 0, 2),
                ("Refrigerator", "refrigeration", 4, 16),
                ("wiesz", "wiesz", 17, 22),
                ("login", "authentication", 23, 28)
            ]
        );
    }

    #[test]
    fn colloquial_filler_detection_catches_common_markers() {
        assert!(is_colloquial_filler("uh"));
        assert!(is_colloquial_filler("wiesz"));
        assert!(is_colloquial_filler("generalnie"));
        assert!(!is_colloquial_filler("refrigeration"));
    }

    #[test]
    fn normalize_text_maps_plural_ids_to_singular() {
        assert_eq!(normalize_text("Stable IDs"), "stable id");
    }

    fn config_with(synonyms: &[(&str, &str)], revision: u32) -> NormalizationConfig {
        let mut config = NormalizationConfig::default_config();
        config.revision = revision;
        config.synonyms = synonyms
            .iter()
            .map(|(from, to)| ((*from).to_owned(), (*to).to_owned()))
            .collect();
        config
    }

    #[test]
    fn equivalent_synonym_maps_in_any_order_have_one_identity() {
        let forward = config_with(
            &[("auth", "authentication"), ("fridge", "refrigeration")],
            1,
        );
        let reversed = config_with(
            &[("fridge", "refrigeration"), ("auth", "authentication")],
            1,
        );
        assert_eq!(
            normalization_fingerprint_of(&forward),
            normalization_fingerprint_of(&reversed)
        );
    }

    #[test]
    fn changed_synonym_settings_and_revision_change_identity() {
        let base = config_with(&[("auth", "authentication")], 1);
        let changed = config_with(&[("auth", "login")], 1);
        let bumped = config_with(&[("auth", "authentication")], 2);
        assert_ne!(
            normalization_fingerprint_of(&base),
            normalization_fingerprint_of(&changed)
        );
        assert_ne!(
            normalization_fingerprint_of(&base),
            normalization_fingerprint_of(&bumped)
        );
    }

    #[test]
    fn length_prefixing_prevents_field_boundary_collisions() {
        let mut left = Vec::new();
        push_len_prefixed(&mut left, b"ab");
        push_len_prefixed(&mut left, b"c");
        let mut right = Vec::new();
        push_len_prefixed(&mut right, b"a");
        push_len_prefixed(&mut right, b"bc");
        assert_ne!(
            crate::fingerprint::content_fingerprint(&left),
            crate::fingerprint::content_fingerprint(&right)
        );
    }
}
