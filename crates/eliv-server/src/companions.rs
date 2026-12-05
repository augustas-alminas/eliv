//! Companion side-terminal PTYs (scoped to a parent session, never listed in the rail)
//! and custom per-project runnable actions (`mode = "terminal" | "background"`).

use crate::preview::strip_leading_drive_slash;
use crate::routes::ApiError;
use crate::state::AppState;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use eliv_core::config::{ProfileConfig, expand_tilde, normalize_path};
use eliv_core::launch::overlay_env;
use eliv_core::types::{
    CompanionTerminalView, HarnessKind, ProjectActionRunResult, ProjectRecord, SpawnSpec,
};
use eliv_providers::SessionContext;
use eliv_providers::util::{base_env, resolve_binary, scrub_env_keys};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const MAX_COMPANIONS_PER_SESSION: usize = 8;
const ACTION_TIMEOUT: Duration = Duration::from_secs(120);
const ACTION_OUTPUT_CAP: usize = 32 * 1024;

#[derive(Debug, Default, Deserialize)]
pub(crate) struct CreateCompanionTerminalReq {
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub command: Option<String>,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct RunProjectActionReq {
    pub session_id: Option<String>,
}

fn find_shell_profile(state: &AppState) -> ProfileConfig {
    if let Some(prof) = state.profile_config("shell") {
        return prof;
    }
    if let Some(prof) = state
        .profiles_map()
        .into_values()
        .find(|p| p.harness == HarnessKind::Shell)
    {
        return prof;
    }
    let binary = if cfg!(windows) {
        if resolve_binary("pwsh").is_file() {
            "pwsh".to_string()
        } else {
            "powershell".to_string()
        }
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
    };
    ProfileConfig {
        harness: HarnessKind::Shell,
        label: Some("Shell".to_string()),
        binary,
        badge: None,
        env: BTreeMap::new(),
        interactive_args: Vec::new(),
        delegate_args: Vec::new(),
        allow_delegation: Some(false),
        model: None,
        models: Vec::new(),
        effort: None,
        cache_warning: None,
    }
}

fn shell_command_args(binary: &FsPath, command: &str, keep_open: bool) -> Vec<String> {
    let name = binary
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name == "pwsh" || name == "powershell" {
        if keep_open {
            vec!["-NoExit".to_string(), "-Command".to_string(), command.to_string()]
        } else {
            vec![
                "-NoProfile".to_string(),
                "-Command".to_string(),
                command.to_string(),
            ]
        }
    } else if name == "cmd" {
        vec![
            if keep_open { "/K" } else { "/C" }.to_string(),
            command.to_string(),
        ]
    } else if keep_open {
        vec![
            "-ic".to_string(),
            format!("{command}; exec \"${{SHELL:-/bin/sh}}\""),
        ]
    } else {
        vec!["-lc".to_string(), command.to_string()]
    }
}

/// A side terminal is a shell: it gets the project's environment but no project arguments (`docs/providers.md` §1.2).
fn build_companion_spec(
    state: &AppState,
    session_id: &str,
    project: &ProjectRecord,
    cwd: &FsPath,
    command: Option<&str>,
) -> SpawnSpec {
    let profile = find_shell_profile(state);
    let program = resolve_binary(&profile.binary);
    let args = match command.map(str::trim).filter(|s| !s.is_empty()) {
        Some(cmd) => shell_command_args(&program, cmd, true),
        None => profile.interactive_args.clone(),
    };
    let ctx = SessionContext {
        session_id,
        project_id: &project.id,
        profile_name: "shell",
        cwd,
        eliv_url: &state.eliv_url,
        data_dir: &state.data_dir,
        eliv_exe: state.eliv_exe.as_deref(),
        project_args: &[],
        project_env: &project.env,
        attachment_dir: None,
    };
    let env = base_env(&profile, &ctx, true);
    SpawnSpec {
        program,
        args,
        cwd: cwd.to_path_buf(),
        env,
        env_remove: scrub_env_keys(),
        assigned_native_id: None,
    }
}

pub(crate) fn resolve_action_cwd(
    raw_cwd: Option<&str>,
    project_root: &str,
    session_cwd: Option<&str>,
) -> PathBuf {
    let Some(raw) = raw_cwd.map(str::trim).filter(|s| !s.is_empty()) else {
        return PathBuf::from(project_root);
    };
    let substituted = raw
        .replace("{project_root}", project_root)
        .replace("{session_cwd}", session_cwd.unwrap_or(project_root));
    let expanded = PathBuf::from(expand_tilde(strip_leading_drive_slash(&substituted)));
    if expanded.is_absolute() {
        expanded
    } else {
        FsPath::new(project_root).join(expanded)
    }
}

pub(crate) async fn list_session_terminals(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
) -> Result<Json<Vec<CompanionTerminalView>>, ApiError> {
    if state
        .db
        .get_session(&session_id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .is_none()
    {
        return Err(ApiError::not_found(format!("Session {session_id} not found")));
    }
    let alive_ids = state.pty.alive_ids();
    let mut map = state
        .companions
        .lock()
        .expect("companions mutex poisoned");
    map.retain(|pty_id, view| alive_ids.contains(pty_id) || view.alive);
    let list: Vec<CompanionTerminalView> = map
        .values()
        .filter(|v| v.session_id == session_id && alive_ids.contains(&v.pty_id))
        .cloned()
        .collect();
    Ok(Json(list))
}

pub(crate) async fn create_session_terminal(
    State(state): State<Arc<AppState>>,
    Path(session_id): Path<String>,
    body: Option<Json<CreateCompanionTerminalReq>>,
) -> Result<(StatusCode, Json<CompanionTerminalView>), ApiError> {
    let req = body.map(|Json(v)| v).unwrap_or_default();
    let session = state
        .db
        .get_session(&session_id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Session {session_id} not found")))?;
    let project = state
        .db
        .get_project(&session.project_id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Project {} not found", session.project_id)))?;

    let active_count = {
        let alive_ids = state.pty.alive_ids();
        let map = state
            .companions
            .lock()
            .expect("companions mutex poisoned");
        map.values()
            .filter(|v| v.session_id == session_id && alive_ids.contains(&v.pty_id))
            .count()
    };
    if active_count >= MAX_COMPANIONS_PER_SESSION {
        return Err(ApiError::bad_request(format!(
            "At most {MAX_COMPANIONS_PER_SESSION} side terminals per session"
        )));
    }

    let cwd_path = match req.cwd.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => resolve_action_cwd(Some(raw), &project.root_path, Some(&session.cwd)),
        None => PathBuf::from(&session.cwd),
    };
    if !cwd_path.is_dir() {
        return Err(ApiError::bad_request(format!(
            "Working directory does not exist: {}",
            cwd_path.display()
        )));
    }
    let cwd = normalize_path(&cwd_path);
    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            FsPath::new(&cwd)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .map_or_else(|| "Shell".to_string(), |leaf| format!("Shell · {leaf}"))
        });

    let pty_id = format!("term-{}", ulid::Ulid::new());
    let spec = build_companion_spec(
        &state,
        &session_id,
        &project,
        FsPath::new(&cwd),
        req.command.as_deref(),
    );
    let view = CompanionTerminalView {
        pty_id: pty_id.clone(),
        session_id: session_id.clone(),
        title,
        cwd,
        alive: true,
        exit_code: None,
    };
    {
        let mut map = state
            .companions
            .lock()
            .expect("companions mutex poisoned");
        map.insert(pty_id.clone(), view.clone());
    }

    let exit_state = Arc::clone(&state);
    let exit_pty_id = pty_id.clone();
    let cols = req.cols.unwrap_or(100);
    let rows = req.rows.unwrap_or(32);
    if let Err(err) = state.pty.spawn(pty_id.clone(), &spec, cols, rows, move |info| {
        let mut map = exit_state
            .companions
            .lock()
            .expect("companions mutex poisoned");
        if let Some(entry) = map.get_mut(&exit_pty_id) {
            entry.alive = false;
            entry.exit_code = Some(info.exit_code);
        }
    }) {
        state
            .companions
            .lock()
            .expect("companions mutex poisoned")
            .remove(&pty_id);
        return Err(ApiError::internal(format!(
            "Failed to start side terminal: {err}"
        )));
    }

    Ok((StatusCode::CREATED, Json(view)))
}

pub(crate) async fn delete_session_terminal(
    State(state): State<Arc<AppState>>,
    Path((session_id, pty_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let removed = {
        let mut map = state
            .companions
            .lock()
            .expect("companions mutex poisoned");
        if map.get(&pty_id).is_some_and(|v| v.session_id == session_id) {
            map.remove(&pty_id)
        } else {
            None
        }
    };
    if removed.is_none() {
        return Err(ApiError::not_found(format!(
            "Companion terminal {pty_id} not found"
        )));
    }
    state.pty.kill(&pty_id);
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn run_project_action(
    State(state): State<Arc<AppState>>,
    Path((project_id, action_id)): Path<(String, String)>,
    body: Option<Json<RunProjectActionReq>>,
) -> Result<Json<ProjectActionRunResult>, ApiError> {
    let req = body.map(|Json(v)| v).unwrap_or_default();
    let project = state
        .db
        .get_project(&project_id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Project {project_id} not found")))?;
    let action = project
        .actions
        .into_iter()
        .find(|a| a.id == action_id)
        .ok_or_else(|| ApiError::not_found(format!("Action {action_id} not found")))?;

    let session_cwd = req
        .session_id
        .as_deref()
        .and_then(|sid| state.db.get_session(sid).ok().flatten())
        .map(|s| s.cwd);
    let cwd_path = resolve_action_cwd(
        action.cwd.as_deref(),
        &project.root_path,
        session_cwd.as_deref(),
    );
    if !cwd_path.is_dir() {
        return Err(ApiError::bad_request(format!(
            "Working directory does not exist: {}",
            cwd_path.display()
        )));
    }

    let profile = find_shell_profile(&state);
    let program = resolve_binary(&profile.binary);
    let args = shell_command_args(&program, &action.command, false);

    let mut cmd = tokio::process::Command::new(&program);
    cmd.args(&args).current_dir(&cwd_path);
    for key in scrub_env_keys() {
        cmd.env_remove(&key);
    }
    // The shell profile's env, then the project's over it, as for a terminal (`docs/providers.md` §1.2).
    let mut env: std::collections::BTreeMap<String, String> = profile
        .env
        .iter()
        .map(|(k, v)| (k.clone(), expand_tilde(v)))
        .collect();
    overlay_env(
        &mut env,
        project
            .env
            .iter()
            .map(|(k, v)| (k.clone(), expand_tilde(v))),
    );
    cmd.envs(&env);
    cmd.env("ELIV_URL", &state.eliv_url);
    cmd.env("ELIV_PROJECT_ID", &project.id);
    if let Some(sid) = req.session_id.as_deref() {
        cmd.env("ELIV_SESSION_ID", sid);
    }

    let output = tokio::time::timeout(ACTION_TIMEOUT, cmd.output())
        .await
        .map_err(|_| {
            ApiError::internal(format!(
                "Action '{}' timed out after {}s",
                action.label,
                ACTION_TIMEOUT.as_secs()
            ))
        })?
        .map_err(|e| ApiError::internal(format!("Failed to run action '{}': {e}", action.label)))?;

    let exit_code = output.status.code().unwrap_or(-1);
    let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.trim().is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&stderr);
    }
    let trimmed = truncate_tail_utf8(combined.trim(), ACTION_OUTPUT_CAP);
    Ok(Json(ProjectActionRunResult {
        action_id: action.id,
        label: action.label,
        exit_code,
        ok: output.status.success(),
        output: trimmed,
    }))
}

fn truncate_tail_utf8(text: &str, cap: usize) -> String {
    if text.len() <= cap {
        return text.to_string();
    }
    let mut start = text.len() - cap;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("…{}", &text[start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_action_cwd_tokens_and_relative_paths() {
        assert_eq!(
            resolve_action_cwd(None, "/repo", Some("/repo/work")),
            PathBuf::from("/repo")
        );
        assert_eq!(
            resolve_action_cwd(Some("scripts"), "/repo", Some("/repo/work")),
            PathBuf::from("/repo").join("scripts")
        );
        assert_eq!(
            resolve_action_cwd(Some("{session_cwd}"), "/repo", Some("/repo/work")),
            PathBuf::from("/repo/work")
        );
    }

    #[test]
    fn builds_shell_command_args_for_pwsh_cmd_and_unix() {
        assert_eq!(
            shell_command_args(FsPath::new("pwsh.exe"), "echo hi", true),
            vec!["-NoExit", "-Command", "echo hi"]
        );
        assert_eq!(
            shell_command_args(FsPath::new("pwsh.exe"), "echo hi", false),
            vec!["-NoProfile", "-Command", "echo hi"]
        );
        assert_eq!(
            shell_command_args(FsPath::new("cmd.exe"), "echo hi", true),
            vec!["/K", "echo hi"]
        );
        assert_eq!(
            shell_command_args(FsPath::new("/bin/bash"), "echo hi", false),
            vec!["-lc", "echo hi"]
        );
    }
}
