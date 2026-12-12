use crate::osc7501::{Osc7501Scanner, TerminalEvent};
use crate::ring::RingBuffer;
use anyhow::{Context, Result, anyhow};
use bytes::Bytes;
use eliv_core::SpawnSpec;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::broadcast;
use tracing::{debug, warn};

pub struct PtyAttachment {
    /// Replay bytes for a freshly reset terminal (see [`RingBuffer::snapshot`]).
    pub snapshot: Bytes,
    /// Older output was dropped, so the snapshot redraws only part of what a full-screen program painted.
    pub truncated: bool,
    pub cols: u16,
    pub rows: u16,
    pub rx: broadcast::Receiver<Bytes>,
}

#[derive(Debug, Clone)]
pub struct PtyExitInfo {
    pub session_id: String,
    pub exit_code: i32,
    pub killed: bool,
    /// Short ANSI-stripped excerpt from the end of PTY output when a process exits non-zero.
    pub output_excerpt: Option<String>,
}

/// Final scrollback snapshot captured when a PTY's reader reaches EOF.
#[derive(Debug, Clone)]
pub struct PtyOutputSnapshot {
    pub snapshot: Bytes,
    pub truncated: bool,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Default)]
struct PtyStreamHooks {
    on_status: Option<Box<dyn FnMut(TerminalEvent) + Send>>,
    on_eof: Option<Box<dyn FnOnce(PtyOutputSnapshot) + Send>>,
}

struct ActivePty {
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    /// Input queue drained by the PTY's own writer thread, so a child that stops reading its input
    /// (a busy process, a large paste) never blocks an async task. `None` once torn down.
    input_tx: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    killed: AtomicBool,
    scrollback: Mutex<RingBuffer>,
    size: Mutex<(u16, u16)>,
    output_tx: broadcast::Sender<Bytes>,
}

pub struct PtyManager {
    scrollback_bytes: usize,
    sessions: Arc<RwLock<HashMap<String, Arc<ActivePty>>>>,
}

