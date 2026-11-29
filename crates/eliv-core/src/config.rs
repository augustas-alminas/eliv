use crate::error::Result;
use crate::types::{CacheWarningConfig, HarnessKind, ProfilePublic, ProjectAction};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElivConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub ui: UiConfig,
    #[serde(default)]
    pub terminal: TerminalConfig,
    #[serde(default)]
    pub hooks: HooksConfig,
    #[serde(default)]
    pub delegation: DelegationConfig,
    /// Per-harness prompt-cache expiry warning defaults (e.g. `[cache_warnings.claude]`).
    #[serde(default)]
    pub cache_warnings: BTreeMap<String, CacheWarningConfig>,
    #[serde(default)]
    pub projects: Vec<ProjectConfig>,
    #[serde(default)]
    pub profiles: BTreeMap<String, ProfileConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub auth_token: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: default_host(),
            port: default_port(),
            auth_token: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wide_layout: Option<String>,
    #[serde(default = "default_editor_command")]
    pub editor_command: String,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: None,
            register: None,
            wide_layout: None,
            editor_command: default_editor_command(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalConfig {
    #[serde(default = "default_scrollback_bytes")]
    pub scrollback_bytes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renderer: Option<String>,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            scrollback_bytes: default_scrollback_bytes(),
            font_size: None,
            font_family: None,
            line_height: None,
            renderer: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HooksConfig {
    #[serde(default)]
    pub discover_external: bool,
    #[serde(default = "default_hook_timeout_ms")]
    pub timeout_ms: u64,
}

impl Default for HooksConfig {
    fn default() -> Self {
        Self {
            discover_external: false,
            timeout_ms: default_hook_timeout_ms(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegationConfig {
    #[serde(default = "default_max_concurrent_per_profile")]
    pub max_concurrent_per_profile: usize,
    #[serde(default = "default_max_depth")]
    pub max_depth: u32,
    #[serde(default = "default_reply_cap_bytes")]
    pub reply_cap_bytes: usize,
    #[serde(default = "default_startup_prompt_timeout_secs")]
    pub startup_prompt_timeout_secs: u64,
    /// Stop the terminal of a finished (replied / failed / cancelled) delegated child after it
    /// has been idle this long; `eliv runs send` restarts it. `0` disables.
    #[serde(default = "default_idle_child_stop_secs")]
    pub idle_child_stop_secs: u64,
}

impl Default for DelegationConfig {
    fn default() -> Self {
        Self {
            max_concurrent_per_profile: default_max_concurrent_per_profile(),
            max_depth: default_max_depth(),
            reply_cap_bytes: default_reply_cap_bytes(),
            startup_prompt_timeout_secs: default_startup_prompt_timeout_secs(),
            idle_child_stop_secs: default_idle_child_stop_secs(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectConfig {
    pub id: Option<String>,
    pub name: String,
    pub path: String,
    pub default_profile: Option<String>,
    /// Optional extra base refs for Branch diff mode (e.g. `["origin/staging", "origin/main"]`).
    #[serde(default)]
    pub base_branches: Vec<String>,
    /// `single` or `wrapper`, overriding the detected layout (`docs/workspaces.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    /// Optional custom runnable project actions (`config.toml` wins when non-empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<ProjectAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileConfig {
    pub harness: HarnessKind,
    #[serde(default)]
    pub label: Option<String>,
    pub binary: String,
    /// Optional 1–2 char alphanumeric badge shown on the harness icon (e.g. `A`, `2`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub interactive_args: Vec<String>,
    #[serde(default)]
    pub delegate_args: Vec<String>,
    #[serde(default)]
    pub allow_delegation: Option<bool>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub effort: Option<String>,
    /// Optional per-profile prompt-cache warning override (takes precedence over `[cache_warnings.<harness>]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_warning: Option<CacheWarningConfig>,
}

impl ProfileConfig {
    /// Builds a starter profile configuration with safe per-harness defaults.
    pub fn starter_for(harness: HarnessKind) -> Self {
        match harness {
            HarnessKind::Claude => Self {
                harness,
                label: Some("Claude".to_string()),
                binary: "claude".to_string(),
                badge: None,
                env: BTreeMap::new(),
                interactive_args: Vec::new(),
                delegate_args: vec!["--permission-mode".to_string(), "acceptEdits".to_string()],
                allow_delegation: Some(false),
                model: None,
                models: Vec::new(),
                effort: None,
                cache_warning: None,
            },
            HarnessKind::Agy => Self {
                harness,
                label: Some("Antigravity".to_string()),
                binary: "agy".to_string(),
                badge: None,
                env: BTreeMap::new(),
                interactive_args: Vec::new(),
                delegate_args: Vec::new(),
                allow_delegation: Some(false),
                model: None,
                models: Vec::new(),
                effort: None,
                cache_warning: None,
            },
            HarnessKind::Pi => Self {
                harness,
                label: Some("Pi".to_string()),
                binary: "pi".to_string(),
                badge: None,
                env: BTreeMap::new(),
                interactive_args: Vec::new(),
                delegate_args: Vec::new(),
                allow_delegation: Some(true),
                model: None,
                models: Vec::new(),
                effort: None,
                cache_warning: None,
            },
            HarnessKind::Shell => Self {
                harness,
                label: Some("Shell".to_string()),
                binary: default_shell_binary(),
                badge: None,
                env: BTreeMap::new(),
                interactive_args: Vec::new(),
                delegate_args: Vec::new(),
                allow_delegation: Some(false),
                model: None,
                models: Vec::new(),
                effort: None,
                cache_warning: None,
            },
        }
    }

    /// Whether this harness supports being targeted by `eliv delegate`.
    /// Antigravity (`agy`) is currently disabled as a delegation target pending policy review;
    /// `shell` is interactive-only.
    pub fn harness_supports_delegation(&self) -> bool {
        matches!(self.harness, HarnessKind::Pi | HarnessKind::Claude)
    }

    /// Whether this profile is enabled as a delegation target.
    /// Defaults to `true` for `pi` (BYOK/API-key) and `false` for `claude` unless opted in
    /// via `allow_delegation = true` in `config.toml`.
    pub fn allows_delegation(&self) -> bool {
        if !self.harness_supports_delegation() {
            return false;
        }
        self.allow_delegation
            .unwrap_or(matches!(self.harness, HarnessKind::Pi))
    }
}

fn default_version() -> u32 {
    1
}
fn default_host() -> String {
    "127.0.0.1".to_string()
}
fn default_port() -> u16 {
    7420
}
fn default_editor_command() -> String {
    "code -g {path}:{line}".to_string()
}
fn default_scrollback_bytes() -> usize {
    262_144
}
fn default_hook_timeout_ms() -> u64 {
    300
}
fn default_max_concurrent_per_profile() -> usize {
    3
}
fn default_max_depth() -> u32 {
    1
}
fn default_reply_cap_bytes() -> usize {
    32 * 1024
}
fn default_startup_prompt_timeout_secs() -> u64 {
    20
}

fn default_idle_child_stop_secs() -> u64 {
    600
}

impl Default for ElivConfig {
    fn default() -> Self {
        Self {
            version: default_version(),
            server: ServerConfig::default(),
            ui: UiConfig::default(),
            terminal: TerminalConfig::default(),
            hooks: HooksConfig::default(),
            delegation: DelegationConfig::default(),
            cache_warnings: BTreeMap::new(),
            projects: Vec::new(),
            profiles: BTreeMap::new(),
        }
    }
}

impl ElivConfig {
    /// Config populated with starter `claude`, `agy`, `pi`, and `shell` profiles (primarily for tests).
    pub fn with_starter_profiles() -> Self {
        let mut cfg = Self::default();
        cfg.profiles
            .insert("claude".to_string(), ProfileConfig::starter_for(HarnessKind::Claude));
        cfg.profiles
            .insert("agy".to_string(), ProfileConfig::starter_for(HarnessKind::Agy));
        cfg.profiles
            .insert("pi".to_string(), ProfileConfig::starter_for(HarnessKind::Pi));
        cfg.profiles
            .insert("shell".to_string(), ProfileConfig::starter_for(HarnessKind::Shell));
        cfg
    }
}

pub(crate) fn default_shell_binary() -> String {
    #[cfg(windows)]
    {
        if which::which("pwsh").is_ok() {
            "pwsh".to_string()
        } else {
            "powershell".to_string()
        }
    }
    #[cfg(not(windows))]
    {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string())
    }
}

impl ElivConfig {
    pub fn default_config_path() -> PathBuf {
        if let Ok(explicit) = std::env::var("ELIV_CONFIG")
            && !explicit.trim().is_empty()
        {
            return PathBuf::from(expand_tilde(&explicit));
        }
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("eliv")
            .join("config.toml")
    }

    pub fn default_data_dir() -> PathBuf {
        if let Ok(explicit) = std::env::var("ELIV_DATA_DIR")
            && !explicit.trim().is_empty()
        {
            return PathBuf::from(expand_tilde(&explicit));
        }
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("eliv")
    }

    pub fn db_path(data_dir: &Path) -> PathBuf {
        data_dir.join("eliv.db")
    }

    pub fn runs_dir(data_dir: &Path) -> PathBuf {
        data_dir.join("runs")
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        let cfg: Self = toml::from_str(&raw)?;
        Ok(cfg)
    }

    pub fn load_or_create(path: &Path) -> Result<Self> {
        if path.exists() {
            Self::load_from(path)
        } else {
            let cfg = Self::default();
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let rendered = toml::to_string_pretty(&cfg)?;
            std::fs::write(path, rendered)?;
            Ok(cfg)
        }
    }

    /// The `[[projects]]` entry for a project, matched by ID or normalized path.
    fn project_entry(&self, project_id: &str, root_path: &str) -> Option<&ProjectConfig> {
        let target_key = normalize_match_key(root_path);
        self.projects.iter().find(|proj| {
            let id_match = proj.id.as_deref() == Some(project_id)
                || (proj.id.is_none() && slugify_id(&proj.name) == project_id);
            let expanded = expand_tilde(&proj.path);
            id_match || normalize_match_key(&normalize_path(Path::new(&expanded))) == target_key
        })
    }

    /// Returns configured diff base branch refs for a project (matched by ID or normalized path).
    pub fn base_branches_for_project(&self, project_id: &str, root_path: &str) -> Vec<String> {
        self.project_entry(project_id, root_path)
            .map(|proj| proj.base_branches.clone())
            .unwrap_or_default()
    }

    /// The layout a project's `config.toml` entry sets, when it sets a valid one.
    pub fn layout_for_project(
        &self,
        project_id: &str,
        root_path: &str,
    ) -> Option<crate::workspace::WorkspaceLayout> {
        self.project_entry(project_id, root_path)
            .and_then(|proj| proj.layout.as_deref())
            .and_then(crate::workspace::WorkspaceLayout::parse)
    }

    /// Returns configured runnable actions for a project (matched by ID or normalized path), filling missing IDs.
    pub fn actions_for_project(&self, project_id: &str, root_path: &str) -> Vec<ProjectAction> {
        let Some(proj) = self.project_entry(project_id, root_path) else {
            return Vec::new();
        };
        normalize_config_actions(&proj.actions)
    }

    /// What a project's `config.toml` entry sets, which the UI shows read-only; `None` when it has no entry.
    pub fn project_config_keys(
        &self,
        project_id: &str,
        root_path: &str,
    ) -> Option<crate::types::ProjectConfigKeys> {
        let proj = self.project_entry(project_id, root_path)?;
        let actions = normalize_config_actions(&proj.actions);
        Some(crate::types::ProjectConfigKeys {
            name: Some(proj.name.clone()),
            default_profile: proj.default_profile.clone(),
            layout: proj
                .layout
                .as_deref()
                .and_then(crate::workspace::WorkspaceLayout::parse)
                .map(|layout| layout.as_str().to_string()),
            base_branches: (!proj.base_branches.is_empty()).then(|| proj.base_branches.clone()),
            actions: (!actions.is_empty()).then_some(actions),
        })
    }

    /// Preference keys explicitly set in `config.toml` (locked read-only in the UI).
    pub fn preference_config_keys(&self) -> crate::preferences::PreferenceConfigKeys {
        use crate::preferences::{
            normalize_cache_warning_rule, normalize_font_family, normalize_register,
            normalize_renderer, normalize_theme, normalize_wide_layout,
        };
        let mut cache_warnings = Vec::new();
        for harness in ["claude", "agy", "pi"] {
            if self
                .cache_warnings
                .get(harness)
                .copied()
                .and_then(normalize_cache_warning_rule)
                .is_some()
            {
                cache_warnings.push(harness.to_string());
            }
        }
        crate::preferences::PreferenceConfigKeys {
            theme: self.ui.theme.as_deref().and_then(normalize_theme).is_some(),
            register: self
                .ui
                .register
                .as_deref()
                .and_then(normalize_register)
                .is_some(),
            wide_layout: self
                .ui
                .wide_layout
                .as_deref()
                .and_then(normalize_wide_layout)
                .is_some(),
            font_family: self
                .terminal
                .font_family
                .as_deref()
                .and_then(normalize_font_family)
                .is_some(),
            font_size: self.terminal.font_size.is_some(),
            line_height: self.terminal.line_height.is_some_and(f32::is_finite),
            renderer: self
                .terminal
                .renderer
                .as_deref()
                .and_then(normalize_renderer)
                .is_some(),
            cache_warnings,
        }
    }

    pub fn public_profiles(&self) -> Vec<ProfilePublic> {
        self.profiles
            .iter()
            .map(|(name, profile)| {
                crate::profiles::profile_to_public(
                    self,
                    name,
                    profile,
                    crate::types::ProfileSource::Config,
                )
            })
            .collect()
    }

    /// Resolves the prompt-cache warning policy from `config.toml`: profile override wins over `[cache_warnings.<harness>]`.
    pub fn cache_warning_for(&self, profile: &ProfileConfig) -> Option<CacheWarningConfig> {
        if let Some(override_cfg) = profile.cache_warning {
            return Some(override_cfg);
        }
        let harness = profile.harness.as_str();
        self.cache_warnings
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(harness))
            .map(|(_, v)| *v)
    }

    /// Returns `(expanded_dir, profile_names)` for any `CLAUDE_CONFIG_DIR` shared by two or more Claude profiles.
    pub fn claude_config_dir_collisions(&self) -> Vec<(String, Vec<String>)> {
        let default_dir = dirs::home_dir()
            .map(|h| h.join(".claude").to_string_lossy().into_owned())
            .unwrap_or_else(|| "~/.claude".to_string());
        let mut by_key: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
        for (name, profile) in &self.profiles {
            if profile.harness != HarnessKind::Claude {
                continue;
            }
            let resolved = profile
                .env
                .get("CLAUDE_CONFIG_DIR")
                .map(|v| expand_tilde(v.trim()))
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| default_dir.clone());
            let key = normalize_match_key(&resolved);
            let entry = by_key
                .entry(key)
                .or_insert_with(|| (resolved, Vec::new()));
            entry.1.push(name.clone());
        }
        by_key
            .into_values()
            .filter(|(_, names)| names.len() > 1)
            .collect()
    }
}

fn normalize_config_actions(raw: &[ProjectAction]) -> Vec<ProjectAction> {
    let mut used = std::collections::HashSet::new();
    let mut out = Vec::new();
    for action in raw {
        let label = action.label.trim().to_string();
        let command = action.command.trim().to_string();
        if label.is_empty() || command.is_empty() {
            continue;
        }
        let base_id = if action.id.trim().is_empty() {
            slugify_id(&label)
        } else {
            action.id.trim().to_string()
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
            cwd: action
                .cwd
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            mode: action.mode,
        });
    }
    out
}

pub(crate) fn profile_config_dir_raw(profile: &ProfileConfig) -> Option<&str> {
    let key = match profile.harness {
        HarnessKind::Claude => "CLAUDE_CONFIG_DIR",
        HarnessKind::Pi => "PI_CODING_AGENT_DIR",
        HarnessKind::Agy => "ANTIGRAVITY_APP_DATA_DIR",
        HarnessKind::Shell => return None,
    };
    profile
        .env
        .get(key)
        .map(String::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

/// Expands a leading `~` or `~/` / `~\` to the user's home directory.
pub fn expand_tilde(input: &str) -> String {
    if input == "~" {
        return dirs::home_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| input.to_string());
    }
    if let Some(rest) = input.strip_prefix("~/").or_else(|| input.strip_prefix("~\\"))
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest).to_string_lossy().into_owned();
    }
    input.to_string()
}

/// Canonicalizes a path if it exists and strips Windows `\\?\` verbatim prefixes.
pub fn normalize_path(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = resolved.to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        if let Some(stripped) = text.strip_prefix(r"\\?\") {
            return stripped.to_string();
        }
    }
    text
}

pub(crate) fn normalize_match_key(path: &str) -> String {
    let slashes = path.replace('\\', "/");
    let trimmed = slashes.trim_end_matches('/');
    #[cfg(windows)]
    {
        trimmed.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        trimmed.to_string()
    }
}

pub fn slugify_id(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_end_matches('-');
    if trimmed.is_empty() {
        ulid::Ulid::new().to_string().to_lowercase()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_tilde_prefix() {
        let expanded = expand_tilde("~/.claude-alt");
        assert!(!expanded.starts_with("~/"));
        assert!(expanded.ends_with(".claude-alt"));
    }

    #[test]
    fn default_config_round_trips_toml() {
        let cfg = ElivConfig::default();
        let text = toml::to_string_pretty(&cfg).expect("serialize");
        let parsed: ElivConfig = toml::from_str(&text).expect("deserialize");
        assert_eq!(parsed.server.port, 7420);
        assert_eq!(parsed.delegation.max_concurrent_per_profile, 3);
        assert_eq!(parsed.delegation.max_depth, 1);
        assert_eq!(parsed.delegation.reply_cap_bytes, 32 * 1024);
        assert_eq!(parsed.delegation.startup_prompt_timeout_secs, 20);
        assert_eq!(parsed.delegation.idle_child_stop_secs, 600);
        assert!(parsed.profiles.is_empty());

        let starter = ElivConfig::with_starter_profiles();
        assert!(starter.profiles.contains_key("claude"));
        assert!(starter.profiles.contains_key("agy"));
        assert!(starter.profiles.contains_key("pi"));
        assert!(starter.profiles["pi"].allows_delegation());
        assert!(!starter.profiles["claude"].allows_delegation());
        assert!(!starter.profiles["agy"].allows_delegation());
    }

    #[test]
    fn profile_delegation_policy_respects_harness_and_opt_in() {
        let mut agy = ProfileConfig::starter_for(HarnessKind::Agy);
        agy.allow_delegation = Some(true);
        assert!(!agy.allows_delegation(), "agy delegation stays disabled");

        let mut claude = ProfileConfig::starter_for(HarnessKind::Claude);
        claude.allow_delegation = None;
        assert!(!claude.allows_delegation(), "claude defaults to opt-in");
        claude.allow_delegation = Some(true);
        assert!(claude.allows_delegation(), "claude allows explicit opt-in");

        let mut pi = ProfileConfig::starter_for(HarnessKind::Pi);
        pi.allow_delegation = None;
        assert!(pi.allows_delegation(), "pi defaults to enabled");
        pi.allow_delegation = Some(false);
        assert!(!pi.allows_delegation(), "pi can be disabled explicitly");
    }

    #[test]
    fn slugify_handles_punctuation() {
        assert_eq!(slugify_id("My Project!"), "my-project");
        assert_eq!(slugify_id("my_repo 2"), "my-repo-2");
    }

    #[test]
    fn detects_claude_config_dir_collisions_and_exposes_config_dir() {
        let mut cfg = ElivConfig::with_starter_profiles();
        let mut alt = cfg.profiles["claude"].clone();
        alt.label = Some("Claude Alt".to_string());
        // Without CLAUDE_CONFIG_DIR, both claude and claude-alt collide on default ~/.claude.
        cfg.profiles.insert("claude-alt".to_string(), alt.clone());
        let collisions = cfg.claude_config_dir_collisions();
        assert_eq!(collisions.len(), 1);
        assert_eq!(collisions[0].1, vec!["claude", "claude-alt"]);

        // Setting an isolated dir clears the collision and surfaces config_dir on ProfilePublic.
        alt.env
            .insert("CLAUDE_CONFIG_DIR".to_string(), "~/.claude-alt".to_string());
        cfg.profiles.insert("claude-alt".to_string(), alt);
        assert!(cfg.claude_config_dir_collisions().is_empty());

        let public = cfg.public_profiles();
        let pub_default = public.iter().find(|p| p.name == "claude").unwrap();
        let pub_alt = public.iter().find(|p| p.name == "claude-alt").unwrap();
        assert_eq!(pub_default.config_dir, None);
        assert_eq!(pub_alt.config_dir.as_deref(), Some("~/.claude-alt"));
    }

    #[test]
    fn resolves_cache_warnings_with_profile_override_over_harness_default() {
        let raw = r#"
version = 1

[cache_warnings.claude]
warn_after_mins = 50
expire_after_mins = 60
notify = true

[profiles.claude]
harness = "claude"
binary = "claude"

[profiles.claude-fast]
harness = "claude"
binary = "claude"
cache_warning = { warn_after_mins = 4, expire_after_mins = 5, notify = false }

[profiles.pi]
harness = "pi"
binary = "pi"
"#;
        let cfg: ElivConfig = toml::from_str(raw).expect("parse toml");
        let public = cfg.public_profiles();
        let def = public.iter().find(|p| p.name == "claude").unwrap();
        let fast = public.iter().find(|p| p.name == "claude-fast").unwrap();
        let pi = public.iter().find(|p| p.name == "pi").unwrap();

        assert_eq!(
            def.cache_warning,
            Some(CacheWarningConfig {
                warn_after_mins: 50,
                expire_after_mins: 60,
                notify: true,
            })
        );
        assert_eq!(
            fast.cache_warning,
            Some(CacheWarningConfig {
                warn_after_mins: 4,
                expire_after_mins: 5,
                notify: false,
            })
        );
        assert_eq!(pi.cache_warning, None);
    }

    #[test]
    fn parses_project_actions_from_config_and_dedupes_ids() {
        let raw = r#"
version = 1

[[projects]]
id = "demo"
name = "Demo"
path = "/tmp/demo"

[[projects.actions]]
label = "Run tests"
command = "cargo test"
cwd = "crates"

[[projects.actions]]
label = "Run tests"
command = "echo second"
mode = "background"
"#;
        let cfg: ElivConfig = toml::from_str(raw).expect("parse toml");
        let actions = cfg.actions_for_project("demo", "/tmp/demo");
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].id, "run-tests");
        assert_eq!(actions[0].cwd.as_deref(), Some("crates"));
        assert_eq!(actions[0].mode, crate::types::ProjectActionMode::Terminal);
        assert_eq!(actions[1].id, "run-tests-2");
        assert_eq!(actions[1].mode, crate::types::ProjectActionMode::Background);
        let keys = cfg
            .project_config_keys("demo", "/tmp/demo")
            .expect("config keys");
        assert_eq!(keys.actions.as_ref().map(Vec::len), Some(2));
    }
}
