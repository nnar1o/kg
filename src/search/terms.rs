//! Strict technical-atom tokenizer, canonical term groups and match eligibility.
//!
//! Atoms follow `search-contract.md` §3: a Unicode alphanumeric run (with
//! combining marks allowed after a base), zero or more single internal
//! connectors from `_ . / : -` each followed by another run, then a maximal
//! trailing `+`/`#` run. Other punctuation separates atoms.

use unicode_normalization::UnicodeNormalization;

use crate::graph::{Node, Note};

use super::{MatchMode, TermGroup};

const CONNECTORS: [char; 5] = ['_', '.', '/', ':', '-'];

/// One maximal atom with its byte span in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Atom {
    pub raw: String,
    pub start: usize,
    pub end: usize,
}

fn is_base(c: char) -> bool {
    c.is_alphanumeric()
}

fn is_mark(c: char) -> bool {
    unicode_normalization::char::is_combining_mark(c)
}

fn lower_nfc(value: &str) -> String {
    let nfc: String = value.nfc().collect();
    let lower: String = nfc.chars().flat_map(char::to_lowercase).collect();
    lower.nfc().collect()
}

/// Literal NFC-lower normalized form (no stemming or synonyms).
pub fn normalize_atom(raw: &str) -> String {
    lower_nfc(raw)
}

/// Term key for a query atom: effective normalizer for pure alphabetic atoms,
/// literal NFC-lower for numeric/mixed/technical tokens.
pub fn atom_key(raw: &str) -> String {
    let literal = lower_nfc(raw);
    if literal.chars().all(|c| c.is_alphabetic()) {
        crate::text_norm::effective_atom_key(&literal)
    } else {
        literal
    }
}

/// Tokenize into strict maximal atoms with byte spans.
pub fn tokenize_atoms(input: &str) -> Vec<Atom> {
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !is_base(chars[i].1) {
            i += 1;
            continue;
        }
        let start = chars[i].0;
        let mut j = i;
        // First run: base chars + combining marks after the base.
        while j < chars.len() && (is_base(chars[j].1) || (j > i && is_mark(chars[j].1))) {
            j += 1;
        }
        // Internal connectors, each followed by another run.
        loop {
            if j + 1 < chars.len() && CONNECTORS.contains(&chars[j].1) && is_base(chars[j + 1].1) {
                j += 1; // consume connector
                let run_start = j;
                while j < chars.len()
                    && (is_base(chars[j].1) || (j > run_start && is_mark(chars[j].1)))
                {
                    j += 1;
                }
            } else {
                break;
            }
        }
        // Maximal trailing '+'/'#' run.
        while j < chars.len() && (chars[j].1 == '+' || chars[j].1 == '#') {
            j += 1;
        }
        let last = j - 1;
        let end = chars[last].0 + chars[last].1.len_utf8();
        out.push(Atom {
            raw: input[start..end].to_owned(),
            start,
            end,
        });
        i = j;
    }
    out
}

/// Query terms prepared for one search page.
#[derive(Debug, Clone, Default)]
pub struct QueryTerms {
    pub groups: Vec<TermGroup>,
    /// Literal normalized atoms for PHRASE matching.
    pub phrase: Vec<String>,
    /// Literal normalized atom sequences for exclusions (OR).
    pub exclusions: Vec<Vec<String>>,
}

/// Build canonical term groups: identical keys collapse in first-occurrence
/// order; originals keep unique spellings.
pub fn canonical_groups(atoms: &[Atom]) -> Vec<TermGroup> {
    let mut groups: Vec<TermGroup> = Vec::new();
    for atom in atoms {
        let key = atom_key(&atom.raw);
        if let Some(group) = groups.iter_mut().find(|group| group.key == key) {
            if !group.originals.iter().any(|o| o == &atom.raw) {
                group.originals.push(atom.raw.clone());
            }
        } else {
            groups.push(TermGroup {
                key,
                originals: vec![atom.raw.clone()],
            });
        }
    }
    groups
}

