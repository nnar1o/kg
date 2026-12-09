use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

const DEFAULT_LOCK_TIMEOUT_MS: u64 = 30_000;
const LOCK_RETRY_SLEEP_MS: u64 = 50;

/// Exclusive writer lock for one resolved graph.
///
/// The lock is an OS advisory lock held on an open file handle. Dropping the
/// guard (or the process dying) releases it, so a killed writer can never
/// leave a stale lock behind. The lock file itself is deliberately kept on
/// disk: removing it while another handle still owns the inode would split
/// lock ownership between the old and the new file.
///
/// Acquisition is re-entrant for the thread that already holds the lock, which
/// keeps "locked orchestration" and internal helpers such as the legacy-graph
/// upgrade from deadlocking on a second file descriptor. Other threads of the
/// same process still contend normally.
pub struct GraphWriteLock {
    file: Option<File>,
    identity: PathBuf,
    path: PathBuf,
    owner: ThreadId,
}

impl GraphWriteLock {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for GraphWriteLock {
    fn drop(&mut self) {
        let Some(file) = self.file.take() else {
            // Re-entrant guard: the owning guard releases the OS lock.
            return;
        };
        // Closing the handle also releases the lock; unlocking first keeps the
        // release explicit and independent of descriptor lifetime details.
        let _ = file.unlock();
        release_registry(&self.identity, self.owner);
    }
}

static HELD_LOCKS: Mutex<Vec<(PathBuf, ThreadId)>> = Mutex::new(Vec::new());

fn held_by_current_thread(identity: &Path) -> bool {
    let held = HELD_LOCKS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let thread = std::thread::current().id();
    held.iter()
        .any(|(path, owner)| path == identity && *owner == thread)
}

fn register_lock(identity: PathBuf) {
    let mut held = HELD_LOCKS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    held.push((identity, std::thread::current().id()));
}

fn release_registry(identity: &Path, owner: ThreadId) {
    let mut held = HELD_LOCKS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(index) = held
        .iter()
        .position(|(path, held_by)| path == identity && *held_by == owner)
    {
        held.remove(index);
    }
}

pub fn acquire_for_graph(graph_path: &Path) -> Result<GraphWriteLock> {
    acquire_for_graph_with_timeout(graph_path, lock_timeout_from_env())
}

pub(crate) fn acquire_for_graph_with_timeout(
    graph_path: &Path,
    timeout: Duration,
) -> Result<GraphWriteLock> {
    let identity = canonical_graph_identity(graph_path)?;
    let lock_path = lock_path_for_identity(&identity);
    if held_by_current_thread(&identity) {
        return Ok(GraphWriteLock {
            file: None,
            identity,
            path: lock_path,
            owner: std::thread::current().id(),
        });
    }
    if let Some(parent) = lock_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create cache directory: {}", parent.display()))?;
    }

    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .with_context(|| format!("failed to open graph lock: {}", lock_path.display()))?;

    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => {
                write_lock_owner(&file);
                register_lock(identity.clone());
                return Ok(GraphWriteLock {
                    file: Some(file),
                    identity,
                    path: lock_path,
                    owner: std::thread::current().id(),
                });
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                if start.elapsed() >= timeout {
                    bail!(
                        "graph is locked by another process: {} (waited {} ms)",
                        graph_path.display(),
                        timeout.as_millis()
                    );
                }
                thread::sleep(Duration::from_millis(LOCK_RETRY_SLEEP_MS));
            }
            Err(std::fs::TryLockError::Error(err)) => {
                return Err(err)
                    .with_context(|| format!("failed to acquire lock: {}", lock_path.display()));
            }
        }
    }
}

fn lock_timeout_from_env() -> Duration {
    let timeout_ms = std::env::var("KG_GRAPH_LOCK_TIMEOUT_MS")
        .ok()
        .and_then(|raw| raw.parse::<u64>().ok())
        .unwrap_or(DEFAULT_LOCK_TIMEOUT_MS);
    Duration::from_millis(timeout_ms)
}

