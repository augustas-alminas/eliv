//! User-managed harness profiles (`GET/POST /api/profiles`, `GET/PATCH/DELETE /api/profiles/{name}`,
//! `GET /api/profiles/presets`, `GET /api/profiles/check-binary`).
//!
//! Profiles persist in SQLite and broadcast live over `/ws/events`.

use crate::routes::ApiError;
use crate::state::AppState;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use eliv_core::config::{ProfileConfig, slugify_id};
use eliv_core::profiles::{
    MAX_PROFILE_ARGS, MAX_PROFILE_BINARY_CHARS, MAX_PROFILE_ENV_VARS, MAX_PROFILE_LABEL_CHARS,
    MAX_PROFILE_MODELS, clean_badge, config_dir_env_key, detect_presets, is_batch_shim_binary,
    profile_to_details, profile_to_public, resolve_binary_availability, validate_profile_id,
};
use eliv_core::types::{
    CacheWarningConfig, HarnessKind, ProfileDetails, ProfilePreset, ProfilePublic, ServerEvent,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub(crate) struct CreateProfileReq {
    pub name: Option<String>,
    pub harness: HarnessKind,
    pub label: String,
    pub binary: String,
    pub badge: Option<String>,
    pub config_dir: Option<String>,
    pub allow_delegation: Option<bool>,
    pub model: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    pub effort: Option<String>,
    #[serde(default)]
    pub interactive_args: Vec<String>,
    #[serde(default)]
    pub delegate_args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub cache_warning: Option<CacheWarningConfig>,
}

/// Partial update to a SQLite-backed profile; absent fields are left untouched, `null` clears nullable fields.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct UpdateProfileReq {
    pub label: Option<String>,
    pub binary: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub badge: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub config_dir: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub allow_delegation: Option<Option<bool>>,
    #[serde(default, deserialize_with = "double_option")]
    pub model: Option<Option<String>>,
    pub models: Option<Vec<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub effort: Option<Option<String>>,
    pub interactive_args: Option<Vec<String>>,
    pub delegate_args: Option<Vec<String>>,
    pub env: Option<BTreeMap<String, String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub cache_warning: Option<Option<CacheWarningConfig>>,
}

fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Deserialize)]
pub(crate) struct CheckBinaryQuery {
    pub binary: String,
    #[serde(default)]
    pub harness: Option<HarnessKind>,
}

#[derive(Debug, Serialize)]
pub(crate) struct CheckBinaryResp {
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub is_batch_shim: bool,
}

pub(crate) async fn list_profiles(
    State(state): State<Arc<AppState>>,
) -> Json<Vec<ProfilePublic>> {
    Json(state.public_profiles())
}

