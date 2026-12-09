//! Background worker: owns the mutable SearchSession, one coalescing pending
//! mailbox (Reload > Search > Explain), cheap metadata hints + periodic full
//! verification. No database handle is retained between jobs.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use kg::search::{QuerySpec, SearchOptions, SearchPage, SearchRequest, SearchSession, SnapshotId};

use super::state::{Effect, PageKey, WorkerMsg};

pub const HINT_INTERVAL: Duration = Duration::from_secs(1);
pub const FULL_CHECK_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataHint {
    pub canonical_path: PathBuf,
    pub len: u64,
    pub modified_nanos: i128,
    pub dev: u64,
    pub ino: u64,
}

pub fn metadata_hint(path: &Path) -> Option<MetadataHint> {
    let meta = std::fs::metadata(path).ok()?;
    let modified_nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| (d.as_secs() as i128) * 1_000_000_000 + d.subsec_nanos() as i128)
        .unwrap_or(-1);
    #[cfg(unix)]
    let (dev, ino) = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino())
    };
    #[cfg(not(unix))]
    let (dev, ino) = (0u64, 0u64);
    Some(MetadataHint {
        canonical_path: std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
        len: meta.len(),
        modified_nanos,
        dev,
        ino,
    })
}

pub fn backend_label(path: &Path) -> String {
    match path.extension().and_then(|e| e.to_str()) {
        Some("db") => "redb".to_owned(),
        Some("kg") => "kg".to_owned(),
        Some("json") => "json".to_owned(),
        _ => "unknown".to_owned(),
    }
}

pub struct PendingSearch {
    key: PageKey,
    text: String,
    options: SearchOptions,
    offset: usize,
    browse: bool,
}

pub struct PendingExplain {
    key: PageKey,
    node_id: String,
    generation: u64,
    page: Arc<SearchPage>,
}

#[derive(Default)]
pub struct Mailbox {
    reload: Option<u64>,
    search: Option<PendingSearch>,
    explain: Option<PendingExplain>,
}

pub enum Work {
    Reload(u64),
    Search(PendingSearch),
    Explain(PendingExplain),
    Stop,
}

impl Mailbox {
    pub fn offer(&mut self, work: Work) {
        match work {
            Work::Reload(generation) => {
                self.reload = Some(generation);
                self.search = None;
                self.explain = None;
            }
            Work::Search(s) => {
                self.explain = None;
                self.search = Some(s);
            }
            Work::Explain(e) => {
                if self.search.is_none() && self.reload.is_none() {
                    self.explain = Some(e);
                }
            }
            Work::Stop => {}
        }
    }
    pub fn take_next(&mut self) -> Option<Work> {
        if let Some(generation) = self.reload.take() {
            return Some(Work::Reload(generation));
        }
        if let Some(s) = self.search.take() {
            return Some(Work::Search(s));
        }
        self.explain.take().map(Work::Explain)
    }
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.reload.is_none() && self.search.is_none() && self.explain.is_none()
    }
}

pub struct WorkerHandle {
    to_worker: mpsc::Sender<Work>,
    pub from_worker: mpsc::Receiver<WorkerMsg>,
    join: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    pub fn send_effect(&self, effect: &Effect) -> bool {
        let work = match effect {
            Effect::Search {
                key,
                text,
                options,
                offset,
                browse,
            } => Work::Search(PendingSearch {
                key: key.clone(),
                text: text.clone(),
                options: options.clone(),
                offset: *offset,
                browse: *browse,
            }),
            Effect::Explain {
                key,
                node_id,
                generation,
                page,
            } => Work::Explain(PendingExplain {
                key: key.clone(),
                node_id: node_id.clone(),
                generation: *generation,
                page: page.clone(),
            }),
            Effect::Reload { generation } => Work::Reload(*generation),
            Effect::RestartWorker { generation } => Work::Reload(*generation),
        };
        self.to_worker.send(work).is_ok()
    }
    /// Detach without joining (terminal already restored by caller).
    pub fn detach(mut self) {
        let _ = self.to_worker.send(Work::Stop);
        let _ = self.join.take();
    }
}

pub fn spawn(cwd: PathBuf, graph: String, force_legacy: bool) -> WorkerHandle {
    let (work_tx, work_rx) = mpsc::channel::<Work>();
    let (msg_tx, msg_rx) = mpsc::channel::<WorkerMsg>();
    let join = std::thread::spawn(move || {
        run_worker(cwd, graph, force_legacy, work_rx, msg_tx);
    });
    WorkerHandle {
        to_worker: work_tx,
        from_worker: msg_rx,
        join: Some(join),
    }
}

