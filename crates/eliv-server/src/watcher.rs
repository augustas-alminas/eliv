use eliv_core::config::normalize_path;
use eliv_core::types::ServerEvent;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tokio::sync::broadcast;
use tracing::{debug, warn};

const DEBOUNCE_WINDOW: Duration = Duration::from_millis(120);

struct WatchRegistry {
    watcher: Option<RecommendedWatcher>,
    /// Normalized canonical key -> (display path, refcount)
    files: HashMap<String, (String, usize)>,
    /// Parent directory -> refcount
    dirs: HashMap<PathBuf, usize>,
}

/// Reference-counted file watcher watching parent directories (surviving atomic save-via-rename)
/// with 120ms per-file debounce before broadcasting `ServerEvent::PreviewFileChanged`.
pub struct FileWatcher {
    registry: Arc<Mutex<WatchRegistry>>,
    _stop_tx: mpsc::Sender<WatcherMsg>,
}

enum WatcherMsg {
    Paths(Vec<PathBuf>),
    Shutdown,
}

impl FileWatcher {
    pub fn new(events_tx: broadcast::Sender<ServerEvent>) -> Self {
        let (tx, rx) = mpsc::channel::<WatcherMsg>();
        let notify_tx = tx.clone();

        let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else {
                return;
            };
            if matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_))
                && !event.paths.is_empty()
            {
                let _ = notify_tx.send(WatcherMsg::Paths(event.paths));
            }
        })
        .map_err(|err| {
            warn!(error = %err, "failed to initialize filesystem watcher");
            err
        })
        .ok();

        let registry = Arc::new(Mutex::new(WatchRegistry {
            watcher,
            files: HashMap::new(),
            dirs: HashMap::new(),
        }));

        let debouncer_registry = Arc::clone(&registry);
        let _ = std::thread::Builder::new()
            .name("eliv-file-watcher".to_string())
            .spawn(move || run_debouncer(rx, debouncer_registry, events_tx));

        Self {
            registry,
            _stop_tx: tx,
        }
    }

    pub fn watch(&self, canonical_path: &Path) -> Option<String> {
        let normalized = normalize_path(canonical_path);
        let key = path_key(&normalized);
        // Key dirs by the same normalized path form that `unwatch` uses (without Windows `\\?\` prefix)
        // so parent directory handles are always released cleanly when tabs close.
        let parent = PathBuf::from(&normalized).parent()?.to_path_buf();

        let mut reg = self.registry.lock().expect("watcher mutex poisoned");
        let entry = reg
            .files
            .entry(key)
            .or_insert_with(|| (normalized.clone(), 0));
        entry.1 += 1;

        let was_empty = {
            let dir_count = reg.dirs.entry(parent.clone()).or_insert(0);
            let empty = *dir_count == 0;
            *dir_count += 1;
            empty
        };
        if was_empty
            && let Some(ref mut watcher) = reg.watcher
            && let Err(err) = watcher.watch(&parent, RecursiveMode::NonRecursive)
        {
            debug!(dir = %parent.display(), error = %err, "unable to watch parent dir");
        }

        Some(normalized)
    }

    pub fn unwatch(&self, normalized_path: &str) {
        let key = path_key(normalized_path);
        let parent = Path::new(normalized_path).parent().map(Path::to_path_buf);

        let mut reg = self.registry.lock().expect("watcher mutex poisoned");
        let should_decrement_dir = if let Some(entry) = reg.files.get_mut(&key) {
            entry.1 = entry.1.saturating_sub(1);
            if entry.1 == 0 {
                reg.files.remove(&key);
            }
            true
        } else {
            false
        };

        if should_decrement_dir
            && let Some(dir) = parent
            && let Some(count) = reg.dirs.get_mut(&dir)
        {
            *count = count.saturating_sub(1);
            if *count == 0 {
                reg.dirs.remove(&dir);
                if let Some(ref mut watcher) = reg.watcher {
                    let _ = watcher.unwatch(&dir);
                }
            }
        }
    }
}