pub(crate) async fn list_profile_presets(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<ProfilePreset>>, ApiError> {
    let profiles = state.profiles_map();
    let presets = tokio::task::spawn_blocking(move || detect_presets(&profiles))
        .await
        .map_err(|e| ApiError::internal(format!("Preset detection failed: {e}")))?;
    Ok(Json(presets))
}

pub(crate) async fn check_binary(
    State(state): State<Arc<AppState>>,
    Query(query): Query<CheckBinaryQuery>,
) -> Result<Json<CheckBinaryResp>, ApiError> {
    let binary = query.binary.trim().to_string();
    if binary.len() > MAX_PROFILE_BINARY_CHARS {
        return Err(ApiError::bad_request(format!(
            "Binary path must be at most {MAX_PROFILE_BINARY_CHARS} characters"
        )));
    }
    // Never resolve UNC / network share paths or execute binaries on GET: check-binary is strictly
    // read-only (live PATH/file availability plus already-cached version only).
    if binary.starts_with(r"\\") || binary.starts_with("//") {
        return Ok(Json(CheckBinaryResp {
            available: false,
            resolved_path: None,
            version: None,
            is_batch_shim: false,
        }));
    }
    let harness = query.harness;
    let state_bg = Arc::clone(&state);
    let resp = tokio::task::spawn_blocking(move || {
        let (available, resolved_path) = resolve_binary_availability(&binary);
        let is_batch_shim = is_batch_shim_binary(&binary);
        let version = match (available, resolved_path.as_deref(), harness) {
            (true, Some(resolved), Some(kind))
                if eliv_providers::provider_for(kind).version_args().is_some() =>
            {
                state_bg
                    .binary_versions
                    .peek_cached(std::path::Path::new(resolved))
            }
            (true, Some(resolved), None) => state_bg
                .binary_versions
                .peek_cached(std::path::Path::new(resolved)),
            _ => None,
        };
        CheckBinaryResp {
            available,
            resolved_path,
            version,
            is_batch_shim,
        }
    })
    .await
    .map_err(|e| ApiError::internal(format!("Binary check failed: {e}")))?;
    Ok(Json(resp))
}

pub(crate) async fn get_profile(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<Json<ProfileDetails>, ApiError> {
    let Some(profile) = state.profile_config(&name) else {
        return Err(ApiError::not_found(format!("Profile '{name}' not found")));
    };
    Ok(Json(
        state.enrich_profile_details(profile_to_details(&name, &profile)),
    ))
}

pub(crate) async fn create_profile(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateProfileReq>,
) -> Result<(StatusCode, Json<ProfileDetails>), ApiError> {
    let label = clean_label(&req.label)?;
    let binary = clean_binary(&req.binary)?;
    let badge = clean_badge(req.badge.as_deref()).map_err(|e| ApiError::bad_request(e.to_string()))?;

    let existing = state.profiles_map();
    let id = match req.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(explicit) => {
            let valid = validate_profile_id(explicit)
                .map_err(|e| ApiError::bad_request(e.to_string()))?;
            if existing.contains_key(&valid) {
                return Err(ApiError::conflict(format!(
                    "Profile '{valid}' already exists"
                )));
            }
            valid
        }
        None => {
            let base = slugify_id(&label);
            let base = validate_profile_id(&base)
                .unwrap_or_else(|_| req.harness.as_str().to_string());
            let mut candidate = base.clone();
            let mut suffix = 2u32;
            while existing.contains_key(&candidate) {
                candidate = format!("{base}-{suffix}");
                suffix += 1;
            }
            candidate
        }
    };

    let mut env = clean_env(req.env, "profile")?;
    apply_config_dir(req.harness, &mut env, req.config_dir.as_deref());

    let starter = ProfileConfig::starter_for(req.harness);
    let allow_delegation = if starter.harness_supports_delegation() {
        Some(req.allow_delegation.unwrap_or_else(|| starter.allows_delegation()))
    } else {
        Some(false)
    };
    let delegate_args = if req.delegate_args.is_empty() && req.harness == HarnessKind::Claude {
        starter.delegate_args
    } else {
        clean_string_list(req.delegate_args, MAX_PROFILE_ARGS, "delegate_args")?
    };

    let config = ProfileConfig {
        harness: req.harness,
        label: Some(label),
        binary,
        badge,
        env,
        interactive_args: clean_string_list(
            req.interactive_args,
            MAX_PROFILE_ARGS,
            "interactive_args",
        )?,
        delegate_args,
        allow_delegation,
        model: clean_optional(req.model.as_deref()),
        models: clean_string_list(req.models, MAX_PROFILE_MODELS, "models")?,
        effort: clean_optional(req.effort.as_deref()),
        cache_warning: req.cache_warning.map(clean_cache_warning),
    };

    let created = state
        .db
        .create_profile(&id, &config)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let public = state.enrich_profile_public(profile_to_public(&created.name, &created.config));
    let details = state.enrich_profile_details(profile_to_details(&created.name, &created.config));
    state.broadcast(ServerEvent::ProfileUpsert { profile: public });
    crate::profile_versions::schedule_profile_version_probes(&state, false);
    Ok((StatusCode::CREATED, Json(details)))
}

pub(crate) async fn update_profile(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    Json(req): Json<UpdateProfileReq>,
) -> Result<Json<ProfileDetails>, ApiError> {
    let Some(existing) = state
        .db
        .get_profile(&name)
        .map_err(|e| ApiError::internal(e.to_string()))?
    else {
        return Err(ApiError::not_found(format!("Profile '{name}' not found")));
    };

    let env_changed = req.env.is_some() || req.config_dir.is_some();
    let mut cfg = existing.config;
    if let Some(label) = req.label {
        cfg.label = Some(clean_label(&label)?);
    }
    if let Some(binary) = req.binary {
        cfg.binary = clean_binary(&binary)?;
    }
    if let Some(badge_opt) = req.badge {
        cfg.badge = clean_badge(badge_opt.as_deref())
            .map_err(|e| ApiError::bad_request(e.to_string()))?;
    }
    if let Some(env_map) = req.env {
        // Preserve the harness config_dir key if the caller only edited extra env without passing config_dir.
        let prev_dir = config_dir_env_key(cfg.harness).and_then(|k| cfg.env.get(k).cloned());
        cfg.env = clean_env(env_map, "profile")?;
        if req.config_dir.is_none()
            && let Some(key) = config_dir_env_key(cfg.harness)
            && !cfg.env.contains_key(key)
            && let Some(val) = prev_dir
        {
            cfg.env.insert(key.to_string(), val);
        }
    }
    if let Some(dir_opt) = req.config_dir {
        apply_config_dir(cfg.harness, &mut cfg.env, dir_opt.as_deref());
    }
    if let Some(allow_opt) = req.allow_delegation {
        if cfg.harness_supports_delegation() {
            cfg.allow_delegation = allow_opt;
        } else {
            cfg.allow_delegation = Some(false);
        }
    }
    if let Some(model_opt) = req.model {
        cfg.model = clean_optional(model_opt.as_deref());
    }
    if let Some(models) = req.models {
        cfg.models = clean_string_list(models, MAX_PROFILE_MODELS, "models")?;
    }
    if let Some(effort_opt) = req.effort {
        cfg.effort = clean_optional(effort_opt.as_deref());
    }
    if let Some(args) = req.interactive_args {
        cfg.interactive_args = clean_string_list(args, MAX_PROFILE_ARGS, "interactive_args")?;
    }
    if let Some(args) = req.delegate_args {
        cfg.delegate_args = clean_string_list(args, MAX_PROFILE_ARGS, "delegate_args")?;
    }
    if let Some(cw_opt) = req.cache_warning {
        cfg.cache_warning = cw_opt.map(clean_cache_warning);
    }

    let updated = state
        .db
        .update_profile(&name, &cfg)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found(format!("Profile '{name}' not found")))?;
    let public = state.enrich_profile_public(profile_to_public(&updated.name, &updated.config));
    let details = state.enrich_profile_details(profile_to_details(&updated.name, &updated.config));
    state.broadcast(ServerEvent::ProfileUpsert { profile: public });
    if env_changed {
        let (_, resolved) = resolve_binary_availability(&updated.config.binary);
        if let Some(resolved) = resolved {
            state
                .binary_versions
                .invalidate(std::path::Path::new(&resolved));
        }
    }
    crate::profile_versions::schedule_profile_version_probes(&state, false);
    Ok(Json(details))
}

