//! Staged desktop auto-updater commands (`check_update`, `download_update`, `apply_update`) gated by a
//! runtime capability scoped strictly to the active local daemon origin and `main` window. Never exposes
//! raw updater JS APIs to the webview.

use crate::DesktopState;
use serde::Serialize;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::ipc::CapabilityBuilder;
use tauri::{AppHandle, Manager, Webview};
use tauri_plugin_updater::{Update, UpdaterExt};

const DEFAULT_CHANNEL: &str = "stable";
const PROGRESS_MIN_BYTES: u64 = 64 * 1024;
const PROGRESS_MIN_INTERVAL: Duration = Duration::from_millis(80);

pub(crate) struct StagedUpdate {
    pub(crate) version: String,
    pub(crate) date: Option<String>,
    pub(crate) body: Option<String>,
    pub(crate) release_url: Option<String>,
    pub(crate) update: Update,
    pub(crate) bytes: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct UpdaterState {
    pub(crate) pending_check: Option<Update>,
    pub(crate) staged: Option<StagedUpdate>,
    pub(crate) downloading: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateCheckResult {
    /// `"up_to_date"`, `"available"`, `"ready"`, or `"unconfigured"` (when no Ed25519 pubkey is baked in).
    pub status: &'static str,
    pub current_version: String,
    pub channel: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadUpdateResult {
    pub version: String,
    pub channel: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_url: Option<String>,
    pub bytes_len: usize,
}

#[derive(Debug, Clone, Serialize)]
struct UpdateProgressPayload<'a> {
    version: &'a str,
    downloaded: u64,
    total: Option<u64>,
}

struct DownloadGuard {
    app: AppHandle,
}

impl Drop for DownloadGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.app.state::<DesktopState>().updater.lock() {
            guard.downloading = false;
        }
    }
}

/// Granted at runtime only to the exact local daemon origin and `main` window, never in static `capabilities/`.
pub fn updater_capability(daemon_origin: &str, window: &str) -> CapabilityBuilder {
    CapabilityBuilder::new("desktop-updater")
        .remote(format!("{daemon_origin}/*"))
        .local(false)
        .window(window)
        .permission("allow-check-update")
        .permission("allow-download-update")
        .permission("allow-apply-update")
}

/// Returns the non-empty Ed25519 public key configured for the updater, or `None` in unsigned/dev builds.
pub fn configured_pubkey(app: &AppHandle) -> Option<String> {
    let updater_cfg = app.config().plugins.0.get("updater")?;
    let key = updater_cfg.get("pubkey")?.as_str()?.trim();
    if key.is_empty() {
        None
    } else {
        Some(key.to_string())
    }
}

fn verify_origin(window_origin: Option<&str>, daemon_origin: &str) -> Result<(), String> {
    match window_origin {
        Some(origin) if origin.eq_ignore_ascii_case(daemon_origin) => Ok(()),
        _ => Err("Update commands are only permitted from the local ELIV workbench origin".to_string()),
    }
}

fn release_url_from_homepage(homepage: Option<&str>, version: &str) -> Option<String> {
    let base = homepage?.trim().trim_end_matches('/');
    if !(base.starts_with("https://github.com/") || base.starts_with("http://github.com/")) {
        return None;
    }
    let clean_ver = version.trim().trim_start_matches('v');
    if clean_ver.is_empty() {
        return None;
    }
    Some(format!("{base}/releases/tag/v{clean_ver}"))
}

fn release_url_for(app: &AppHandle, version: &str) -> Option<String> {
    release_url_from_homepage(app.config().bundle.homepage.as_deref(), version)
}

