//! kg-tui entry, event loop and key mapping (bin-local, outside library).

pub mod detail;
pub mod input;
pub mod search_ui;
pub mod state;
pub mod terminal;
pub mod view;
pub mod worker;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use clap::{Parser, ValueEnum};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use kg::output::FindMode;
use kg::search::{ExplainLevel, MatchMode, SearchOptions};

use detail::relation_targets;
use input::TextEdit;
use search_ui::{FilterDraft, next_match, next_mode};
use state::{AppState, Effect, Focus, GroupStatus, MAX_DRAFT_BYTES, SCORE_TAB};
use terminal::{CrosstermOps, TerminalGuard};
use view::DetailCache;
use worker::WorkerHandle;

#[derive(Debug, Parser)]
#[command(
    name = "kg-tui",
    about = "Interactive graph browser (async search)",
    version
)]
pub struct Args {
    /// Graph name or explicit path (.kg / .json / .db)
    pub graph: String,
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
    #[arg(long, value_enum, default_value_t = ModeArg::Hybrid)]
    pub mode: ModeArg,
    #[arg(long, value_enum)]
    pub r#match: Option<MatchArg>,
    /// Include nodes of type Feature (hidden by default)
    #[arg(long)]
    pub include_features: bool,
    /// Explicitly exclude Feature nodes (conflicts with --include-features)
    #[arg(long, conflicts_with = "include_features")]
    pub exclude_features: bool,
    #[arg(long)]
    pub include_metadata: bool,
    /// Initial query group text (repeatable, max 10)
    #[arg(long = "query")]
    pub queries: Vec<String>,
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum ModeArg {
    Fuzzy,
    Bm25,
    Hybrid,
}

impl ModeArg {
    pub fn to_mode(self) -> FindMode {
        match self {
            ModeArg::Fuzzy => FindMode::Fuzzy,
            ModeArg::Bm25 => FindMode::Bm25,
            ModeArg::Hybrid => FindMode::Hybrid,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum MatchArg {
    Ranked,
    Any,
    All,
    Phrase,
    #[value(name = "exact-id")]
    ExactId,
    Agent,
}

impl MatchArg {
    pub fn to_match(self) -> MatchMode {
        match self {
            MatchArg::Ranked => MatchMode::Ranked,
            MatchArg::Any => MatchMode::Any,
            MatchArg::All => MatchMode::All,
            MatchArg::Phrase => MatchMode::Phrase,
            MatchArg::ExactId => MatchMode::ExactId,
            MatchArg::Agent => MatchMode::Agent,
        }
    }
}

pub fn validate_args(args: &Args) -> Result<SearchOptions, String> {
    if !(1..=1000).contains(&args.limit) {
        return Err(format!("--limit must be 1..=1000 (got {})", args.limit));
    }
    if args.queries.len() > 10 {
        return Err(format!(
            "at most 10 --query groups (got {})",
            args.queries.len()
        ));
    }
    for q in &args.queries {
        if q.len() > MAX_DRAFT_BYTES {
            return Err(format!("--query exceeds {MAX_DRAFT_BYTES} bytes"));
        }
    }
    Ok(SearchOptions {
        mode: args.mode.to_mode(),
        match_mode: args.r#match.map(|m| m.to_match()).unwrap_or_default(),
        limit: args.limit,
        include_features: args.include_features,
        include_metadata: args.include_metadata,
        explain: ExplainLevel::Summary,
        ..Default::default()
    })
}

fn now_ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

struct Runtime {
    worker: WorkerHandle,
    cwd: PathBuf,
    graph: String,
    force_legacy: bool,
}

impl Runtime {
    fn dispatch(&mut self, effects: Vec<Effect>, state: &mut AppState) {
        for effect in effects {
            match effect {
                Effect::RestartWorker { .. } => {
                    // Replace the failed worker; queued reload follows.
                    let old = std::mem::replace(
                        &mut self.worker,
                        worker::spawn(self.cwd.clone(), self.graph.clone(), self.force_legacy),
                    );
                    old.detach();
                    // worker_failed cleared when ReloadReady accepted; send reload now
                    let generation = state.reload_generation;
                    let _ = self.worker.send_effect(&Effect::Reload { generation });
                }
                other => {
                    if !self.worker.send_effect(&other) {
                        state.status_message = Some("worker disconnected (F5 restarts)".to_owned());
                        state.worker_failed = true;
                    }
                }
            }
        }
    }
    fn has_pending(&self, state: &AppState) -> bool {
        state.reload_in_flight.is_some()
            || state
                .groups
                .iter()
                .any(|g| g.status == GroupStatus::Pending)
    }
}

fn sync_detail(state: &mut AppState) {
    if state.detail.selected_id.is_none() {
        state.detail.selected_id = state.active_group().and_then(|g| g.selected_id.clone());
    }
}

fn enter_details(state: &mut AppState, start: Instant, rt: &mut Runtime) {
    sync_detail(state);
    state.focus = Focus::Details;
    if state.detail.tab == SCORE_TAB {
        let fx = state.request_explain_if_needed();
        rt.dispatch(fx, state);
    }
    let _ = start;
}

/// Edit active draft through a TextEdit reconstructed from group state.
/// Returns true if draft changed.
fn apply_edit(state: &mut AppState, f: impl FnOnce(&mut TextEdit) -> bool, now: u64) -> bool {
    let Some(g) = state.active_group() else {
        return false;
    };
    let mut te = TextEdit {
        text: g.draft.clone(),
        cursor: g.cursor_byte.min(g.draft.len()),
    };
    if !f(&mut te) {
        return false;
    }
    if let Some(g) = state.active_group_mut() {
        g.draft = te.text;
        g.cursor_byte = te.cursor;
    }
    state.history_recall = None;
    state.touch_edit(state.active_group_id, now);
    true
}

fn history_recall(state: &mut AppState, delta: i32, now: u64) {
    if state.history.is_empty() {
        return;
    }
    let cur = state.history_recall.unwrap_or(state.history.len());
    let next = if delta < 0 {
        cur.saturating_sub(1)
    } else {
        (cur + 1).min(state.history.len())
    };
    if state.history_recall.is_none() && delta < 0 {
        state.recall_stash = state.active_group().map(|g| g.draft.clone());
    }
    state.history_recall = Some(next);
    let text = if next >= state.history.len() {
        state.recall_stash.clone().unwrap_or_default()
    } else {
        state.history[next].clone()
    };
    if let Some(g) = state.active_group_mut() {
        g.draft = text.clone();
        g.cursor_byte = text.len();
    }
    state.touch_edit(state.active_group_id, now);
}

pub fn run(args: Args) -> i32 {
    let options = match validate_args(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("kg-tui: {e}");
            return 2;
        }
    };
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let graph = args.graph.clone();
    let mut state = AppState::new(graph.clone(), options, args.queries.clone());
    let start = Instant::now();
    let mut rt = Runtime {
        worker: worker::spawn(cwd.clone(), graph.clone(), false),
        cwd: cwd.clone(),
        graph: graph.clone(),
        force_legacy: false,
    };
    let mut cache = DetailCache::default();

    let effects = state.request_reload(now_ms(start));
    rt.dispatch(effects, &mut state);

    let mut guard = TerminalGuard::new(CrosstermOps::new(std::io::stdout()));
    if let Err(e) = guard.setup() {
        eprintln!("kg-tui: terminal setup failed: {e}");
        return 1;
    }
    let result = run_loop(&mut guard, &mut state, &mut rt, &mut cache, start);
    // Restore terminal before any worker wait (detach is non-blocking).
    let restore_result = guard.restore();
    rt.worker.detach();
    if let Err(e) = result {
        eprintln!("kg-tui: {e}");
        return 1;
    }
    if let Err(e) = restore_result {
        eprintln!("kg-tui: terminal restore failed: {e}");
        return 1;
    }
    0
}

fn run_loop(
    guard: &mut TerminalGuard<CrosstermOps<std::io::Stdout>>,
    state: &mut AppState,
    rt: &mut Runtime,
    cache: &mut DetailCache,
    start: Instant,
) -> Result<(), String> {
    let backend = CrosstermBackend::new(guard.ops().writer());
    let mut terminal = Terminal::new(backend).map_err(|e| e.to_string())?;
    let mut dirty = true;

    while !state.quit {
        if dirty {
            terminal
                .draw(|f| view::draw(f, state, cache))
                .map_err(|e| e.to_string())?;
            dirty = false;
        }
        // drain worker messages
        while let Ok(msg) = rt.worker.from_worker.try_recv() {
            let fx = state.handle_worker_msg(msg, now_ms(start));
            rt.dispatch(fx, state);
            dirty = true;
        }
        let fx = state.tick(now_ms(start));
        if !fx.is_empty() {
            rt.dispatch(fx, state);
            dirty = true;
        }
        let timeout = if rt.has_pending(state) || dirty {
            Duration::from_millis(20)
        } else {
            Duration::from_millis(100)
        };
        if event::poll(timeout).map_err(|e| e.to_string())? {
            let ev = event::read().map_err(|e| e.to_string())?;
            match ev {
                Event::Key(key) => {
                    if key.kind == KeyEventKind::Release {
                        continue;
                    }
                    handle_key(key, state, rt, start);
                    dirty = true;
                }
                Event::Paste(text) => {
                    handle_paste(&text, state, rt, start);
                    dirty = true;
                }
                Event::Resize(_, _) => {
                    dirty = true;
                }
                _ => {}
            }
        }
        // Score tab lazy evidence (selection/tab changes go through handle_key
        // or accept_search; poll here as a safety net after messages arrive).
        if state.focus == Focus::Details && state.detail.tab == SCORE_TAB {
            let fx = state.request_explain_if_needed();
            if !fx.is_empty() {
                rt.dispatch(fx, state);
                dirty = true;
            }
        }
    }
    Ok(())
}

fn handle_paste(text: &str, state: &mut AppState, rt: &mut Runtime, start: Instant) {
    let clean: String = text
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    match state.focus {
        Focus::Filters => {
            if let Some(d) = &mut state.filter_draft {
                d.insert_text(&clean);
            }
        }
        Focus::Search => {
            let now = now_ms(start);
            if apply_edit(state, |te| te.insert(&clean, MAX_DRAFT_BYTES), now) {
                let fx = state.tick(now);
                rt.dispatch(fx, state);
            } else {
                state.status_message = Some(format!("input exceeds {MAX_DRAFT_BYTES} bytes"));
            }
        }
        _ => {}
    }
}

fn open_filters(state: &mut AppState) {
    state.focus_before_modal = state.focus;
    let baseline = state.initial_options.clone();
    state.filter_draft = Some(FilterDraft::from_options(
        &state.options,
        &state.graph_types.clone(),
        &baseline,
    ));
    state.focus = Focus::Filters;
}

fn open_help(state: &mut AppState) {
    if state.focus != Focus::Help {
        state.focus_before_modal = state.focus;
    }
    state.focus = Focus::Help;
}

fn close_modal(state: &mut AppState) {
    state.focus = state.focus_before_modal;
    if state.focus.is_modal() {
        state.focus = Focus::Search;
    }
    state.filter_draft = None;
}

fn cycle_focus(state: &mut AppState, forward: bool) {
    let order = [Focus::Search, Focus::Results, Focus::Details];
    let cur = order.iter().position(|f| *f == state.focus).unwrap_or(0) as i32;
    let n = order.len() as i32;
    let idx = (if forward { cur + 1 } else { cur - 1 }).rem_euclid(n) as usize;
    state.focus = order[idx];
    if state.focus == Focus::Details {
        sync_detail(state);
    }
}

#[allow(clippy::too_many_lines)]
fn handle_key(key: KeyEvent, state: &mut AppState, rt: &mut Runtime, start: Instant) {
    let now = now_ms(start);
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);

    // Global quit
    if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('q')) {
        state.quit = true;
        return;
    }
    // F1 help toggle (works in modals too)
    if key.code == KeyCode::F(1) {
        if state.focus == Focus::Help {
            close_modal(state);
        } else {
            open_help(state);
        }
        return;
    }