fn write_lock_owner(mut file: &File) {
    let pid = std::process::id();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let _ = file.set_len(0);
    let _ = file.seek(SeekFrom::Start(0));
    let _ = writeln!(file, "pid={pid} ts={now}");
}

/// Resolve the identity a lock must be keyed by: symlinks and `..` segments
/// collapse to one canonical path, and a graph that does not exist yet is
/// identified by its canonical parent plus its own file name.
pub(crate) fn canonical_graph_identity(graph_path: &Path) -> Result<PathBuf> {
    if let Ok(resolved) = fs::canonicalize(graph_path) {
        return Ok(resolved);
    }
    let absolute = absolutize(graph_path);
    let file_name = absolute
        .file_name()
        .with_context(|| format!("graph path has no file name: {}", absolute.display()))?
        .to_os_string();
    let parent = absolute.parent().unwrap_or_else(|| Path::new("/"));

    // The file (and maybe some of its directories) does not exist yet:
    // canonicalize the deepest existing ancestor and re-append what is missing.
    let mut missing: Vec<std::ffi::OsString> = Vec::new();
    let mut current = parent;
    loop {
        if let Ok(resolved) = fs::canonicalize(current) {
            let mut joined = resolved;
            for component in missing.iter().rev() {
                joined.push(component);
            }
            return Ok(joined.join(file_name));
        }
        let Some(name) = current.file_name() else {
            return Ok(absolute);
        };
        missing.push(name.to_os_string());
        match current.parent() {
            Some(parent) => current = parent,
            None => return Ok(absolute),
        }
    }
}

