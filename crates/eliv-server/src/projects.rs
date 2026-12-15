//! Per-project settings (`docs/workspaces.md` §6), stored in SQLite.

use crate::profiles::{clean_env, clean_string_list};
use crate::routes::ApiError;
use crate::state::AppState;
use axum::Json;
use axum::extract::{Path, State};
use eliv_core::config::slugify_id;
use eliv_core::launch::{is_reserved_env_key, same_env_key};
use eliv_core::profiles::MAX_PROFILE_ARGS;
use eliv_core::types::{
    HarnessKind, ProjectAction, ProjectLaunchArgs, ProjectPatch, ProjectRecord,
    ProjectSettingsView, ServerEvent, SessionStatus,
};
use eliv_core::workspace::WorkspaceLayout;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

const MAX_NAME_CHARS: usize = 80;
const MAX_BASE_BRANCHES: usize = 8;
const MAX_REF_CHARS: usize = 120;
const MAX_ACTIONS: usize = 16;
const MAX_ACTION_LABEL_CHARS: usize = 60;
const MAX_ACTION_CMD_CHARS: usize = 1000;
const MAX_ACTION_CWD_CHARS: usize = 500;
/// Sessions whose git state is reprobed after a layout or base change, the most recently active first.
const MAX_REPROBED_SESSIONS: usize = 24;

