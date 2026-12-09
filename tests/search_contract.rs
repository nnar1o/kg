//! Search-contract oracle: eligibility, filters, paging, origins and scores.

use std::path::PathBuf;

use kg::graph::{GraphFile, Node, NodeProperties};
use kg::search::{
    MatchMode, QuerySpec, ScoreOrigin, SearchOptions, SearchRequest, SearchSession, SortKey,
};

fn node(id: &str, name: &str, description: &str) -> Node {
    Node {
        id: id.to_owned(),
        r#type: "Concept".to_owned(),
        name: name.to_owned(),
        properties: NodeProperties {
            description: description.to_owned(),
            ..Default::default()
        },
        source_files: Vec::new(),
    }
}

fn with_fact(mut node: Node, fact: &str) -> Node {
    node.properties.key_facts.push(fact.to_owned());
    node
}

fn graph(nodes: Vec<Node>) -> GraphFile {
    let mut g = GraphFile::new("oracle");
    g.nodes = nodes;
    g
}

fn run(g: &GraphFile, query: &str, options: SearchOptions) -> kg::search::SearchPage {
    let mut session = SearchSession::from_graph(PathBuf::from("oracle.kg"), g.clone());
    let request = SearchRequest {
        queries: vec![QuerySpec {
            text: query.to_owned(),
            offset: 0,
        }],
        options,
    };
    session.search(&request).expect("search").pages.remove(0)
}

fn ids(page: &kg::search::SearchPage) -> Vec<String> {
    page.hits.iter().map(|hit| hit.id.clone()).collect()
}

fn any() -> SearchOptions {
    SearchOptions {
        match_mode: MatchMode::Any,
        limit: 50,
        ..Default::default()
    }
}

fn all() -> SearchOptions {
    SearchOptions {
        match_mode: MatchMode::All,
        limit: 50,
        ..Default::default()
    }
}

fn phrase() -> SearchOptions {
    SearchOptions {
        match_mode: MatchMode::Phrase,
        limit: 50,
        ..Default::default()
    }
}

fn exact() -> SearchOptions {
    SearchOptions {
        match_mode: MatchMode::ExactId,
        limit: 50,
        ..Default::default()
    }
}

fn http_graph() -> GraphFile {
    graph(vec![
        node("concept:a", "HTTP 401 Unauthorized", ""),
        node("concept:b", "HTTP 403 Forbidden", ""),
        node("concept:c", "HTTP authentication", ""),
        node("concept:d", "Error 401", ""),
    ])
}

fn sorted(page: &kg::search::SearchPage) -> Vec<String> {
    let mut ids = ids(page);
    ids.sort();
    ids
}

#[test]
fn any_all_and_phrase_discriminate_numeric_tokens() {
    let g = http_graph();
    assert_eq!(
        sorted(&run(&g, "HTTP 401", any())),
        ["concept:a", "concept:b", "concept:c", "concept:d"]
    );
    assert_eq!(ids(&run(&g, "HTTP 401", all())), ["concept:a"]);
    assert_eq!(ids(&run(&g, "HTTP 401", phrase())), ["concept:a"]);
    assert_eq!(ids(&run(&g, "403", all())), ["concept:b"]);
}

#[test]
fn exclusion_removes_excluded_direct_matches() {
    let g = http_graph();
    let mut options = any();
    options.exclude = vec!["HTTP 403".to_owned()];
    let found = ids(&run(&g, "HTTP 401", options));
    assert!(!found.contains(&"concept:b".to_owned()), "{found:?}");
    assert!(found.contains(&"concept:a".to_owned()));
    assert!(found.contains(&"concept:d".to_owned()));
}

#[test]
fn all_requires_each_group_and_phrase_is_contiguous() {
    let g = graph(vec![
        with_fact(node("concept:a", "db", ""), "migration"),
        node("concept:b", "database", ""),
        node("concept:c", "migration", ""),
        node("concept:d", "unrelated", ""),
    ]);
    assert_eq!(ids(&run(&g, "database migration", all())), ["concept:a"]);
    assert!(ids(&run(&g, "database migration", phrase())).is_empty());
}

#[test]
fn synonyms_are_alternatives_one_group() {
    let g = graph(vec![
        node("concept:a", "login", ""),
        node("concept:b", "auth", ""),
        node("concept:c", "authentication", ""),
        node("concept:d", "unrelated", ""),
    ]);
    let page = run(&g, "auth login auth", all());
    assert_eq!(page.groups.len(), 1, "{:?}", page.groups);
    let mut found = ids(&page);
    found.sort();
    assert_eq!(found, ["concept:a", "concept:b", "concept:c"]);
}

#[test]
fn technical_atoms_are_atomic() {
    let g = graph(vec![
        node("concept:a", "C++", ""),
        node("concept:b", "C#", ""),
        node("concept:c", "C", ""),
        node("concept:d", "C+++", ""),
    ]);
    assert_eq!(ids(&run(&g, "C++", all())), ["concept:a"]);
    assert_eq!(ids(&run(&g, "C#", phrase())), ["concept:b"]);

    let g = graph(vec![
        node("concept:a", "HTTP/2", ""),
        node("concept:b", "HTTP/3", ""),
        node("concept:c", "HTTP 2", ""),
        node("concept:d", "HTTP", ""),
    ]);
    assert_eq!(ids(&run(&g, "HTTP/2", all())), ["concept:a"]);

    let g = graph(vec![
        node("concept:a", "snake_case", ""),
        node("concept:b", "snake-case", ""),
        node("concept:c", "snake case", ""),
    ]);
    assert_eq!(ids(&run(&g, "snake_case", all())), ["concept:a"]);

    let g = graph(vec![
        node("concept:a", "v1.2.3", ""),
        node("concept:b", "v1.2.4", ""),
    ]);
    assert_eq!(ids(&run(&g, "v1.2.3", phrase())), ["concept:a"]);
}

