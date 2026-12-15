use crate::error::Result;
use crate::types::{CacheWarningConfig, HarnessKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Daemon/bootstrap configuration stored in `config.toml`.
///
/// User-managed profiles, registered projects, UI/terminal preferences, and prompt-cache
/// warning rules live exclusively in SQLite.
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
    #[serde(default = "default_editor_command")]
    pub editor_command: String,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            editor_command: default_editor_command(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalConfig {
    #[serde(default = "default_scrollback_bytes")]
    pub scrollback_bytes: usize,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            scrollback_bytes: default_scrollback_bytes(),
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
    /// Optional per-profile prompt-cache warning override (takes precedence over harness defaults).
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
            HarnessKind::Codex => Self {
                harness,
                label: Some("Codex".to_string()),
                binary: "codex".to_string(),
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
        matches!(self.harness, HarnessKind::Pi | HarnessKind::Claude | HarnessKind::Codex)
    }

    /// Whether this profile is enabled as a delegation target.
    /// Defaults to `true` for `pi` (BYOK/API-key) and `false` for `claude` and `codex` unless opted in
    /// via the profile's settings.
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
        }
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
}

pub(crate) fn profile_config_dir_raw(profile: &ProfileConfig) -> Option<&str> {
    let key = match profile.harness {
        HarnessKind::Claude => "CLAUDE_CONFIG_DIR",
        HarnessKind::Pi => "PI_CODING_AGENT_DIR",
        HarnessKind::Codex => "CODEX_HOME",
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
        if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{unc}");
        }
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
    fn default_config_round_trips_toml_and_ignores_retired_sections() {
        let cfg = ElivConfig::default();
        let text = toml::to_string_pretty(&cfg).expect("serialize");
        let parsed: ElivConfig = toml::from_str(&text).expect("deserialize");
        assert_eq!(parsed.server.port, 7420);
        assert_eq!(parsed.delegation.max_concurrent_per_profile, 3);
        assert_eq!(parsed.delegation.max_depth, 1);
        assert_eq!(parsed.delegation.reply_cap_bytes, 32 * 1024);
        assert_eq!(parsed.delegation.startup_prompt_timeout_secs, 20);
        assert_eq!(parsed.delegation.idle_child_stop_secs, 600);

        // Legacy UI/profile/project keys left in an older config.toml are ignored cleanly.
        let legacy = r#"
version = 1

[server]
port = 7421

[ui]
theme = "light"
editor_command = "code -g {path}:{line}"

[terminal]
renderer = "dom"
scrollback_bytes = 131072

[cache_warnings.claude]
warn_after_mins = 50
expire_after_mins = 60

[[projects]]
name = "Old"
path = "/tmp/old"

[profiles.claude]
harness = "claude"
binary = "claude"
"#;
        let parsed_legacy: ElivConfig = toml::from_str(legacy).expect("parse legacy toml");
        assert_eq!(parsed_legacy.server.port, 7421);
        assert_eq!(parsed_legacy.terminal.scrollback_bytes, 131_072);
    }

    #[test]
    fn profile_delegation_policy_respects_harness_and_opt_in() {
        let mut codex = ProfileConfig::starter_for(HarnessKind::Codex);
        assert!(!codex.allows_delegation());
        codex.allow_delegation = None;
        assert!(!codex.allows_delegation());
        codex.allow_delegation = Some(true);
        assert!(codex.allows_delegation());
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
}