impl PtyManager {
    pub fn new(scrollback_bytes: usize) -> Self {
        Self {
            scrollback_bytes,
            sessions: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn spawn<F>(
        &self,
        session_id: String,
        spec: &SpawnSpec,
        cols: u16,
        rows: u16,
        on_exit: F,
    ) -> Result<()>
    where
        F: FnOnce(PtyExitInfo) + Send + 'static,
    {
        self.spawn_inner(session_id, spec, cols, rows, on_exit, PtyStreamHooks::default())
    }

    /// Spawns a PTY and invokes `on_status` in arrival order for live OSC 7501 status and OSC 0/2 title changes.
    /// Status updates are scanned only from live output, never replayed on WebSocket reconnect.
    pub fn spawn_with_status<F, S>(
        &self,
        session_id: String,
        spec: &SpawnSpec,
        cols: u16,
        rows: u16,
        on_exit: F,
        on_status: S,
    ) -> Result<()>
    where
        F: FnOnce(PtyExitInfo) + Send + 'static,
        S: FnMut(TerminalEvent) + Send + 'static,
    {
        self.spawn_inner(
            session_id,
            spec,
            cols,
            rows,
            on_exit,
            PtyStreamHooks {
                on_status: Some(Box::new(on_status)),
                on_eof: None,
            },
        )
    }

    /// Spawns a short-lived PTY and captures its final scrollback snapshot once the reader reaches EOF,
    /// so clients connecting slightly after a quick exit can still replay the complete terminal output.
    pub fn spawn_with_eof<F, E>(
        &self,
        session_id: String,
        spec: &SpawnSpec,
        cols: u16,
        rows: u16,
        on_exit: F,
        on_eof: E,
    ) -> Result<()>
    where
        F: FnOnce(PtyExitInfo) + Send + 'static,
        E: FnOnce(PtyOutputSnapshot) + Send + 'static,
    {
        self.spawn_inner(
            session_id,
            spec,
            cols,
            rows,
            on_exit,
            PtyStreamHooks {
                on_status: None,
                on_eof: Some(Box::new(on_eof)),
            },
        )
    }

    fn spawn_inner<F>(
        &self,
        session_id: String,
        spec: &SpawnSpec,
        cols: u16,
        rows: u16,
        on_exit: F,
        hooks: PtyStreamHooks,
    ) -> Result<()>
    where
        F: FnOnce(PtyExitInfo) + Send + 'static,
    {
        let PtyStreamHooks {
            mut on_status,
            on_eof,
        } = hooks;
        let cols = cols.max(20);
        let rows = rows.max(5);

        // If already alive, avoid double-spawning.
        if self.is_alive(&session_id) {
            return Ok(());
        }

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("failed to open PTY")?;

        let cmd = build_command(spec);

        let mut child = pair
            .slave
            .spawn_command(cmd)
            .with_context(|| format!("failed to spawn {}", spec.program.display()))?;
        drop(pair.slave);

        let killer = child.clone_killer();
        let mut reader = pair
            .master
            .try_clone_reader()
            .context("failed to clone PTY reader")?;
        let writer = pair
            .master
            .take_writer()
            .context("failed to take PTY writer")?;
        let (input_tx, input_rx) = mpsc::channel::<Vec<u8>>();
        let writer_sid = session_id.clone();
        std::thread::Builder::new()
            .name(format!("eliv-pty-write-{writer_sid}"))
            .spawn(move || {
                if let Err(err) = run_input_writer(&input_rx, writer) {
                    debug!(session_id = %writer_sid, error = %err, "pty write ended");
                }
            })
            .context("failed to spawn PTY writer thread")?;

        let (output_tx, _) = broadcast::channel(512);
        let active = Arc::new(ActivePty {
            master: Mutex::new(Some(pair.master)),
            input_tx: Mutex::new(Some(input_tx)),
            killer: Mutex::new(killer),
            killed: AtomicBool::new(false),
            scrollback: Mutex::new(RingBuffer::new(self.scrollback_bytes)),
            size: Mutex::new((cols, rows)),
            output_tx,
        });

        {
            let mut map = self.sessions.write().expect("pty map lock poisoned");
            map.insert(session_id.clone(), Arc::clone(&active));
        }

        // Dedicated reader thread pumping PTY output into ring buffer + broadcast channel.
        let (eof_tx, eof_rx) = mpsc::channel::<()>();
        let reader_active = Arc::clone(&active);
        let reader_sid = session_id.clone();
        std::thread::Builder::new()
            .name(format!("eliv-pty-read-{reader_sid}"))
            .spawn(move || {
                let mut buf = vec![0u8; 65_536];
                let mut osc7501 = Osc7501Scanner::default();
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => {
                            debug!(session_id = %reader_sid, "pty EOF");
                            break;
                        }
                        Ok(n) => {
                            let raw = &buf[..n];
                            let has_dsr = raw.windows(4).any(|w| w == b"\x1b[6n");
                            let has_live_clients = reader_active.output_tx.receiver_count() > 0;
                            if has_dsr && !has_live_clients {
                                // Windows ConPTY emits ESC[6n on startup and blocks until a CPR reply arrives.
                                // When no terminal emulator is attached yet, answer immediately so the child boots.
                                reader_active.queue_input(b"\x1b[1;1R");
                            }
                            let chunk = Bytes::copy_from_slice(raw);
                            {
                                // Never persist ESC[6n in scrollback so reconnecting xterm.js clients do not
                                // emit spurious cursor-position replies into a live session's stdin.
                                let cleaned = if has_dsr {
                                    strip_dsr_query(raw)
                                } else {
                                    Vec::new()
                                };
                                let mut ring = reader_active
                                    .scrollback
                                    .lock()
                                    .expect("scrollback mutex poisoned");
                                if has_dsr {
                                    ring.push(&cleaned);
                                } else {
                                    ring.push(&chunk);
                                }
                            }
                            let _ = reader_active.output_tx.send(chunk);
                            if let Some(cb) = on_status.as_mut() {
                                osc7501.feed_events(raw, cb);
                            }
                        }
                        Err(err) => {
                            debug!(session_id = %reader_sid, error = %err, "pty read ended");
                            break;
                        }
                    }
                }
                if let Some(cb) = on_eof {
                    let (snapshot, truncated) = {
                        let ring = reader_active
                            .scrollback
                            .lock()
                            .expect("scrollback mutex poisoned");
                        (ring.snapshot(), ring.is_truncated())
                    };
                    let (cols, rows) = *reader_active.size.lock().expect("size mutex poisoned");
                    cb(PtyOutputSnapshot {
                        snapshot,
                        truncated,
                        cols,
                        rows,
                    });
                }
                let _ = eof_tx.send(());
            })
            .context("failed to spawn PTY reader thread")?;

        // Dedicated exit watcher thread cleaning up map entry and notifying server state.
        let sessions_ref = Arc::clone(&self.sessions);
        let wait_active = Arc::clone(&active);
        let wait_sid = session_id.clone();
        std::thread::Builder::new()
            .name(format!("eliv-pty-wait-{wait_sid}"))
            .spawn(move || {
                let exit_code = match child.wait() {
                    Ok(status) => status.exit_code() as i32,
                    Err(err) => {
                        warn!(session_id = %wait_sid, error = %err, "pty wait failed");
                        -1
                    }
                };
                let killed = wait_active.killed.load(Ordering::SeqCst);
                {
                    let mut map = sessions_ref.write().expect("pty map lock poisoned");
                    if map
                        .get(&wait_sid)
                        .is_some_and(|cur| Arc::ptr_eq(cur, &wait_active))
                    {
                        map.remove(&wait_sid);
                    }
                }
                // Release PTY master/writer handles so reader thread observes clean EOF (closing the
                // input queue lets the writer thread finish and drop its handle).
                *wait_active.input_tx.lock().expect("input mutex poisoned") = None;
                *wait_active.master.lock().expect("master mutex poisoned") = None;
                let output_excerpt = if exit_code != 0 && !killed {
                    let _ = eof_rx.recv_timeout(std::time::Duration::from_millis(250));
                    let snapshot = wait_active
                        .scrollback
                        .lock()
                        .expect("scrollback mutex poisoned")
                        .snapshot();
                    extract_exit_error_excerpt(&snapshot)
                } else {
                    None
                };
                on_exit(PtyExitInfo {
                    session_id: wait_sid,
                    exit_code,
                    killed,
                    output_excerpt,
                });
            })
            .context("failed to spawn PTY wait thread")?;

        Ok(())
    }