pub(crate) async fn delete_profile(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
) -> Result<StatusCode, ApiError> {
    if state
        .db
        .get_profile(&name)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .is_none()
    {
        return Err(ApiError::not_found(format!("Profile '{name}' not found")));
    }

    // Refuse deletion if any live terminal or active/queued delegated run currently uses this profile.
    let alive = state.pty.alive_ids();
    if !alive.is_empty() {
        let sessions = state
            .db
            .list_sessions(None)
            .map_err(|e| ApiError::internal(e.to_string()))?;
        let live_count = sessions
            .iter()
            .filter(|s| s.profile_name == name && alive.contains(&s.id))
            .count();
        if live_count > 0 {
            let noun = if live_count == 1 { "session" } else { "sessions" };
            return Err(ApiError::conflict(format!(
                "Stop {live_count} running {noun} using '{name}' before deleting it"
            )));
        }
    }

    let active_delegations = state
        .db
        .count_active_delegations_for_profile(&name)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if active_delegations > 0 {
        let noun = if active_delegations == 1 { "run" } else { "runs" };
        return Err(ApiError::conflict(format!(
            "Cancel {active_delegations} active delegated {noun} using '{name}' before deleting it"
        )));
    }

    let Some(affected_projects) = state
        .db
        .delete_profile(&name)
        .map_err(|e| ApiError::internal(e.to_string()))?
    else {
        return Err(ApiError::not_found(format!("Profile '{name}' not found")));
    };

    for project_id in affected_projects {
        if let Ok(Some(project)) = state.db.get_project(&project_id) {
            state.broadcast(ServerEvent::ProjectUpsert { project });
        }
    }
    state.broadcast(ServerEvent::ProfileRemoved { name });
    Ok(StatusCode::NO_CONTENT)
}

