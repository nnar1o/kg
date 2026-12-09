//! Rendering: pure presentation over AppState (plus viewport caches).
//! No ranking, I/O or graph-wide scans on redraw.

use kg::search::{ScoreOrigin, SearchHit};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};

use super::detail::{DetailCacheKey, build_lines, relation_targets};
use super::input::{visible_slice, wrap_line};
use super::search_ui::{
    FIELD_COUNT, field_name, filter_summary, match_label, mode_label, sort_label,
};
use super::state::{AppState, DETAIL_TABS, ExplainState, Focus, GroupStatus, SnapshotStatus};

fn origin_short(origin: Option<ScoreOrigin>) -> &'static str {
    match origin {
        Some(ScoreOrigin::Lexical) => "lexical",
        Some(ScoreOrigin::RuleOnly) => "rule_only",
        Some(ScoreOrigin::ExactId) => "exact_id",
        None => "n/a",
    }
}

/// Cached wrapped detail lines keyed by (node, tab, width, snapshot, hit, explanation).
#[derive(Default)]
pub struct DetailCache {
    key: Option<DetailCacheKey>,
    lines: Vec<String>,
}

fn hit_summary_lines(_state: &AppState, hit: Option<&SearchHit>) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let Some(hit) = hit else {
        lines.push(Line::from("selected: (none)"));
        return lines;
    };
    lines.push(Line::from(format!(
        "score={} origin={} id={}",
        hit.score
            .map(|s| s.to_string())
            .unwrap_or_else(|| "N/A".to_owned()),
        origin_short(hit.origin),
        hit.id
    )));
    if let Some(summary) = &hit.summary {
        lines.push(Line::from(format!(
            "coverage={}/{} importance-node",
            summary.coverage.matched_group_indices.len(),
            summary.coverage.total_groups
        )));
    } else {
        lines.push(Line::from("coverage=N/A (browse/unscored)"));
    }
    lines
}

fn results_item(state: &AppState, rank: usize, hit: &SearchHit, width: u16) -> ListItem<'static> {
    let view = state.snapshot.as_ref();
    let node = view.and_then(|v| v.node(&hit.id));
    let score = hit
        .score
        .map(|s| s.to_string())
        .unwrap_or_else(|| "N/A".to_owned());
    let coverage = hit
        .summary
        .as_ref()
        .map(|s| {
            format!(
                "{}/{}",
                s.coverage.matched_group_indices.len(),
                s.coverage.total_groups
            )
        })
        .unwrap_or_else(|| "n/a".to_owned());
    let importance = node
        .map(|n| format!("{:.2}", n.properties.importance))
        .unwrap_or_else(|| "-".to_owned());
    let ntype = node.map(|n| n.r#type.clone()).unwrap_or_default();
    let name = node.map(|n| n.name.clone()).unwrap_or_default();
    let text = if width >= 80 {
        format!(
            "{rank:>3} {score:>6} imp={importance} cov={coverage} {ntype} {name} <{}>",
            hit.id
        )
    } else if width >= 40 {
        format!("{rank:>3} {score:>6} imp={importance} {name} <{}>", hit.id)
    } else {
        format!("{rank:>2} {score:>5} {name}")
    };
    ListItem::new(text)
}

pub fn draw(frame: &mut Frame, state: &mut AppState, cache: &mut DetailCache) {
    let area = frame.area();
    let height = area.height;
    let header_h = if height >= 12 { 3 } else { 2 };
    let search_h = if height >= 10 { 3 } else { 1 };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_h),
            Constraint::Length(search_h),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(area);

    draw_header(frame, state, chunks[0]);
    draw_search(frame, state, chunks[1]);
    draw_body(frame, state, cache, chunks[2]);
    draw_footer(frame, state, chunks[3]);

    match state.focus {
        Focus::Filters => draw_filters(frame, state, area),
        Focus::History => draw_history(frame, state, area),
        Focus::Help => draw_help(frame, state, area),
        _ => {}
    }
}