/// Normalizes `time::OffsetDateTime::to_string()` (`"2026-12-01 14:30:00.0 +00:00:00"`) into ISO-8601/RFC3339.
fn normalize_release_date(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains('T') {
        return trimmed.to_string();
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() != 3 {
        return trimmed.to_string();
    }
    let date_part = parts[0];
    let time_part = parts[1].split('.').next().unwrap_or(parts[1]);
    let offset_part = parts[2];
    let offset = if offset_part == "+00:00:00" || offset_part == "-00:00:00" || offset_part == "+00:00" {
        "Z".to_string()
    } else if offset_part.len() == 9 && offset_part.ends_with(":00") {
        offset_part[..6].to_string()
    } else {
        offset_part.to_string()
    };
    format!("{date_part}T{time_part}{offset}")
}

fn tray_menu_label(status: &str, version: Option<&str>) -> String {
    match (status, version) {
        ("ready", Some(ver)) => format!("Restart to Update (v{ver})…"),
        ("available", Some(ver)) => format!("Update Available (v{ver})…"),
        _ => "Check for Updates…".to_string(),
    }
}

fn sync_tray_label(app: &AppHandle, status: &str, version: Option<&str>) {
    let label = tray_menu_label(status, version);
    if let Ok(slot) = app.state::<DesktopState>().updates_menu_item.lock()
        && let Some(item) = slot.as_ref()
    {
        let _ = item.set_text(label);
    }
}

fn emit_progress(webview: &Webview, version: &str, downloaded: u64, total: Option<u64>) {
    let payload = UpdateProgressPayload {
        version,
        downloaded,
        total,
    };
    if let Ok(json) = serde_json::to_string(&payload) {
        let script = format!(
            "window.dispatchEvent(new CustomEvent('eliv:update-progress', {{ detail: {json} }}));"
        );
        let _ = webview.eval(&script);
    }
}

fn emit_applying(webview: &Webview) {
    let _ = webview.eval("window.dispatchEvent(new CustomEvent('eliv:update-applying'));");
}

#[tauri::command]
pub async fn check_update(app: AppHandle, webview: Webview) -> Result<UpdateCheckResult, String> {
    let daemon_origin = app.state::<DesktopState>().daemon_origin.clone();
    let window_origin = webview.url().ok().map(|u| u.origin().ascii_serialization());
    verify_origin(window_origin.as_deref(), &daemon_origin)?;

    let current_version = app.package_info().version.to_string();
    if configured_pubkey(&app).is_none() {
        sync_tray_label(&app, "unconfigured", None);
        return Ok(UpdateCheckResult {
            status: "unconfigured",
            current_version,
            channel: DEFAULT_CHANNEL,
            version: None,
            date: None,
            body: None,
            release_url: None,
        });
    }

    let updater = app
        .updater()
        .map_err(|e| format!("Updater unavailable: {e}"))?;
    let found = updater
        .check()
        .await
        .map_err(|e| format!("Could not check for updates: {e}"))?;

    match found {
        Some(update) => {
            let version = update.version.clone();
            let date = update.date.map(|d| normalize_release_date(&d.to_string()));
            let body = update.body.clone();
            let release_url = release_url_for(&app, &version);

            let already_staged = {
                let state = app.state::<DesktopState>();
                let mut guard = state.updater.lock().expect("updater mutex poisoned");
                if let Some(staged) = guard.staged.as_mut()
                    && staged.version == version
                {
                    staged.date = date.clone();
                    staged.body = body.clone();
                    staged.release_url = release_url.clone();
                    guard.pending_check = None;
                    true
                } else {
                    guard.pending_check = Some(update);
                    false
                }
            };

            let status = if already_staged { "ready" } else { "available" };
            sync_tray_label(&app, status, Some(&version));

            Ok(UpdateCheckResult {
                status,
                current_version,
                channel: DEFAULT_CHANNEL,
                version: Some(version),
                date,
                body,
                release_url,
            })
        }
        None => {
            {
                let state = app.state::<DesktopState>();
                let mut guard = state.updater.lock().expect("updater mutex poisoned");
                guard.pending_check = None;
                guard.staged = None;
            }
            sync_tray_label(&app, "up_to_date", None);
            Ok(UpdateCheckResult {
                status: "up_to_date",
                current_version,
                channel: DEFAULT_CHANNEL,
                version: None,
                date: None,
                body: None,
                release_url: None,
            })
        }
    }
}

#[tauri::command]
pub async fn download_update(app: AppHandle, webview: Webview) -> Result<DownloadUpdateResult, String> {
    let daemon_origin = app.state::<DesktopState>().daemon_origin.clone();
    let window_origin = webview.url().ok().map(|u| u.origin().ascii_serialization());
    verify_origin(window_origin.as_deref(), &daemon_origin)?;

    if configured_pubkey(&app).is_none() {
        return Err("Auto-updates are not enabled in this build (no signing key configured)".to_string());
    }

    let pending_update = {
        let state = app.state::<DesktopState>();
        let mut guard = state.updater.lock().expect("updater mutex poisoned");
        if guard.downloading {
            return Err("An update download is already in progress.".to_string());
        }
        if guard.pending_check.is_none()
            && let Some(staged) = guard.staged.as_ref()
        {
            return Ok(DownloadUpdateResult {
                version: staged.version.clone(),
                channel: DEFAULT_CHANNEL,
                date: staged.date.clone(),
                body: staged.body.clone(),
                release_url: staged.release_url.clone(),
                bytes_len: staged.bytes.len(),
            });
        }
        guard.downloading = true;
        guard.pending_check.take()
    };

    let _download_guard = DownloadGuard { app: app.clone() };

    let update = match pending_update {
        Some(update) => update,
        None => {
            let updater = app
                .updater()
                .map_err(|e| format!("Updater unavailable: {e}"))?;
            let Some(found) = updater
                .check()
                .await
                .map_err(|e| format!("Could not check for updates: {e}"))?
            else {
                {
                    let state = app.state::<DesktopState>();
                    let mut guard = state.updater.lock().expect("updater mutex poisoned");
                    guard.staged = None;
                }
                sync_tray_label(&app, "up_to_date", None);
                return Err("ELIV is already up to date.".to_string());
            };
            found
        }
    };

    let version = update.version.clone();
    let date = update.date.map(|d| normalize_release_date(&d.to_string()));
    let body = update.body.clone();
    let release_url = release_url_for(&app, &version);

    // If the exact same version is already staged in memory, reuse it immediately.
    {
        let state = app.state::<DesktopState>();
        let mut guard = state.updater.lock().expect("updater mutex poisoned");
        if let Some(staged) = guard.staged.as_mut()
            && staged.version == version
        {
            staged.date = date.clone();
            staged.body = body.clone();
            staged.release_url = release_url.clone();
            sync_tray_label(&app, "ready", Some(&version));
            return Ok(DownloadUpdateResult {
                version,
                channel: DEFAULT_CHANNEL,
                date,
                body,
                release_url,
                bytes_len: staged.bytes.len(),
            });
        }
    }

    let mut downloaded: u64 = 0;
    let mut last_emit_bytes: u64 = 0;
    let mut last_emit_at: Option<Instant> = None;
    let progress_webview = webview.clone();
    let progress_version = version.clone();

    // Download and verify Ed25519 signature BEFORE touching the running daemon.
    let bytes = match update
        .download(
            move |chunk_len, content_len| {
                downloaded = downloaded.saturating_add(chunk_len as u64);
                let now = Instant::now();
                let should_emit = match last_emit_at {
                    None => true,
                    Some(prev) => {
                        downloaded.saturating_sub(last_emit_bytes) >= PROGRESS_MIN_BYTES
                            || now.duration_since(prev) >= PROGRESS_MIN_INTERVAL
                            || content_len.is_some_and(|total| downloaded >= total)
                    }
                };
                if should_emit {
                    last_emit_bytes = downloaded;
                    last_emit_at = Some(now);
                    emit_progress(&progress_webview, &progress_version, downloaded, content_len);
                }
            },
            || {},
        )
        .await
    {
        Ok(bytes) => bytes,
        Err(err) => {
            if let Ok(mut guard) = app.state::<DesktopState>().updater.lock() {
                guard.pending_check = Some(update);
            }
            return Err(format!("Failed to download update: {err}"));
        }
    };

    let bytes_len = bytes.len();
    emit_progress(&webview, &version, bytes_len as u64, Some(bytes_len as u64));

    {
        let state = app.state::<DesktopState>();
        let mut guard = state.updater.lock().expect("updater mutex poisoned");
        guard.staged = Some(StagedUpdate {
            version: version.clone(),
            date: date.clone(),
            body: body.clone(),
            release_url: release_url.clone(),
            update,
            bytes,
        });
        guard.pending_check = None;
    }

    sync_tray_label(&app, "ready", Some(&version));

    Ok(DownloadUpdateResult {
        version,
        channel: DEFAULT_CHANNEL,
        date,
        body,
        release_url,
        bytes_len,
    })
}

#[tauri::command]
pub async fn apply_update(app: AppHandle, webview: Webview) -> Result<(), String> {
    let state = app.state::<DesktopState>();
    let window_origin = webview.url().ok().map(|u| u.origin().ascii_serialization());
    verify_origin(window_origin.as_deref(), &state.daemon_origin)?;

    if configured_pubkey(&app).is_none() {
        return Err("Auto-updates are not enabled in this build (no signing key configured)".to_string());
    }

    // Refuse before stopping anything if an externally launched `eliv serve` holds the port/binary.
    {
        let mut daemon = state.daemon.lock().expect("daemon mutex poisoned");
        if daemon.is_external_running() {
            return Err(format!(
                "An external `eliv serve` process is running on port {}. Stop it first, then click Restart to update again.",
                daemon.config.port
            ));
        }
    }

    let staged = {
        let mut guard = state.updater.lock().expect("updater mutex poisoned");
        if guard.downloading {
            return Err("Wait for the update download to finish before restarting.".to_string());
        }
        guard
            .staged
            .take()
            .ok_or_else(|| "Download the update first before restarting.".to_string())?
    };

    // Signal the frontend before stopping the daemon so the UI does not flash a reconnect warning.
    emit_applying(&webview);

    // Hand off cleanly: stop the owned daemon and wait for `eliv.exe` to exit so Windows releases binary locks.
    state.quitting.store(true, Ordering::SeqCst);
    {
        let mut daemon = state.daemon.lock().expect("daemon mutex poisoned");
        daemon.shutdown_if_owned();
    }

    if let Err(err) = staged.update.install(&staged.bytes) {
        state.quitting.store(false, Ordering::SeqCst);
        {
            let mut guard = state.updater.lock().expect("updater mutex poisoned");
            guard.staged = Some(staged);
        }
        crate::ensure_daemon_and_navigate(app.clone());
        return Err(format!("Failed to install update: {err}"));
    }

    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_gate_allows_only_exact_daemon_origin() {
        assert!(verify_origin(Some("http://127.0.0.1:7420"), "http://127.0.0.1:7420").is_ok());
        assert!(verify_origin(Some("HTTP://127.0.0.1:7420"), "http://127.0.0.1:7420").is_ok());
        assert!(verify_origin(Some("http://127.0.0.1:7421"), "http://127.0.0.1:7420").is_err());
        assert!(verify_origin(Some("https://example.com"), "http://127.0.0.1:7420").is_err());
        assert!(verify_origin(None, "http://127.0.0.1:7420").is_err());
    }

    #[test]
    fn release_url_builds_from_github_homepage() {
        assert_eq!(
            release_url_from_homepage(Some("https://github.com/augustas-alminas/eliv/"), "0.1.3"),
            Some("https://github.com/augustas-alminas/eliv/releases/tag/v0.1.3".to_string())
        );
        assert_eq!(
            release_url_from_homepage(Some("https://github.com/augustas-alminas/eliv"), "v0.1.3"),
            Some("https://github.com/augustas-alminas/eliv/releases/tag/v0.1.3".to_string())
        );
        assert_eq!(
            release_url_from_homepage(Some("https://example.com/eliv"), "0.1.3"),
            None
        );
        assert_eq!(release_url_from_homepage(None, "0.1.3"), None);
    }

    #[test]
    fn normalize_release_date_outputs_iso_rfc3339() {
        assert_eq!(
            normalize_release_date("2026-12-01 14:30:00.0 +00:00:00"),
            "2026-12-01T14:30:00Z"
        );
        assert_eq!(
            normalize_release_date("2026-12-01 16:30:00.0 +02:00:00"),
            "2026-12-01T16:30:00+02:00"
        );
        assert_eq!(
            normalize_release_date("2026-12-01T14:30:00Z"),
            "2026-12-01T14:30:00Z"
        );
    }

    #[test]
    fn tray_label_reflects_update_state() {
        assert_eq!(tray_menu_label("ready", Some("0.1.3")), "Restart to Update (v0.1.3)…");
        assert_eq!(
            tray_menu_label("available", Some("0.1.3")),
            "Update Available (v0.1.3)…"
        );
        assert_eq!(tray_menu_label("up_to_date", None), "Check for Updates…");
    }

    #[test]
    fn updater_capability_resolves_against_app_acl() {
        use std::collections::BTreeMap;
        use tauri::ipc::RuntimeCapability;
        use tauri::utils::acl::capability::CapabilityFile;
        use tauri::utils::acl::manifest::Manifest;
        use tauri::utils::acl::resolved::Resolved;

        let raw = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/gen/schemas/acl-manifests.json"
        ))
        .expect("acl manifests");
        let acl: BTreeMap<String, Manifest> = serde_json::from_str(&raw).expect("parse acl manifests");
        let CapabilityFile::Capability(capability) =
            updater_capability("http://127.0.0.1:7420", "main").build()
        else {
            panic!("expected single capability");
        };
        let capabilities = BTreeMap::from([(capability.identifier.clone(), capability)]);
        let resolved =
            Resolved::resolve(&acl, capabilities, tauri::utils::platform::Target::current())
                .expect("updater capability must resolve against app ACL");
        assert!(resolved.allowed_commands.keys().any(|c| c == "check_update"));
        assert!(resolved.allowed_commands.keys().any(|c| c == "download_update"));
        assert!(resolved.allowed_commands.keys().any(|c| c == "apply_update"));
    }
}