fn absolutize(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

fn lock_path_for_identity(identity: &Path) -> PathBuf {
    let stem = identity
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("graph");
    let ext = identity
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("json");
    let key = stable_path_hash(identity.as_os_str().to_string_lossy().as_bytes());
    let cache_root = crate::cache_paths::cache_root_for_graph(identity);
    cache_root.join(format!("{stem}.{ext}.{key:016x}.write.lock"))
}

/// Deterministic FNV-1a hash. `DefaultHasher` is not stable across Rust
/// versions, and a lock name that changes between builds would let two
/// writers of different binaries run at the same time.
fn stable_path_hash(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_graph_root(tag: &str) -> PathBuf {
        let unique = format!(
            "kg-lock-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let root = std::env::temp_dir().join(unique).join(".kg").join("graphs");
        fs::create_dir_all(&root).expect("create graph root");
        root
    }

    #[test]
    fn graph_lock_blocks_parallel_writer() {
        let root = temp_graph_root("block");
        let graph_path = root.join("fridge.kg");
        fs::write(&graph_path, "{}").expect("write graph");

        let _first = acquire_for_graph_with_timeout(&graph_path, Duration::from_millis(50))
            .expect("first lock");
        let contended_path = graph_path.clone();
        let second = std::thread::spawn(move || {
            acquire_for_graph_with_timeout(&contended_path, Duration::from_millis(120)).map(|_| ())
        })
        .join()
        .expect("join contender");
        assert!(second.is_err());

        let cleanup = root.parent().and_then(|p| p.parent()).expect("temp parent");
        let _ = fs::remove_dir_all(cleanup);
    }

    #[test]
    fn nested_acquire_on_the_owning_thread_is_reentrant() {
        let root = temp_graph_root("reentrant");
        let graph_path = root.join("fridge.kg");
        fs::write(&graph_path, "{}").expect("write graph");

        let _outer = acquire_for_graph_with_timeout(&graph_path, Duration::from_millis(50))
            .expect("outer lock");
        let inner = acquire_for_graph_with_timeout(&graph_path, Duration::from_millis(50))
            .expect("nested acquire must not deadlock");
        assert_eq!(inner.path(), _outer.path());
        drop(inner);

        let contended_path = graph_path.clone();
        let other_thread = std::thread::spawn(move || {
            acquire_for_graph_with_timeout(&contended_path, Duration::from_millis(120)).map(|_| ())
        })
        .join()
        .expect("join contender");
        assert!(other_thread.is_err(), "another thread must still contend");

        let cleanup = root.parent().and_then(|p| p.parent()).expect("temp parent");
        let _ = fs::remove_dir_all(cleanup);
    }

    #[test]
    fn graph_lock_file_survives_release_and_is_reused() {
        let root = temp_graph_root("persist");
        let graph_path = root.join("fridge.kg");
        fs::write(&graph_path, "{}").expect("write graph");

        let first_path = {
            let _lock = acquire_for_graph_with_timeout(&graph_path, Duration::from_millis(50))
                .expect("first lock");
            _lock.path().to_path_buf()
        };
        assert!(first_path.exists(), "lock file must not be unlinked");

        let _again = acquire_for_graph_with_timeout(&graph_path, Duration::from_millis(500))
            .expect("reacquire after release");

        let cleanup = root.parent().and_then(|p| p.parent()).expect("temp parent");
        let _ = fs::remove_dir_all(cleanup);
    }

    #[test]
    fn same_basename_in_different_directories_does_not_collide() {
        let root = temp_graph_root("basename");
        let left = root.join("left");
        let right = root.join("right");
        fs::create_dir_all(&left).expect("left dir");
        fs::create_dir_all(&right).expect("right dir");
        let left_graph = left.join("graph.json");
        let right_graph = right.join("graph.json");
        fs::write(&left_graph, "{}").expect("write left");
        fs::write(&right_graph, "{}").expect("write right");

        let _left = acquire_for_graph_with_timeout(&left_graph, Duration::from_millis(50))
            .expect("left lock");
        let _right = acquire_for_graph_with_timeout(&right_graph, Duration::from_millis(80))
            .expect("right lock must not be blocked by left");

        let cleanup = root.parent().and_then(|p| p.parent()).expect("temp parent");
        let _ = fs::remove_dir_all(cleanup);
    }

    // Symlink creation is Unix-only in the test suite: Windows requires a
    // privilege most CI accounts do not have. The portable canonicalization
    // behavior is covered on every platform by
    // `missing_graph_is_keyed_by_canonical_parent_and_name` below.
    #[cfg(unix)]
    #[test]
    fn symlink_alias_shares_the_same_lock() {
        let root = temp_graph_root("alias");
        let graph_path = root.join("fridge.kg");
        fs::write(&graph_path, "{}").expect("write graph");
        let alias = root.join("alias.kg");
        std::os::unix::fs::symlink(&graph_path, &alias).expect("symlink");

        let _lock = acquire_for_graph_with_timeout(&graph_path, Duration::from_millis(50))
            .expect("direct lock");
        let alias_path = alias.clone();
        let via_alias = std::thread::spawn(move || {
            acquire_for_graph_with_timeout(&alias_path, Duration::from_millis(120)).map(|_| ())
        })
        .join()
        .expect("join alias contender");
        assert!(via_alias.is_err(), "aliases must contend for one lock");

        let cleanup = root.parent().and_then(|p| p.parent()).expect("temp parent");
        let _ = fs::remove_dir_all(cleanup);
    }

    #[test]
    fn missing_graph_is_keyed_by_canonical_parent_and_name() {
        let root = temp_graph_root("new");
        let missing = root.join("fresh.kg");

        let identity = canonical_graph_identity(&missing).expect("identity");
        assert_eq!(
            identity.file_name().and_then(|n| n.to_str()),
            Some("fresh.kg")
        );
        assert!(identity.parent().is_some_and(|p| p.is_absolute()));

        let via_dot = canonical_graph_identity(&root.join(".").join("fresh.kg")).expect("identity");
        assert_eq!(identity, via_dot);
    }
}