fn draw_header(frame: &mut Frame, state: &AppState, area: Rect) {
    let fp = state
        .snapshot
        .as_ref()
        .map(|s| {
            let f = &s.id().source_fingerprint;
            f.chars().take(8).collect::<String>()
        })
        .unwrap_or_else(|| "........".to_owned());
    let mut lines = vec![Line::from(format!(
        "kg-tui {} backend={} snap={} [{}] algo={} match={} sort={} {}",
        state.graph_label,
        if state.backend_label.is_empty() {
            "?"
        } else {
            &state.backend_label
        },
        fp,
        state.snapshot_status.label(),
        mode_label(state.options.mode),
        match_label(state.options.match_mode),
        sort_label(state.options.sort),
        filter_summary(&state.options),
    ))];
    let (idx, total_g) = (state.active_index().unwrap_or(0) + 1, state.groups.len());
    let g = state.active_group();
    let (range, eval) = match g {
        Some(g) if g.page_is_current(state.snapshot_id().as_ref(), state.options_epoch) => {
            let page = g.page.as_ref().unwrap();
            let start = if page.total == 0 { 0 } else { page.offset + 1 };
            let end = page.offset + page.returned;
            (
                format!(
                    "{}-{} / {} (matched {})",
                    start, end, page.total, page.matched_total
                ),
                g.last_eval_ms.map(|m| format!("{m}ms")).unwrap_or_default(),
            )
        }
        Some(g) => (
            match g.status {
                GroupStatus::Pending => "searching…".to_owned(),
                GroupStatus::Dirty => {
                    if state.snapshot_status == SnapshotStatus::Stale {
                        "stale".to_owned()
                    } else {
                        "updating…".to_owned()
                    }
                }
                GroupStatus::Error => "error".to_owned(),
                GroupStatus::Empty => "empty group".to_owned(),
                GroupStatus::Ready => "stale".to_owned(),
            },
            String::new(),
        ),
        None => (String::new(), String::new()),
    };
    let group = g.map(|g| g.draft.clone()).unwrap_or_default();
    lines.push(Line::from(format!(
        "group {idx}/{total_g} {range} eval={eval} q={group}"
    )));
    if let Some(err) = &state.snapshot_error {
        lines.push(Line::from(Span::styled(
            format!("snapshot error: {err}"),
            Style::default().fg(Color::Yellow),
        )));
    } else if let Some(msg) = &state.status_message {
        lines.push(Line::from(Span::styled(
            msg.clone(),
            Style::default().fg(Color::DarkGray),
        )));
    }
    let p = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL).title("kg-tui"))
        .wrap(Wrap { trim: true });
    frame.render_widget(p, area);
}

fn draw_search(frame: &mut Frame, state: &AppState, area: Rect) {
    let Some(g) = state.active_group() else {
        return;
    };
    let label = format!("Search[g{}]: ", g.id);
    let avail = (area.width as usize).saturating_sub(label.chars().count() + 2);
    let (vis, col) = visible_slice(&g.draft, g.cursor_byte, avail.max(1));
    let text = format!("{label}{vis}");
    let widget = if area.height >= 3 {
        Paragraph::new(text.clone())
            .block(Block::default().borders(Borders::ALL).title("Search"))
            .wrap(Wrap { trim: false })
    } else {
        Paragraph::new(text.clone())
    };
    frame.render_widget(widget, area);
    if state.focus == Focus::Search && area.height >= 1 {
        let x = area.x + 1 + (label.chars().count() + col) as u16;
        let y = if area.height >= 3 { area.y + 1 } else { area.y };
        if x < area.x + area.width {
            frame.set_cursor_position((x, y));
        }
    }
}

fn draw_body(frame: &mut Frame, state: &mut AppState, cache: &mut DetailCache, area: Rect) {
    if area.width >= 80 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
            .split(area);
        draw_results(frame, state, cols[0]);
        draw_detail(frame, state, cache, cols[1]);
    } else {
        let rows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
            .split(area);
        draw_results(frame, state, rows[0]);
        draw_detail(frame, state, cache, rows[1]);
    }
}