    match state.focus {
        Focus::Filters => {
            if key.code == KeyCode::Esc {
                state.filter_draft = None;
                close_modal(state);
                return;
            }
            let Some(draft) = state.filter_draft.take() else {
                state.focus = Focus::Search;
                return;
            };
            let mut draft = draft;
            match draft.handle_key(key) {
                Some(true) => match draft.apply_to(&state.options.clone()) {
                    Ok(new_options) => {
                        state.options = new_options;
                        state.filter_draft = None;
                        close_modal(state);
                        let fx = state.apply_options_changed(now);
                        rt.dispatch(fx, state);
                    }
                    Err(e) => {
                        draft.error = Some(e);
                        state.filter_draft = Some(draft);
                    }
                },
                Some(false) => {
                    state.filter_draft = None;
                    close_modal(state);
                }
                None => {
                    state.filter_draft = Some(draft);
                }
            }
            return;
        }
        Focus::History => {
            match key.code {
                KeyCode::Esc => close_modal(state),
                KeyCode::Up => {
                    state.history_cursor = state.history_cursor.saturating_sub(1);
                }
                KeyCode::Down => {
                    if state.history_cursor + 1 < state.history.len() {
                        state.history_cursor += 1;
                    }
                }
                KeyCode::Enter => {
                    if let Some(q) = state.history.get(state.history_cursor).cloned() {
                        if let Some(g) = state.active_group_mut() {
                            g.draft = q.clone();
                            g.cursor_byte = q.len();
                        }
                        state.touch_edit(state.active_group_id, now);
                        close_modal(state);
                        state.focus = Focus::Search;
                        let fx = state.submit_active(now);
                        rt.dispatch(fx, state);
                    } else {
                        close_modal(state);
                    }
                }
                _ => {}
            }
            return;
        }
        Focus::Help => {
            if key.code == KeyCode::Esc {
                close_modal(state);
            }
            return;
        }
        _ => {}
    }

