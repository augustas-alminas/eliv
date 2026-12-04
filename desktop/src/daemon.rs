use anyhow::{Context, Result, bail};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const HEALTH_PROBE_TIMEOUT: Duration = Duration::from_millis(300);
const STARTUP_WAIT_BUDGET: Duration = Duration::from_secs(10);
const SHUTDOWN_WAIT_BUDGET: Duration = Duration::from_secs(3);

#[derive(Debug, Clone)]
pub struct DaemonConfig {
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub bind_host: String,
    pub connect_host: String,
    pub port: u16,
    pub base_url: String,
    pub ui_dir: Option<PathBuf>,
}

impl DaemonConfig {
    pub fn new(
        config_path: PathBuf,
        data_dir: PathBuf,
        bind_host: String,
        port: u16,
        ui_dir: Option<PathBuf>,
    ) -> Self {
        let connect_host = connect_host_for(&bind_host);
        let base_url = format!("http://{connect_host}:{port}/");
        Self {
            config_path,
            data_dir,
            bind_host,
            connect_host,
            port,
            base_url,
            ui_dir,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonStatus {
    AttachedExisting,
    StartedNew,
}

pub struct ManagedDaemon {
    pub config: DaemonConfig,
    child: Option<Child>,
    shutdown_token: Option<String>,
    ui_token: Option<String>,
    log_path: PathBuf,
}

impl ManagedDaemon {
    pub fn new(config: DaemonConfig) -> Self {
        let log_path = config.data_dir.join("eliv-daemon.log");
        Self {
            config,
            child: None,
            shutdown_token: None,
            ui_token: None,
            log_path,
        }
    }

    /// Returns the per-launch UI capability token for an owned daemon, if running.
    pub fn ui_token(&self) -> Option<String> {
        self.ui_token.clone()
    }

    pub fn is_healthy(&self) -> bool {
        probe_health(&self.config.connect_host, self.config.port)
    }

    /// True when an externally started `eliv serve` (not spawned by this desktop process) is listening on the port.
    pub fn is_external_running(&mut self) -> bool {
        if let Some(child) = self.child.as_mut()
            && matches!(child.try_wait(), Ok(Some(_)))
        {
            self.child = None;
            self.shutdown_token = None;
            self.ui_token = None;
        }
        self.child.is_none() && self.is_healthy()
    }

    pub fn ensure_running(&mut self) -> Result<DaemonStatus> {
        if let Some(child) = self.child.as_mut()
            && matches!(child.try_wait(), Ok(Some(_)))
        {
            self.child = None;
            self.shutdown_token = None;
            self.ui_token = None;
        }

        if self.is_healthy() {
            return Ok(DaemonStatus::AttachedExisting);
        }

        let eliv_bin = resolve_eliv_binary()?;
        fs::create_dir_all(&self.config.data_dir).with_context(|| {
            format!(
                "Failed to create ELIV data directory {}",
                self.config.data_dir.display()
            )
        })?;

        let log_file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&self.log_path)
            .with_context(|| {
                format!("Failed to open daemon log {}", self.log_path.display())
            })?;
        let err_file = log_file.try_clone()?;

        let token = uuid::Uuid::new_v4().to_string();
        let ui_token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let mut cmd = Command::new(&eliv_bin);
        cmd.arg("--config")
            .arg(&self.config.config_path)
            .arg("--data-dir")
            .arg(&self.config.data_dir)
            .arg("serve")
            .arg("--host")
            .arg(&self.config.bind_host)
            .arg("--port")
            .arg(self.config.port.to_string())
            .env("ELIV_SHUTDOWN_TOKEN", &token)
            .env("ELIV_UI_TOKEN", &ui_token)
            // Started in the data folder, the daemon finds no repository's `web/apps/eliv-web/dist` to serve.
            .current_dir(&self.config.data_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log_file))
            .stderr(Stdio::from(err_file));

        if let Some(ref ui_dir) = self.config.ui_dir {
            cmd.arg("--ui-dir").arg(ui_dir);
        }

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd.spawn().with_context(|| {
            format!(
                "Failed to spawn ELIV daemon ({})",
                eliv_bin.display()
            )
        })?;

        let deadline = Instant::now() + STARTUP_WAIT_BUDGET;
        while Instant::now() < deadline {
            if self.is_healthy() {
                self.child = Some(child);
                self.shutdown_token = Some(token);
                self.ui_token = Some(ui_token);
                return Ok(DaemonStatus::StartedNew);
            }
            if let Ok(Some(exit)) = child.try_wait() {
                bail!(
                    "ELIV daemon exited early with status {exit} (binary: {}).",
                    eliv_bin.display()
                );
            }
            std::thread::sleep(Duration::from_millis(60));
        }

        let _ = child.kill();
        let _ = child.wait();
        bail!(
            "Timed out waiting for ELIV daemon at {} (binary: {}).",
            self.config.base_url,
            eliv_bin.display()
        );
    }

    pub fn shutdown_if_owned(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        let token = self.shutdown_token.take();
        self.ui_token = None;

        if let Some(tok) = token {
            let _ = request_graceful_shutdown(&self.config.connect_host, self.config.port, &tok);
            let deadline = Instant::now() + SHUTDOWN_WAIT_BUDGET;
            while Instant::now() < deadline {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }

        let _ = child.kill();
        let _ = child.wait();
    }

    pub fn read_log_tail(&self, max_lines: usize) -> String {
        let Ok(content) = fs::read_to_string(&self.log_path) else {
            return String::new();
        };
        let lines: Vec<&str> = content.lines().collect();
        let start = lines.len().saturating_sub(max_lines);
        lines[start..].join("\n")
    }
}

pub fn connect_host_for(bind_host: &str) -> String {
    let trimmed = bind_host.trim();
    if trimmed.is_empty() || trimmed == "0.0.0.0" || trimmed == "::" || trimmed == "[::]" {
        "127.0.0.1".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn is_allowed_in_app_url(url: &str, connect_host: &str, port: u16) -> bool {
    let lower = url.to_ascii_lowercase();
    if lower == "about:blank"
        || lower.starts_with("tauri://")
        || lower.starts_with("http://tauri.localhost")
        || lower.starts_with("https://tauri.localhost")
        || lower.starts_with("blob:")
        || lower.starts_with("data:")
    {
        return true;
    }

    let allowed_origins = [
        format!("http://{}:{port}", connect_host.to_ascii_lowercase()),
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
    ];
    allowed_origins.iter().any(|origin| {
        lower == *origin
            || lower
                .strip_prefix(origin)
                .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#'))
    })
}

fn resolve_eliv_binary() -> Result<PathBuf> {
    if let Ok(explicit) = std::env::var("ELIV_BIN") {
        let path = PathBuf::from(explicit.trim());
        if path.is_file() {
            return Ok(path);
        }
    }

    let bin_name = if cfg!(windows) { "eliv.exe" } else { "eliv" };
    if let Ok(current) = std::env::current_exe()
        && let Some(dir) = current.parent()
    {
        let sibling = dir.join(bin_name);
        if sibling.is_file() {
            return Ok(sibling);
        }
        // Dev convenience: `desktop/target/{debug,release}/eliv-desktop.exe` -> repo `target/{release,debug}/eliv.exe`
        if let Some(repo_root) = find_repo_root(dir) {
            for profile in ["release", "debug"] {
                let candidate = repo_root.join("target").join(profile).join(bin_name);
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
    }

    if let Ok(found) = which::which("eliv") {
        return Ok(found);
    }

    bail!(
        "Could not locate `{bin_name}` next to eliv-desktop or on PATH. Build `eliv` first (`cargo build --release --bin eliv`) or set ELIV_BIN."
    )
}

fn find_repo_root(start: &Path) -> Option<PathBuf> {
    for ancestor in start.ancestors().take(6) {
        if ancestor.join("Cargo.toml").is_file() && ancestor.join("crates").is_dir() {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

fn connect_local(host: &str, port: u16, timeout: Duration) -> Option<TcpStream> {
    let addr: SocketAddr = (host, port).to_socket_addrs().ok()?.next()?;
    let stream = TcpStream::connect_timeout(&addr, timeout).ok()?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    Some(stream)
}

pub fn probe_health(host: &str, port: u16) -> bool {
    let Some(mut stream) = connect_local(host, port, HEALTH_PROBE_TIMEOUT) else {
        return false;
    };
    let req = format!(
        "GET /api/health HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    parse_health_response(&raw)
}

fn parse_health_response(raw: &[u8]) -> bool {
    let text = String::from_utf8_lossy(raw);
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return false;
    };
    let Some(status_line) = head.lines().next() else {
        return false;
    };
    if !status_line.contains(" 200 ") && !status_line.ends_with(" 200") {
        return false;
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(body.trim()) else {
        return false;
    };
    val.get("status").and_then(|v| v.as_str()) == Some("ok")
        && val.get("platform").and_then(|v| v.as_str()).is_some()
}

fn request_graceful_shutdown(host: &str, port: u16, token: &str) -> Result<()> {
    let Some(mut stream) = connect_local(host, port, Duration::from_millis(500)) else {
        bail!("Could not reach ELIV daemon for graceful shutdown");
    };
    let body = serde_json::json!({ "token": token }).to_string();
    let req = format!(
        "POST /api/internal/shutdown HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(req.as_bytes())?;
    let mut resp = Vec::new();
    let _ = stream.read_to_end(&mut resp);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_host_maps_wildcard_to_loopback() {
        assert_eq!(connect_host_for("0.0.0.0"), "127.0.0.1");
        assert_eq!(connect_host_for("::"), "127.0.0.1");
        assert_eq!(connect_host_for("127.0.0.1"), "127.0.0.1");
        assert_eq!(connect_host_for("localhost"), "localhost");
    }

    #[test]
    fn parse_health_response_validates_eliv_payload() {
        let ok = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"status\":\"ok\",\"version\":\"0.1.0\",\"uptime_ms\":12,\"platform\":\"windows\"}";
        assert!(parse_health_response(ok));

        let html = b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<html>other app</html>";
        assert!(!parse_health_response(html));

        let err = b"HTTP/1.1 500 Internal Server Error\r\n\r\n{\"status\":\"ok\",\"platform\":\"windows\"}";
        assert!(!parse_health_response(err));
    }

    #[test]
    fn allowed_in_app_urls_keep_external_links_outside() {
        assert!(is_allowed_in_app_url("http://127.0.0.1:7420/", "127.0.0.1", 7420));
        assert!(is_allowed_in_app_url("http://localhost:7420/sessions/1", "127.0.0.1", 7420));
        assert!(is_allowed_in_app_url("http://tauri.localhost/index.html", "127.0.0.1", 7420));
        assert!(is_allowed_in_app_url("about:blank", "127.0.0.1", 7420));

        assert!(!is_allowed_in_app_url("https://github.com/example/repo", "127.0.0.1", 7420));
        assert!(!is_allowed_in_app_url("http://127.0.0.1:74209/", "127.0.0.1", 7420));
        assert!(!is_allowed_in_app_url("http://127.0.0.1:8080/", "127.0.0.1", 7420));
    }
}