fn draw_results(frame: &mut Frame, state: &AppState, area: Rect) {
    let g = state.active_group().cloned();
    let Some(g) = g else { return };
    let current = g.page_is_current(state.snapshot_id().as_ref(), state.options_epoch);
    let mut items: Vec<ListItem<'static>> = Vec::new();
    let mut selected_idx: Option<usize> = None;
    if current {
        if let Some(page) = &g.page {
            if page.hits.is_empty() {
                items.push(ListItem::new("(no results)"));
            }
            for (i, hit) in page.hits.iter().enumerate() {
                if g.selected_id.as_deref() == Some(hit.id.as_str()) {
                    selected_idx = Some(i);
                }
                items.push(results_item(state, g.offset + i + 1, hit, area.width));
            }
            if page.hits.is_empty() {
                selected_idx = None;
            }
        }
    } else {
        let text = match state.snapshot_status {
            SnapshotStatus::Loading => "loading graph…",
            SnapshotStatus::Reloading => "reloading…",
            SnapshotStatus::Stale => "STALE snapshot (results unavailable, F5 retry)",
            SnapshotStatus::Error => "graph failed to load (see header, Ctrl+Q quit)",
            SnapshotStatus::Current => match g.status {
                GroupStatus::Pending => "searching…",
                GroupStatus::Dirty => "updating…",
                GroupStatus::Error => "search error (see header)",
                GroupStatus::Empty => "(empty group)",
                GroupStatus::Ready => "stale results unavailable",
            },
        };
        items.push(ListItem::new(text));
    }
    let mut list_state = ListState::default();
    list_state.select(selected_idx);
    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title("Results"))
        .highlight_style(
            Style::default()
                .fg(Color::Black)
                .bg(Color::LightBlue)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");
    frame.render_stateful_widget(list, area, &mut list_state);

    // selected summary under results when there is room in a wide pane
    if area.width >= 40 && area.height >= 10 {
        let hit = state.selected_hit(state.active_group_id).cloned();
        let summary_area = Rect {
            x: area.x + 1,
            y: area.y + area.height.saturating_sub(4),
            width: area.width.saturating_sub(2),
            height: 3,
        };
        let lines = hit_summary_lines(state, hit.as_ref());
        frame.render_widget(Paragraph::new(lines), summary_area);
    }
}

fn detail_selected_id(state: &AppState) -> Option<String> {
    if let Some(id) = &state.detail.selected_id {
        return Some(id.clone());
    }
    state.active_group().and_then(|g| g.selected_id.clone())
}

