//! Runtime-scoped IPC command (`get_ui_token`) delivering the daemon's per-launch `ELIV_UI_TOKEN`
//! capability exclusively to the authentic `main` WebView at the exact local daemon origin.

use crate::{DesktopState, MAIN_WINDOW_LABEL};
use tauri::ipc::CapabilityBuilder;
use tauri::{AppHandle, Manager, Webview};

/// Granted at runtime only to the exact local daemon origin and `main` window, never in static `capabilities/`.
pub fn ui_token_capability(daemon_origin: &str, window: &str) -> CapabilityBuilder {
    CapabilityBuilder::new("desktop-ui-token")
        .remote(format!("{daemon_origin}/*"))
        .local(false)
        .window(window)
        .permission("allow-get-ui-token")
}

fn verify_origin(window_origin: Option<&str>, daemon_origin: &str) -> Result<(), String> {
    match window_origin {
        Some(origin) if origin.eq_ignore_ascii_case(daemon_origin) => Ok(()),
        _ => Err("UI capability token is only available to the local ELIV workbench origin".to_string()),
    }
}

fn verify_webview(webview: &Webview, daemon_origin: &str) -> Result<(), String> {
    if webview.label() != MAIN_WINDOW_LABEL {
        return Err("UI capability token is only available to the main ELIV window".to_string());
    }
    let current_origin = webview.url().ok().map(|u| u.origin().ascii_serialization());
    verify_origin(current_origin.as_deref(), daemon_origin)
}

#[tauri::command]
pub fn get_ui_token(app: AppHandle, webview: Webview) -> Result<Option<String>, String> {
    let state = app.state::<DesktopState>();
    verify_webview(&webview, &state.daemon_origin)?;
    let guard = state
        .daemon
        .lock()
        .map_err(|_| "Daemon state lock poisoned".to_string())?;
    Ok(guard.ui_token())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::ipc::RuntimeCapability;

    #[test]
    fn verify_origin_allows_exact_daemon_origin_only() {
        assert!(verify_origin(Some("http://127.0.0.1:7420"), "http://127.0.0.1:7420").is_ok());
        assert!(verify_origin(Some("HTTP://127.0.0.1:7420"), "http://127.0.0.1:7420").is_ok());
        assert!(verify_origin(Some("http://127.0.0.1:7421"), "http://127.0.0.1:7420").is_err());
        assert!(verify_origin(Some("https://evil.example"), "http://127.0.0.1:7420").is_err());
        assert!(verify_origin(None, "http://127.0.0.1:7420").is_err());
    }

    #[test]
    fn runtime_capability_resolves_get_ui_token_against_app_acl() {
        use std::collections::BTreeMap;
        use tauri::utils::acl::capability::CapabilityFile;
        use tauri::utils::acl::manifest::Manifest;
        use tauri::utils::acl::resolved::Resolved;

        let raw = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/gen/schemas/acl-manifests.json"
        ))
        .expect("acl manifests");
        let acl: BTreeMap<String, Manifest> = serde_json::from_str(&raw).expect("parse acl manifests");
        let CapabilityFile::Capability(built) =
            ui_token_capability("http://127.0.0.1:7420", MAIN_WINDOW_LABEL).build()
        else {
            panic!("expected single capability");
        };
        assert_eq!(built.identifier, "desktop-ui-token");
        assert!(!built.local);
        assert_eq!(built.windows, vec![MAIN_WINDOW_LABEL]);
        let remote = built.remote.clone().expect("remote access");
        assert_eq!(remote.urls, vec!["http://127.0.0.1:7420/*"]);

        let capabilities = BTreeMap::from([(built.identifier.clone(), built)]);
        let resolved =
            Resolved::resolve(&acl, capabilities, tauri::utils::platform::Target::current())
                .expect("ui_token capability must resolve against app ACL");
        assert!(resolved.allowed_commands.keys().any(|c| c == "get_ui_token"));
    }
}
