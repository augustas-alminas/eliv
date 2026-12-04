//! HTTP handlers and helpers for Rust-owned user preferences, workbench UI state, per-session UI
//! state, session attention actions (`ack-done`, `dismiss-cache-warning`), and zero-FOUC HTML
//! theme/register attribute injection.

use crate::routes::ApiError;
use crate::state::AppState;
use axum::Json;
use axum::extract::{Path, State};
use eliv_core::preferences::{
    PreferencesPatch, PreferencesView, SessionUiPatch, SessionUiState, WorkbenchState,
    WorkbenchStatePatch, apply_preferences_patch, apply_session_ui_patch,
    apply_workbench_state_patch, record_last_draft_project, record_recent_model,
};
use eliv_core::types::{ServerEvent, SessionView, now_ms};
use std::sync::Arc;

pub(crate) async fn get_preferences(
    State(state): State<Arc<AppState>>,
) -> Json<PreferencesView> {
    Json(state.preferences_view())
}

pub(crate) async fn patch_preferences(
    State(state): State<Arc<AppState>>,
    Json(patch): Json<PreferencesPatch>,
) -> Result<Json<PreferencesView>, ApiError> {
    let mut stored = state
        .db
        .get_stored_preferences()
        .map_err(|e| ApiError::internal(e.to_string()))?;
    apply_preferences_patch(&mut stored, patch).map_err(ApiError::bad_request)?;
    state
        .db
        .save_stored_preferences(&stored)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let view = eliv_core::preferences::resolve_preferences(&stored);
    state.broadcast(ServerEvent::PreferencesUpdated {
        preferences: view.clone(),
    });
    Ok(Json(view))
}

pub(crate) async fn get_ui_state(State(state): State<Arc<AppState>>) -> Json<WorkbenchState> {
    Json(state.workbench_state())
}

pub(crate) async fn patch_ui_state(
    State(state): State<Arc<AppState>>,
    Json(patch): Json<WorkbenchStatePatch>,
) -> Result<Json<WorkbenchState>, ApiError> {
    let mut wb = state
        .db
        .get_workbench_state()
        .map_err(|e| ApiError::internal(e.to_string()))?;
    apply_workbench_state_patch(&mut wb, patch).map_err(ApiError::bad_request)?;
    state
        .db
        .save_workbench_state(&wb)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    state.broadcast(ServerEvent::UiStateUpdated {
        workbench_state: wb.clone(),
    });
    Ok(Json(wb))
}

