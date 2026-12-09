//! Metadata, validity filters and typed sort/page helpers.
//!
//! Filters run AFTER normalization so they never change retained scores. The
//! sort comparators are deterministic: requested key descending, then score
//! descending, then canonical id ascending.

use std::cmp::Ordering;

use unicode_normalization::UnicodeNormalization;

use crate::graph::Node;

use super::{SearchFilters, SortKey};

fn nfc_lower(value: &str) -> String {
    let nfc: String = value.nfc().collect();
    let lower: String = nfc.chars().flat_map(char::to_lowercase).collect();
    lower.nfc().collect()
}

fn type_matches(requested: &str, node_type: &str) -> bool {
    if requested == node_type {
        return true;
    }
    match requested {
        "D" => node_type == "DataStore",
        "F" => node_type == "Feature",
        _ => crate::validate::VALID_TYPES
            .iter()
            .copied()
            .find(|known| *known == requested)
            .map(|known| known == node_type)
            .unwrap_or(false),
    }
}

/// Validity predicate: inclusive `[valid_from, valid_to]`, empty means open.
/// Returns `false` for an unparseable node date (bounded warning is collected
/// by the caller).
pub fn valid_node_at(node: &Node, valid_at: &str) -> bool {
    let Some(at) = crate::time_util::normalize_validity_timestamp(valid_at) else {
        return false;
    };
    let from = node.properties.valid_from.trim();
    let from_ok = if from.is_empty() {
        true
    } else {
        match crate::time_util::normalize_validity_timestamp(from) {
            Some(value) => value.as_str() <= at.as_str(),
            None => return false,
        }
    };
    let to = node.properties.valid_to.trim();
    let to_ok = if to.is_empty() {
        true
    } else {
        match crate::time_util::normalize_validity_timestamp(to) {
            Some(value) => at.as_str() <= value.as_str(),
            None => return false,
        }
    };
    from_ok && to_ok
}

/// Whether a node passes the metadata/validity filters.
pub fn filter_node(node: &Node, filters: &SearchFilters) -> bool {
    if !filters.types.is_empty()
        && !filters
            .types
            .iter()
            .any(|requested| type_matches(requested, &node.r#type))
    {
        return false;
    }
    if let Some(domain) = &filters.domain
        && nfc_lower(&node.properties.domain_area) != nfc_lower(domain)
    {
        return false;
    }
    if let Some(provenance) = &filters.provenance
        && nfc_lower(&node.properties.provenance) != nfc_lower(provenance)
    {
        return false;
    }
    if let Some(min) = filters.min_importance {
        match node.properties.importance.partial_cmp(&min) {
            Some(Ordering::Less) | None => return false,
            _ => {}
        }
    }
    if let Some(min) = filters.min_confidence {
        match node.properties.confidence {
            Some(value) if value >= min => {}
            _ => return false,
        }
    }
    if let Some(valid_at) = &filters.valid_at
        && !valid_node_at(node, valid_at)
    {
        return false;
    }
    true
}

/// One row's sortable metadata.
#[derive(Debug, Clone, Copy)]
pub struct SortRow<'a> {
    pub node: &'a Node,
    pub score: i64,
    pub connections: usize,
}

fn cmp_desc<T: PartialOrd>(left: T, right: T) -> Ordering {
    right.partial_cmp(&left).unwrap_or(Ordering::Equal)
}

/// Deterministic comparator: requested key descending (missing/invalid last),
/// then score descending, then canonical id ascending.
pub fn compare_sort(left: SortRow<'_>, right: SortRow<'_>, sort: SortKey) -> Ordering {
    let primary = match sort {
        SortKey::Score => right.score.cmp(&left.score),
        SortKey::Importance => cmp_desc(
            left.node.properties.importance,
            right.node.properties.importance,
        ),
        SortKey::Confidence => match (
            left.node.properties.confidence,
            right.node.properties.confidence,
        ) {
            (Some(a), Some(b)) => cmp_desc(a, b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        },
        SortKey::CreatedAt => cmp_desc(
            left.node.properties.created_at.as_str(),
            right.node.properties.created_at.as_str(),
        ),
        SortKey::Connections => cmp_desc(left.connections, right.connections),
    };
    primary
        .then_with(|| right.score.cmp(&left.score))
        .then_with(|| left.node.id.cmp(&right.node.id))
}

/// Half-open `[start, end)` page bounds and the returned count.
pub fn page_bounds(total: usize, offset: usize, limit: usize) -> (usize, usize, usize) {
    if offset >= total {
        return (total.min(offset), total.min(offset), 0);
    }
    let start = offset;
    let end = start.saturating_add(limit).min(total);
    let returned = end - start;
    (start, end, returned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::NodeProperties;

    fn node(id: &str) -> Node {
        Node {
            id: id.to_owned(),
            r#type: "Concept".to_owned(),
            name: id.to_owned(),
            properties: NodeProperties::default(),
            source_files: Vec::new(),
        }
    }

    #[test]
    fn missing_confidence_fails_minimum_even_for_zero() {
        let mut with_none = node("concept:a");
        with_none.properties.confidence = None;
        let mut with_zero = node("concept:b");
        with_zero.properties.confidence = Some(0.0);
        let filters = SearchFilters {
            min_confidence: Some(0.0),
            ..Default::default()
        };
        assert!(!filter_node(&with_none, &filters));
        assert!(filter_node(&with_zero, &filters));
    }

    #[test]
    fn validity_is_inclusive_and_rejects_invalid_dates() {
        let mut a = node("concept:a");
        a.properties.valid_to = "2026-01-02".to_owned();
        let mut b = node("concept:b");
        b.properties.valid_to = "2026-01-01".to_owned();
        let mut c = node("concept:c");
        c.properties.valid_to = "not-a-date".to_owned();
        let at = "2026-01-02T00:00:00Z";
        assert!(valid_node_at(&a, at));
        assert!(!valid_node_at(&b, at));
        assert!(!valid_node_at(&c, at));
    }

    #[test]
    fn page_bounds_handles_offset_at_end() {
        assert_eq!(page_bounds(3, 1, 1), (1, 2, 1));
        assert_eq!(page_bounds(3, 3, 5), (3, 3, 0));
        assert_eq!(page_bounds(3, 5, 5), (3, 3, 0));
    }

    #[test]
    fn sort_ties_break_by_id_ascending() {
        let a = node("concept:a");
        let b = node("concept:b");
        let left = SortRow {
            node: &a,
            score: 10,
            connections: 0,
        };
        let right = SortRow {
            node: &b,
            score: 10,
            connections: 0,
        };
        assert_eq!(compare_sort(left, right, SortKey::Score), Ordering::Less);
    }
}
