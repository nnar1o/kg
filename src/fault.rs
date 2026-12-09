use anyhow::{Result, anyhow};

/// Deterministic fault-injection seams.
///
/// Tests set `KG_FAULT_INJECT` to one of [`Seam::as_str`] before running an
/// operation. Unlike sleep-based tests this fails the same way on every run
/// and needs no wall-clock coordination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Seam {
    /// Failure while writing the primary destination, before it is replaced.
    PreCommit,
    /// Failure of an optional artifact after the primary commit.
    PostCommit,
    /// Failure while writing the redb BM25 sidecar after the graph commit.
    IndexWrite,
    /// Failure while writing the pre-migration backup.
    Backup,
    /// Failure while appending the event-log snapshot after the commit.
    EventLog,
    /// Failure of the directory sync that follows the atomic replace.
    DirSync,
    /// Failure while reading a discovered custom schema.
    SchemaRead,
}

impl Seam {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Seam::PreCommit => "pre_commit",
            Seam::PostCommit => "post_commit",
            Seam::IndexWrite => "index_write",
            Seam::Backup => "backup",
            Seam::EventLog => "event_log",
            Seam::DirSync => "dir_sync",
            Seam::SchemaRead => "schema_read",
        }
    }
}

fn requested_seam() -> Option<String> {
    std::env::var("KG_FAULT_INJECT")
        .ok()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
}

pub(crate) fn is_injected(seam: Seam) -> bool {
    requested_seam().as_deref() == Some(seam.as_str())
}

pub(crate) fn injected(seam: Seam) -> Option<anyhow::Error> {
    is_injected(seam).then(|| anyhow!("injected fault at {} seam", seam.as_str()))
}

pub(crate) fn check(seam: Seam) -> Result<()> {
    match injected(seam) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
