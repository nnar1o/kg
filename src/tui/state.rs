//! Pure application state and reducer (design 12.1 contract).
//! No terminal I/O, no sleeps: time is passed in as `now_ms` (fake clock tests).

use std::sync::Arc;

use kg::search::{
    HitExplanation, SearchOptions, SearchPage, SearchWarning, SnapshotId, SnapshotView,
};

use super::search_ui::FilterDraft;

pub const MAX_GROUPS: usize = 10;
pub const MAX_DRAFT_BYTES: usize = 4096;
pub const MAX_HISTORY: usize = 50;
pub const MAX_RELATION_HISTORY: usize = 100;
pub const DEBOUNCE_MS: u64 = 200;
pub const DETAIL_TABS: [&str; 7] = [
    "Overview",
    "Facts",
    "Relations",
    "Notes",
    "Sources",
    "Metadata",
    "Score",
];
pub const SCORE_TAB: usize = 6;
pub const RELATIONS_TAB: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Search,
    Results,
    Details,
    Filters,
    History,
    Help,
}

impl Focus {
    pub fn is_modal(self) -> bool {
        matches!(self, Focus::Filters | Focus::History | Focus::Help)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotStatus {
    Loading,
    Current,
    Reloading,
    Stale,
    Error,
}

impl SnapshotStatus {
    pub fn label(self) -> &'static str {
        match self {
            SnapshotStatus::Loading => "LOADING",
            SnapshotStatus::Current => "CURRENT",
            SnapshotStatus::Reloading => "RELOADING",
            SnapshotStatus::Stale => "STALE",
            SnapshotStatus::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupStatus {
    Dirty,
    Pending,
    Ready,
    Error,
    Empty,
}

/// Identity of one evaluated page. Results/messages are accepted only when
/// their key equals the group's current key and the snapshot is Current.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageKey {
    pub snapshot: SnapshotId,
    pub options_epoch: u64,
    pub group_id: u64,
    pub revision: u64,
    pub offset: usize,
}

#[derive(Debug, Clone)]
pub struct QueryGroup {
    pub id: u64,
    pub revision: u64,
    pub draft: String,
    pub cursor_byte: usize,
    pub offset: usize,
    pub page: Option<Arc<SearchPage>>,
    pub page_key: Option<PageKey>,
    pub status: GroupStatus,
    pub selected_id: Option<String>,
    pub dirty_since_ms: u64,
    pub last_eval_ms: Option<u64>,
    pub warnings: Vec<SearchWarning>,
}

impl QueryGroup {
    pub fn new(id: u64, draft: String) -> Self {
        Self {
            id,
            revision: 0,
            cursor_byte: draft.len(),
            draft,
            offset: 0,
            page: None,
            page_key: None,
            status: GroupStatus::Dirty,
            selected_id: None,
            dirty_since_ms: 0,
            last_eval_ms: None,
            warnings: Vec::new(),
        }
    }
    pub fn current_key(&self, snapshot: &SnapshotId, epoch: u64) -> PageKey {
        PageKey {
            snapshot: snapshot.clone(),
            options_epoch: epoch,
            group_id: self.id,
            revision: self.revision,
            offset: self.offset,
        }
    }
    pub fn page_is_current(&self, snapshot: Option<&SnapshotId>, epoch: u64) -> bool {
        let Some(snapshot) = snapshot else {
            return false;
        };
        self.page.is_some() && self.page_key.as_ref() == Some(&self.current_key(snapshot, epoch))
    }
    pub fn is_blank(&self) -> bool {
        self.draft.trim().is_empty()
    }
}

#[derive(Clone)]
pub enum WorkerMsg {
    SearchReady {
        key: PageKey,
        page: Arc<SearchPage>,
        warnings: Vec<SearchWarning>,
        elapsed_ms: u64,
    },
    SearchFailed {
        key: PageKey,
        error: String,
    },
    ExplainReady {
        key: PageKey,
        node_id: String,
        generation: u64,
        explanation: Box<HitExplanation>,
    },
    ExplainFailed {
        key: PageKey,
        node_id: String,
        generation: u64,
        error: String,
    },
    ReloadReady {
        generation: u64,
        view: Arc<SnapshotView>,
        unchanged: bool,
        backend: String,
    },
    ReloadFailed {
        generation: u64,
        error: String,
    },
    ChangeDetected {
        snapshot: SnapshotId,
    },
    WorkerFailed {
        error: String,
    },
}

#[derive(Debug, Clone)]
pub enum Effect {
    Search {
        key: PageKey,
        text: String,
        options: SearchOptions,
        offset: usize,
        browse: bool,
    },
    Explain {
        key: PageKey,
        node_id: String,
        generation: u64,
        page: Arc<SearchPage>,
    },
    Reload {
        generation: u64,
    },
    RestartWorker {
        generation: u64,
    },
}

#[derive(Debug, Clone)]
pub enum ExplainState {
    Loading,
    Ready(HitExplanation),
    Failed(String),
}

#[derive(Clone)]
pub struct ExplanationSlot {
    pub key: PageKey,
    pub node_id: String,
    pub generation: u64,
    pub state: ExplainState,
}

#[derive(Debug, Clone, Default)]
pub struct DetailState {
    pub selected_id: Option<String>,
    pub tab: usize,
    pub scroll: usize,
    pub relation_cursor: usize,
    pub back: Vec<String>,
    pub forward: Vec<String>,
    // render-maintained viewport facts (clamped by view each frame)
    pub max_scroll: usize,
    pub relation_count: usize,
}

pub struct AppState {
    pub graph_label: String,
    pub backend_label: String,
    pub focus: Focus,
    pub focus_before_modal: Focus,
    pub snapshot: Option<Arc<SnapshotView>>,
    pub snapshot_status: SnapshotStatus,
    pub snapshot_error: Option<String>,
    pub reload_generation: u64,
    pub reload_in_flight: Option<u64>,
    pub options: SearchOptions,
    pub initial_options: SearchOptions,
    pub options_epoch: u64,
    pub groups: Vec<QueryGroup>,
    pub active_group_id: u64,
    pub next_group_id: u64,
    pub history: Vec<String>,
    pub history_recall: Option<usize>,
    pub recall_stash: Option<String>,
    pub history_cursor: usize,
    pub detail: DetailState,
    pub explanation: Option<ExplanationSlot>,
    pub explanation_generation: u64,
    pub filter_draft: Option<FilterDraft>,
    pub graph_types: Vec<String>,
    pub status_message: Option<String>,
    pub worker_failed: bool,
    pub quit: bool,
}

impl AppState {
    pub fn new(graph_label: String, options: SearchOptions, initial_drafts: Vec<String>) -> Self {
        let mut drafts = initial_drafts;
        if drafts.is_empty() {
            drafts.push(String::new());
        }
        drafts.truncate(MAX_GROUPS);
        let mut groups = Vec::new();
        for (i, draft) in drafts.into_iter().enumerate() {
            let mut g = QueryGroup::new(i as u64 + 1, draft);
            if g.is_blank() {
                g.status = GroupStatus::Dirty;
            }
            groups.push(g);
        }
        let active = groups[0].id;
        let next = groups.len() as u64 + 1;
        Self {
            graph_label,
            backend_label: String::new(),
            focus: Focus::Search,
            focus_before_modal: Focus::Search,
            snapshot: None,
            snapshot_status: SnapshotStatus::Loading,
            snapshot_error: None,
            reload_generation: 0,
            reload_in_flight: None,
            initial_options: options.clone(),
            options,
            options_epoch: 0,
            groups,
            active_group_id: active,
            next_group_id: next,
            history: Vec::new(),
            history_recall: None,
            recall_stash: None,
            history_cursor: 0,
            detail: DetailState::default(),
            explanation: None,
            explanation_generation: 0,
            filter_draft: None,
            graph_types: Vec::new(),
            status_message: None,
            worker_failed: false,
            quit: false,
        }
    }

    pub fn active_index(&self) -> Option<usize> {
        self.groups
            .iter()
            .position(|g| g.id == self.active_group_id)
    }
    pub fn active_group(&self) -> Option<&QueryGroup> {
        self.groups.iter().find(|g| g.id == self.active_group_id)
    }
    pub fn active_group_mut(&mut self) -> Option<&mut QueryGroup> {
        let id = self.active_group_id;
        self.groups.iter_mut().find(|g| g.id == id)
    }
    pub fn group_mut(&mut self, id: u64) -> Option<&mut QueryGroup> {
        self.groups.iter_mut().find(|g| g.id == id)
    }
    pub fn snapshot_id(&self) -> Option<SnapshotId> {
        self.snapshot.as_ref().map(|s| s.id().clone())
    }
    pub fn is_sole_group(&self) -> bool {
        self.groups.len() == 1
    }

    pub fn current_key(&self, group_id: u64) -> Option<PageKey> {
        let snapshot = self.snapshot_id()?;
        let group = self.groups.iter().find(|g| g.id == group_id)?;
        Some(group.current_key(&snapshot, self.options_epoch))
    }

    pub fn invalidate_explanation(&mut self) {
        self.explanation_generation += 1;
        self.explanation = None;
    }

    fn refresh_graph_types(&mut self) {
        let Some(view) = &self.snapshot else {
            self.graph_types.clear();
            return;
        };
        let mut types: Vec<String> = Vec::new();
        for node in &view.graph().nodes {
            if !types.contains(&node.r#type) {
                types.push(node.r#type.clone());
            }
        }
        types.sort();
        self.graph_types = types;
    }

    /// Mark a group edited: bump only its revision, reset offset, dirty it.
    pub fn touch_edit(&mut self, group_id: u64, now_ms: u64) {
        let sole = self.is_sole_group();
        let Some(g) = self.group_mut(group_id) else {
            return;
        };
        g.revision += 1;
        g.offset = 0;
        g.dirty_since_ms = now_ms;
        g.status = if g.is_blank() && !sole {
            GroupStatus::Empty
        } else {
            GroupStatus::Dirty
        };
        if self
            .explanation
            .as_ref()
            .is_some_and(|e| e.key.group_id == group_id)
        {
            self.invalidate_explanation();
        }
    }

    fn empty_status(&self, group: &QueryGroup) -> GroupStatus {
        if group.is_blank() && !self.is_sole_group() {
            GroupStatus::Empty
        } else {
            GroupStatus::Dirty
        }
    }

    /// Build a search effect for a group if it should be evaluated now.
    fn make_effect(&mut self, group_id: u64, now_ms: u64) -> Vec<Effect> {
        if self.worker_failed || self.reload_in_flight.is_some() {
            return Vec::new();
        }
        if self.snapshot_status != SnapshotStatus::Current {
            return Vec::new();
        }
        let Some(snapshot) = self.snapshot_id() else {
            return Vec::new();
        };
        let sole = self.is_sole_group();
        let epoch = self.options_epoch;
        let options_clone = self.options.clone();
        let Some(g) = self.group_mut(group_id) else {
            return Vec::new();
        };
        if g.is_blank() && !sole {
            g.status = GroupStatus::Empty;
            return Vec::new();
        }
        let browse = g.is_blank();
        g.status = GroupStatus::Pending;
        g.dirty_since_ms = now_ms;
        let key = g.current_key(&snapshot, epoch);
        vec![Effect::Search {
            key,
            text: g.draft.trim().to_owned(),
            options: options_clone,
            offset: g.offset,
            browse,
        }]
    }

    /// Immediate dispatch (Enter, page move, option change, group switch).
    pub fn dispatch_active_now(&mut self, now_ms: u64) -> Vec<Effect> {
        let id = self.active_group_id;
        self.make_effect(id, now_ms)
    }

    /// Debounce tick: dispatch active Dirty group once due.
    pub fn tick(&mut self, now_ms: u64) -> Vec<Effect> {
        if self.worker_failed || self.reload_in_flight.is_some() {
            return Vec::new();
        }
        let Some(g) = self.active_group() else {
            return Vec::new();
        };
        if g.status != GroupStatus::Dirty {
            return Vec::new();
        }
        if now_ms.saturating_sub(g.dirty_since_ms) < DEBOUNCE_MS {
            return Vec::new();
        }
        self.dispatch_active_now(now_ms)
    }

    pub fn record_history(&mut self, raw: &str) {
        let q = raw.trim();
        if q.is_empty() {
            return;
        }
        self.history.retain(|h| h != q);
        self.history.insert(0, q.to_owned());
        self.history.truncate(MAX_HISTORY);
    }

    pub fn submit_active(&mut self, now_ms: u64) -> Vec<Effect> {
        let draft = self
            .active_group()
            .map(|g| g.draft.clone())
            .unwrap_or_default();
        self.record_history(&draft);
        self.history_recall = None;
        self.recall_stash = None;
        self.dispatch_active_now(now_ms)
    }

    /// Shared options changed: invalidate every group lazily, evaluate active only.
    pub fn apply_options_changed(&mut self, now_ms: u64) -> Vec<Effect> {
        self.options_epoch += 1;
        self.invalidate_explanation();
        let epoch_status: Vec<(u64, GroupStatus)> = self
            .groups
            .iter()
            .map(|g| (g.id, self.empty_status(g)))
            .collect();
        for (id, status) in epoch_status {
            if let Some(g) = self.group_mut(id) {
                g.offset = 0;
                g.status = status;
                g.dirty_since_ms = now_ms;
            }
        }
        self.dispatch_active_now(now_ms)
    }

    pub fn request_reload(&mut self, now_ms: u64) -> Vec<Effect> {
        let _ = now_ms;
        if self.reload_in_flight.is_some() {
            return Vec::new();
        }
        self.reload_generation += 1;
        let generation = self.reload_generation;
        self.reload_in_flight = Some(generation);
        self.snapshot_status = if self.snapshot.is_some() {
            SnapshotStatus::Reloading
        } else {
            SnapshotStatus::Loading
        };
        self.snapshot_error = None;
        if self.worker_failed {
            vec![Effect::RestartWorker { generation }]
        } else {
            vec![Effect::Reload { generation }]
        }
    }
}

impl AppState {
    pub fn handle_worker_msg(&mut self, msg: WorkerMsg, now_ms: u64) -> Vec<Effect> {
        match msg {
            WorkerMsg::SearchReady {
                key,
                page,
                warnings,
                elapsed_ms,
            } => self.accept_search(key, page, warnings, elapsed_ms),
            WorkerMsg::SearchFailed { key, error } => {
                if self.current_key(key.group_id) == Some(key.clone())
                    && self.snapshot_status == SnapshotStatus::Current
                    && let Some(g) = self.group_mut(key.group_id)
                {
                    g.status = GroupStatus::Error;
                    self.status_message = Some(error);
                }
                Vec::new()
            }
            WorkerMsg::ExplainReady {
                key,
                node_id,
                generation,
                explanation,
            } => {
                let valid = self.explanation.as_ref().is_some_and(|e| {
                    e.generation == generation && e.key == key && e.node_id == node_id
                }) && self.current_key(key.group_id) == Some(key);
                if valid && let Some(slot) = &mut self.explanation {
                    slot.state = ExplainState::Ready(*explanation);
                }
                Vec::new()
            }
            WorkerMsg::ExplainFailed {
                key,
                node_id,
                generation,
                error,
            } => {
                let valid = self.explanation.as_ref().is_some_and(|e| {
                    e.generation == generation && e.key == key && e.node_id == node_id
                });
                if valid && let Some(slot) = &mut self.explanation {
                    slot.state = ExplainState::Failed(error);
                }
                Vec::new()
            }
            WorkerMsg::ReloadReady {
                generation,
                view,
                unchanged,
                backend,
            } => self.accept_reload(generation, view, unchanged, backend, now_ms),
            WorkerMsg::ReloadFailed { generation, error } => {
                if self.reload_in_flight == Some(generation) {
                    self.reload_in_flight = None;
                    self.snapshot_error = Some(error.clone());
                    self.status_message = Some(error);
                    self.snapshot_status = if self.snapshot.is_some() {
                        SnapshotStatus::Stale
                    } else {
                        SnapshotStatus::Error
                    };
                    // retain last-good groups as stale: mark pending-dirty so a
                    // later successful reload re-evaluates them
                    for g in &mut self.groups {
                        if g.status == GroupStatus::Pending {
                            g.status = GroupStatus::Dirty;
                        }
                    }
                }
                Vec::new()
            }
            WorkerMsg::ChangeDetected { snapshot } => {
                let differs = self
                    .snapshot_id()
                    .is_some_and(|cur| cur.source_fingerprint != snapshot.source_fingerprint);
                if differs && self.reload_in_flight.is_none() {
                    self.status_message = Some("external change detected, reloading".to_owned());
                    self.request_reload(now_ms)
                } else {
                    Vec::new()
                }
            }
            WorkerMsg::WorkerFailed { error } => {
                self.worker_failed = true;
                self.reload_in_flight = None;
                self.status_message = Some(format!("worker failed: {error} (F5 restarts)"));
                Vec::new()
            }
        }
    }

    fn accept_search(
        &mut self,
        key: PageKey,
        page: Arc<SearchPage>,
        warnings: Vec<SearchWarning>,
        elapsed_ms: u64,
    ) -> Vec<Effect> {
        // Exact-key + Current acceptance; late/stale messages ignored.
        if self.snapshot_status != SnapshotStatus::Current {
            return Vec::new();
        }
        if self.current_key(key.group_id) != Some(key.clone()) {
            return Vec::new();
        }
        let first_id = page.hits.first().map(|h| h.id.clone());
        let hint = self
            .group_mut(key.group_id)
            .and_then(|g| g.selected_id.clone());
        if let Some(g) = self.group_mut(key.group_id) {
            let keep = hint.filter(|id| page.hits.iter().any(|h| &h.id == id));
            g.selected_id = keep.or(first_id);
            g.page = Some(page);
            g.page_key = Some(key);
            g.status = GroupStatus::Ready;
            g.last_eval_ms = Some(elapsed_ms);
            g.warnings = warnings;
        }
        Vec::new()
    }

    fn accept_reload(
        &mut self,
        generation: u64,
        view: Arc<SnapshotView>,
        unchanged: bool,
        backend: String,
        now_ms: u64,
    ) -> Vec<Effect> {
        if self.reload_in_flight != Some(generation) && generation != self.reload_generation {
            return Vec::new();
        }
        self.reload_in_flight = None;
        self.worker_failed = false;
        self.backend_label = backend;
        if unchanged && self.snapshot.is_some() {
            self.snapshot_status = SnapshotStatus::Current;
            self.snapshot_error = None;
            return self.dispatch_active_now(now_ms);
        }
        let changed = self.snapshot_id().is_none_or(|cur| cur != *view.id());
        self.snapshot = Some(view);
        self.snapshot_status = SnapshotStatus::Current;
        self.snapshot_error = None;
        self.refresh_graph_types();
        if changed {
            self.options_epoch += 1;
            self.invalidate_explanation();
            let statuses: Vec<(u64, GroupStatus)> = self
                .groups
                .iter()
                .map(|g| (g.id, self.empty_status(g)))
                .collect();
            for (id, status) in statuses {
                if let Some(g) = self.group_mut(id) {
                    g.offset = 0;
                    g.status = status;
                    g.dirty_since_ms = now_ms;
                }
            }
            self.prune_detail_to_snapshot();
        }
        self.dispatch_active_now(now_ms)
    }

    fn prune_detail_to_snapshot(&mut self) {
        let Some(view) = &self.snapshot else {
            self.detail.selected_id = None;
            return;
        };
        let exists = |id: &String| view.node(id).is_some();
        self.detail.back.retain(&exists);
        self.detail.forward.retain(&exists);
        if let Some(id) = &self.detail.selected_id
            && !exists(id)
        {
            self.detail.selected_id = self
                .active_group()
                .and_then(|g| g.selected_id.clone())
                .filter(|id| exists(id));
            self.status_message = Some("selected node removed by reload".to_owned());
        }
        if let Some(g) = self.active_group()
            && let Some(id) = &g.selected_id
            && !exists(id)
        {
            // selection hint restored from next page on arrival
        }
    }

    /// Request lazy evidence for the selected scored hit (Score tab entry).
    pub fn request_explain_if_needed(&mut self) -> Vec<Effect> {
        if self.snapshot_status != SnapshotStatus::Current || self.worker_failed {
            return Vec::new();
        }
        let Some(g) = self.active_group() else {
            return Vec::new();
        };
        let (Some(page), Some(key), Some(node_id)) =
            (g.page.clone(), g.page_key.clone(), g.selected_id.clone())
        else {
            return Vec::new();
        };
        if Some(&key) != self.current_key(g.id).as_ref()
            && key != self.current_key(g.id).unwrap_or(key.clone())
        {
            // page_key must equal current key; fallthrough check below handles it
        }
        if self.current_key(g.id) != Some(key.clone()) {
            return Vec::new();
        }
        let scored = page
            .hits
            .iter()
            .find(|h| h.id == node_id)
            .is_some_and(|h| h.summary.is_some());
        if !scored {
            return Vec::new();
        }
        if let Some(slot) = &self.explanation
            && slot.key == key
            && slot.node_id == node_id
        {
            return Vec::new();
        }
        self.explanation_generation += 1;
        let generation = self.explanation_generation;
        self.explanation = Some(ExplanationSlot {
            key: key.clone(),
            node_id: node_id.clone(),
            generation,
            state: ExplainState::Loading,
        });
        vec![Effect::Explain {
            key,
            node_id,
            generation,
            page,
        }]
    }

    pub fn selected_hit(&self, group_id: u64) -> Option<&kg::search::SearchHit> {
        let g = self.groups.iter().find(|g| g.id == group_id)?;
        let page = g.page.as_ref()?;
        if !g.page_is_current(self.snapshot_id().as_ref(), self.options_epoch) {
            return None;
        }
        let id = g.selected_id.as_ref()?;
        page.hits.iter().find(|h| &h.id == id)
    }

    pub fn add_group(&mut self, now_ms: u64) -> Vec<Effect> {
        if self.groups.len() >= MAX_GROUPS {
            self.status_message = Some(format!("max {MAX_GROUPS} query groups"));
            return Vec::new();
        }
        let id = self.next_group_id;
        self.next_group_id += 1;
        let mut g = QueryGroup::new(id, String::new());
        g.status = GroupStatus::Empty;
        g.dirty_since_ms = now_ms;
        self.groups.push(g);
        self.active_group_id = id;
        self.invalidate_explanation();
        self.focus = Focus::Search;
        Vec::new()
    }

    pub fn remove_active_group(&mut self, now_ms: u64) -> Vec<Effect> {
        if self.groups.len() == 1 {
            if let Some(g) = self.active_group_mut() {
                g.draft.clear();
                g.cursor_byte = 0;
            }
            self.touch_edit(self.active_group_id, now_ms);
            return self.dispatch_active_now(now_ms);
        }
        let idx = self.active_index().unwrap_or(0);
        self.groups.remove(idx);
        let new_idx = idx.min(self.groups.len() - 1);
        self.active_group_id = self.groups[new_idx].id;
        self.invalidate_explanation();
        self.dispatch_active_now(now_ms)
    }

    pub fn switch_group(&mut self, delta: i32, now_ms: u64) -> Vec<Effect> {
        let Some(idx) = self.active_index() else {
            return Vec::new();
        };
        let n = self.groups.len() as i32;
        let next = ((idx as i32 + delta).rem_euclid(n)) as usize;
        if next == idx {
            return Vec::new();
        }
        self.active_group_id = self.groups[next].id;
        self.invalidate_explanation();
        // valid cached page: zero evaluations (dispatch only if not Ready-current)
        let g = self.active_group().unwrap();
        let usable = g.page_is_current(self.snapshot_id().as_ref(), self.options_epoch)
            && g.status == GroupStatus::Ready;
        if usable {
            Vec::new()
        } else {
            self.dispatch_active_now(now_ms)
        }
    }

    pub fn page_move(&mut self, delta_pages: i32, now_ms: u64) -> Vec<Effect> {
        let limit = self.options.limit.max(1) as i32;
        let snapshot_id = self.snapshot_id();
        let epoch = self.options_epoch;
        let Some(g) = self.active_group_mut() else {
            return Vec::new();
        };
        let Some(page) = &g.page else {
            return Vec::new();
        };
        if !g.page_is_current(snapshot_id.as_ref(), epoch) {
            return Vec::new();
        }
        let total = page.total as i32;
        let max_offset = if total == 0 {
            0
        } else {
            ((total - 1) / limit) * limit
        };
        let new_offset = ((g.offset as i32 + delta_pages * limit).clamp(0, max_offset)) as usize;
        if new_offset == g.offset {
            return Vec::new();
        }
        g.offset = new_offset;
        g.revision += 1;
        g.status = GroupStatus::Dirty;
        g.dirty_since_ms = now_ms;
        self.invalidate_explanation();
        self.dispatch_active_now(now_ms)
    }

    pub fn set_selected_index(&mut self, idx: usize) {
        let Some(g) = self.active_group() else { return };
        if !g.page_is_current(self.snapshot_id().as_ref(), self.options_epoch) {
            return;
        }
        let Some(page) = &g.page else { return };
        let Some(hit) = page.hits.get(idx) else {
            return;
        };
        let new_id = hit.id.clone();
        let changed = self
            .active_group()
            .and_then(|g| g.selected_id.as_ref())
            .is_none_or(|old| old != &new_id);
        if changed {
            if let Some(g) = self.active_group_mut() {
                g.selected_id = Some(new_id);
            }
            self.invalidate_explanation();
        }
    }

    pub fn selected_index(&self) -> Option<usize> {
        let g = self.active_group()?;
        let page = g.page.as_ref()?;
        let id = g.selected_id.as_ref()?;
        page.hits.iter().position(|h| &h.id == id)
    }

    /// Detail navigation: follow relation target (must exist in snapshot).
    pub fn follow_relation(&mut self, target: &str) -> bool {
        let Some(view) = &self.snapshot else {
            return false;
        };
        if self.snapshot_status != SnapshotStatus::Current {
            self.status_message = Some("stale snapshot: navigation disabled".to_owned());
            return false;
        }
        if view.node(target).is_none() {
            self.status_message = Some(format!("unresolved target: {target}"));
            return false;
        }
        if let Some(cur) = self.detail.selected_id.clone() {
            self.detail.back.push(cur);
            if self.detail.back.len() > MAX_RELATION_HISTORY {
                let excess = self.detail.back.len() - MAX_RELATION_HISTORY;
                self.detail.back.drain(0..excess);
            }
        }
        self.detail.forward.clear();
        self.detail.selected_id = Some(target.to_owned());
        self.detail.scroll = 0;
        self.detail.relation_cursor = 0;
        true
    }

    pub fn detail_back(&mut self) {
        if let Some(prev) = self.detail.back.pop() {
            if let Some(cur) = self.detail.selected_id.replace(prev.clone()) {
                self.detail.forward.push(cur);
                if self.detail.forward.len() > MAX_RELATION_HISTORY {
                    let excess = self.detail.forward.len() - MAX_RELATION_HISTORY;
                    self.detail.forward.drain(0..excess);
                }
            }
            self.detail.scroll = 0;
            self.detail.relation_cursor = 0;
        }
    }

    pub fn detail_forward(&mut self) {
        if let Some(next) = self.detail.forward.pop() {
            if let Some(cur) = self.detail.selected_id.replace(next.clone()) {
                self.detail.back.push(cur);
                if self.detail.back.len() > MAX_RELATION_HISTORY {
                    let excess = self.detail.back.len() - MAX_RELATION_HISTORY;
                    self.detail.back.drain(0..excess);
                }
            }
            self.detail.scroll = 0;
            self.detail.relation_cursor = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kg::GraphFile;
    use kg::search::{SearchHit, SearchPage, SnapshotView};
    use std::path::PathBuf;

    fn test_graph() -> GraphFile {
        let mut g = GraphFile::new("t");
        for (id, name) in [
            ("concept:alpha", "Alpha query"),
            ("concept:beta", "Beta query"),
            ("concept:gamma", "Gamma"),
        ] {
            g.nodes.push(kg::Node {
                id: id.into(),
                r#type: "Concept".into(),
                name: name.into(),
                properties: kg::NodeProperties {
                    description: "query term here".into(),
                    ..Default::default()
                },
                source_files: Vec::new(),
            });
        }
        g
    }

    fn loaded_state() -> AppState {
        let opts = SearchOptions {
            limit: 20,
            explain: kg::search::ExplainLevel::Summary,
            ..Default::default()
        };
        let mut st = AppState::new("t".into(), opts, vec!["query".into()]);
        let view = Arc::new(SnapshotView::build(
            PathBuf::from("/tmp/t.kg"),
            test_graph(),
        ));
        st.snapshot = Some(view.clone());
        st.snapshot_status = SnapshotStatus::Current;
        st.backend_label = "kg".into();
        st.refresh_graph_types();
        st
    }

    fn page_for(ids: &[&str]) -> Arc<SearchPage> {
        Arc::new(SearchPage {
            query: "query".into(),
            matched_total: ids.len(),
            total: ids.len(),
            returned: ids.len(),
            offset: 0,
            hits: ids
                .iter()
                .map(|id| SearchHit {
                    id: id.to_string(),
                    score: Some(100),
                    origin: Some(kg::search::ScoreOrigin::Lexical),
                    match_reason: None,
                    summary: None,
                    explanation: None,
                    explanation_status: kg::search::ExplanationStatus::NotRequested,
                })
                .collect(),
            groups: Vec::new(),
            weights: None,
        })
    }

    #[test]
    fn edit_b_only_increments_b_revision() {
        let mut st = AppState::new(
            "t".into(),
            SearchOptions::default(),
            vec!["a".into(), "b".into(), "c".into()],
        );
        let revs: Vec<u64> = st.groups.iter().map(|g| g.revision).collect();
        st.touch_edit(2, 1000);
        assert_eq!(st.groups[0].revision, revs[0]);
        assert_eq!(st.groups[1].revision, revs[1] + 1);
        assert_eq!(st.groups[2].revision, revs[2]);
    }

    #[test]
    fn stale_result_before_debounce_ignored() {
        let mut st = loaded_state();
        let key = st.current_key(1).unwrap();
        st.touch_edit(1, 1000);
        let fx = st.handle_worker_msg(
            WorkerMsg::SearchReady {
                key,
                page: page_for(&["concept:beta"]),
                warnings: vec![],
                elapsed_ms: 1,
            },
            1100,
        );
        assert!(fx.is_empty());
        assert!(st.active_group().unwrap().page_key.is_none());
    }

    #[test]
    fn switch_cached_group_zero_evaluations() {
        let mut st = loaded_state();
        let key = st.current_key(1).unwrap();
        st.handle_worker_msg(
            WorkerMsg::SearchReady {
                key: key.clone(),
                page: page_for(&["concept:alpha"]),
                warnings: vec![],
                elapsed_ms: 1,
            },
            100,
        );
        // add second group with cached page manually
        st.add_group(200);
        assert_eq!(st.groups.len(), 2);
        let g2id = st.active_group_id;
        // give g2 a valid page: set draft and accept
        if let Some(g) = st.group_mut(g2id) {
            g.draft = "beta".into();
        }
        st.touch_edit(g2id, 300);
        let k2 = st.current_key(g2id).unwrap();
        st.handle_worker_msg(
            WorkerMsg::SearchReady {
                key: k2,
                page: page_for(&["concept:beta"]),
                warnings: vec![],
                elapsed_ms: 1,
            },
            400,
        );
        let fx = st.switch_group(-1, 500);
        assert!(fx.is_empty(), "cached switch must not evaluate: {fx:?}");
        let fx = st.switch_group(1, 600);
        assert!(fx.is_empty());
    }

    #[test]
    fn options_change_invalidates_all_lazily_active_only() {
        let mut st = AppState::new(
            "t".into(),
            SearchOptions {
                limit: 20,
                explain: kg::search::ExplainLevel::Summary,
                ..Default::default()
            },
            vec!["alpha".into(), "beta".into()],
        );
        let view = Arc::new(SnapshotView::build(
            PathBuf::from("/tmp/t.kg"),
            test_graph(),
        ));
        st.snapshot = Some(view);
        st.snapshot_status = SnapshotStatus::Current;
        let fx = st.apply_options_changed(1000);
        assert_eq!(fx.len(), 1);
        assert!(matches!(fx[0], Effect::Search { .. }));
        assert_eq!(st.options_epoch, 1);
        // inactive group is Dirty/Empty, not Ready
        assert!(
            st.groups
                .iter()
                .any(|g| g.status == GroupStatus::Dirty || g.status == GroupStatus::Empty)
        );
    }

    #[test]
    fn removed_group_late_message_ignored() {
        let mut st = loaded_state();
        st.add_group(0);
        let g2 = st.active_group_id;
        if let Some(g) = st.group_mut(g2) {
            g.draft = "x".into();
        }
        st.touch_edit(g2, 100);
        let key = st.current_key(g2).unwrap();
        st.remove_active_group(200);
        let fx = st.handle_worker_msg(
            WorkerMsg::SearchReady {
                key,
                page: page_for(&["concept:alpha"]),
                warnings: vec![],
                elapsed_ms: 1,
            },
            300,
        );
        assert!(fx.is_empty());
        assert_eq!(st.groups.len(), 1);
    }

    #[test]
    fn history_dedup_and_bound() {
        let mut st = loaded_state();
        for i in 0..60 {
            st.record_history(&format!("q{i}"));
        }
        assert_eq!(st.history.len(), 50);
        st.record_history("q59");
        assert_eq!(st.history[0], "q59");
        assert_eq!(st.history.iter().filter(|h| *h == "q59").count(), 1);
        st.record_history("  ");
        assert_eq!(st.history.len(), 50);
    }

    #[test]
    fn debounce_timing() {
        let mut st = loaded_state();
        st.touch_edit(1, 1000);
        assert!(st.tick(1100).is_empty());
        assert_eq!(st.tick(1200).len(), 1);
    }

    #[test]
    fn pagination_bounds() {
        let mut st = loaded_state();
        let key = st.current_key(1).unwrap();
        let mut p = (*page_for(&["concept:alpha"])).clone();
        p.total = 45;
        p.returned = 1;
        st.handle_worker_msg(
            WorkerMsg::SearchReady {
                key,
                page: Arc::new(p),
                warnings: vec![],
                elapsed_ms: 1,
            },
            100,
        );
        st.options.limit = 20;
        let fx = st.page_move(1, 200);
        assert_eq!(st.active_group().unwrap().offset, 20);
        assert_eq!(fx.len(), 1);
        // accept the second page before moving again (page must be current)
        let k2 = st.current_key(1).unwrap();
        let mut p2 = (*page_for(&["concept:beta"])).clone();
        p2.total = 45;
        p2.offset = 20;
        st.handle_worker_msg(
            WorkerMsg::SearchReady {
                key: k2,
                page: Arc::new(p2),
                warnings: vec![],
                elapsed_ms: 1,
            },
            250,
        );
        st.page_move(5, 300);
        assert_eq!(st.active_group().unwrap().offset, 40);
        let k3 = st.current_key(1).unwrap();
        let mut p3 = (*page_for(&["concept:gamma"])).clone();
        p3.total = 45;
        p3.offset = 40;
        st.handle_worker_msg(
            WorkerMsg::SearchReady {
                key: k3,
                page: Arc::new(p3),
                warnings: vec![],
                elapsed_ms: 1,
            },
            350,
        );
        st.page_move(-9, 400);
        assert_eq!(st.active_group().unwrap().offset, 0);
    }

    #[test]
    fn reload_unchanged_reuses_no_epoch_bump() {
        let mut st = loaded_state();
        let key = st.current_key(1).unwrap();
        st.handle_worker_msg(
            WorkerMsg::SearchReady {
                key,
                page: page_for(&["concept:alpha"]),
                warnings: vec![],
                elapsed_ms: 1,
            },
            100,
        );
        let epoch = st.options_epoch;
        let view = st.snapshot.clone().unwrap();
        let fx = st.handle_worker_msg(
            WorkerMsg::ReloadReady {
                generation: 0,
                view,
                unchanged: true,
                backend: "kg".into(),
            },
            200,
        );
        assert_eq!(st.options_epoch, epoch);
        assert!(st.active_group().unwrap().page.is_some());
        let _ = fx;
    }
}
