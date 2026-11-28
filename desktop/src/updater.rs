//! Desktop auto-updater commands (`check_update`, `install_update`) gated by a runtime capability scoped
//! strictly to the active local daemon origin and `main` window. Never exposes raw updater JS APIs to the webview.

use crate::DesktopState;
use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::ipc::CapabilityBuilder;
use tauri::{AppHandle, Manager, Webview};
use tauri_plugin_updater::UpdaterExt;

#[derive(Debug, Clone, Serialize)]
pub struct UpdateCheckResult {
    /// `"up_to_date"`, `"available"`, or `"unconfigured"` (when no Ed25519 pubkey is baked into this build).
    pub status: &'static str,
    pub current_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
}

/// Granted at runtime only to the exact local daemon origin and `main` window, never in static `capabilities/`.
pub fn updater_capability(daemon_origin: &str, window: &str) -> CapabilityBuilder {
    CapabilityBuilder::new("desktop-updater")
        .remote(format!("{daemon_origin}/*"))
        .local(false)
        .window(window)
        .permission("allow-check-update")
        .permission("allow-install-update")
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

#[tauri::command]
pub async fn check_update(app: AppHandle, webview: Webview) -> Result<UpdateCheckResult, String> {
    let daemon_origin = app.state::<DesktopState>().daemon_origin.clone();
    let window_origin = webview.url().ok().map(|u| u.origin().ascii_serialization());
    verify_origin(window_origin.as_deref(), &daemon_origin)?;

    let current_version = app.package_info().version.to_string();
    if configured_pubkey(&app).is_none() {
        return Ok(UpdateCheckResult {
            status: "unconfigured",
            current_version,
            version: None,
            date: None,
            body: None,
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
        Some(update) => Ok(UpdateCheckResult {
            status: "available",
            current_version,
            version: Some(update.version),
            date: update.date.map(|d| d.to_string()),
            body: update.body,
        }),
        None => Ok(UpdateCheckResult {
            status: "up_to_date",
            current_version,
            version: None,
            date: None,
            body: None,
        }),
    }
}

#[tauri::command]
pub async fn install_update(app: AppHandle, webview: Webview) -> Result<(), String> {
    let state = app.state::<DesktopState>();
    let window_origin = webview.url().ok().map(|u| u.origin().ascii_serialization());
    verify_origin(window_origin.as_deref(), &state.daemon_origin)?;

    if configured_pubkey(&app).is_none() {
        return Err("Auto-updates are not enabled in this build (no signing key configured)".to_string());
    }

    // Refuse before downloading if an externally launched `eliv serve` holds the port/binary.
    {
        let mut daemon = state.daemon.lock().expect("daemon mutex poisoned");
        if daemon.is_external_running() {
            return Err(format!(
                "An external `eliv serve` process is running on port {}. Stop it first, then click Install & restart again.",
                daemon.config.port
            ));
        }
    }

    let updater = app
        .updater()
        .map_err(|e| format!("Updater unavailable: {e}"))?;
    let Some(update) = updater
        .check()
        .await
        .map_err(|e| format!("Could not check for updates: {e}"))?
    else {
        return Err("ELIV is already up to date.".to_string());
    };

    // Download and verify signature BEFORE touching the running daemon so failed downloads never disrupt sessions.
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| format!("Failed to download update: {e}"))?;

    // Hand off cleanly: stop the owned daemon and wait for `eliv.exe` to exit so Windows releases binary locks.
    state.quitting.store(true, Ordering::SeqCst);
    {
        let mut daemon = state.daemon.lock().expect("daemon mutex poisoned");
        daemon.shutdown_if_owned();
    }

    if let Err(err) = update.install(bytes) {
        state.quitting.store(false, Ordering::SeqCst);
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
        assert!(resolved.allowed_commands.keys().any(|c| c == "install_update"));
    }
}
