//! User-managed harness profiles stored in SQLite and overlaid by `config.toml` (`config.toml` wins on ID collision).

use crate::config::{
    ElivConfig, ProfileConfig, default_shell_binary, expand_tilde, normalize_match_key,
    profile_config_dir_raw,
};
use crate::db::Db;
use crate::error::{CoreError, Result};
use crate::types::{
    CacheWarningConfig, HarnessKind, HookMode, ProfileDetails, ProfilePreset, ProfilePublic,
    ProfileSource, now_ms,
};
use rusqlite::{OptionalExtension, Row, params};
use std::collections::BTreeMap;
use std::path::Path;

pub const MAX_PROFILE_ID_CHARS: usize = 48;
pub const MAX_PROFILE_LABEL_CHARS: usize = 60;
pub const MAX_PROFILE_BINARY_CHARS: usize = 400;
pub const MAX_PROFILE_BADGE_CHARS: usize = 2;
pub const MAX_PROFILE_ARGS: usize = 32;
pub const MAX_PROFILE_MODELS: usize = 32;
pub const MAX_PROFILE_ENV_VARS: usize = 48;

const PROFILE_COLUMNS: &str = "name, harness, label, binary, badge, env, interactive_args, delegate_args, \
    allow_delegation, model, models, effort, cache_warning, created_at, updated_at";

#[derive(Debug, Clone)]
pub struct ProfileRecord {
    pub name: String,
    pub config: ProfileConfig,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Validates and normalizes a profile ID (`a-z`, `0-9`, `-`, `_`, starting with alphanumeric, 1..=48 chars).
pub fn validate_profile_id(raw: &str) -> Result<String> {
    let id = raw.trim().to_ascii_lowercase();
    let ok_len = !id.is_empty() && id.len() <= MAX_PROFILE_ID_CHARS;
    let starts_ok = id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
    let chars_ok = id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !ok_len || !starts_ok || !chars_ok {
        return Err(CoreError::InvalidInput(format!(
            "Profile ID must be 1 to {MAX_PROFILE_ID_CHARS} letters, digits, '-' or '_', starting with a letter or digit"
        )));
    }
    Ok(id)
}

/// Validates an optional 1–2 character alphanumeric badge (trimmed & uppercased; empty clears it).
pub fn clean_badge(raw: Option<&str>) -> Result<Option<String>> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let count = text.chars().count();
    if count > MAX_PROFILE_BADGE_CHARS || !text.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(CoreError::InvalidInput(
            "Badge must be 1 or 2 letters or digits (A–Z, 0–9)".to_string(),
        ));
    }
    Ok(Some(text.to_ascii_uppercase()))
}

/// Checks whether a binary resolves to a Windows `.cmd` or `.bat` batch shim (which cannot take free-text prompts safely).
pub fn is_batch_shim_binary(binary: &str) -> bool {
    let expanded = expand_tilde(binary.trim());
    let resolved = if Path::new(&expanded).is_file() {
        std::path::PathBuf::from(&expanded)
    } else if let Ok(found) = which::which(&expanded) {
        found
    } else {
        std::path::PathBuf::from(&expanded)
    };
    resolved
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

/// Returns `(available, resolved_path)` for a binary name or explicit path.
pub fn resolve_binary_availability(binary: &str) -> (bool, Option<String>) {
    let trimmed = binary.trim();
    if trimmed.is_empty() {
        return (false, None);
    }
    let expanded = expand_tilde(trimmed);
    let direct = Path::new(&expanded);
    if direct.is_file() {
        return (true, Some(direct.to_string_lossy().into_owned()));
    }
    match which::which(&expanded) {
        Ok(found) => (true, Some(found.to_string_lossy().into_owned())),
        Err(_) => (false, None),
    }
}

pub fn hook_mode_for(harness: HarnessKind) -> HookMode {
    match harness {
        HarnessKind::Claude | HarnessKind::Pi => HookMode::EphemeralCli,
        HarnessKind::Agy => HookMode::ProjectLocal,
        HarnessKind::Shell => HookMode::None,
    }
}

pub fn config_dir_env_key(harness: HarnessKind) -> Option<&'static str> {
    match harness {
        HarnessKind::Claude => Some("CLAUDE_CONFIG_DIR"),
        HarnessKind::Pi => Some("PI_CODING_AGENT_DIR"),
        HarnessKind::Agy => Some("ANTIGRAVITY_APP_DATA_DIR"),
        HarnessKind::Shell => None,
    }
}