    pub fn attach(&self, session_id: &str) -> Option<PtyAttachment> {
        let active = {
            let map = self.sessions.read().expect("pty map lock poisoned");
            map.get(session_id).cloned()?
        };
        // Lock scrollback while subscribing so no chunks are dropped between snapshot and stream.
        let ring = active.scrollback.lock().expect("scrollback mutex poisoned");
        let rx = active.output_tx.subscribe();
        let snapshot = ring.snapshot();
        let truncated = ring.is_truncated();
        drop(ring);
        let (cols, rows) = *active.size.lock().expect("size mutex poisoned");
        Some(PtyAttachment {
            snapshot,
            truncated,
            cols,
            rows,
            rx,
        })
    }

    /// Queues client input for a live PTY without blocking; the PTY's writer thread delivers it in
    /// order. Returns `false` when the PTY has already exited or is being torn down — input racing a
    /// stop/quit (a last keystroke, focus report or automatic terminal reply) is expected and dropped.
    pub fn write(&self, session_id: &str, data: &[u8]) -> bool {
        let active = {
            let map = self.sessions.read().expect("pty map lock poisoned");
            let Some(active) = map.get(session_id).cloned() else {
                return false;
            };
            active
        };
        active.queue_input(data)
    }

    pub fn resize(&self, session_id: &str, cols: u16, rows: u16) -> Result<()> {
        let cols = cols.max(20);
        let rows = rows.max(5);
        let active = {
            let map = self.sessions.read().expect("pty map lock poisoned");
            map.get(session_id)
                .cloned()
                .ok_or_else(|| anyhow!("no live PTY for session {session_id}"))?
        };
        {
            let mut size = active.size.lock().expect("size mutex poisoned");
            if *size == (cols, rows) {
                return Ok(());
            }
            let guard = active.master.lock().expect("master mutex poisoned");
            if let Some(master) = guard.as_ref() {
                master.resize(PtySize {
                    rows,
                    cols,
                    pixel_width: 0,
                    pixel_height: 0,
                })?;
            }
            *size = (cols, rows);
        }
        Ok(())
    }

    pub fn kill(&self, session_id: &str) -> bool {
        let active = {
            let mut map = self.sessions.write().expect("pty map lock poisoned");
            map.remove(session_id)
        };
        if let Some(active) = active {
            terminate_active(session_id, &active);
            true
        } else {
            false
        }
    }

    pub fn kill_all(&self) {
        let all: Vec<(String, Arc<ActivePty>)> = {
            let mut map = self.sessions.write().expect("pty map lock poisoned");
            map.drain().collect()
        };
        for (sid, active) in all {
            terminate_active(&sid, &active);
        }
    }

    pub fn is_alive(&self, session_id: &str) -> bool {
        let map = self.sessions.read().expect("pty map lock poisoned");
        map.contains_key(session_id)
    }

