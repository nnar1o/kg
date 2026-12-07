use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

const DEFAULT_LOCK_TIMEOUT_MS: u64 = 30_000;
const DEFAULT_LOCK_STALE_MS: u64 = 30 * 60 * 1000;
const LOCK_RETRY_SLEEP_MS: u64 = 50;

pub struct GraphWriteLock {
    path: PathBuf,
}

impl Drop for GraphWriteLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub fn acquire_for_graph(graph_path: &Path) -> Result<GraphWriteLock> {
    let timeout_ms = std::env::var("KG_GRAPH_LOCK_TIMEOUT_MS")
        .ok()
        .and_then(|raw| raw.parse::<u64>().ok())
        .unwrap_or(DEFAULT_LOCK_TIMEOUT_MS);
    acquire_for_graph_with_timeout(graph_path, Duration::from_millis(timeout_ms))
}

pub(crate) fn acquire_for_graph_with_timeout(
    graph_path: &Path,
    timeout: Duration,
) -> Result<GraphWriteLock> {
    let lock_path = lock_path_for_graph(graph_path);
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create cache directory: {}", parent.display()))?;
    }

    let start = SystemTime::now();
    let stale_after = Duration::from_millis(lock_stale_ms());
    loop {
        match OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&lock_path)
        {
            Ok(mut file) => {
                let pid = std::process::id();
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                let _ = writeln!(file, "pid={pid} ts={now}");
                return Ok(GraphWriteLock { path: lock_path });
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                if remove_stale_lock(&lock_path, stale_after) {
                    continue;
                }
                let elapsed = start.elapsed().unwrap_or_default();
                if elapsed >= timeout {
                    bail!(
                        "graph is locked by another process: {} (waited {} ms)",
                        graph_path.display(),
                        timeout.as_millis()
                    );
                }
                thread::sleep(Duration::from_millis(LOCK_RETRY_SLEEP_MS));
            }
            Err(err) => {
                return Err(err)
                    .with_context(|| format!("failed to acquire lock: {}", lock_path.display()));
            }
        }
    }
}

fn lock_stale_ms() -> u64 {
    std::env::var("KG_GRAPH_LOCK_STALE_MS")
        .ok()
        .and_then(|raw| raw.parse::<u64>().ok())
        .unwrap_or(DEFAULT_LOCK_STALE_MS)
}

/// Remove a lock left behind by a crashed writer once it is older than the
/// configured grace period. The default grace period is deliberately much
/// longer than a normal write so a live writer is not preempted.
fn remove_stale_lock(lock_path: &Path, stale_after: Duration) -> bool {
    let Ok(metadata) = fs::metadata(lock_path) else {
        return false;
    };
    let Ok(modified) = metadata.modified() else {
        return false;
    };
    let Ok(age) = SystemTime::now().duration_since(modified) else {
        return false;
    };
    if age < stale_after {
        return false;
    }
    match fs::remove_file(lock_path) {
        Ok(()) => true,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
    }
}

fn lock_path_for_graph(graph_path: &Path) -> PathBuf {
    let stem = graph_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("graph");
    let ext = graph_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("json");
    crate::cache_paths::cache_root_for_graph(graph_path).join(format!("{stem}.{ext}.write.lock"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_lock_blocks_parallel_writer() {
        let unique = format!(
            "kg-lock-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let root = std::env::temp_dir().join(unique).join(".kg").join("graphs");
        fs::create_dir_all(&root).expect("create graph root");
        let graph_path = root.join("fridge.kg");
        fs::write(&graph_path, "{}").expect("write graph");

        let _first = acquire_for_graph_with_timeout(&graph_path, Duration::from_millis(50))
            .expect("first lock");
        let second = acquire_for_graph_with_timeout(&graph_path, Duration::from_millis(120));
        assert!(second.is_err());

        let parent = root.parent().and_then(|p| p.parent()).expect("temp parent");
        let _ = fs::remove_dir_all(parent);
    }

    #[test]
    fn stale_graph_lock_is_recovered() {
        let unique = format!(
            "kg-lock-stale-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let root = std::env::temp_dir().join(unique).join(".kg").join("graphs");
        fs::create_dir_all(&root).expect("create graph root");
        let graph_path = root.join("fridge.kg");
        fs::write(&graph_path, "{}").expect("write graph");

        let lock_path = lock_path_for_graph(&graph_path);
        if let Some(parent) = lock_path.parent() {
            fs::create_dir_all(parent).expect("create cache dir");
        }
        fs::write(&lock_path, "pid=999999 ts=0\n").expect("write stale lock");

        assert!(remove_stale_lock(&lock_path, Duration::ZERO));
        let lock = acquire_for_graph_with_timeout(&graph_path, Duration::from_millis(200));
        assert!(lock.is_ok(), "stale lock should be removed");

        let parent = root.parent().and_then(|p| p.parent()).expect("temp parent");
        let _ = fs::remove_dir_all(parent);
    }
}