fn open_session(cwd: &Path, graph: &str, force_legacy: bool) -> Result<SearchSession, String> {
    SearchSession::open_readonly(cwd, graph, force_legacy).map_err(|e| e.to_string())
}

fn run_worker(
    cwd: PathBuf,
    graph: String,
    force_legacy: bool,
    work_rx: mpsc::Receiver<Work>,
    msg_tx: mpsc::Sender<WorkerMsg>,
) {
    let mut session: Option<SearchSession> = None;
    let mut staged: Option<SearchSession> = None;
    let mut hint: Option<MetadataHint> = None;
    let mut last_hint_check = Instant::now();
    let mut last_full_check = Instant::now();
    let mut mailbox = Mailbox::default();
    let mut stopped = false;

    while !stopped {
        // Collect pending work without blocking long.
        match work_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Work::Stop) => break,
            Ok(w) => mailbox.offer(w),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        // drain everything already queued (newest wins via Mailbox)
        loop {
            match work_rx.try_recv() {
                Ok(Work::Stop) => {
                    stopped = true;
                    break;
                }
                Ok(w) => mailbox.offer(w),
                Err(_) => break,
            }
        }
        if stopped {
            break;
        }
        if let Some(work) = mailbox.take_next() {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                execute(
                    work,
                    &cwd,
                    &graph,
                    force_legacy,
                    &mut session,
                    &mut staged,
                    &msg_tx,
                )
            }));
            match result {
                Ok(Ok(())) => {
                    if let Some(s) = &session {
                        hint = metadata_hint(&s.snapshot().id().canonical_path);
                        last_full_check = Instant::now();
                    }
                }
                Ok(Err(e)) => {
                    let _ = msg_tx.send(WorkerMsg::WorkerFailed { error: e });
                    session = None;
                    staged = None;
                }
                Err(_) => {
                    let _ = msg_tx.send(WorkerMsg::WorkerFailed {
                        error: "worker panicked".to_owned(),
                    });
                    session = None;
                    staged = None;
                }
            }
            continue;
        }
        // Idle periodic checks (never on UI thread).
        let now = Instant::now();
        let path = session
            .as_ref()
            .map(|s| s.snapshot().id().canonical_path.clone());
        if let Some(path) = path {
            let hint_due = now.duration_since(last_hint_check) >= HINT_INTERVAL;
            let full_due = now.duration_since(last_full_check) >= FULL_CHECK_INTERVAL;
            if hint_due || full_due {
                last_hint_check = now;
                let new_hint = metadata_hint(&path);
                let hint_changed = new_hint.is_some() && new_hint != hint;
                if hint_changed || full_due {
                    last_full_check = now;
                    match open_session(&cwd, &graph, force_legacy) {
                        Ok(fresh) => {
                            let fresh_id = fresh.snapshot().id().clone();
                            let cur_id = session.as_ref().map(|s| s.snapshot().id().clone());
                            if cur_id.as_ref() != Some(&fresh_id) {
                                staged = Some(fresh);
                                hint = new_hint.clone();
                                let _ =
                                    msg_tx.send(WorkerMsg::ChangeDetected { snapshot: fresh_id });
                            }
                        }
                        Err(_) => {
                            // busy/error: keep last-good session; retry next cycle
                        }
                    }
                }
                if hint.is_none() {
                    hint = new_hint;
                }
            }
        }
    }
}