fn draw_detail(frame: &mut Frame, state: &mut AppState, cache: &mut DetailCache, area: Rect) {
    let Some(view) = state.snapshot.clone() else {
        let p = Paragraph::new("no snapshot")
            .block(Block::default().borders(Borders::ALL).title("Detail"));
        frame.render_widget(p, area);
        return;
    };
    let Some(node_id) = detail_selected_id(state) else {
        let p = Paragraph::new("No selection")
            .block(Block::default().borders(Borders::ALL).title("Detail"));
        frame.render_widget(p, area);
        return;
    };
    // maintain relation count for reducer clamping
    let rel_count = relation_targets(&view, &node_id).len();
    state.detail.relation_count = rel_count;
    if state.detail.relation_cursor >= rel_count && rel_count > 0 {
        state.detail.relation_cursor = rel_count - 1;
    }

    let hit_owned = state.selected_hit(state.active_group_id).cloned();
    let hit = hit_owned.as_ref().filter(|h| h.id == node_id);
    let (exp_lines_hit, exp_state_label, exp_gen) = match &state.explanation {
        Some(slot) if slot.node_id == node_id => {
            let label = match &slot.state {
                ExplainState::Loading => "loading".to_owned(),
                ExplainState::Ready(_) => "ready".to_owned(),
                ExplainState::Failed(e) => format!("error:{e}"),
            };
            (true, label, slot.generation)
        }
        _ => (false, "none".to_owned(), 0),
    };
    let _ = exp_lines_hit;
    let weights = state
        .active_group()
        .and_then(|g| g.page.as_ref())
        .and_then(|p| p.weights.as_ref())
        .cloned();
    let key = DetailCacheKey {
        node_id: node_id.clone(),
        tab: state.detail.tab,
        width: area.width,
        snapshot_fingerprint: view.id().source_fingerprint.clone(),
        include_metadata: state.options.include_metadata,
        hit_id: hit.map(|h| h.id.clone()),
        hit_score: hit.and_then(|h| h.score),
        explain_generation: exp_gen,
        explain_status: exp_state_label.clone(),
    };
    if cache.key.as_ref() != Some(&key) {
        let (explanation, loading, error) = match &state.explanation {
            Some(slot) if slot.node_id == node_id => match &slot.state {
                ExplainState::Ready(e) => (Some(e.clone()), false, None),
                ExplainState::Loading => (None, true, None),
                ExplainState::Failed(e) => (None, false, Some(e.clone())),
            },
            _ => (None, false, None),
        };
        let logical = build_lines(
            &view,
            &node_id,
            state.detail.tab,
            hit,
            explanation.as_ref(),
            loading,
            error.as_deref(),
            weights.as_ref(),
            state.options.include_metadata,
        );
        let inner_w = (area.width.saturating_sub(2)).max(1) as usize;
        let mut wrapped: Vec<String> = Vec::new();
        for line in logical {
            let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
            if text.is_empty() {
                wrapped.push(String::new());
            } else {
                wrapped.extend(wrap_line(&text, inner_w));
            }
        }
        cache.key = Some(key);
        cache.lines = wrapped;
    }
    let total = cache.lines.len();
    let viewport = (area.height.saturating_sub(3)).max(1) as usize;
    let max_scroll = total.saturating_sub(viewport);
    state.detail.max_scroll = max_scroll;
    if state.detail.scroll > max_scroll {
        state.detail.scroll = max_scroll;
    }
    let scroll = state.detail.scroll;
    let visible: Vec<Line<'static>> = cache.lines[scroll..(scroll + viewport).min(total)]
        .iter()
        .map(|l| Line::from(l.clone()))
        .collect();
    let tabs = DETAIL_TABS
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if i == state.detail.tab {
                format!("[{t}]")
            } else {
                format!(" {t} ")
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut lines = vec![Line::from(tabs)];
    // relation cursor indicator is rendered in content prefix by scroll? keep simple:
    lines.extend(visible);
    let title = format!("Detail {}/{}", scroll + 1, total.max(1));
    let p = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL).title(title))
        .wrap(Wrap { trim: false });
    frame.render_widget(p, area);
}

fn draw_footer(frame: &mut Frame, state: &AppState, area: Rect) {
    let legend = match state.focus {
        Focus::Search => {
            "Tab results · F1 help · F2 algo · F3 filters · F5 reload · F6 match · Ctrl+R history · Ctrl+Q quit"
        }
        Focus::Results => {
            "↑↓ select · PgUp/PgDn page · Alt+←→ group · Enter detail · F1 help · Ctrl+Q quit"
        }
        Focus::Details => {
            "[ ] tabs · ↑↓ scroll/relation · Enter follow · Alt+←/→ back/fwd · Ctrl+Q quit"
        }
        Focus::Filters => {
            "Tab field · Space toggle · Enter apply/activate · Esc cancel · Ctrl+Q quit"
        }
        Focus::History => "↑↓ select · Enter use · Esc cancel · Ctrl+Q quit",
        Focus::Help => "F1/Esc close · Ctrl+Q quit",
    };
    frame.render_widget(
        Paragraph::new(legend).style(Style::default().fg(Color::DarkGray)),
        area,
    );
}

fn centered(area: Rect, w_pct: u16, h_pct: u16) -> Rect {
    let v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - h_pct) / 2),
            Constraint::Percentage(h_pct),
            Constraint::Percentage((100 - h_pct) / 2),
        ])
        .split(area);
    let h = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - w_pct) / 2),
            Constraint::Percentage(w_pct),
            Constraint::Percentage((100 - w_pct) / 2),
        ])
        .split(v[1]);
    h[1]
}