    // Global function keys (non-modal)
    match key.code {
        KeyCode::F(2) => {
            state.options.mode = next_mode(state.options.mode);
            let fx = state.apply_options_changed(now);
            rt.dispatch(fx, state);
            return;
        }
        KeyCode::F(3) => {
            open_filters(state);
            return;
        }
        KeyCode::F(4) => {
            state.detail.tab = SCORE_TAB;
            enter_details(state, start, rt);
            return;
        }
        KeyCode::F(5) => {
            let fx = state.request_reload(now);
            rt.dispatch(fx, state);
            return;
        }
        KeyCode::F(6) => {
            state.options.match_mode = next_match(state.options.match_mode);
            let fx = state.apply_options_changed(now);
            rt.dispatch(fx, state);
            return;
        }
        KeyCode::F(7) => {
            let _ = state.add_group(now);
            return;
        }
        KeyCode::F(8) => {
            let fx = state.remove_active_group(now);
            rt.dispatch(fx, state);
            return;
        }
        KeyCode::Esc => {
            match state.focus {
                Focus::Results | Focus::Details => state.focus = Focus::Search,
                Focus::Search => {
                    if let Some(g) = state.active_group_mut() {
                        g.draft.clear();
                        g.cursor_byte = 0;
                    }
                    state.touch_edit(state.active_group_id, now);
                    let fx = state.dispatch_active_now(now);
                    rt.dispatch(fx, state);
                }
                _ => {}
            }
            return;
        }
        KeyCode::Tab => {
            cycle_focus(state, !key.modifiers.contains(KeyModifiers::SHIFT));
            return;
        }
        KeyCode::BackTab => {
            cycle_focus(state, false);
            return;
        }
        KeyCode::Char('r') if ctrl => {
            state.focus_before_modal = state.focus;
            state.history_cursor = 0;
            state.focus = Focus::History;
            return;
        }
        _ => {}
    }