fn clean_label(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim().to_string();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_PROFILE_LABEL_CHARS {
        return Err(ApiError::bad_request(format!(
            "Profile label needs 1 to {MAX_PROFILE_LABEL_CHARS} characters"
        )));
    }
    Ok(trimmed)
}

fn clean_binary(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim().to_string();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_PROFILE_BINARY_CHARS {
        return Err(ApiError::bad_request(format!(
            "Binary needs 1 to {MAX_PROFILE_BINARY_CHARS} characters"
        )));
    }
    if trimmed.contains('\0') {
        return Err(ApiError::bad_request("Binary path cannot contain NUL bytes"));
    }
    Ok(trimmed)
}

fn clean_optional(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

pub(crate) fn clean_string_list(
    items: Vec<String>,
    max: usize,
    field: &str,
) -> Result<Vec<String>, ApiError> {
    let cleaned: Vec<String> = items
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if cleaned.len() > max {
        return Err(ApiError::bad_request(format!(
            "At most {max} entries allowed in {field}"
        )));
    }
    Ok(cleaned)
}

pub(crate) fn clean_env(
    raw: BTreeMap<String, String>,
    owner: &str,
) -> Result<BTreeMap<String, String>, ApiError> {
    let mut out = BTreeMap::new();
    for (k, v) in raw {
        let key = k.trim().to_string();
        if key.is_empty() {
            continue;
        }
        if key.contains('=') || key.contains('\0') || v.contains('\0') {
            return Err(ApiError::bad_request(format!(
                "Invalid environment variable: {key}"
            )));
        }
        out.insert(key, v.trim().to_string());
    }
    if out.len() > MAX_PROFILE_ENV_VARS {
        return Err(ApiError::bad_request(format!(
            "At most {MAX_PROFILE_ENV_VARS} environment variables per {owner}"
        )));
    }
    Ok(out)
}

fn apply_config_dir(
    harness: HarnessKind,
    env: &mut BTreeMap<String, String>,
    config_dir: Option<&str>,
) {
    let Some(key) = config_dir_env_key(harness) else {
        return;
    };
    match config_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(dir) => {
            env.insert(key.to_string(), dir.to_string());
        }
        None => {
            env.remove(key);
        }
    }
}

fn clean_cache_warning(mut cw: CacheWarningConfig) -> CacheWarningConfig {
    cw.warn_after_mins = cw.warn_after_mins.min(1440);
    cw.expire_after_mins = cw.expire_after_mins.min(1440);
    if cw.warn_after_mins > 0 && cw.expire_after_mins <= cw.warn_after_mins {
        cw.expire_after_mins = (cw.warn_after_mins + 10).min(1440);
    }
    cw
}

#[cfg(test)]
mod tests {
    use super::*;
    use eliv_core::config::ElivConfig;
    use eliv_core::db::Db;
    use eliv_pty::PtyManager;

    fn empty_state() -> Arc<AppState> {
        let dir = std::env::temp_dir().join(format!("eliv-prof-test-{}", ulid::Ulid::new()));
        let db = Db::open_in_memory().expect("db");
        Arc::new(AppState::new(
            ElivConfig::default(),
            dir.join("config.toml"),
            dir,
            None,
            db,
            PtyManager::new(1024),
            "http://127.0.0.1:7420".to_string(),
        ))
    }

    #[tokio::test]
    async fn profile_crud_and_delegation_guard() {
        let state = empty_state();
        assert!(state.public_profiles().is_empty());

        let (status, Json(created)) = create_profile(
            State(Arc::clone(&state)),
            Json(CreateProfileReq {
                name: None,
                harness: HarnessKind::Claude,
                label: "Claude API".to_string(),
                binary: "claude".to_string(),
                badge: Some("b".to_string()),
                config_dir: Some("~/.claude-api".to_string()),
                allow_delegation: Some(true),
                model: Some("opus".to_string()),
                models: vec!["opus".to_string()],
                effort: Some("high".to_string()),
                interactive_args: vec![],
                delegate_args: vec![],
                env: BTreeMap::new(),
                cache_warning: None,
            }),
        )
        .await
        .expect("create");
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created.name, "claude-api");
        assert_eq!(created.badge.as_deref(), Some("B"));
        assert_eq!(created.config_dir.as_deref(), Some("~/.claude-api"));
        assert!(created.effective_allow_delegation);
        // Claude starter delegate_args filled when omitted on create.
        assert_eq!(created.delegate_args, vec!["--permission-mode", "acceptEdits"]);