    pub fn alive_ids(&self) -> HashSet<String> {
        let map = self.sessions.read().expect("pty map lock poisoned");
        map.keys().cloned().collect()
    }
}

impl ActivePty {
    /// Queues bytes for the writer thread. `false` once the PTY is torn down or its writer has stopped.
    fn queue_input(&self, data: &[u8]) -> bool {
        let guard = self.input_tx.lock().expect("input mutex poisoned");
        guard
            .as_ref()
            .is_some_and(|tx| tx.send(data.to_vec()).is_ok())
    }
}

/// Delivers queued input to the PTY in order until the queue closes (teardown) or a write fails
/// (the child or pseudo console is gone). Runs on the PTY's dedicated writer thread.
fn run_input_writer(
    input: &mpsc::Receiver<Vec<u8>>,
    mut writer: impl Write,
) -> std::io::Result<()> {
    while let Ok(data) = input.recv() {
        writer.write_all(&data)?;
        writer.flush()?;
    }
    Ok(())
}

fn terminate_active(session_id: &str, active: &ActivePty) {
    active.killed.store(true, Ordering::SeqCst);
    let mut killer = active.killer.lock().expect("killer mutex poisoned");
    if let Err(err) = killer.kill() {
        debug!(session_id = %session_id, error = %err, "pty kill returned non-fatal error");
    }
    *active.input_tx.lock().expect("input mutex poisoned") = None;
    *active.master.lock().expect("master mutex poisoned") = None;
}

fn build_command(spec: &SpawnSpec) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(&spec.program);
    cmd.args(&spec.args);
    cmd.cwd(&spec.cwd);
    for key in &spec.env_remove {
        cmd.env_remove(key);
    }
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    cmd
}