impl Drop for FileWatcher {
    fn drop(&mut self) {
        let _ = self._stop_tx.send(WatcherMsg::Shutdown);
    }
}

fn run_debouncer(
    rx: mpsc::Receiver<WatcherMsg>,
    registry: Arc<Mutex<WatchRegistry>>,
    events_tx: broadcast::Sender<ServerEvent>,
) {
    let mut pending: HashMap<String, (String, Instant)> = HashMap::new();

    loop {
        let wait = if pending.is_empty() {
            Duration::from_secs(60)
        } else {
            Duration::from_millis(40)
        };

        match rx.recv_timeout(wait) {
            Ok(WatcherMsg::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(WatcherMsg::Paths(paths)) => {
                let reg = registry.lock().expect("watcher mutex poisoned");
                if reg.files.is_empty() {
                    continue;
                }
                let now = Instant::now();
                for path in paths {
                    // Fast path: pure in-memory lookup with zero filesystem syscalls for sibling churn.
                    let fast_key = fast_path_key(&path);
                    if let Some((display_path, _)) = reg.files.get(&fast_key) {
                        pending.insert(fast_key, (display_path.clone(), now));
                        continue;
                    }
                    // Fallback to canonicalize only when the basename matches a watched file (e.g. symlinked dir).
                    let Some(event_name) = path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    let name_matches = reg.files.values().any(|(watched, _)| {
                        Path::new(watched)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|w| w.eq_ignore_ascii_case(event_name))
                    });
                    if !name_matches {
                        continue;
                    }
                    let norm = normalize_path(&path);
                    let key = path_key(&norm);
                    if let Some((display_path, _)) = reg.files.get(&key) {
                        pending.insert(key, (display_path.clone(), now));
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }

        if pending.is_empty() {
            continue;
        }
        let now = Instant::now();
        let ready_keys: Vec<String> = pending
            .iter()
            .filter(|(_, (_, seen_at))| now.duration_since(*seen_at) >= DEBOUNCE_WINDOW)
            .map(|(k, _)| k.clone())
            .collect();

        for key in ready_keys {
            if let Some((display_path, _)) = pending.remove(&key) {
                let mtime_ms = file_mtime_ms(Path::new(&display_path));
                let _ = events_tx.send(ServerEvent::PreviewFileChanged {
                    path: display_path,
                    mtime_ms,
                });
            }
        }
    }
}

pub fn file_mtime_ms(path: &Path) -> i64 {
    std::fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn fast_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    #[cfg(windows)]
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    #[cfg(not(windows))]
    let stripped = raw.as_ref();
    path_key(stripped)
}

pub fn path_key(path: &str) -> String {
    let slashes = path.replace('\\', "/");
    #[cfg(windows)]
    {
        slashes.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        slashes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watches_file_and_emits_debounced_change_event() {
        let dir = std::env::temp_dir().join(format!("eliv-watch-test-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let file = dir.join("live.md");
        std::fs::write(&file, "# initial\n").expect("write");
        let canon = std::fs::canonicalize(&file).expect("canon");

        let (tx, mut rx) = broadcast::channel(16);
        let watcher = FileWatcher::new(tx);
        let norm = watcher.watch(&canon).expect("watch");

        // Let the OS watcher finish registering before writing.
        std::thread::sleep(Duration::from_millis(80));
        std::fs::write(&file, "# updated\n").expect("update");

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut received = false;
        while Instant::now() < deadline {
            match rx.try_recv() {
                Ok(ServerEvent::PreviewFileChanged { path, .. })
                    if path_key(&path) == path_key(&norm) =>
                {
                    received = true;
                    break;
                }
                _ => std::thread::sleep(Duration::from_millis(30)),
            }
        }

        watcher.unwatch(&norm);
        {
            let reg = watcher.registry.lock().expect("reg");
            assert!(reg.files.is_empty(), "watched files should be empty after unwatch");
            assert!(reg.dirs.is_empty(), "watched parent dirs should be released after unwatch");
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(received, "expected PreviewFileChanged event after file write");
    }
}