fn load(state: &AppState, id: &str) -> Result<ProjectRecord, ApiError> {
    state
        .db
        .get_project(id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Project {id} not found")))
}

pub(crate) async fn get_project_settings(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<ProjectSettingsView>, ApiError> {
    let project = load(&state, &id)?;
    Ok(Json(
        state
            .project_settings(project)
            .await
            .map_err(ApiError::internal)?,
    ))
}

/// Applies a settings change; base refs must look like plain git refs, since they reach git
/// command lines.
pub(crate) async fn update_project(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(patch): Json<ProjectPatch>,
) -> Result<Json<ProjectSettingsView>, ApiError> {
    let before = load(&state, &id)?;
    let mut patch = validate(&state, patch)?;
    if let Some(mut spec) = patch.project_context.take() {
        let root = before.root_path.clone();
        let previous = before.project_context.clone();
        patch.project_context = Some(
            tokio::task::spawn_blocking(move || {
                eliv_providers::context::discovery::normalize(&mut spec, &root, &previous)?;
                Ok::<_, String>(spec)
            })
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(ApiError::bad_request)?,
        );
    }
    let after = state
        .db
        .update_project(&id, &patch)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Project {id} not found")))?;

    let layout_changed = after.layout != before.layout;
    if layout_changed {
        state.refresh_project_layout(&after).await;
    }
    state.broadcast(ServerEvent::ProjectUpsert {
        project: after.clone(),
    });
    if layout_changed || after.base_branches != before.base_branches {
        reprobe_sessions(&state, &after.id);
    }
    if layout_changed {
        // Session views depend on the layout (a wrapper root's own git state is hidden), so clients refetch them.
        state.prs.invalidate_open_feed();
        crate::pulls::spawn_open_pr_refresh(&state, crate::pulls::PrRefresh::Forced);
        state.broadcast(ServerEvent::SessionsRefresh);
    }
    Ok(Json(
        state
            .project_settings(after)
            .await
            .map_err(ApiError::internal)?,
    ))
}

fn validate(state: &AppState, mut patch: ProjectPatch) -> Result<ProjectPatch, ApiError> {
    if let Some(name) = patch.name.take() {
        let name = name.trim().to_string();
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
            return Err(ApiError::bad_request(format!(
                "A project name needs 1 to {MAX_NAME_CHARS} characters"
            )));
        }
        patch.name = Some(name);
    }
    if let Some(profile) = &patch.default_profile
        && let Some(name) = profile
        && !state.has_profile(name)
    {
        return Err(ApiError::bad_request(format!("Unknown profile: {name}")));
    }
    if let Some(layout) = patch.layout.take() {
        let parsed = match layout.as_deref() {
            None => None,
            Some(raw) => Some(
                WorkspaceLayout::parse(raw)
                    .ok_or_else(|| ApiError::bad_request(format!("Unknown layout: {raw}")))?,
            ),
        };
        patch.layout = Some(parsed.map(|layout| layout.as_str().to_string()));
    }
    if let Some(refs) = patch.base_branches.take() {
        patch.base_branches = Some(clean_base_branches(refs)?);
    }
    if let Some(actions) = patch.actions.take() {
        patch.actions = Some(clean_actions(actions)?);
    }
    if let Some(args) = patch.launch_args.take() {
        patch.launch_args = Some(clean_launch_args(args)?);
    }
    if let Some(context) = &patch.codex_context {
        eliv_providers::codex::context::validate(context).map_err(ApiError::bad_request)?;
    }
    if let Some(env) = patch.env.take() {
        patch.env = Some(clean_project_env(env)?);
    }
    Ok(patch)
}

/// Each harness's list follows the profile rules for `interactive_args` (trimmed, blanks dropped, at most
/// `MAX_PROFILE_ARGS`) and holds no control characters, since a line break ends a `cmd.exe` command line
/// (`docs/providers.md` §1.1). A shell takes no project arguments. Empty lists are dropped.
fn clean_launch_args(raw: ProjectLaunchArgs) -> Result<ProjectLaunchArgs, ApiError> {
    let mut out = ProjectLaunchArgs::new();
    for (harness, args) in raw {
        let field = format!("launch_args.{}", harness.as_str());
        let args = clean_string_list(args, MAX_PROFILE_ARGS, &field)?;
        if args.is_empty() {
            continue;
        }
        if harness == HarnessKind::Shell {
            return Err(ApiError::bad_request(
                "A shell takes no project arguments (they depend on the shell's binary)",
            ));
        }
        if let Some(arg) = args.iter().find(|arg| arg.chars().any(char::is_control)) {
            return Err(ApiError::bad_request(format!(
                "Project arguments cannot contain line breaks or other control characters: {arg:?}"
            )));
        }
        out.insert(harness, args);
    }
    Ok(out)
}

/// The profile rules for `env`, plus: `ELIV_*` names are ELIV's own, and on Windows two names that differ only by case
/// would be one variable.
fn clean_project_env(raw: BTreeMap<String, String>) -> Result<BTreeMap<String, String>, ApiError> {
    let env = clean_env(raw, "project")?;
    if let Some(key) = env.keys().find(|key| is_reserved_env_key(key)) {
        return Err(ApiError::bad_request(format!(
            "{key}: ELIV_* variables are set by ELIV itself"
        )));
    }
    let keys: Vec<&String> = env.keys().collect();
    for (idx, key) in keys.iter().enumerate() {
        if let Some(other) = keys[idx + 1..].iter().find(|other| same_env_key(key, other)) {
            return Err(ApiError::bad_request(format!(
                "Duplicate environment variable name: {key} and {other}"
            )));
        }
    }
    Ok(env)
}

fn clean_actions(actions: Vec<ProjectAction>) -> Result<Vec<ProjectAction>, ApiError> {
    if actions.len() > MAX_ACTIONS {
        return Err(ApiError::bad_request(format!(
            "At most {MAX_ACTIONS} actions per project"
        )));
    }
    let mut used = HashSet::new();
    let mut out = Vec::with_capacity(actions.len());
    for raw in actions {
        let label = raw.label.trim().to_string();
        let command = raw.command.trim().to_string();
        if label.is_empty() || label.chars().count() > MAX_ACTION_LABEL_CHARS {
            return Err(ApiError::bad_request(format!(
                "Action label needs 1 to {MAX_ACTION_LABEL_CHARS} characters"
            )));
        }
        if command.is_empty() || command.chars().count() > MAX_ACTION_CMD_CHARS {
            return Err(ApiError::bad_request(format!(
                "Action command needs 1 to {MAX_ACTION_CMD_CHARS} characters"
            )));
        }
        let cwd = raw
            .cwd
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if cwd
            .as_deref()
            .is_some_and(|c| c.chars().count() > MAX_ACTION_CWD_CHARS)
        {
            return Err(ApiError::bad_request(format!(
                "Action folder must be at most {MAX_ACTION_CWD_CHARS} characters"
            )));
        }
        let base_id = if raw.id.trim().is_empty() {
            slugify_id(&label)
        } else {
            slugify_id(raw.id.trim())
        };
        let mut id = base_id.clone();
        let mut suffix = 2u32;
        while !used.insert(id.clone()) {
            id = format!("{base_id}-{suffix}");
            suffix += 1;
        }
        out.push(ProjectAction {
            id,
            label,
            command,
            cwd,
            mode: raw.mode,
        });
    }
    Ok(out)
}

/// Trims, drops blanks and repeats, and refuses anything that is not a plain ref name (a leading `-` would read as a
/// git option).
fn clean_base_branches(refs: Vec<String>) -> Result<Vec<String>, ApiError> {
    let mut out: Vec<String> = Vec::new();
    for raw in refs {
        let name = raw.trim().to_string();
        if name.is_empty() || out.contains(&name) {
            continue;
        }
        let plain = name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c));
        let starts_ok = name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric());
        if !plain
            || !starts_ok
            || name.contains("..")
            || name.ends_with('/')
            || name.len() > MAX_REF_CHARS
        {
            return Err(ApiError::bad_request(format!("Not a branch name: {name}")));
        }
        out.push(name);
    }
    if out.len() > MAX_BASE_BRANCHES {
        return Err(ApiError::bad_request(format!(
            "At most {MAX_BASE_BRANCHES} base branches"
        )));
    }
    Ok(out)
}