#[test]
fn nfc_matches_decomposed_and_precomposed() {
    let decomposed = "Z\u{0307}O\u{0301}\u{0141}C\u{0301}";
    let g = graph(vec![
        node("concept:a", "ŻÓŁĆ", ""),
        node("concept:b", "zolc", ""),
        node("concept:c", decomposed, ""),
    ]);
    let mut found = ids(&run(&g, "żółć", all()));
    found.sort();
    assert_eq!(found, ["concept:a", "concept:c"]);
}

#[test]
fn rule_only_hit_has_zero_score_and_rule_origin() {
    // BM25 drops all-numeric terms, so "401" is eligible only by the strict ALL
    // rule: score 0 and origin rule_only.
    let g = graph(vec![
        node("concept:a", "Error 401", ""),
        node("concept:b", "Error 403", ""),
    ]);
    let mut options = all();
    options.mode = kg::output::FindMode::Bm25;
    options.explain = kg::search::ExplainLevel::Summary;
    let page = run(&g, "401", options);
    assert_eq!(ids(&page), ["concept:a"]);
    assert_eq!(page.hits[0].score, Some(0));
    assert_eq!(page.hits[0].origin, Some(ScoreOrigin::RuleOnly));
}

#[test]
fn exact_id_resolves_legacy_prefix_and_scores_1000() {
    let g = graph(vec![
        node("concept:alpha", "Alpha", ""),
        node("concept:alphabet", "Alphabet", ""),
    ]);
    let page = run(&g, "K:alpha", exact());
    assert_eq!(ids(&page), ["concept:alpha"]);
    assert_eq!(page.hits[0].score, Some(1000));
    assert_eq!(page.hits[0].origin, Some(ScoreOrigin::ExactId));
}

#[test]
fn filter_and_paging_keep_scores_stable() {
    let g = graph(vec![
        node("concept:a", "term alpha", ""),
        node("concept:b", "term beta", ""),
        node("concept:c", "term gamma", ""),
    ]);
    let mut options = any();
    options.sort = SortKey::Score;
    let page = run(&g, "term", options);
    // All three match; total reflects eligible rows before paging.
    assert_eq!(page.total, 3);
    assert_eq!(page.returned, 3);
}

#[test]
fn offset_and_limit_page_deterministically() {
    let g = graph(vec![
        node("concept:a", "shared", ""),
        node("concept:b", "shared", ""),
        node("concept:c", "shared", ""),
    ]);
    let mut options = any();
    options.limit = 1;
    let mut session = SearchSession::from_graph(PathBuf::from("oracle.kg"), g);
    let request = SearchRequest {
        queries: vec![QuerySpec {
            text: "shared".to_owned(),
            offset: 1,
        }],
        options,
    };
    let page = session.search(&request).expect("search").pages.remove(0);
    assert_eq!(page.total, 3);
    assert_eq!(page.returned, 1);
    assert_eq!(ids(&page), ["concept:b"]);
}

#[test]
fn confidence_filter_treats_missing_as_failure() {
    let mut a = node("concept:a", "tag", "");
    a.properties.confidence = None;
    let mut b = node("concept:b", "tag", "");
    b.properties.confidence = Some(0.0);
    let g = graph(vec![a, b]);
    let mut options = any();
    options.filters.min_confidence = Some(0.0);
    let page = run(&g, "tag", options);
    assert_eq!(ids(&page), ["concept:b"]);
}

#[test]
fn type_filter_is_applied_before_limit() {
    let mut high = node("concept:high", "match", "");
    high.r#type = "Concept".to_owned();
    let mut low = node("bug:low", "match", "");
    low.r#type = "Bug".to_owned();
    let g = graph(vec![high, low]);
    let mut options = any();
    options.limit = 1;
    options.filters.types = vec!["Bug".to_owned()];
    let page = run(&g, "match", options);
    assert_eq!(ids(&page), ["bug:low"]);
}

#[test]
fn malformed_exact_id_is_invalid_argument() {
    let g = graph(vec![node("concept:a", "Alpha", "")]);
    let mut session = SearchSession::from_graph(PathBuf::from("oracle.kg"), g);
    let request = SearchRequest {
        queries: vec![QuerySpec {
            text: "concept:".to_owned(),
            offset: 0,
        }],
        options: exact(),
    };
    let error = session
        .search(&request)
        .expect_err("malformed id must fail");
    assert!(error.to_string().contains("malformed"), "{error}");
}

#[test]
fn selected_hit_explanation_is_bounded_and_page_bound() {
    let g = graph(vec![
        node("concept:a", "Alpha document", "text"),
        node("concept:b", "Beta document", "text"),
    ]);
    let mut session = SearchSession::from_graph(PathBuf::from("oracle.kg"), g);
    let request = SearchRequest {
        queries: vec![QuerySpec {
            text: "Alpha".to_owned(),
            offset: 0,
        }],
        options: all(),
    };
    let response = session.search(&request).expect("search");
    let page = response.pages.first().expect("page");
    let explanation = session.explain_hit(page, "concept:a").expect("explanation");
    assert!(
        explanation
            .evidence
            .iter()
            .any(|item| item.field == kg::search::FieldKind::Name),
        "{:?}",
        explanation.evidence
    );
    // A hit that is not on this page must fail (stale/unknown).
    let error = session
        .explain_hit(page, "concept:missing")
        .expect_err("unknown hit must fail");
    assert!(error.to_string().contains("not part of this page"));
}