    match state.focus {
        Focus::Search => handle_search_key(key, state, rt, start),
        Focus::Results => handle_results_key(key, state, rt, start),
        Focus::Details => handle_detail_key(key, state, rt, start),
        _ => {}
    }
}

fn handle_search_key(key: KeyEvent, state: &mut AppState, rt: &mut Runtime, start: Instant) {
    let now = now_ms(start);
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return;
    }
    let changed = match key.code {
        KeyCode::Char(ch) => {
            apply_edit(state, |te| te.insert(&ch.to_string(), MAX_DRAFT_BYTES), now)
        }
        KeyCode::Backspace => apply_edit(state, |te| te.backspace(), now),
        KeyCode::Delete => apply_edit(state, |te| te.delete(), now),
        KeyCode::Left => {
            if let Some(g) = state.active_group_mut() {
                let mut te = TextEdit {
                    text: g.draft.clone(),
                    cursor: g.cursor_byte,
                };
                te.move_left();
                g.cursor_byte = te.cursor;
            }
            false
        }
        KeyCode::Right => {
            if let Some(g) = state.active_group_mut() {
                let mut te = TextEdit {
                    text: g.draft.clone(),
                    cursor: g.cursor_byte,
                };
                te.move_right();
                g.cursor_byte = te.cursor;
            }
            false
        }
        KeyCode::Home => {
            if let Some(g) = state.active_group_mut() {
                g.cursor_byte = 0;
            }
            false
        }
        KeyCode::End => {
            if let Some(g) = state.active_group_mut() {
                g.cursor_byte = g.draft.len();
            }
            false
        }
        KeyCode::Up => {
            history_recall(state, -1, now);
            false
        }
        KeyCode::Down => {
            history_recall(state, 1, now);
            false
        }
        KeyCode::Enter => {
            let fx = state.submit_active(now);
            rt.dispatch(fx, state);
            return;
        }
        _ => false,
    };
    if changed {
        let fx = state.tick(now);
        rt.dispatch(fx, state);
    } else if matches!(key.code, KeyCode::Char(_))
        && state
            .active_group()
            .is_some_and(|g| g.draft.len() >= MAX_DRAFT_BYTES)
    {
        state.status_message = Some(format!("input exceeds {MAX_DRAFT_BYTES} bytes"));
    }
}