fn draw_filters(frame: &mut Frame, state: &AppState, area: Rect) {
    let Some(d) = &state.filter_draft else { return };
    let rect = centered(area, 90, 90);
    frame.render_widget(Clear, rect);
    let mut lines: Vec<Line<'static>> = Vec::new();
    for field in 0..FIELD_COUNT {
        let marker = if d.field == field { "▶" } else { " " };
        let value = match field {
            0 => {
                let sel: Vec<String> = d
                    .all_types
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| d.selected_types.contains(&d.all_types[*i]))
                    .map(|(_, t)| t.clone())
                    .collect();
                format!(
                    "{} (↑↓ Space)",
                    if sel.is_empty() {
                        "all".to_owned()
                    } else {
                        sel.join(",")
                    }
                )
            }
            1 => d.domain.text.clone(),
            2 => d.provenance.text.clone(),
            3 => d.min_importance.text.clone(),
            4 => d.min_confidence.text.clone(),
            5 => d.valid_at.text.clone(),
            6 => d
                .exclusions
                .iter()
                .map(|e| {
                    if e.text.is_empty() {
                        "·".to_owned()
                    } else {
                        e.text.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(" | "),
            7 => d.include_features.to_string(),
            8 => d.include_metadata.to_string(),
            9 => sort_label(d.sort).to_owned(),
            10 => d.page_size.text.clone(),
            11..=13 => String::new(),
            _ => String::new(),
        };
        lines.push(Line::from(format!(
            "{marker} {}: {value}",
            field_name(field)
        )));
        if field == 0 {
            // type rows under field when focused/open
            for (i, t) in d.all_types.iter().enumerate().take(14) {
                let check = if d.selected_types.contains(t) {
                    "[x]"
                } else {
                    "[ ]"
                };
                let cur = if i == d.type_cursor { "▶" } else { " " };
                lines.push(Line::from(format!("  {cur}{check} {t}")));
            }
        }
        if field == 6 {
            for (i, e) in d.exclusions.iter().enumerate() {
                let cur = if i == d.exclusion_cursor { "▶" } else { " " };
                lines.push(Line::from(format!("  {cur}excl[{i}]: {}", e.text)));
            }
        }
    }
    if let Some(err) = &d.error {
        lines.push(Line::from(Span::styled(
            format!("error: {err}"),
            Style::default().fg(Color::Red),
        )));
    }
    let p = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Filters (Tab fields, Esc cancel)"),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(p, rect);
}

fn draw_history(frame: &mut Frame, state: &AppState, area: Rect) {
    let rect = centered(area, 70, 60);
    frame.render_widget(Clear, rect);
    let mut lines = vec![Line::from("History (Enter fills + submits, Esc cancels)")];
    if state.history.is_empty() {
        lines.push(Line::from("(no queries yet)"));
    }
    for (i, q) in state.history.iter().enumerate() {
        let marker = if i == state.history_cursor {
            "▶"
        } else {
            " "
        };
        lines.push(Line::from(format!("{marker} {q}")));
    }
    let p = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL).title("History"))
        .wrap(Wrap { trim: false });
    frame.render_widget(p, rect);
}