fn strip_dsr_query(input: &[u8]) -> Vec<u8> {
    let needle = b"\x1b[6n";
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if i + needle.len() <= input.len() && &input[i..i + needle.len()] == needle {
            i += needle.len();
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
    out
}

const MAX_EXIT_EXCERPT_CHARS: usize = 300;
const ERROR_KEYWORDS: &[&str] = &[
    "error",
    "fatal",
    "panic",
    "failed",
    "invalid",
    "unknown option",
    "unexpected argument",
    "permission denied",
    "not found",
    "cannot ",
    "refusing",
];

/// Extracts a readable single-line diagnostic excerpt from raw PTY output after a non-zero exit.
/// Replaces cursor-positioning CSI sequences with line breaks so TUI error text is not glued to
/// adjacent status bar cells.
pub(crate) fn extract_exit_error_excerpt(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(raw);
    let cleaned = strip_ansi_preserving_breaks(&text);
    let candidates: Vec<String> = cleaned
        .lines()
        .map(collapse_whitespace)
        .filter(|line| is_readable_diagnostic_line(line))
        .collect();
    let chosen = candidates
        .iter()
        .rev()
        .find(|line| {
            let lower = line.to_ascii_lowercase();
            ERROR_KEYWORDS.iter().any(|kw| lower.contains(kw))
        })
        .or_else(|| candidates.last())?;
    Some(truncate_chars(chosen, MAX_EXIT_EXCERPT_CHARS))
}

fn strip_ansi_preserving_breaks(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            if i + 1 >= bytes.len() {
                break;
            }
            match bytes[i + 1] {
                b'[' => {
                    // CSI: ESC [ <params> <intermediates> <final 0x40..=0x7E>
                    i += 2;
                    while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                        i += 1;
                    }
                    if i < bytes.len() {
                        let final_byte = bytes[i];
                        i += 1;
                        if matches!(final_byte, b'H' | b'f' | b'E' | b'F' | b'J' | b'K' | b'G' | b'd') {
                            out.push('\n');
                        } else if final_byte == b'C' {
                            out.push(' ');
                        }
                    }
                }
                b']' | b'P' | b'_' | b'^' | b'X' => {
                    // OSC / DCS / APC / PM / SOS terminated by BEL or ST (ESC \)
                    i += 2;
                    while i < bytes.len() {
                        if bytes[i] == 0x07 {
                            i += 1;
                            break;
                        }
                        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                }
                b'(' | b')' | b'*' | b'+' => {
                    // 3-byte charset designation sequence (e.g. ESC ( B)
                    i = (i + 3).min(bytes.len());
                }
                _ => {
                    // 2-byte ESC sequence (e.g. ESC =, ESC >)
                    i += 2;
                }
            }
            continue;
        }
        if bytes[i] == b'\r' {
            out.push('\n');
            i += 1;
            continue;
        }
        if bytes[i] < 0x20 && bytes[i] != b'\n' && bytes[i] != b'\t' {
            i += 1;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn collapse_whitespace(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_readable_diagnostic_line(line: &str) -> bool {
    let alnum = line.chars().filter(|c| c.is_alphanumeric()).count();
    if alnum < 4 {
        return false;
    }
    let total = line.chars().filter(|c| !c.is_whitespace()).count();
    // Skip TUI banners/braille art/box-drawing borders.
    let decorative = line
        .chars()
        .filter(|&c| {
            ('\u{2500}'..='\u{259F}').contains(&c) || ('\u{2800}'..='\u{28FF}').contains(&c)
        })
        .count();
    decorative * 2 < total
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    #[test]
    fn write_to_exited_pty_is_dropped_not_an_error() {
        let mgr = PtyManager::new(1024);
        assert!(!mgr.write("gone-session", b"\x1b[O"));
    }

    #[test]
    fn input_writer_delivers_queued_input_in_order_until_the_queue_closes() {
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        tx.send(b"echo ".to_vec()).unwrap();
        tx.send(b"hi\r".to_vec()).unwrap();
        tx.send(b"\x1b[1;1R".to_vec()).unwrap();
        drop(tx);
        let mut out = Vec::new();
        run_input_writer(&rx, &mut out).expect("in-memory writes succeed");
        assert_eq!(out, b"echo hi\r\x1b[1;1R");
    }

    #[test]
    fn input_writer_stops_at_the_first_failed_write() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        tx.send(b"lost".to_vec()).unwrap();
        tx.send(b"never read".to_vec()).unwrap();
        assert!(run_input_writer(&rx, Broken).is_err());
        drop(rx);
        assert!(
            tx.send(b"late".to_vec()).is_err(),
            "queue closes once the writer stops"
        );
    }

    #[test]
    fn build_command_removes_inherited_vars_before_applying_overrides() {
        let (inherited_key, _) = std::env::vars()
            .find(|(k, v)| !k.is_empty() && !v.is_empty())
            .expect("process should have at least one env var");

        let mut env = BTreeMap::new();
        env.insert("ELIV_EXPLICIT_VAR".to_string(), "ok".to_string());
        env.insert("ELIV_OVERRIDE_REMOVED".to_string(), "kept".to_string());

        let spec = SpawnSpec {
            program: PathBuf::from("echo"),
            args: vec!["hi".to_string()],
            cwd: PathBuf::from("."),
            env,
            env_remove: vec![
                inherited_key.clone(),
                "ELIV_OVERRIDE_REMOVED".to_string(),
            ],
            assigned_native_id: None,
        };

        let cmd = build_command(&spec);
        assert!(
            cmd.get_env(&inherited_key).is_none(),
            "expected inherited env var {inherited_key} to be removed"
        );
        assert_eq!(
            cmd.get_env("ELIV_EXPLICIT_VAR").and_then(|v| v.to_str()),
            Some("ok")
        );
        assert_eq!(
            cmd.get_env("ELIV_OVERRIDE_REMOVED").and_then(|v| v.to_str()),
            Some("kept"),
            "explicit spec.env values must override env_remove"
        );
    }

    #[test]
    fn extract_exit_error_excerpt_isolates_tui_error_lines_from_conpty_output() {
        let raw = concat!(
            "\x1b]0;codex\x07",
            "⣀⣤⣤⣤⣀⣀\r\n",
            "────────────────────────\r\n",
            "\x1b[20;1H? for shortcuts\x1b[20;20HD:\\dev\\eliv\x1b[21;1H",
            "\x1b[31mError adding directories: Ignoring --add-dir (D:\\dev\\notes) because the effective permissions do not allow additional writable roots.\x1b[0m\r\n"
        );
        assert_eq!(
            extract_exit_error_excerpt(raw.as_bytes()).as_deref(),
            Some(
                "Error adding directories: Ignoring --add-dir (D:\\dev\\notes) because the effective permissions do not allow additional writable roots."
            )
        );
    }

    #[test]
    fn extract_exit_error_excerpt_ignores_empty_or_decorative_output() {
        assert_eq!(extract_exit_error_excerpt(b"\x1b[2J\x1b[H   \r\n"), None);
        assert_eq!(extract_exit_error_excerpt("───────\n⣀⣤⣤⣤\n".as_bytes()), None);
        assert_eq!(
            extract_exit_error_excerpt(b"custom binary failed to initialize\r\n").as_deref(),
            Some("custom binary failed to initialize")
        );
    }
}