/// Merges SQLite-stored profiles with `config.toml` profiles (`config.toml` wins on ID collision).
pub fn merge_profiles(
    config: &ElivConfig,
    db_profiles: &[ProfileRecord],
) -> BTreeMap<String, (ProfileConfig, ProfileSource)> {
    let mut merged = BTreeMap::new();
    for rec in db_profiles {
        merged.insert(rec.name.clone(), (rec.config.clone(), ProfileSource::Db));
    }
    for (name, prof) in &config.profiles {
        merged.insert(name.clone(), (prof.clone(), ProfileSource::Config));
    }
    merged
}

pub fn profile_to_public(
    config: &ElivConfig,
    name: &str,
    profile: &ProfileConfig,
    source: ProfileSource,
) -> ProfilePublic {
    let (available, _) = resolve_binary_availability(&profile.binary);
    let is_batch_shim = is_batch_shim_binary(&profile.binary);
    let hook_mode = hook_mode_for(profile.harness);
    let supports_import = !matches!(profile.harness, HarnessKind::Shell);
    let supports_delegation = profile.harness_supports_delegation();
    let allow_delegation = profile.allows_delegation();
    let config_dir = profile_config_dir_raw(profile).map(str::to_string);
    let cache_warning = config.cache_warning_for(profile);
    let badge = clean_badge(profile.badge.as_deref()).ok().flatten();
    ProfilePublic {
        name: name.to_string(),
        harness: profile.harness,
        label: profile
            .label
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| name.to_string()),
        binary: profile.binary.clone(),
        badge,
        available,
        is_batch_shim,
        hook_mode,
        supports_import,
        supports_delegation,
        allow_delegation,
        model: profile.model.clone(),
        models: profile.models.clone(),
        effort: profile.effort.clone(),
        config_dir,
        cache_warning,
        source,
    }
}

pub fn profile_to_details(
    config: &ElivConfig,
    name: &str,
    profile: &ProfileConfig,
    source: ProfileSource,
) -> ProfileDetails {
    let (available, _) = resolve_binary_availability(&profile.binary);
    let is_batch_shim = is_batch_shim_binary(&profile.binary);
    let config_dir = profile_config_dir_raw(profile).map(str::to_string);
    let badge = clean_badge(profile.badge.as_deref()).ok().flatten();
    ProfileDetails {
        name: name.to_string(),
        harness: profile.harness,
        label: profile
            .label
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| name.to_string()),
        binary: profile.binary.clone(),
        badge,
        env: profile.env.clone(),
        interactive_args: profile.interactive_args.clone(),
        delegate_args: profile.delegate_args.clone(),
        allow_delegation: profile.allow_delegation,
        supports_delegation: profile.harness_supports_delegation(),
        effective_allow_delegation: profile.allows_delegation(),
        model: profile.model.clone(),
        models: profile.models.clone(),
        effort: profile.effort.clone(),
        cache_warning: profile.cache_warning.clone(),
        effective_cache_warning: config.cache_warning_for(profile),
        config_dir,
        available,
        is_batch_shim,
        hook_mode: hook_mode_for(profile.harness),
        source,
    }
}

pub fn public_profiles_from(
    config: &ElivConfig,
    merged: &BTreeMap<String, (ProfileConfig, ProfileSource)>,
) -> Vec<ProfilePublic> {
    merged
        .iter()
        .map(|(name, (prof, source))| profile_to_public(config, name, prof, *source))
        .collect()
}