/// Reprobes the git state of the project's unsettled sessions in the background (deduplicated per session).
fn reprobe_sessions(state: &Arc<AppState>, project_id: &str) {
    let sessions = state.db.list_sessions(Some(project_id)).unwrap_or_default();
    for session in sessions
        .into_iter()
        .filter(|s| s.status != SessionStatus::Settled)
        .take(MAX_REPROBED_SESSIONS)
    {
        state.spawn_git_refresh(session.id, session.cwd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_branches_are_cleaned_and_refused_when_not_plain_refs() {
        let cleaned = clean_base_branches(vec![
            " origin/develop ".into(),
            String::new(),
            "origin/develop".into(),
            "staging/v2".into(),
        ])
        .expect("plain refs");
        assert_eq!(cleaned, vec!["origin/develop", "staging/v2"]);
        for bad in ["--output=x", "-b", "a..b", "a b", "origin/", "a;rm"] {
            assert!(
                clean_base_branches(vec![bad.into()]).is_err(),
                "{bad} should be refused"
            );
        }
        assert!(clean_base_branches((0..9).map(|i| format!("b{i}")).collect()).is_err());
    }

    #[test]
    fn actions_are_cleaned_deduped_and_validated() {
        use eliv_core::types::ProjectActionMode;

        let cleaned = clean_actions(vec![
            ProjectAction {
                id: String::new(),
                label: " Run tests ".into(),
                command: " cargo test ".into(),
                cwd: Some("  ".into()),
                mode: ProjectActionMode::Terminal,
            },
            ProjectAction {
                id: String::new(),
                label: "Run tests".into(),
                command: "echo second".into(),
                cwd: Some(" crates ".into()),
                mode: ProjectActionMode::Background,
            },
        ])
        .expect("valid actions");
        assert_eq!(cleaned.len(), 2);
        assert_eq!(cleaned[0].id, "run-tests");
        assert_eq!(cleaned[0].label, "Run tests");
        assert_eq!(cleaned[0].command, "cargo test");
        assert_eq!(cleaned[0].cwd, None);
        assert_eq!(cleaned[0].mode, ProjectActionMode::Terminal);
        assert_eq!(cleaned[1].id, "run-tests-2");
        assert_eq!(cleaned[1].cwd.as_deref(), Some("crates"));
        assert_eq!(cleaned[1].mode, ProjectActionMode::Background);

        assert!(
            clean_actions(vec![ProjectAction {
                id: String::new(),
                label: "   ".into(),
                command: "echo hi".into(),
                cwd: None,
                mode: ProjectActionMode::Terminal,
            }])
            .is_err()
        );
        assert!(
            clean_actions(vec![ProjectAction {
                id: String::new(),
                label: "Empty cmd".into(),
                command: "   ".into(),
                cwd: None,
                mode: ProjectActionMode::Terminal,
            }])
            .is_err()
        );
    }

    #[test]
    fn clean_launch_args_and_env_validate_boundaries() {
        let cleaned = clean_launch_args(ProjectLaunchArgs::from([
            (
                HarnessKind::Claude,
                vec![" --add-dir ".into(), String::new(), "/work/shared".into()],
            ),
            (HarnessKind::Pi, vec!["   ".into()]),
        ]))
        .expect("valid launch args");
        assert_eq!(
            cleaned,
            ProjectLaunchArgs::from([(
                HarnessKind::Claude,
                vec!["--add-dir".into(), "/work/shared".into()]
            )])
        );

        assert!(
            clean_launch_args(ProjectLaunchArgs::from([(HarnessKind::Shell, vec!["-NoLogo".into()])]))
                .is_err(),
            "shell takes no project args"
        );
        assert!(
            clean_launch_args(ProjectLaunchArgs::from([(
                HarnessKind::Claude,
                vec!["line\nbreak".into()]
            )]))
            .is_err(),
            "control chars refused"
        );

        let env = clean_project_env(BTreeMap::from([
            (" DOCS_DIR ".into(), " D:/dev/docs ".into()),
            ("   ".into(), "ignored".into()),
        ]))
        .expect("valid env");
        assert_eq!(env.get("DOCS_DIR").map(String::as_str), Some("D:/dev/docs"));
        assert!(
            clean_project_env(BTreeMap::from([("ELIV_URL".into(), "http://x".into())])).is_err(),
            "reserved ELIV_* refused"
        );
        if cfg!(windows) {
            assert!(
                clean_project_env(BTreeMap::from([
                    ("Path".into(), "a".into()),
                    ("PATH".into(), "b".into()),
                ]))
                .is_err(),
                "case-colliding env keys refused on Windows"
            );
        }
    }
}