fn handle_results_key(key: KeyEvent, state: &mut AppState, rt: &mut Runtime, start: Instant) {
    let now = now_ms(start);
    let page_len = state
        .active_group()
        .and_then(|g| g.page.as_ref())
        .map(|p| p.hits.len())
        .unwrap_or(0);
    let cur = state.selected_index().unwrap_or(0);
    match key.code {
        KeyCode::Char('q') if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            state.quit = true;
        }
        KeyCode::Char('/') => state.focus = Focus::Search,
        KeyCode::Char('?') => open_help(state),
        KeyCode::Up => {
            if page_len > 0 {
                state.set_selected_index(cur.saturating_sub(1));
            }
        }
        KeyCode::Down => {
            if page_len > 0 {
                state.set_selected_index((cur + 1).min(page_len - 1));
            }
        }
        KeyCode::Home => state.set_selected_index(0),
        KeyCode::End => {
            if page_len > 0 {
                state.set_selected_index(page_len - 1);
            }
        }
        KeyCode::Enter => enter_details(state, start, rt),
        KeyCode::PageUp => {
            let fx = state.page_move(-1, now);
            rt.dispatch(fx, state);
        }
        KeyCode::PageDown => {
            let fx = state.page_move(1, now);
            rt.dispatch(fx, state);
        }
        KeyCode::Left if key.modifiers.contains(KeyModifiers::ALT) => {
            let fx = state.switch_group(-1, now);
            rt.dispatch(fx, state);
        }
        KeyCode::Right if key.modifiers.contains(KeyModifiers::ALT) => {
            let fx = state.switch_group(1, now);
            rt.dispatch(fx, state);
        }
        _ => {}
    }
}