        // Update badge + clear config_dir.
        let Json(updated) = update_profile(
            State(Arc::clone(&state)),
            Path("claude-api".to_string()),
            Json(UpdateProfileReq {
                badge: Some(Some("K2".to_string())),
                config_dir: Some(None),
                ..UpdateProfileReq::default()
            }),
        )
        .await
        .expect("update");
        assert_eq!(updated.badge.as_deref(), Some("K2"));
        assert_eq!(updated.config_dir, None);

        // Project default_profile gets cleared on delete.
        state
            .db
            .upsert_project("p1", "Demo", "/tmp/demo", Some("claude-api"))
            .expect("project");

        // Active delegation blocks delete with 409.
        state
            .db
            .create_session(eliv_core::db::NewSession {
                id: "s1",
                project_id: "p1",
                profile_name: "claude-api",
                harness: HarnessKind::Claude,
                kind: eliv_core::SessionKind::Delegated,
                parent_session_id: None,
                title: "Child",
                title_source: eliv_core::TitleSource::Auto,
                status: eliv_core::SessionStatus::Working,
                cwd: "/tmp/demo",
                native_session_id: None,
                transcript_path: None,
                git: eliv_core::git::GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .expect("session");
        state
            .db
            .create_delegation_run(&eliv_core::DelegationRunRecord {
                session_id: "s1".to_string(),
                prompt: "do work".to_string(),
                state: eliv_core::DelegationState::Running,
                model_override: None,
                effort_override: None,
                result_summary: None,
                last_message: None,
                replied_seq: None,
                user_stepped_in: false,
                started_at: 1,
                finished_at: None,
            })
            .expect("run");

        let blocked = delete_profile(State(Arc::clone(&state)), Path("claude-api".to_string())).await;
        assert!(blocked.is_err(), "active delegation must block deletion");

        state
            .db
            .update_delegation_run("s1", eliv_core::DelegationState::Replied, Some("ok"), None, Some(0), Some(100))
            .expect("finish run");

        let status = delete_profile(State(Arc::clone(&state)), Path("claude-api".to_string()))
            .await
            .expect("delete");
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(
            state.db.get_project("p1").expect("get").expect("proj").default_profile,
            None
        );
        // Historical session stays intact.
        assert!(state.db.get_session("s1").expect("get").is_some());
    }

    #[tokio::test]
    async fn check_binary_is_read_only_and_rejects_unc_paths() {
        let state = empty_state();
        let dir = std::env::temp_dir().join(format!("eliv-check-bin-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("executed.txt");
        #[cfg(windows)]
        let script = {
            let path = dir.join("fake-cli.cmd");
            std::fs::write(&path, format!("@echo 9.9.9 > \"{}\"\r\n@echo 9.9.9\r\n", marker.display())).unwrap();
            path
        };
        #[cfg(not(windows))]
        let script = {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join("fake-cli.sh");
            std::fs::write(&path, format!("#!/bin/sh\necho 9.9.9 > \"{}\"\necho 9.9.9\n", marker.display())).unwrap();
            let mut perms = std::fs::metadata(&path).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&path, perms).unwrap();
            path
        };

        let Json(resp) = check_binary(
            State(Arc::clone(&state)),
            Query(CheckBinaryQuery {
                binary: script.to_string_lossy().into_owned(),
                harness: Some(HarnessKind::Claude),
            }),
        )
        .await
        .expect("check_binary");
        assert!(resp.available);
        assert_eq!(resp.version, None);
        assert!(
            !marker.exists(),
            "GET /api/profiles/check-binary must never execute the target binary"
        );

        let Json(unc) = check_binary(
            State(Arc::clone(&state)),
            Query(CheckBinaryQuery {
                binary: r"\\attacker\share\payload.exe".to_string(),
                harness: Some(HarnessKind::Claude),
            }),
        )
        .await
        .expect("unc check");
        assert!(!unc.available);
        assert_eq!(unc.resolved_path, None);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