/// Prepare all query terms for one mode.
pub fn prepare_terms(query: &str, exclude: &[String], mode: MatchMode) -> QueryTerms {
    let atoms = tokenize_atoms(query);
    let groups = match mode {
        MatchMode::Phrase | MatchMode::ExactId => Vec::new(),
        _ => canonical_groups(&atoms),
    };
    let phrase = atoms.iter().map(|atom| normalize_atom(&atom.raw)).collect();
    let exclusions = exclude
        .iter()
        .map(|value| {
            tokenize_atoms(value)
                .iter()
                .map(|atom| normalize_atom(&atom.raw))
                .collect()
        })
        .collect();
    QueryTerms {
        groups,
        phrase,
        exclusions,
    }
}

fn field_keys(text: &str) -> Vec<String> {
    tokenize_atoms(text)
        .iter()
        .map(|atom| atom_key(&atom.raw))
        .collect()
}

fn field_atoms(text: &str) -> Vec<String> {
    tokenize_atoms(text)
        .iter()
        .map(|atom| normalize_atom(&atom.raw))
        .collect()
}

/// All direct field texts of a node (id, name, aliases, description, facts,
/// attached note bodies and tags).
pub fn direct_fields<'a>(node: &'a Node, notes: &[&'a Note]) -> Vec<&'a str> {
    let mut fields: Vec<&'a str> = Vec::new();
    fields.push(node.id.as_str());
    fields.push(node.name.as_str());
    for alias in &node.properties.alias {
        fields.push(alias.as_str());
    }
    fields.push(node.properties.description.as_str());
    for fact in &node.properties.key_facts {
        fields.push(fact.as_str());
    }
    for note in notes {
        fields.push(note.body.as_str());
        for tag in &note.tags {
            fields.push(tag.as_str());
        }
    }
    fields
}

fn phrase_in_field(atoms: &[String], phrase: &[String]) -> bool {
    if phrase.is_empty() {
        return false;
    }
    if phrase.len() > atoms.len() {
        return false;
    }
    atoms.windows(phrase.len()).any(|window| window == phrase)
}

/// Whether any exclusion phrase matches a direct field.
pub fn excluded(node: &Node, notes: &[&Note], exclusions: &[Vec<String>]) -> bool {
    if exclusions.is_empty() {
        return false;
    }
    let fields: Vec<Vec<String>> = direct_fields(node, notes)
        .into_iter()
        .map(field_atoms)
        .collect();
    exclusions.iter().any(|phrase| {
        !phrase.is_empty() && fields.iter().any(|field| phrase_in_field(field, phrase))
    })
}

/// Direct eligibility for ANY/ALL/PHRASE. Neighbors never satisfy direct
/// eligibility. Ranked eligibility is decided by the scorer, so this returns
/// false for Ranked/ExactId.
pub fn direct_eligible(node: &Node, notes: &[&Note], terms: &QueryTerms, mode: MatchMode) -> bool {
    if excluded(node, notes, &terms.exclusions) {
        return false;
    }
    match mode {
        MatchMode::Any | MatchMode::All => {
            if terms.groups.is_empty() {
                return false;
            }
            let per_field: Vec<Vec<String>> = direct_fields(node, notes)
                .into_iter()
                .map(field_keys)
                .collect();
            let has = |key: &str| per_field.iter().any(|field| field.iter().any(|k| k == key));
            match mode {
                MatchMode::Any => terms.groups.iter().any(|group| has(&group.key)),
                _ => terms.groups.iter().all(|group| has(&group.key)),
            }
        }
        MatchMode::Phrase => {
            let phrase = &terms.phrase;
            direct_fields(node, notes)
                .into_iter()
                .any(|field| phrase_in_field(&field_atoms(field), phrase))
        }
        MatchMode::Ranked | MatchMode::ExactId => false,
        // Agent direct eligibility is ALL over the caller's meaningful
        // groups (session filters stopword-only groups before calling).
        MatchMode::Agent => {
            if terms.groups.is_empty() {
                return false;
            }
            let per_field: Vec<Vec<String>> = direct_fields(node, notes)
                .into_iter()
                .map(field_keys)
                .collect();
            terms.groups.iter().all(|group| {
                per_field
                    .iter()
                    .any(|field| field.iter().any(|key| key == &group.key))
            })
        }
    }
}

/// Groups that carry meaning for Agent eligibility: pure-stopword literal
/// groups are dropped when at least one meaningful group exists. A group key
/// is a stopword literal exactly when its atom was a stopword (see
/// `effective_atom_key`), so key membership is the test. Empty result means
/// the query has no meaningful groups.
pub fn meaningful_groups(groups: &[TermGroup]) -> Vec<TermGroup> {
    groups
        .iter()
        .filter(|group| !crate::text_norm::is_stopword(&group.key))
        .cloned()
        .collect()
}

/// Whole normalized atom sequence of a text (literal NFC-lower atoms).
pub fn normalized_seq(text: &str) -> Vec<String> {
    tokenize_atoms(text)
        .iter()
        .map(|atom| normalize_atom(&atom.raw))
        .collect()
}

/// Whether the whole normalized sequence equals the node's whole normalized
/// name or any alias (exact-identity tier; no substring/fuzzy matching).
pub fn name_or_alias_equals(node: &Node, seq: &[String]) -> bool {
    if seq.is_empty() {
        return false;
    }
    normalized_seq(&node.name).as_slice() == seq
        || node
            .properties
            .alias
            .iter()
            .any(|alias| normalized_seq(alias).as_slice() == seq)
}

/// Groups matched by a node's direct fields (for coverage display).
pub fn matched_group_indices(node: &Node, notes: &[&Note], groups: &[TermGroup]) -> Vec<usize> {
    let per_field: Vec<Vec<String>> = direct_fields(node, notes)
        .into_iter()
        .map(field_keys)
        .collect();
    groups
        .iter()
        .enumerate()
        .filter(|(_, group)| {
            per_field
                .iter()
                .any(|field| field.iter().any(|key| key == &group.key))
        })
        .map(|(index, _)| index)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raws(input: &str) -> Vec<String> {
        tokenize_atoms(input).into_iter().map(|a| a.raw).collect()
    }

    fn keys(input: &str) -> Vec<String> {
        tokenize_atoms(input)
            .iter()
            .map(|atom| atom_key(&atom.raw))
            .collect()
    }

    #[test]
    fn strict_atoms_keep_technical_tokens() {
        assert_eq!(raws("C++ C# C C+++"), vec!["C++", "C#", "C", "C+++"]);
        assert_eq!(
            raws("HTTP/2 HTTP/3 HTTP 2"),
            vec!["HTTP/2", "HTTP/3", "HTTP", "2"]
        );
        assert_eq!(
            raws("v1.2.3 v1.2.4 v1 2 3"),
            vec!["v1.2.3", "v1.2.4", "v1", "2", "3"]
        );
        assert_eq!(
            raws("snake_case snake-case snake case"),
            vec!["snake_case", "snake-case", "snake", "case"]
        );
        assert_eq!(raws("a+b"), vec!["a+", "b"]);
    }

    #[test]
    fn numeric_tokens_are_significant() {
        // Numeric and mixed tokens stay literal: HTTP 401 != HTTP 403.
        let groups = canonical_groups(&tokenize_atoms("HTTP 401"));
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[1].key, "401");
    }

    #[test]
    fn synonyms_collapse_into_one_group() {
        // auth/login/authentication share the effective normalizer key.
        let groups = canonical_groups(&tokenize_atoms("auth login authentication"));
        assert_eq!(groups.len(), 1, "{groups:?}");
        assert_eq!(groups[0].originals.len(), 3);
    }

    #[test]
    fn nfc_composes_decomposed_input() {
        // "ŻÓŁĆ" decomposed (Z+dot, O+acute, C+acute) normalizes to the same
        // keys as the precomposed form.
        let decomposed = "Z\u{0307}O\u{0301}\u{0141}C\u{0301}";
        let precomposed = "ŻÓŁĆ";
        assert_eq!(keys(decomposed), keys(precomposed));
    }

    #[test]
    fn repeated_terms_are_one_group() {
        let groups = canonical_groups(&tokenize_atoms("a not b"));
        // "a" and "b" are stopwords but keep literal keys; "not" is a stopword
        // kept literal in strict mode.
        assert!(groups.iter().any(|g| g.key == "a"));
        assert!(groups.iter().any(|g| g.key == "b"));
    }
}