/// Returns `(harness, expanded_dir, profile_names)` for any harness where 2+ profiles share the same config directory.
pub fn config_dir_collisions_for(
    merged: &BTreeMap<String, (ProfileConfig, ProfileSource)>,
) -> Vec<(HarnessKind, String, Vec<String>)> {
    let default_dir_for = |harness: HarnessKind| -> Option<String> {
        let home = dirs::home_dir();
        match harness {
            HarnessKind::Claude => Some(
                home.map(|h| h.join(".claude").to_string_lossy().into_owned())
                    .unwrap_or_else(|| "~/.claude".to_string()),
            ),
            HarnessKind::Pi => Some(
                home.map(|h| h.join(".pi").join("agent").to_string_lossy().into_owned())
                    .unwrap_or_else(|| "~/.pi/agent".to_string()),
            ),
            HarnessKind::Agy => Some(
                home.map(|h| h.join(".gemini").join("antigravity-cli").to_string_lossy().into_owned())
                    .unwrap_or_else(|| "~/.gemini/antigravity-cli".to_string()),
            ),
            HarnessKind::Shell => None,
        }
    };

    let mut by_key: BTreeMap<(u8, String), (HarnessKind, String, Vec<String>)> = BTreeMap::new();
    for (name, (profile, _)) in merged {
        let Some(env_key) = config_dir_env_key(profile.harness) else {
            continue;
        };
        let Some(default_dir) = default_dir_for(profile.harness) else {
            continue;
        };
        let resolved = profile
            .env
            .get(env_key)
            .map(|v| expand_tilde(v.trim()))
            .filter(|v| !v.is_empty())
            .unwrap_or(default_dir);
        let harness_ord = match profile.harness {
            HarnessKind::Claude => 0,
            HarnessKind::Agy => 1,
            HarnessKind::Pi => 2,
            HarnessKind::Shell => 3,
        };
        let key = (harness_ord, normalize_match_key(&resolved));
        let entry = by_key
            .entry(key)
            .or_insert_with(|| (profile.harness, resolved, Vec::new()));
        entry.2.push(name.clone());
    }
    by_key
        .into_values()
        .filter(|(_, _, names)| names.len() > 1)
        .collect()
}

/// Probes `PATH` for known first-party harnesses and local shell binaries to offer 1-click starter presets.
pub fn detect_presets(
    merged: &BTreeMap<String, (ProfileConfig, ProfileSource)>,
) -> Vec<ProfilePreset> {
    let shell_binary = default_shell_binary();
    let shell_label = if shell_binary.eq_ignore_ascii_case("pwsh") {
        "PowerShell"
    } else if shell_binary.eq_ignore_ascii_case("powershell") {
        "Windows PowerShell"
    } else {
        "Shell"
    };

    let candidates: [(HarnessKind, &str, &str, String); 4] = [
        (HarnessKind::Claude, "claude", "Claude", "claude".to_string()),
        (HarnessKind::Agy, "agy", "Antigravity", "agy".to_string()),
        (HarnessKind::Pi, "pi", "Pi", "pi".to_string()),
        (HarnessKind::Shell, "shell", shell_label, shell_binary),
    ];

    candidates
        .into_iter()
        .map(|(harness, id, label, binary)| {
            let (detected, resolved_path) = resolve_binary_availability(&binary);
            let starter = ProfileConfig::starter_for(harness);
            let already_configured = merged
                .iter()
                .any(|(name, (prof, _))| name == id || prof.harness == harness);
            ProfilePreset {
                id: id.to_string(),
                harness,
                label: label.to_string(),
                binary,
                detected,
                resolved_path,
                already_configured,
                supports_delegation: starter.harness_supports_delegation(),
                default_allow_delegation: starter.allows_delegation(),
                delegate_args: starter.delegate_args,
            }
        })
        .collect()
}

