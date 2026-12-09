//! Detail content builders. All lookups go through SnapshotView indices
//! (node index, incident edges, note index); never a graph-wide scan.

use kg::search::{HitExplanation, ModeTrace, ScoreOrigin, SearchHit, SnapshotView, WeightConfig};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::state::{RELATIONS_TAB, SCORE_TAB};

pub const GRAPH_INFO_NODE_ID: &str = "^:graph_info";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailCacheKey {
    pub node_id: String,
    pub tab: usize,
    pub width: u16,
    pub snapshot_fingerprint: String,
    pub include_metadata: bool,
    pub hit_id: Option<String>,
    pub hit_score: Option<i64>,
    pub explain_generation: u64,
    pub explain_status: String,
}

/// Neighbor ids in Relations-line order (for Enter-follow mapping).
pub fn relation_targets(view: &SnapshotView, node_id: &str) -> Vec<String> {
    let mut out = Vec::new();
    for &idx in view.incident_edges(node_id) {
        let edge = &view.graph().edges[idx];
        if edge.source_id == node_id {
            out.push(edge.target_id.clone());
        } else if edge.target_id == node_id {
            out.push(edge.source_id.clone());
        }
    }
    out
}

fn heading(text: &str) -> Line<'static> {
    Line::from(Span::styled(
        text.to_owned(),
        Style::default().add_modifier(Modifier::BOLD),
    ))
}

fn kv(key: &str, value: &str) -> Line<'static> {
    Line::from(format!("{key}: {value}"))
}

fn missing_or(value: &str) -> String {
    if value.is_empty() {
        "(missing)".to_owned()
    } else {
        value.to_owned()
    }
}

fn fmt_score_components(edge: &kg::Edge) -> String {
    if edge.properties.score_components.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = edge
        .properties
        .score_components
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    format!(" score[{}]", parts.join(","))
}