pub const HELP_LINES: [&str; 28] = [
    "Keyboard:",
    "Global: Ctrl+C / Ctrl+Q quit, F1 help (toggle), Esc close modal / back to Search",
    "Search: type text (q is text), Enter submit, Up/Down history recall (no submit)",
    "  Left/Right/Home/End/Backspace/Delete edit, paste inserts text (newlines -> space)",
    "Focus: Tab / Shift+Tab cycle Search -> Results -> Details (modal traps Tab)",
    "  F2 algorithm Hybrid->BM25->Fuzzy, F3 filters, F4 details/score, F5 reload,",
    "  F6 match Ranked->Any->All->Phrase->ExactId, F7 add group, F8 remove/clear group,",
    "  Ctrl+R history, / focus search (outside text), ? help (outside text), q quit (outside text)",
    "Results: Up/Down select, Home/End first/last, Enter details, PgUp/PgDn page,",
    "  Alt+Left/Right previous/next query group",
    "Details: [ ] previous/next tab (7 tabs), Up/Down scroll or select relation,",
    "  PgUp/PgDn scroll, Home/End top/bottom, Enter follow relation,",
    "  Backspace / Alt+Left back, Alt+Right forward",
    "Filters modal: Tab fields in order types,domain,provenance,min importance,",
    "  min confidence,valid-at,exclusions,include features,include metadata,sort,",
    "  page size,Apply,Cancel,Reset. Space toggles, Left/Right select fields,",
    "  Insert adds exclusion, Ctrl+D removes exclusion, Enter activates button.",
    "History modal: Up/Down select, Enter fills active query and submits, Esc cancels.",
    "Scores: ranked score is an integer relevance score (not probability/confidence).",
    "Browse / followed unscored nodes show Score N/A. Confidence is metadata only.",
    "Freshness: background metadata check ~1s, full verification <=30s, F5 forces full check.",
    "Reload failure keeps the last snapshot marked STALE; F5 retries.",
    "Pages: one page per group (limit rows), invalidated lazily on option/snapshot change.",
    "Read-only: TUI never writes the graph, logs searches, or edits nodes.",
    "",
    "Press F1 or Esc to close.",
    "",
    "",
];

fn draw_help(frame: &mut Frame, state: &AppState, area: Rect) {
    let _ = state;
    let rect = centered(area, 92, 92);
    frame.render_widget(Clear, rect);
    let lines: Vec<Line<'static>> = HELP_LINES.iter().map(|l| Line::from(*l)).collect();
    let p = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL).title("Help"))
        .wrap(Wrap { trim: false });
    frame.render_widget(p, rect);
}

#[cfg(test)]
mod tests {
    use super::*;
    use kg::GraphFile;
    use kg::search::{ExplainLevel, SearchOptions, SnapshotView};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn sample_state() -> AppState {
        let mut g = GraphFile::new("t");
        g.nodes.push(kg::Node {
            id: "concept:alpha".into(),
            r#type: "Concept".into(),
            name: "Alpha query node".into(),
            properties: kg::NodeProperties {
                description: "query description".into(),
                key_facts: (0..9).map(|i| format!("fact {i}")).collect(),
                ..Default::default()
            },
            source_files: vec!["a.rs".into()],
        });
        let view = Arc::new(SnapshotView::build(PathBuf::from("/tmp/t.kg"), g));
        let opts = SearchOptions {
            limit: 20,
            explain: ExplainLevel::Summary,
            ..Default::default()
        };
        let mut st = AppState::new("t".into(), opts, vec!["query".into()]);
        st.snapshot = Some(view);
        st.snapshot_status = SnapshotStatus::Current;
        st.backend_label = "kg".into();
        st
    }

    fn buffer_text(w: u16, h: u16, st: &mut AppState) -> String {
        let backend = TestBackend::new(w, h);
        let mut term = Terminal::new(backend).unwrap();
        let mut cache = DetailCache::default();
        term.draw(|f| draw(f, st, &mut cache)).unwrap();
        let buf = term.backend().buffer().clone();
        let mut out = String::new();
        for y in 0..h {
            for x in 0..w {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn renders_at_four_sizes_without_panic() {
        for (w, h) in [(120u16, 40u16), (80, 24), (40, 12), (20, 8)] {
            let mut st = sample_state();
            let text = buffer_text(w, h, &mut st);
            assert!(text.contains("kg-tui"), "size {w}x{h}");
            assert!(text.contains("Search"), "size {w}x{h}");
        }
    }

    #[test]
    fn wide_shows_results_and_detail_panes() {
        let mut st = sample_state();
        let text = buffer_text(120, 40, &mut st);
        assert!(text.contains("Results"));
        assert!(text.contains("Detail"));
    }

    #[test]
    fn tiny_size_still_quittable_text_present() {
        let mut st = sample_state();
        st.focus = Focus::Help;
        let text = buffer_text(20, 8, &mut st);
        assert!(text.contains("Help"));
    }
}