fn map_profile_row(row: &Row<'_>) -> rusqlite::Result<ProfileRecord> {
    let harness_str: String = row.get(1)?;
    let harness = HarnessKind::parse(&harness_str).unwrap_or(HarnessKind::Shell);
    let env_raw: String = row.get(5)?;
    let interactive_raw: String = row.get(6)?;
    let delegate_raw: String = row.get(7)?;
    let allow_del: Option<i64> = row.get(8)?;
    let models_raw: String = row.get(10)?;
    let cache_raw: Option<String> = row.get(12)?;

    let env: BTreeMap<String, String> = serde_json::from_str(&env_raw).unwrap_or_default();
    let interactive_args: Vec<String> = serde_json::from_str(&interactive_raw).unwrap_or_default();
    let delegate_args: Vec<String> = serde_json::from_str(&delegate_raw).unwrap_or_default();
    let models: Vec<String> = serde_json::from_str(&models_raw).unwrap_or_default();
    let cache_warning: Option<CacheWarningConfig> =
        cache_raw.and_then(|raw| serde_json::from_str(&raw).ok());

    Ok(ProfileRecord {
        name: row.get(0)?,
        config: ProfileConfig {
            harness,
            label: row.get(2)?,
            binary: row.get(3)?,
            badge: row.get(4)?,
            env,
            interactive_args,
            delegate_args,
            allow_delegation: allow_del.map(|v| v != 0),
            model: row.get(9)?,
            models,
            effort: row.get(11)?,
            cache_warning,
        },
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

fn get_profile_locked(conn: &rusqlite::Connection, name: &str) -> Result<Option<ProfileRecord>> {
    conn.query_row(
        &format!("SELECT {PROFILE_COLUMNS} FROM profiles WHERE name = ?1"),
        params![name],
        map_profile_row,
    )
    .optional()
    .map_err(Into::into)
}

impl Db {
    pub fn list_profiles(&self) -> Result<Vec<ProfileRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {PROFILE_COLUMNS} FROM profiles ORDER BY name ASC"
        ))?;
        let rows = stmt.query_map([], map_profile_row)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }

    pub fn get_profile(&self, name: &str) -> Result<Option<ProfileRecord>> {
        let conn = self.lock();
        get_profile_locked(&conn, name)
    }

    pub fn create_profile(&self, name: &str, config: &ProfileConfig) -> Result<ProfileRecord> {
        let conn = self.lock();
        let ts = now_ms();
        let env_json = serde_json::to_string(&config.env)?;
        let interactive_json = serde_json::to_string(&config.interactive_args)?;
        let delegate_json = serde_json::to_string(&config.delegate_args)?;
        let models_json = serde_json::to_string(&config.models)?;
        let cache_json = config
            .cache_warning
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        conn.execute(
            "INSERT INTO profiles
                (name, harness, label, binary, badge, env, interactive_args, delegate_args,
                 allow_delegation, model, models, effort, cache_warning, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)",
            params![
                name,
                config.harness.as_str(),
                config.label,
                config.binary,
                config.badge,
                env_json,
                interactive_json,
                delegate_json,
                config.allow_delegation.map(i64::from),
                config.model,
                models_json,
                config.effort,
                cache_json,
                ts,
            ],
        )?;
        get_profile_locked(&conn, name)?
            .ok_or_else(|| CoreError::NotFound(format!("profile {name}")))
    }

    pub fn update_profile(
        &self,
        name: &str,
        config: &ProfileConfig,
    ) -> Result<Option<ProfileRecord>> {
        let conn = self.lock();
        if get_profile_locked(&conn, name)?.is_none() {
            return Ok(None);
        }
        let ts = now_ms();
        let env_json = serde_json::to_string(&config.env)?;
        let interactive_json = serde_json::to_string(&config.interactive_args)?;
        let delegate_json = serde_json::to_string(&config.delegate_args)?;
        let models_json = serde_json::to_string(&config.models)?;
        let cache_json = config
            .cache_warning
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        conn.execute(
            "UPDATE profiles
             SET label = ?1, binary = ?2, badge = ?3, env = ?4, interactive_args = ?5,
                 delegate_args = ?6, allow_delegation = ?7, model = ?8, models = ?9,
                 effort = ?10, cache_warning = ?11, updated_at = ?12
             WHERE name = ?13",
            params![
                config.label,
                config.binary,
                config.badge,
                env_json,
                interactive_json,
                delegate_json,
                config.allow_delegation.map(i64::from),
                config.model,
                models_json,
                config.effort,
                cache_json,
                ts,
                name,
            ],
        )?;
        get_profile_locked(&conn, name)
    }

    /// Deletes a SQLite profile and clears any `projects.default_profile` pointing to it.
    /// Returns `Ok(Some(affected_project_ids))` when deleted, or `Ok(None)` if not found.
    pub fn delete_profile(&self, name: &str) -> Result<Option<Vec<String>>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let deleted = tx.execute("DELETE FROM profiles WHERE name = ?1", params![name])?;
        if deleted == 0 {
            return Ok(None);
        }
        let ts = now_ms();
        let affected: Vec<String> = {
            let mut stmt = tx.prepare(
                "UPDATE projects
                 SET default_profile = NULL, updated_at = ?1
                 WHERE default_profile = ?2
                 RETURNING id",
            )?;
            let rows = stmt.query_map(params![ts, name], |row| row.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        tx.commit()?;
        Ok(Some(affected))
    }

    /// Counts queued or running delegations currently assigned to `profile_name`.
    pub fn count_active_delegations_for_profile(&self, profile_name: &str) -> Result<usize> {
        let conn = self.lock();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*)
             FROM delegation_runs d
             JOIN sessions s ON s.id = d.session_id
             WHERE s.profile_name = ?1 AND d.state IN ('queued', 'running')",
            params![profile_name],
            |row| row.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_profile_ids_and_badges() {
        assert_eq!(validate_profile_id(" Claude-Alt_2 ").unwrap(), "claude-alt_2");
        assert!(validate_profile_id("").is_err());
        assert!(validate_profile_id("-leading").is_err());
        assert!(validate_profile_id("bad space").is_err());
        assert!(validate_profile_id(&"a".repeat(MAX_PROFILE_ID_CHARS + 1)).is_err());

        assert_eq!(clean_badge(None).unwrap(), None);
        assert_eq!(clean_badge(Some("   ")).unwrap(), None);
        assert_eq!(clean_badge(Some("b")).unwrap().as_deref(), Some("B"));
        assert_eq!(clean_badge(Some("k2")).unwrap().as_deref(), Some("K2"));
        assert!(clean_badge(Some("ABC")).is_err());
        assert!(clean_badge(Some("!")).is_err());
    }

    #[test]
    fn sqlite_profiles_crud_overlay_and_project_cleanup() {
        let db = Db::open_in_memory().expect("db");
        let mut prof = ProfileConfig::starter_for(HarnessKind::Claude);
        prof.label = Some("Claude Alt".to_string());
        prof.badge = Some("B".to_string());
        prof.env
            .insert("CLAUDE_CONFIG_DIR".to_string(), "~/.claude-alt".to_string());

        let created = db.create_profile("claude-alt", &prof).expect("create");
        assert_eq!(created.name, "claude-alt");
        assert_eq!(created.config.badge.as_deref(), Some("B"));
        assert_eq!(
            created.config.env.get("CLAUDE_CONFIG_DIR").map(String::as_str),
            Some("~/.claude-alt")
        );

        let mut cfg = ElivConfig::default();
        assert!(cfg.profiles.is_empty(), "default config starts at 0 profiles");
        cfg.profiles.insert(
            "claude-alt".to_string(),
            ProfileConfig {
                label: Some("Locked From Toml".to_string()),
                ..ProfileConfig::starter_for(HarnessKind::Claude)
            },
        );
        let merged = merge_profiles(&cfg, &db.list_profiles().expect("list"));
        assert_eq!(merged["claude-alt"].1, ProfileSource::Config);
        assert_eq!(
            merged["claude-alt"].0.label.as_deref(),
            Some("Locked From Toml")
        );

        db.upsert_project("p1", "Demo", "/tmp/demo", Some("claude-alt"))
            .expect("project");
        let affected = db.delete_profile("claude-alt").expect("delete").expect("existed");
        assert_eq!(affected, vec!["p1"]);
        assert_eq!(
            db.get_project("p1").expect("get").expect("proj").default_profile,
            None
        );
        assert!(db.get_profile("claude-alt").expect("get").is_none());
    }

    #[test]
    fn detects_collisions_across_harnesses() {
        let mut merged = BTreeMap::new();
        merged.insert(
            "claude".to_string(),
            (ProfileConfig::starter_for(HarnessKind::Claude), ProfileSource::Db),
        );
        merged.insert(
            "claude-2".to_string(),
            (ProfileConfig::starter_for(HarnessKind::Claude), ProfileSource::Db),
        );
        let mut pi_a = ProfileConfig::starter_for(HarnessKind::Pi);
        pi_a.env
            .insert("PI_CODING_AGENT_DIR".to_string(), "~/.pi-shared".to_string());
        let mut pi_b = ProfileConfig::starter_for(HarnessKind::Pi);
        pi_b.env
            .insert("PI_CODING_AGENT_DIR".to_string(), "~/.pi-shared".to_string());
        merged.insert("pi-a".to_string(), (pi_a, ProfileSource::Db));
        merged.insert("pi-b".to_string(), (pi_b, ProfileSource::Db));

        let collisions = config_dir_collisions_for(&merged);
        assert_eq!(collisions.len(), 2);
        assert_eq!(collisions[0].0, HarnessKind::Claude);
        assert_eq!(collisions[0].2, vec!["claude", "claude-2"]);
        assert_eq!(collisions[1].0, HarnessKind::Pi);
        assert_eq!(collisions[1].2, vec!["pi-a", "pi-b"]);
    }
}