/// Build unwrapped logical lines for a detail tab.
#[allow(clippy::too_many_arguments)]
pub fn build_lines(
    view: &SnapshotView,
    node_id: &str,
    tab: usize,
    hit: Option<&SearchHit>,
    explanation: Option<&HitExplanation>,
    explain_loading: bool,
    explain_error: Option<&str>,
    weights: Option<&WeightConfig>,
    include_metadata: bool,
) -> Vec<Line<'static>> {
    let _ = explanation; // explanation rendered by caller section below via param reuse
    let mut lines: Vec<Line<'static>> = Vec::new();
    let Some(node) = view.node(node_id) else {
        lines.push(Line::from(format!("node not found: {node_id}")));
        return lines;
    };
    let hidden_graph_info = node.id == GRAPH_INFO_NODE_ID && !include_metadata;
    match tab {
        0 => {
            lines.push(heading(&format!("{} | {}", node.id, node.name)));
            if hidden_graph_info {
                lines.push(Line::from("(graph_info hidden: enable include metadata)"));
                return lines;
            }
            lines.push(kv("type", &node.r#type));
            lines.push(kv("id", &node.id));
            lines.push(kv("name", &missing_or(&node.name)));
            lines.push(kv("description", &missing_or(&node.properties.description)));
            if !node.properties.alias.is_empty() {
                lines.push(kv("aliases", &node.properties.alias.join(", ")));
            }
            lines.push(kv("facts", &node.properties.key_facts.len().to_string()));
            lines.push(kv("notes", &view.note_indices(node_id).len().to_string()));
            lines.push(kv(
                "relations",
                &view.incident_edges(node_id).len().to_string(),
            ));
            lines.push(kv("sources", &node.source_files.len().to_string()));
        }
        1 => {
            lines.push(heading("Facts"));
            if node.properties.key_facts.is_empty() {
                lines.push(Line::from("(no facts)"));
            }
            for (i, fact) in node.properties.key_facts.iter().enumerate() {
                lines.push(Line::from(format!("{}. {fact}", i + 1)));
            }
            if hidden_graph_info {
                lines.push(Line::from("(hidden)"));
            }
        }
        RELATIONS_TAB => {
            lines.push(heading("Relations"));
            let targets = relation_targets(view, node_id);
            if targets.is_empty() {
                lines.push(Line::from("(no relations)"));
            }
            for (i, &idx) in view.incident_edges(node_id).iter().enumerate() {
                let edge = &view.graph().edges[idx];
                let (dir, neighbor_id) = if edge.source_id == node_id {
                    ("->", edge.target_id.clone())
                } else {
                    ("<-", edge.source_id.clone())
                };
                let neighbor = view.node(&neighbor_id);
                let (nname, ntype) = match neighbor {
                    Some(n) => (n.name.clone(), n.r#type.clone()),
                    None => ("<unresolved>".to_owned(), "?".to_owned()),
                };
                let mut text = format!(
                    "{dir} {} {} ({ntype}) {}",
                    edge.relation, neighbor_id, nname
                );
                if !edge.properties.detail.is_empty() {
                    text.push_str(&format!(" detail={}", edge.properties.detail));
                }
                if !edge.properties.valid_from.is_empty() || !edge.properties.valid_to.is_empty() {
                    text.push_str(&format!(
                        " valid={}..{}",
                        edge.properties.valid_from, edge.properties.valid_to
                    ));
                }
                if edge.properties.bidirectional {
                    text.push_str(" bidirectional");
                }
                text.push_str(&fmt_score_components(edge));
                let _ = i;
                lines.push(Line::from(format!(" {text}")));
            }
        }
        3 => {
            lines.push(heading("Notes"));
            let notes = view.notes_for(node_id);
            if notes.is_empty() {
                lines.push(Line::from("(no notes)"));
            }
            for note in notes {
                let mut head = String::new();
                if !note.created_at.is_empty() {
                    head.push_str(&note.created_at);
                    head.push(' ');
                }
                if !note.author.is_empty() {
                    head.push_str(&note.author);
                    head.push_str(": ");
                }
                lines.push(Line::from(Span::styled(
                    head,
                    Style::default().add_modifier(Modifier::BOLD),
                )));
                lines.push(Line::from(note.body.clone()));
                if !note.tags.is_empty() {
                    lines.push(kv("tags", &note.tags.join(", ")));
                }
                if !note.provenance.is_empty() {
                    lines.push(kv("provenance", &note.provenance));
                }
                for s in &note.source_files {
                    lines.push(kv("source", s));
                }
                lines.push(Line::from(""));
            }
        }
        4 => {
            lines.push(heading("Sources"));
            if node.source_files.is_empty()
                && view
                    .notes_for(node_id)
                    .iter()
                    .all(|n| n.source_files.is_empty())
            {
                lines.push(Line::from("(no sources)"));
            }
            for s in &node.source_files {
                lines.push(Line::from(format!("- {s}")));
            }
            for note in view.notes_for(node_id) {
                for s in &note.source_files {
                    lines.push(Line::from(format!("- {s} (note {})", note.id)));
                }
            }
        }
        5 => {
            lines.push(heading("Metadata"));
            if hidden_graph_info {
                lines.push(Line::from("(graph_info hidden: enable include metadata)"));
                return lines;
            }
            let conf = node
                .properties
                .confidence
                .map(|c| c.to_string())
                .unwrap_or_else(|| "unknown".to_owned());
            lines.push(kv("importance", &node.properties.importance.to_string()));
            lines.push(kv("confidence", &conf));
            lines.push(kv("provenance", &missing_or(&node.properties.provenance)));
            lines.push(kv("domain", &missing_or(&node.properties.domain_area)));
            lines.push(kv("created_at", &missing_or(&node.properties.created_at)));
            lines.push(kv("valid_from", &missing_or(&node.properties.valid_from)));
            lines.push(kv("valid_to", &missing_or(&node.properties.valid_to)));
            lines.push(kv("type", &node.r#type));
            lines.push(kv("id", &node.id));
        }
        SCORE_TAB => {
            lines.extend(score_lines(
                view,
                node,
                hit,
                explanation,
                explain_loading,
                explain_error,
                weights,
            ));
        }
        _ => {
            lines.push(Line::from("unknown tab"));
        }
    }
    lines
}

fn origin_label(origin: ScoreOrigin) -> &'static str {
    match origin {
        ScoreOrigin::Lexical => "lexical",
        ScoreOrigin::RuleOnly => "rule_only",
        ScoreOrigin::ExactId => "exact_id",
    }
}

#[allow(clippy::too_many_arguments)]
fn score_lines(
    view: &SnapshotView,
    node: &kg::Node,
    hit: Option<&SearchHit>,
    explanation: Option<&HitExplanation>,
    explain_loading: bool,
    explain_error: Option<&str>,
    weights: Option<&WeightConfig>,
) -> Vec<Line<'static>> {
    let mut lines = vec![heading("Score")];
    let Some(hit) = hit else {
        lines.push(Line::from(
            "Score: N/A (browse or followed node, not in current page)",
        ));
        lines.push(kv("importance", &node.properties.importance.to_string()));
        lines.extend(configuration_lines(weights));
        return lines;
    };
    let _ = view;
    let Some(summary) = &hit.summary else {
        lines.push(Line::from("Score: N/A (no summary for this hit)"));
        if let Some(score) = hit.score {
            lines.push(kv("score", &score.to_string()));
        }
        lines.extend(configuration_lines(weights));
        return lines;
    };
    if let Some(score) = hit.score {
        lines.push(kv("score", &score.to_string()));
    }
    if let Some(origin) = hit.origin {
        lines.push(kv("origin", origin_label(origin)));
    }
    let b = &summary.breakdown;
    lines.push(kv(
        "normalized relevance",
        &b.normalized_relevance.to_string(),
    ));
    lines.push(kv("raw relevance", &format!("{:.2}", b.raw_relevance)));
    lines.push(kv("lexical boost", &b.lexical_boost.to_string()));
    lines.push(kv("importance boost", &b.importance_boost.to_string()));
    lines.push(kv("authority raw", &b.authority_raw.to_string()));
    lines.push(kv("authority applied", &b.authority_applied.to_string()));
    lines.push(kv("authority cap", &b.authority_cap.to_string()));
    lines.push(kv(
        "importance (metadata)",
        &node.properties.importance.to_string(),
    ));
    lines.push(kv(
        "coverage",
        &format!(
            "{}/{} groups {:?}",
            summary.coverage.matched_group_indices.len(),
            summary.coverage.total_groups,
            summary.coverage.matched_group_indices
        ),
    ));
    if !summary.coverage.neighbor_group_indices.is_empty() {
        lines.push(kv(
            "neighbor coverage",
            &format!("{:?}", summary.coverage.neighbor_group_indices),
        ));
    }
    if let Some(trace) = &summary.trace {
        lines.push(heading("Trace"));
        match trace {
            ModeTrace::Rule { reason } => {
                lines.push(kv("kind", &format!("rule ({})", origin_label(*reason))));
            }
            ModeTrace::Bm25(t) => {
                lines.push(kv("kind", "bm25"));
                lines.push(kv("self score", &format!("{:.2}", t.self_score)));
                lines.push(kv(
                    "best neighbor",
                    &format!("{:.2}", t.best_neighbor_score),
                ));
                if let Some(w) = &t.winning_neighbor_id {
                    lines.push(kv("winning neighbor", w));
                }
                lines.push(kv(
                    "fact volume factor",
                    &format!("{:.3}", t.fact_volume_factor),
                ));
                lines.push(kv("lexical boost", &t.lexical_boost.to_string()));
                lines.push(kv("proximity boost", &t.proximity_boost.to_string()));
                lines.push(kv("raw total", &format!("{:.2}", t.raw_total)));
            }
            ModeTrace::Fuzzy(t) => {
                lines.push(kv("kind", "fuzzy"));
                lines.push(kv(
                    "id/name/alias",
                    &format!("{}/{}/{}", t.id, t.name, t.aliases),
                ));
                lines.push(kv("description", &t.description.to_string()));
                lines.push(kv("facts(vol)", &t.facts_after_volume.to_string()));
                lines.push(kv("notes", &t.notes.to_string()));
                lines.push(kv(
                    "neighbor",
                    &t.neighbor_after_cap_and_divisor.to_string(),
                ));
                lines.push(kv("raw total", &t.raw_total.to_string()));
                if let Some(w) = &t.winning_neighbor_id {
                    lines.push(kv("winning neighbor", w));
                }
            }
            ModeTrace::Hybrid(t) => {
                lines.push(kv("kind", "hybrid"));
                lines.push(kv(
                    "effective weights fuzzy/bm25",
                    &format!(
                        "{:.2}/{:.2}",
                        t.effective_fuzzy_weight, t.effective_bm25_weight
                    ),
                ));
                lines.push(kv(
                    "normalized fuzzy",
                    &format!("{:.2}", t.normalized_fuzzy),
                ));
                lines.push(kv("normalized bm25", &format!("{:.2}", t.normalized_bm25)));
                lines.push(kv("combined raw", &format!("{:.2}", t.combined_raw)));
                if let Some(f) = &t.fuzzy {
                    lines.push(kv("fuzzy raw", &f.raw_total.to_string()));
                }
                if let Some(bm) = &t.bm25 {
                    lines.push(kv("bm25 self", &format!("{:.2}", bm.self_score)));
                    lines.push(kv("bm25 raw", &format!("{:.2}", bm.raw_total)));
                }
            }
        }
    }
    lines.extend(configuration_lines(weights));
    lines.push(heading("Evidence"));
    if explain_loading {
        lines.push(Line::from("evidence: loading…"));
    } else if let Some(err) = explain_error {
        lines.push(Line::from(format!("evidence: unavailable ({err})")));
    } else if let Some(exp) = explanation {
        if exp.evidence.is_empty() {
            lines.push(Line::from("evidence: none recorded"));
        }
        for ev in &exp.evidence {
            lines.push(Line::from(format!(
                "[{:?}/{:?}] {:?} {}: {}",
                ev.scope, ev.kind, ev.field, ev.node_id, ev.excerpt
            )));
        }
        if exp.omitted_count > 0 {
            lines.push(Line::from(format!("… {} more omitted", exp.omitted_count)));
        }
    } else {
        lines.push(Line::from("evidence: not requested"));
    }
    lines
}

fn configuration_lines(weights: Option<&WeightConfig>) -> Vec<Line<'static>> {
    let mut lines = vec![heading("Configuration")];
    let Some(w) = weights else {
        lines.push(Line::from("weights: unavailable (no summary page)"));
        return lines;
    };
    let fmt_opt = |v: Option<f64>| match v {
        Some(x) => format!("{x:.2}"),
        None => "n/a".to_owned(),
    };
    lines.push(kv(
        "configured bm25/fuzzy",
        &format!(
            "{}/{}",
            fmt_opt(w.configured_bm25),
            fmt_opt(w.configured_fuzzy)
        ),
    ));
    lines.push(kv(
        "effective bm25/fuzzy",
        &format!(
            "{}/{}",
            fmt_opt(w.effective_bm25),
            fmt_opt(w.effective_fuzzy)
        ),
    ));
    if let Some(f) = &w.bm25_fields {
        lines.push(kv(
            "bm25 fields id/name/alias/desc/fact/note/tag",
            &format!(
                "{}/{}/{}/{}/{}/{}/{}",
                f.id, f.name, f.alias, f.description, f.fact, f.note_body, f.note_tag
            ),
        ));
    }
    if let Some(f) = &w.fuzzy_fields {
        lines.push(kv(
            "fuzzy fields id/name/alias/desc/fact/note/tag",
            &format!(
                "{}/{}/{}/{}/{}/{}/{}",
                f.id, f.name, f.alias, f.description, f.fact, f.note_body, f.note_tag
            ),
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use kg::GraphFile;
    use kg::search::SnapshotView;
    use std::path::PathBuf;

    fn graph() -> GraphFile {
        let mut g = GraphFile::new("t");
        let mut n1 = kg::Node {
            id: "concept:alpha".into(),
            r#type: "Concept".into(),
            name: "Alpha query".into(),
            properties: kg::NodeProperties {
                description: "first".into(),
                key_facts: (0..12)
                    .map(|i| format!("fact {i} with query term"))
                    .collect(),
                ..Default::default()
            },
            source_files: vec!["a.rs".into()],
        };
        n1.properties.confidence = None;
        g.nodes.push(n1);
        g.nodes.push(kg::Node {
            id: "concept:beta".into(),
            r#type: "Concept".into(),
            name: "Beta".into(),
            properties: kg::NodeProperties::default(),
            source_files: Vec::new(),
        });
        g.edges.push(kg::Edge {
            source_id: "concept:alpha".into(),
            relation: "RELATED_TO".into(),
            target_id: "concept:beta".into(),
            properties: kg::EdgeProperties {
                detail: "link detail".into(),
                ..Default::default()
            },
        });
        g.edges.push(kg::Edge {
            source_id: "concept:alpha".into(),
            relation: "DEPENDS_ON".into(),
            target_id: "concept:missing".into(),
            properties: kg::EdgeProperties::default(),
        });
        for i in 0..8 {
            g.notes.push(kg::Note {
                id: format!("note:{i}"),
                node_id: "concept:alpha".into(),
                body: format!("note body {i}"),
                author: "me".into(),
                created_at: "2026-01-01T00:00:00Z".into(),
                ..Default::default()
            });
        }
        g
    }

    fn text(lines: &[Line<'static>]) -> String {
        lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn all_facts_and_notes_rendered_not_truncated_at_five() {
        let view = SnapshotView::build(PathBuf::from("/tmp/t.kg"), graph());
        let facts = text(&build_lines(
            &view,
            "concept:alpha",
            1,
            None,
            None,
            false,
            None,
            None,
            false,
        ));
        assert!(facts.contains("fact 11"));
        let notes = text(&build_lines(
            &view,
            "concept:alpha",
            3,
            None,
            None,
            false,
            None,
            None,
            false,
        ));
        assert!(notes.contains("note body 7"));
    }

    #[test]
    fn relations_show_neighbor_and_unresolved() {
        let view = SnapshotView::build(PathBuf::from("/tmp/t.kg"), graph());
        let rel = text(&build_lines(
            &view,
            "concept:alpha",
            RELATIONS_TAB,
            None,
            None,
            false,
            None,
            None,
            false,
        ));
        assert!(rel.contains("concept:beta"));
        assert!(rel.contains("concept:missing"));
        assert!(rel.contains("<unresolved>"));
        assert_eq!(
            relation_targets(&view, "concept:alpha"),
            vec!["concept:beta".to_owned(), "concept:missing".to_owned()]
        );
    }

    #[test]
    fn metadata_unknown_confidence_and_unscored_score() {
        let view = SnapshotView::build(PathBuf::from("/tmp/t.kg"), graph());
        let meta = text(&build_lines(
            &view,
            "concept:alpha",
            5,
            None,
            None,
            false,
            None,
            None,
            false,
        ));
        assert!(meta.contains("unknown"));
        let score = text(&build_lines(
            &view,
            "concept:alpha",
            SCORE_TAB,
            None,
            None,
            false,
            None,
            None,
            false,
        ));
        assert!(score.contains("N/A"));
    }

    #[test]
    fn sources_are_inert_strings() {
        let view = SnapshotView::build(PathBuf::from("/tmp/t.kg"), graph());
        let src = text(&build_lines(
            &view,
            "concept:alpha",
            4,
            None,
            None,
            false,
            None,
            None,
            false,
        ));
        assert!(src.contains("a.rs"));
    }
}