pub(crate) async fn patch_session_ui_state(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(patch): Json<SessionUiPatch>,
) -> Result<Json<SessionUiState>, ApiError> {
    let session = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;
    let before_mode = state.effective_changes_mode(&id, &session.project_id);
    let mut current = state
        .db
        .get_session_ui_state(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .unwrap_or_default();
    apply_session_ui_patch(&mut current, patch, now_ms()).map_err(ApiError::bad_request)?;
    state
        .db
        .upsert_session_ui_state(&id, &current)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    state.broadcast(ServerEvent::SessionUiStateUpdated {
        session_id: id.clone(),
        state: current.clone(),
    });
    let after_mode = state.effective_changes_mode(&id, &session.project_id);
    if after_mode != before_mode {
        let since = std::time::Instant::now();
        state.record_changes_mode_refresh(&id, after_mode, since);
        state.spawn_git_refresh_since(id, session.cwd, since);
    }
    Ok(Json(current))
}

/// Clears the server-owned one-shot "Done" attention badge for a session once the user views it.
pub(crate) async fn ack_session_done(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<SessionView>, ApiError> {
    let session = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;
    let changed = state.set_unread_done(&id, false);
    let view = state.session_view(session);
    if changed {
        state.broadcast(ServerEvent::SessionUpsert {
            session: view.clone(),
        });
    }
    Ok(Json(view))
}

/// Dismisses the prompt-cache expiry warning for the session's current idle cycle (`last_activity_at`).
pub(crate) async fn dismiss_cache_warning(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<SessionView>, ApiError> {
    let session = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {id} not found")))?;
    let changed = state.set_cache_warning_dismissed(&id, Some(session.last_activity_at));
    let view = state.session_view(session);
    if changed {
        state.broadcast(ServerEvent::SessionUpsert {
            session: view.clone(),
        });
    }
    Ok(Json(view))
}

/// Automatically records `last_draft_project_id` and any explicit launch `model` in SQLite preferences
/// so every UI (web, desktop, and future native) shares recent selections without browser storage.
pub(crate) fn record_session_launch_prefs(
    state: &AppState,
    project_id: &str,
    profile_name: &str,
    model: Option<&str>,
) {
    let Ok(mut stored) = state.db.get_stored_preferences() else {
        return;
    };
    let mut changed = record_last_draft_project(&mut stored, project_id);
    if let Some(m) = model
        && record_recent_model(&mut stored, profile_name, m)
    {
        changed = true;
    }
    if changed && state.db.save_stored_preferences(&stored).is_ok() {
        let view = eliv_core::preferences::resolve_preferences(&stored);
        state.broadcast(ServerEvent::PreferencesUpdated { preferences: view });
    }
}

/// Rewrites the opening `<html ...>` tag in `index.html` with the current resolved `data-theme`
/// and `data-register` attributes so page loads have zero theme flash without `localStorage`.
pub(crate) fn inject_html_theme_attrs(bytes: Vec<u8>, theme: &str, register: &str) -> Vec<u8> {
    let html = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(err) => return err.into_bytes(),
    };
    let Some(start) = html.find("<html") else {
        return html.into_bytes();
    };
    let Some(rel_end) = html[start..].find('>') else {
        return html.into_bytes();
    };
    let end = start + rel_end + 1;

    let mut tag = String::from("<html lang=\"en\"");
    if theme == "light" || theme == "dark" {
        tag.push_str(" data-theme=\"");
        tag.push_str(theme);
        tag.push('"');
    }
    if register != "current" && matches!(register, "grid" | "studio" | "terminal") {
        tag.push_str(" data-register=\"");
        tag.push_str(register);
        tag.push('"');
    }
    tag.push('>');

    let mut out = String::with_capacity(html.len() + 32);
    out.push_str(&html[..start]);
    out.push_str(&tag);
    out.push_str(&html[end..]);
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;

    fn test_state(config: eliv_core::ElivConfig) -> Arc<AppState> {
        let dir = std::env::temp_dir().join(format!("eliv-pref-test-{}", ulid::Ulid::new()));
        let db = eliv_core::Db::open_in_memory().expect("db");
        Arc::new(AppState::new(
            config,
            dir.join("config.toml"),
            dir,
            None,
            db,
            eliv_pty::PtyManager::new(1024),
            "http://127.0.0.1:7420".to_string(),
        ))
    }

    #[test]
    fn injects_theme_and_register_attributes_without_flash() {
        let src = b"<!doctype html>\n<html lang=\"en\" data-theme=\"dark\">\n<body></body></html>".to_vec();

        let light_grid = String::from_utf8(inject_html_theme_attrs(src.clone(), "light", "grid")).unwrap();
        assert!(light_grid.contains("<html lang=\"en\" data-theme=\"light\" data-register=\"grid\">"));

        let auto_current = String::from_utf8(inject_html_theme_attrs(src.clone(), "auto", "current")).unwrap();
        assert!(auto_current.contains("<html lang=\"en\">"));
        assert!(!auto_current.contains("data-theme="));
        assert!(!auto_current.contains("data-register="));

        let dark_current = String::from_utf8(inject_html_theme_attrs(src, "dark", "current")).unwrap();
        assert!(dark_current.contains("<html lang=\"en\" data-theme=\"dark\">"));
    }

    #[tokio::test]
    async fn preferences_ui_state_and_attention_handlers_round_trip() {
        let state = test_state(eliv_core::ElivConfig::default());
        state
            .db
            .upsert_project("p1", "Demo", "/tmp/demo", None)
            .expect("project");
        state
            .db
            .create_session(eliv_core::db::NewSession {
                id: "s1",
                project_id: "p1",
                profile_name: "claude",
                harness: eliv_core::HarnessKind::Claude,
                kind: eliv_core::SessionKind::Interactive,
                parent_session_id: None,
                title: "Work",
                title_source: eliv_core::TitleSource::User,
                status: eliv_core::SessionStatus::Idle,
                cwd: "/tmp/demo",
                native_session_id: None,
                transcript_path: None,
                git: eliv_core::git::GitSnapshot::default(),
                created_at: None,
                last_activity_at: Some(9000),
            })
            .expect("session");

        // Invalid theme is refused with 400 Bad Request.
        let invalid = patch_preferences(
            State(Arc::clone(&state)),
            Json(PreferencesPatch {
                theme: Some("neon".to_string()),
                ..PreferencesPatch::default()
            }),
        )
        .await
        .expect_err("invalid theme");
        assert_eq!(invalid.into_response().status(), StatusCode::BAD_REQUEST);

        // Editable fields succeed, clamp, and persist.
        let Json(updated) = patch_preferences(
            State(Arc::clone(&state)),
            Json(PreferencesPatch {
                theme: Some("light".to_string()),
                register: Some("studio".to_string()),
                wide_layout: Some("fill".to_string()),
                font_size: Some(16),
                renderer: Some("dom".to_string()),
                auto_download_updates: Some(false),
                ..PreferencesPatch::default()
            }),
        )
        .await
        .expect("patch prefs");
        assert_eq!(updated.theme, "light");
        assert_eq!(updated.register, "studio");
        assert_eq!(updated.wide_layout, "fill");
        assert_eq!(updated.terminal.font_size, 16);
        assert_eq!(updated.terminal.renderer, "dom");
        assert!(!updated.auto_download_updates);

        // Launch recording persists recent models & last project.
        record_session_launch_prefs(&state, "p1", "claude", Some("sonnet"));
        let Json(fetched) = get_preferences(State(Arc::clone(&state))).await;
        assert_eq!(fetched.last_draft_project_id.as_deref(), Some("p1"));
        assert_eq!(
            fetched.recent_models.get("claude"),
            Some(&vec!["sonnet".to_string()])
        );

        // Global & per-session UI state persist cleanly.
        let Json(wb) = patch_ui_state(
            State(Arc::clone(&state)),
            Json(WorkbenchStatePatch {
                rail_mode: Some("grouped".to_string()),
                rail_width: Some(Some(310)),
                sidebar_collapsed: Some(vec!["details".to_string(), "outputs".to_string()]),
                ..WorkbenchStatePatch::default()
            }),
        )
        .await
        .expect("patch ui state");
        assert_eq!(wb.rail_mode, "grouped");
        assert_eq!(wb.rail_width, Some(310));
        assert_eq!(wb.sidebar_collapsed, vec!["details", "outputs"]);

        let Json(sui) = patch_session_ui_state(
            State(Arc::clone(&state)),
            Path("s1".to_string()),
            Json(SessionUiPatch {
                preview_open: Some(true),
                mode: Some(Some("transcript".to_string())),
                ..SessionUiPatch::default()
            }),
        )
        .await
        .expect("patch session ui");
        assert!(sui.preview_open);
        assert_eq!(sui.mode.as_deref(), Some("transcript"));

        // Dismiss cache warning records session.last_activity_at; ack_done clears unread_done.
        state.set_unread_done("s1", true);
        let Json(acked) = ack_session_done(State(Arc::clone(&state)), Path("s1".to_string()))
            .await
            .expect("ack");
        assert!(!acked.unread_done);
        assert!(!state.session_attention_of("s1").unread_done);

        let Json(dismissed) =
            dismiss_cache_warning(State(Arc::clone(&state)), Path("s1".to_string()))
                .await
                .expect("dismiss");
        assert_eq!(dismissed.cache_warning_dismissed_at, Some(9000));
    }
}