fn handle_detail_key(key: KeyEvent, state: &mut AppState, rt: &mut Runtime, start: Instant) {
    let now = now_ms(start);
    sync_detail(state);
    match key.code {
        KeyCode::Char('q') if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            state.quit = true;
        }
        KeyCode::Char('/') => state.focus = Focus::Search,
        KeyCode::Char('?') => open_help(state),
        KeyCode::Char('[') => {
            state.detail.tab = (state.detail.tab + 6) % 7;
            state.detail.scroll = 0;
            if state.detail.tab == SCORE_TAB {
                let fx = state.request_explain_if_needed();
                rt.dispatch(fx, state);
            }
        }
        KeyCode::Char(']') => {
            state.detail.tab = (state.detail.tab + 1) % 7;
            state.detail.scroll = 0;
            if state.detail.tab == SCORE_TAB {
                let fx = state.request_explain_if_needed();
                rt.dispatch(fx, state);
            }
        }
        KeyCode::Up => {
            if state.detail.tab == 2 {
                state.detail.relation_cursor = state.detail.relation_cursor.saturating_sub(1);
            } else {
                state.detail.scroll = state.detail.scroll.saturating_sub(1);
            }
        }
        KeyCode::Down => {
            if state.detail.tab == 2 {
                let max = state.detail.relation_count.saturating_sub(1);
                state.detail.relation_cursor = (state.detail.relation_cursor + 1).min(max);
            } else {
                state.detail.scroll = (state.detail.scroll + 1).min(state.detail.max_scroll);
            }
        }
        KeyCode::PageUp => {
            state.detail.scroll = state.detail.scroll.saturating_sub(10);
        }
        KeyCode::PageDown => {
            state.detail.scroll = (state.detail.scroll + 10).min(state.detail.max_scroll);
        }
        KeyCode::Home => state.detail.scroll = 0,
        KeyCode::End => state.detail.scroll = state.detail.max_scroll,
        KeyCode::Enter => {
            if state.detail.tab == 2
                && let (Some(view), Some(node_id)) =
                    (state.snapshot.clone(), state.detail.selected_id.clone())
            {
                let targets = relation_targets(&view, &node_id);
                if let Some(t) = targets.get(state.detail.relation_cursor).cloned() {
                    state.follow_relation(&t);
                }
            }
        }
        KeyCode::Backspace => {
            state.detail_back();
        }
        KeyCode::Left if key.modifiers.contains(KeyModifiers::ALT) => {
            state.detail_back();
        }
        KeyCode::Right if key.modifiers.contains(KeyModifiers::ALT) => {
            state.detail_forward();
        }
        _ => {}
    }
    let _ = now;
}

pub fn main_entry() -> i32 {
    let args = <Args as clap::Parser>::parse();
    run(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_limit_bounds() {
        let args = Args {
            graph: "g".into(),
            limit: 0,
            mode: ModeArg::Hybrid,
            r#match: None,
            include_features: false,
            exclude_features: false,
            include_metadata: false,
            queries: vec![],
        };
        assert!(validate_args(&args).is_err());
    }

    #[test]
    fn validate_defaults_hybrid_summary_20() {
        let args = Args {
            graph: "g".into(),
            limit: 20,
            mode: ModeArg::Hybrid,
            r#match: None,
            include_features: false,
            exclude_features: false,
            include_metadata: false,
            queries: vec![],
        };
        let o = validate_args(&args).unwrap();
        assert!(matches!(o.mode, FindMode::Hybrid));
        assert_eq!(o.limit, 20);
        assert_eq!(o.explain, ExplainLevel::Summary);
    }
}