fn execute(
    work: Work,
    cwd: &Path,
    graph: &str,
    force_legacy: bool,
    session: &mut Option<SearchSession>,
    staged: &mut Option<SearchSession>,
    msg_tx: &mpsc::Sender<WorkerMsg>,
) -> Result<(), String> {
    match work {
        Work::Stop => Ok(()),
        Work::Reload(generation) => {
            let had = session.as_ref().map(|s| s.snapshot().id().clone());
            let (fresh, backend) = if let Some(st) = staged.take() {
                let b = backend_label(&st.snapshot().id().canonical_path);
                (st, b)
            } else {
                let s = open_session(cwd, graph, force_legacy).map_err(|e| {
                    let _ = msg_tx.send(WorkerMsg::ReloadFailed {
                        generation,
                        error: format!("failed to open graph '{graph}': {e}"),
                    });
                    e
                });
                match s {
                    Ok(s) => {
                        let b = backend_label(&s.snapshot().id().canonical_path);
                        (s, b)
                    }
                    Err(_) => return Ok(()),
                }
            };
            let unchanged = had.as_ref() == Some(fresh.snapshot().id());
            let view = fresh.snapshot();
            if !unchanged {
                *session = Some(fresh);
            }
            let _ = msg_tx.send(WorkerMsg::ReloadReady {
                generation,
                view,
                unchanged,
                backend,
            });
            Ok(())
        }
        Work::Search(s) => {
            let Some(sess) = session.as_mut() else {
                let _ = msg_tx.send(WorkerMsg::SearchFailed {
                    key: s.key,
                    error: "no snapshot loaded".to_owned(),
                });
                return Ok(());
            };
            let started = Instant::now();
            let result = if s.browse {
                sess.browse(&s.options, s.offset)
            } else {
                sess.search(&SearchRequest {
                    queries: vec![QuerySpec {
                        text: s.text.clone(),
                        offset: s.offset,
                    }],
                    options: s.options.clone(),
                })
            };
            let elapsed = started.elapsed().as_millis() as u64;
            match result {
                Ok(resp) => {
                    let page = resp.pages.into_iter().next().unwrap_or(SearchPage {
                        query: s.text.clone(),
                        matched_total: 0,
                        total: 0,
                        returned: 0,
                        offset: s.offset,
                        hits: Vec::new(),
                        groups: Vec::new(),
                        weights: None,
                    });
                    let _ = msg_tx.send(WorkerMsg::SearchReady {
                        key: s.key,
                        page: Arc::new(page),
                        warnings: resp.warnings,
                        elapsed_ms: elapsed,
                    });
                }
                Err(e) => {
                    let _ = msg_tx.send(WorkerMsg::SearchFailed {
                        key: s.key,
                        error: e.to_string(),
                    });
                }
            }
            Ok(())
        }
        Work::Explain(e) => {
            let Some(sess) = session.as_ref() else {
                let _ = msg_tx.send(WorkerMsg::ExplainFailed {
                    key: e.key,
                    node_id: e.node_id,
                    generation: e.generation,
                    error: "no snapshot loaded".to_owned(),
                });
                return Ok(());
            };
            match sess.explain_hit(&e.page, &e.node_id) {
                Ok(exp) => {
                    let _ = msg_tx.send(WorkerMsg::ExplainReady {
                        key: e.key,
                        node_id: e.node_id,
                        generation: e.generation,
                        explanation: Box::new(exp),
                    });
                }
                Err(err) => {
                    let _ = msg_tx.send(WorkerMsg::ExplainFailed {
                        key: e.key,
                        node_id: e.node_id,
                        generation: e.generation,
                        error: err.to_string(),
                    });
                }
            }
            Ok(())
        }
    }
}

#[allow(dead_code)]
pub fn snapshot_fingerprint_changed(old: &SnapshotId, new: &SnapshotId) -> bool {
    old.source_fingerprint != new.source_fingerprint
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::state::PageKey;
    use kg::search::SnapshotId;
    use std::path::PathBuf as P;

    fn key() -> PageKey {
        PageKey {
            snapshot: SnapshotId {
                canonical_path: P::from("/tmp/g.kg"),
                source_fingerprint: "a".into(),
                build_fingerprint: "a".into(),
            },
            options_epoch: 0,
            group_id: 1,
            revision: 1,
            offset: 0,
        }
    }

    #[test]
    fn mailbox_reload_priority_over_search_and_explain() {
        let mut mb = Mailbox::default();
        mb.offer(Work::Search(PendingSearch {
            key: key(),
            text: "x".into(),
            options: SearchOptions::default(),
            offset: 0,
            browse: false,
        }));
        mb.offer(Work::Reload(7));
        assert!(matches!(mb.take_next(), Some(Work::Reload(7))));
        assert!(mb.take_next().is_none());
    }

    #[test]
    fn mailbox_newest_search_replaces_older_and_drops_explain() {
        let mut mb = Mailbox::default();
        mb.offer(Work::Search(PendingSearch {
            key: key(),
            text: "old".into(),
            options: SearchOptions::default(),
            offset: 0,
            browse: false,
        }));
        let mut k2 = key();
        k2.revision = 2;
        mb.offer(Work::Search(PendingSearch {
            key: k2,
            text: "new".into(),
            options: SearchOptions::default(),
            offset: 0,
            browse: false,
        }));
        match mb.take_next() {
            Some(Work::Search(s)) => assert_eq!(s.text, "new"),
            _ => panic!("expected newest search"),
        }
        assert!(mb.is_empty());
    }

    #[test]
    fn fingerprint_change_detection() {
        let a = SnapshotId {
            canonical_path: P::from("/tmp/g.kg"),
            source_fingerprint: "a".into(),
            build_fingerprint: "a".into(),
        };
        let mut b = a.clone();
        b.source_fingerprint = "b".into();
        assert!(snapshot_fingerprint_changed(&a, &b));
        assert!(!snapshot_fingerprint_changed(&a, &a));
    }
}
