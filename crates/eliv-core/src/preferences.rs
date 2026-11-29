//! Rust-owned user preferences, workbench UI state, per-session UI state, attention state,
//! built-in model catalog, and prompt-cache expiry evaluation.
//!
//! Storing preferences and UI state in SQLite via `eliv-server` keeps web, desktop, and future
//! native UIs in sync with zero browser `localStorage` / `sessionStorage` dependencies.

use crate::config::ElivConfig;
use crate::db::Db;
use crate::error::Result as CoreResult;
use crate::types::{CacheWarningConfig, HarnessKind, ProfilePublic, SessionStatus, SessionView, now_ms};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const KV_KEY_PREFERENCES: &str = "preferences";
const KV_KEY_WORKBENCH_STATE: &str = "workbench_state";

pub const DEFAULT_THEME: &str = "dark";
pub const DEFAULT_REGISTER: &str = "current";
pub const DEFAULT_WIDE_LAYOUT: &str = "center";
pub const DEFAULT_FONT_FAMILY: &str = "Cascadia Mono";
pub const DEFAULT_FONT_SIZE: u16 = 14;
pub const DEFAULT_LINE_HEIGHT: f32 = 1.0;
pub const DEFAULT_RENDERER: &str = "webgl";

pub const MIN_FONT_SIZE: u16 = 11;
pub const MAX_FONT_SIZE: u16 = 22;
pub const MIN_LINE_HEIGHT: f32 = 1.0;
pub const MAX_LINE_HEIGHT: f32 = 1.4;
pub const MAX_FONT_FAMILY_CHARS: usize = 120;
pub const MAX_RECENT_MODELS_PER_PROFILE: usize = 8;
pub const MAX_SESSION_UI_ENTRIES: usize = 200;
pub const MAX_OPEN_TABS: usize = 16;
pub const MAX_CACHE_WARNING_MINS: u32 = 1_440;

const VALID_THEMES: &[&str] = &["light", "dark", "auto"];
const VALID_REGISTERS: &[&str] = &["current", "grid", "studio", "terminal"];
const VALID_WIDE_LAYOUTS: &[&str] = &["center", "fill"];
const VALID_RENDERERS: &[&str] = &["webgl", "dom"];
const VALID_RAIL_MODES: &[&str] = &["flat", "grouped"];
const VALID_SESSION_MODES: &[&str] = &["terminal", "transcript"];
const VALID_SIDEBAR_SECTIONS: &[&str] = &["actions", "outputs", "prs", "changes", "details"];
const VALID_CACHE_HARNESSES: &[&str] = &["claude", "agy", "pi"];

/// Deserializes a JSON field that distinguishes omitted (`None`), explicit `null` (`Some(None)`),
/// and a present value (`Some(Some(T))`).
pub fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

pub fn normalize_theme(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim().to_ascii_lowercase();
    VALID_THEMES.iter().copied().find(|&v| v == trimmed)
}

pub fn normalize_register(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed == "default" {
        return Some(DEFAULT_REGISTER);
    }
    VALID_REGISTERS.iter().copied().find(|&v| v == trimmed)
}

pub fn normalize_wide_layout(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim().to_ascii_lowercase();
    VALID_WIDE_LAYOUTS.iter().copied().find(|&v| v == trimmed)
}

pub fn normalize_renderer(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim().to_ascii_lowercase();
    VALID_RENDERERS.iter().copied().find(|&v| v == trimmed)
}

pub fn normalize_rail_mode(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim().to_ascii_lowercase();
    VALID_RAIL_MODES.iter().copied().find(|&v| v == trimmed)
}

pub fn normalize_session_mode(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim().to_ascii_lowercase();
    VALID_SESSION_MODES.iter().copied().find(|&v| v == trimmed)
}

pub fn clamp_font_size(size: u16) -> u16 {
    size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
}

pub fn clamp_line_height(height: f32) -> f32 {
    if !height.is_finite() {
        return DEFAULT_LINE_HEIGHT;
    }
    (height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT) * 100.0).round() / 100.0
}

pub fn normalize_font_family(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_FONT_FAMILY_CHARS {
        return None;
    }
    Some(trimmed.to_string())
}

pub fn normalize_sidebar_sections(items: &[String]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for item in items {
        let lower = item.trim().to_ascii_lowercase();
        if let Some(&valid) = VALID_SIDEBAR_SECTIONS.iter().find(|&&v| v == lower) {
            set.insert(valid.to_string());
        }
    }
    set.into_iter().collect()
}

pub fn normalize_cache_warning_rule(rule: CacheWarningConfig) -> Option<CacheWarningConfig> {
    let warn = rule.warn_after_mins.min(MAX_CACHE_WARNING_MINS);
    if warn == 0 {
        return None;
    }
    let expire = rule
        .expire_after_mins
        .min(MAX_CACHE_WARNING_MINS)
        .max((warn + 1).min(MAX_CACHE_WARNING_MINS));
    if expire <= warn {
        return None;
    }
    Some(CacheWarningConfig {
        warn_after_mins: warn,
        expire_after_mins: expire,
        notify: rule.notify,
    })
}

/// One model choice offered in the composer / launcher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelChoice {
    pub value: String,
    pub label: String,
    pub detail: Option<String>,
}

/// One reasoning-effort choice offered in the composer / launcher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffortChoice {
    pub value: String,
    pub label: String,
}

/// Built-in model and effort presets owned by `eliv-core` so web and native UIs share one catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCatalog {
    pub efforts: Vec<EffortChoice>,
    pub builtin_models: BTreeMap<String, Vec<ModelChoice>>,
}

pub fn default_model_catalog() -> ModelCatalog {
    let efforts = vec![
        EffortChoice {
            value: String::new(),
            label: "Default".to_string(),
        },
        EffortChoice {
            value: "low".to_string(),
            label: "Low".to_string(),
        },
        EffortChoice {
            value: "medium".to_string(),
            label: "Medium".to_string(),
        },
        EffortChoice {
            value: "high".to_string(),
            label: "High".to_string(),
        },
        EffortChoice {
            value: "xhigh".to_string(),
            label: "Extra High".to_string(),
        },
        EffortChoice {
            value: "max".to_string(),
            label: "Max".to_string(),
        },
    ];
    let mut builtin_models = BTreeMap::new();
    builtin_models.insert(
        "claude".to_string(),
        vec![
            ModelChoice {
                value: "opus".to_string(),
                label: "Claude Opus".to_string(),
                detail: Some("opus".to_string()),
            },
            ModelChoice {
                value: "sonnet".to_string(),
                label: "Claude Sonnet".to_string(),
                detail: Some("sonnet".to_string()),
            },
            ModelChoice {
                value: "haiku".to_string(),
                label: "Claude Haiku".to_string(),
                detail: Some("haiku".to_string()),
            },
            ModelChoice {
                value: "fable".to_string(),
                label: "Claude Fable".to_string(),
                detail: Some("fable".to_string()),
            },
        ],
    );
    builtin_models.insert("agy".to_string(), Vec::new());
    builtin_models.insert("pi".to_string(), Vec::new());
    builtin_models.insert("shell".to_string(), Vec::new());
    ModelCatalog {
        efforts,
        builtin_models,
    }
}

/// Resolved terminal typography and renderer settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TerminalPreferences {
    pub font_family: String,
    pub font_size: u16,
    pub line_height: f32,
    pub renderer: String,
}

impl Default for TerminalPreferences {
    fn default() -> Self {
        Self {
            font_family: DEFAULT_FONT_FAMILY.to_string(),
            font_size: DEFAULT_FONT_SIZE,
            line_height: DEFAULT_LINE_HEIGHT,
            renderer: DEFAULT_RENDERER.to_string(),
        }
    }
}

/// Which preference fields are explicitly locked by `config.toml` (read-only in the UI).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreferenceConfigKeys {
    #[serde(default)]
    pub theme: bool,
    #[serde(default)]
    pub register: bool,
    #[serde(default)]
    pub wide_layout: bool,
    #[serde(default)]
    pub font_family: bool,
    #[serde(default)]
    pub font_size: bool,
    #[serde(default)]
    pub line_height: bool,
    #[serde(default)]
    pub renderer: bool,
    #[serde(default)]
    pub cache_warnings: Vec<String>,
}

/// Raw user preferences persisted in SQLite (`kv_state["preferences"]`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StoredPreferences {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wide_layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renderer: Option<String>,
    #[serde(default)]
    pub cache_warnings: BTreeMap<String, CacheWarningConfig>,
    #[serde(default)]
    pub recent_models: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_draft_project_id: Option<String>,
}

/// Effective preferences delivered to clients (`config.toml` wins over SQLite, then built-in defaults).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreferencesView {
    pub theme: String,
    pub register: String,
    pub wide_layout: String,
    pub terminal: TerminalPreferences,
    pub cache_warnings: BTreeMap<String, CacheWarningConfig>,
    pub recent_models: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_draft_project_id: Option<String>,
    pub config: PreferenceConfigKeys,
}

/// Partial update body for `PATCH /api/preferences`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PreferencesPatch {
    pub theme: Option<String>,
    pub register: Option<String>,
    pub wide_layout: Option<String>,
    pub font_family: Option<String>,
    pub font_size: Option<u16>,
    pub line_height: Option<f32>,
    pub renderer: Option<String>,
    /// Map of harness (`claude` | `agy` | `pi`) to rule (`Some`) or deletion (`None`).
    pub cache_warnings: Option<BTreeMap<String, Option<CacheWarningConfig>>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub last_draft_project_id: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreferencePatchError {
    Locked(String),
    Invalid(String),
}

impl std::fmt::Display for PreferencePatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Locked(msg) | Self::Invalid(msg) => f.write_str(msg),
        }
    }
}

/// Merges `config.toml` overrides over SQLite preferences and built-in defaults.
pub fn resolve_preferences(config: &ElivConfig, stored: &StoredPreferences) -> PreferencesView {
    let config_keys = config.preference_config_keys();

    let theme = config
        .ui
        .theme
        .as_deref()
        .and_then(normalize_theme)
        .or_else(|| stored.theme.as_deref().and_then(normalize_theme))
        .unwrap_or(DEFAULT_THEME)
        .to_string();

    let register = config
        .ui
        .register
        .as_deref()
        .and_then(normalize_register)
        .or_else(|| stored.register.as_deref().and_then(normalize_register))
        .unwrap_or(DEFAULT_REGISTER)
        .to_string();

    let wide_layout = config
        .ui
        .wide_layout
        .as_deref()
        .and_then(normalize_wide_layout)
        .or_else(|| stored.wide_layout.as_deref().and_then(normalize_wide_layout))
        .unwrap_or(DEFAULT_WIDE_LAYOUT)
        .to_string();

    let font_family = config
        .terminal
        .font_family
        .as_deref()
        .and_then(normalize_font_family)
        .or_else(|| stored.font_family.as_deref().and_then(normalize_font_family))
        .unwrap_or_else(|| DEFAULT_FONT_FAMILY.to_string());

    let font_size = config
        .terminal
        .font_size
        .or(stored.font_size)
        .map(clamp_font_size)
        .unwrap_or(DEFAULT_FONT_SIZE);

    let line_height = config
        .terminal
        .line_height
        .filter(|v| v.is_finite())
        .or_else(|| stored.line_height.filter(|v| v.is_finite()))
        .map(clamp_line_height)
        .unwrap_or(DEFAULT_LINE_HEIGHT);

    let renderer = config
        .terminal
        .renderer
        .as_deref()
        .and_then(normalize_renderer)
        .or_else(|| stored.renderer.as_deref().and_then(normalize_renderer))
        .unwrap_or(DEFAULT_RENDERER)
        .to_string();

    let mut cache_warnings = BTreeMap::new();
    for &harness in VALID_CACHE_HARNESSES {
        if let Some(rule) = config
            .cache_warnings
            .get(harness)
            .copied()
            .and_then(normalize_cache_warning_rule)
        {
            cache_warnings.insert(harness.to_string(), rule);
        } else if let Some(rule) = stored
            .cache_warnings
            .get(harness)
            .copied()
            .and_then(normalize_cache_warning_rule)
        {
            cache_warnings.insert(harness.to_string(), rule);
        }
    }

    PreferencesView {
        theme,
        register,
        wide_layout,
        terminal: TerminalPreferences {
            font_family,
            font_size,
            line_height,
            renderer,
        },
        cache_warnings,
        recent_models: stored.recent_models.clone(),
        last_draft_project_id: stored.last_draft_project_id.clone(),
        config: config_keys,
    }
}

/// Validates and applies a `PreferencesPatch` onto `stored`, refusing any key locked by `config.toml`.
pub fn apply_preferences_patch(
    config: &ElivConfig,
    stored: &mut StoredPreferences,
    patch: PreferencesPatch,
) -> Result<(), PreferencePatchError> {
    let locks = config.preference_config_keys();

    if let Some(raw) = patch.theme {
        if locks.theme {
            return Err(PreferencePatchError::Locked("theme is set in config.toml".to_string()));
        }
        let val = normalize_theme(&raw)
            .ok_or_else(|| PreferencePatchError::Invalid(format!("Invalid theme: {raw}")))?;
        stored.theme = Some(val.to_string());
    }
    if let Some(raw) = patch.register {
        if locks.register {
            return Err(PreferencePatchError::Locked(
                "register is set in config.toml".to_string(),
            ));
        }
        let val = normalize_register(&raw)
            .ok_or_else(|| PreferencePatchError::Invalid(format!("Invalid register: {raw}")))?;
        stored.register = Some(val.to_string());
    }
    if let Some(raw) = patch.wide_layout {
        if locks.wide_layout {
            return Err(PreferencePatchError::Locked(
                "wide_layout is set in config.toml".to_string(),
            ));
        }
        let val = normalize_wide_layout(&raw)
            .ok_or_else(|| PreferencePatchError::Invalid(format!("Invalid wide_layout: {raw}")))?;
        stored.wide_layout = Some(val.to_string());
    }
    if let Some(raw) = patch.font_family {
        if locks.font_family {
            return Err(PreferencePatchError::Locked(
                "font_family is set in config.toml".to_string(),
            ));
        }
        let val = normalize_font_family(&raw).ok_or_else(|| {
            PreferencePatchError::Invalid(format!(
                "font_family needs 1 to {MAX_FONT_FAMILY_CHARS} characters"
            ))
        })?;
        stored.font_family = Some(val);
    }
    if let Some(size) = patch.font_size {
        if locks.font_size {
            return Err(PreferencePatchError::Locked(
                "font_size is set in config.toml".to_string(),
            ));
        }
        stored.font_size = Some(clamp_font_size(size));
    }
    if let Some(height) = patch.line_height {
        if locks.line_height {
            return Err(PreferencePatchError::Locked(
                "line_height is set in config.toml".to_string(),
            ));
        }
        if !height.is_finite() {
            return Err(PreferencePatchError::Invalid("Invalid line_height".to_string()));
        }
        stored.line_height = Some(clamp_line_height(height));
    }
    if let Some(raw) = patch.renderer {
        if locks.renderer {
            return Err(PreferencePatchError::Locked(
                "renderer is set in config.toml".to_string(),
            ));
        }
        let val = normalize_renderer(&raw)
            .ok_or_else(|| PreferencePatchError::Invalid(format!("Invalid renderer: {raw}")))?;
        stored.renderer = Some(val.to_string());
    }
    if let Some(rules) = patch.cache_warnings {
        for (harness_raw, maybe_rule) in rules {
            let harness = harness_raw.trim().to_ascii_lowercase();
            if !VALID_CACHE_HARNESSES.contains(&harness.as_str()) {
                return Err(PreferencePatchError::Invalid(format!(
                    "Invalid cache warning harness: {harness_raw}"
                )));
            }
            if locks.cache_warnings.iter().any(|h| h == &harness) {
                return Err(PreferencePatchError::Locked(format!(
                    "cache_warnings.{harness} is set in config.toml"
                )));
            }
            match maybe_rule.and_then(normalize_cache_warning_rule) {
                Some(rule) => {
                    stored.cache_warnings.insert(harness, rule);
                }
                None => {
                    stored.cache_warnings.remove(&harness);
                }
            }
        }
    }
    if let Some(project_opt) = patch.last_draft_project_id {
        stored.last_draft_project_id = project_opt
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }

    Ok(())
}

/// Records a model name at the front of `profile_name`'s recent list (case-insensitive dedup, capped at 8).
/// Returns `true` when the list changed.
pub fn record_recent_model(stored: &mut StoredPreferences, profile_name: &str, model: &str) -> bool {
    let trimmed = model.trim();
    if trimmed.is_empty() {
        return false;
    }
    let entry = stored.recent_models.entry(profile_name.to_string()).or_default();
    if entry.first().is_some_and(|first| first == trimmed) {
        return false;
    }
    entry.retain(|existing| !existing.eq_ignore_ascii_case(trimmed));
    entry.insert(0, trimmed.to_string());
    entry.truncate(MAX_RECENT_MODELS_PER_PROFILE);
    true
}

/// Records the most recently used draft/session project ID. Returns `true` when it changed.
pub fn record_last_draft_project(stored: &mut StoredPreferences, project_id: &str) -> bool {
    let trimmed = project_id.trim();
    if trimmed.is_empty() || stored.last_draft_project_id.as_deref() == Some(trimmed) {
        return false;
    }
    stored.last_draft_project_id = Some(trimmed.to_string());
    true
}

/// Persisted global workbench layout state (`kv_state["workbench_state"]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkbenchState {
    #[serde(default = "default_rail_mode")]
    pub rail_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail_width: Option<u16>,
    #[serde(default)]
    pub rail_collapsed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_width: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_ratio: Option<f32>,
    #[serde(default)]
    pub file_tree_open: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_sidebar_open: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_width: Option<u16>,
    #[serde(default = "default_sidebar_collapsed")]
    pub sidebar_collapsed: Vec<String>,
}

fn default_rail_mode() -> String {
    "flat".to_string()
}

fn default_sidebar_collapsed() -> Vec<String> {
    vec!["details".to_string()]
}

impl Default for WorkbenchState {
    fn default() -> Self {
        Self {
            rail_mode: default_rail_mode(),
            rail_width: None,
            rail_collapsed: false,
            preview_width: None,
            preview_ratio: None,
            file_tree_open: false,
            session_sidebar_open: None,
            session_width: None,
            sidebar_collapsed: default_sidebar_collapsed(),
        }
    }
}

/// Partial update body for `PATCH /api/ui-state`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct WorkbenchStatePatch {
    pub rail_mode: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub rail_width: Option<Option<u16>>,
    pub rail_collapsed: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub preview_width: Option<Option<u16>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub preview_ratio: Option<Option<f32>>,
    pub file_tree_open: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub session_sidebar_open: Option<Option<bool>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub session_width: Option<Option<u16>>,
    pub sidebar_collapsed: Option<Vec<String>>,
}

pub fn apply_workbench_state_patch(
    state: &mut WorkbenchState,
    patch: WorkbenchStatePatch,
) -> Result<(), String> {
    if let Some(raw) = patch.rail_mode {
        let mode = normalize_rail_mode(&raw).ok_or_else(|| format!("Invalid rail_mode: {raw}"))?;
        state.rail_mode = mode.to_string();
    }
    if let Some(width) = patch.rail_width {
        state.rail_width = width.map(|w| w.clamp(220, 440));
    }
    if let Some(collapsed) = patch.rail_collapsed {
        state.rail_collapsed = collapsed;
    }
    if let Some(width) = patch.preview_width {
        state.preview_width = width.map(|w| w.clamp(320, 2400));
    }
    if let Some(ratio) = patch.preview_ratio {
        state.preview_ratio = ratio
            .filter(|r| r.is_finite())
            .map(|r| (r.clamp(0.2, 0.65) * 10_000.0).round() / 10_000.0);
    }
    if let Some(open) = patch.file_tree_open {
        state.file_tree_open = open;
    }
    if let Some(open) = patch.session_sidebar_open {
        state.session_sidebar_open = open;
    }
    if let Some(width) = patch.session_width {
        state.session_width = width.map(|w| w.clamp(220, 420));
    }
    if let Some(sections) = patch.sidebar_collapsed {
        state.sidebar_collapsed = normalize_sidebar_sections(&sections);
    }
    Ok(())
}

/// Persisted per-session panel, tab, and mode state (`session_ui_state` table).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionUiState {
    #[serde(default)]
    pub preview_open: bool,
    #[serde(default)]
    pub preview_wide: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_width: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_tab_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_tabs: Vec<serde_json::Value>,
    #[serde(default)]
    pub touched_at: i64,
}

/// Partial update body for `PATCH /api/sessions/{id}/ui-state`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SessionUiPatch {
    pub preview_open: Option<bool>,
    pub preview_wide: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub preview_width: Option<Option<u16>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub tree_root: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub mode: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub active_tab_id: Option<Option<String>>,
    pub open_tabs: Option<Vec<serde_json::Value>>,
}

fn sanitize_open_tabs(tabs: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    let mut out = Vec::with_capacity(tabs.len().min(MAX_OPEN_TABS));
    let mut seen_ids = BTreeSet::new();
    for tab in tabs {
        let Some(obj) = tab.as_object() else {
            continue;
        };
        let Some(id) = obj.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(kind) = obj.get("kind").and_then(|v| v.as_str()) else {
            continue;
        };
        if !matches!(kind, "file" | "diff" | "terminal") {
            continue;
        }
        if !seen_ids.insert(id.to_string()) {
            continue;
        }
        out.push(tab);
        if out.len() >= MAX_OPEN_TABS {
            break;
        }
    }
    out
}

pub fn apply_session_ui_patch(
    state: &mut SessionUiState,
    patch: SessionUiPatch,
    now_ms: i64,
) -> Result<(), String> {
    if let Some(open) = patch.preview_open {
        state.preview_open = open;
    }
    if let Some(wide) = patch.preview_wide {
        state.preview_wide = wide;
    }
    if let Some(width) = patch.preview_width {
        state.preview_width = width.map(|w| w.clamp(320, 2400));
    }
    if let Some(root) = patch.tree_root {
        state.tree_root = root.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    }
    if let Some(mode_opt) = patch.mode {
        state.mode = match mode_opt {
            None => None,
            Some(raw) => Some(
                normalize_session_mode(&raw)
                    .ok_or_else(|| format!("Invalid session mode: {raw}"))?
                    .to_string(),
            ),
        };
    }
    if let Some(tab_id) = patch.active_tab_id {
        state.active_tab_id = tab_id.filter(|s| !s.is_empty());
    }
    if let Some(tabs) = patch.open_tabs {
        state.open_tabs = sanitize_open_tabs(tabs);
    }
    state.touched_at = now_ms;
    Ok(())
}

/// Server-owned attention flags per session (`session_attention` table).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionAttention {
    pub unread_done: bool,
    pub cache_warning_dismissed_at: Option<i64>,
}

/// One idle session currently inside its prompt-cache warning window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpiringSessionInfo {
    pub session_id: String,
    pub remaining_ms: i64,
    pub remaining_mins: u32,
    pub notify: bool,
}

/// Resolves the active prompt-cache warning rule for a profile (`config.toml` / profile override wins over UI rules).
pub fn resolve_cache_warning_rule(
    profile: &ProfilePublic,
    ui_rules: &BTreeMap<String, CacheWarningConfig>,
) -> Option<CacheWarningConfig> {
    if profile.harness == HarnessKind::Shell {
        return None;
    }
    let candidate = profile
        .cache_warning
        .or_else(|| ui_rules.get(profile.harness.as_str()).copied())?;
    normalize_cache_warning_rule(candidate)
}

/// Selects unsettled idle root sessions sitting inside `[warn_after_mins, expire_after_mins)` since
/// `last_activity_at` and not dismissed for the current idle cycle, ordered soonest-to-expire first.
pub fn evaluate_expiring_sessions(
    sessions: &[SessionView],
    profiles: &[ProfilePublic],
    ui_rules: &BTreeMap<String, CacheWarningConfig>,
    now_ms: i64,
) -> Vec<ExpiringSessionInfo> {
    const MS_PER_MIN: i64 = 60_000;
    let by_name: BTreeMap<&str, &ProfilePublic> = profiles.iter().map(|p| (p.name.as_str(), p)).collect();
    let mut out = Vec::new();
    for view in sessions {
        if view.session.status != SessionStatus::Idle || view.session.parent_session_id.is_some() {
            continue;
        }
        if view.compacted_at.is_some() {
            continue;
        }
        let Some(profile) = by_name.get(view.session.profile_name.as_str()) else {
            continue;
        };
        let Some(rule) = resolve_cache_warning_rule(profile, ui_rules) else {
            continue;
        };
        if view.cache_warning_dismissed_at == Some(view.session.last_activity_at) {
            continue;
        }
        let idle_ms = now_ms - view.session.last_activity_at;
        let warn_ms = i64::from(rule.warn_after_mins) * MS_PER_MIN;
        let expire_ms = i64::from(rule.expire_after_mins) * MS_PER_MIN;
        if idle_ms < warn_ms || idle_ms >= expire_ms {
            continue;
        }
        let remaining_ms = (expire_ms - idle_ms).max(0);
        let remaining_mins = u32::try_from((remaining_ms + MS_PER_MIN - 1) / MS_PER_MIN)
            .unwrap_or(1)
            .max(1);
        out.push(ExpiringSessionInfo {
            session_id: view.session.id.clone(),
            remaining_ms,
            remaining_mins,
            notify: rule.notify,
        });
    }
    out.sort_by_key(|item| item.remaining_ms);
    out
}

impl Db {
    fn get_kv_json<T: serde::de::DeserializeOwned + Default>(&self, key: &str) -> CoreResult<T> {
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_state WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default())
    }

    fn set_kv_json<T: Serialize>(&self, key: &str, value: &T) -> CoreResult<()> {
        let conn = self.lock();
        let json = serde_json::to_string(value)?;
        conn.execute(
            "INSERT INTO kv_state (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET
               value_json = excluded.value_json,
               updated_at = excluded.updated_at",
            params![key, json, now_ms()],
        )?;
        Ok(())
    }

    pub fn get_stored_preferences(&self) -> CoreResult<StoredPreferences> {
        self.get_kv_json(KV_KEY_PREFERENCES)
    }

    pub fn save_stored_preferences(&self, prefs: &StoredPreferences) -> CoreResult<()> {
        self.set_kv_json(KV_KEY_PREFERENCES, prefs)
    }

    pub fn get_workbench_state(&self) -> CoreResult<WorkbenchState> {
        self.get_kv_json(KV_KEY_WORKBENCH_STATE)
    }

    pub fn save_workbench_state(&self, state: &WorkbenchState) -> CoreResult<()> {
        self.set_kv_json(KV_KEY_WORKBENCH_STATE, state)
    }

    pub fn get_session_ui_state(&self, session_id: &str) -> CoreResult<Option<SessionUiState>> {
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT state_json FROM session_ui_state WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|json| serde_json::from_str(&json).ok()))
    }

    pub fn list_session_ui_states(&self, limit: usize) -> CoreResult<BTreeMap<String, SessionUiState>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT session_id, state_json FROM session_ui_state
             ORDER BY touched_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut out = BTreeMap::new();
        for row in rows {
            let (id, raw) = row?;
            if let Ok(state) = serde_json::from_str::<SessionUiState>(&raw) {
                out.insert(id, state);
            }
        }
        Ok(out)
    }

    pub fn upsert_session_ui_state(&self, session_id: &str, state: &SessionUiState) -> CoreResult<()> {
        let conn = self.lock();
        let json = serde_json::to_string(state)?;
        conn.execute(
            "INSERT INTO session_ui_state (session_id, state_json, touched_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(session_id) DO UPDATE SET
               state_json = excluded.state_json,
               touched_at = excluded.touched_at",
            params![session_id, json, state.touched_at],
        )?;
        // Cap persisted per-session UI state rows to the most recently touched entries.
        conn.execute(
            "DELETE FROM session_ui_state
             WHERE session_id NOT IN (
                 SELECT session_id FROM session_ui_state
                 ORDER BY touched_at DESC
                 LIMIT ?1
             )",
            params![MAX_SESSION_UI_ENTRIES as i64],
        )?;
        Ok(())
    }

    pub fn list_session_attention(&self) -> CoreResult<HashMap<String, SessionAttention>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT session_id, unread_done, cache_warning_dismissed_at FROM session_attention",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                SessionAttention {
                    unread_done: row.get::<_, i64>(1)? != 0,
                    cache_warning_dismissed_at: row.get::<_, Option<i64>>(2)?,
                },
            ))
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let (id, att) = row?;
            if att.unread_done || att.cache_warning_dismissed_at.is_some() {
                out.insert(id, att);
            }
        }
        Ok(out)
    }

    pub fn set_session_unread_done(&self, session_id: &str, unread: bool) -> CoreResult<()> {
        let conn = self.lock();
        let ts = now_ms();
        conn.execute(
            "INSERT INTO session_attention (session_id, unread_done, cache_warning_dismissed_at, updated_at)
             VALUES (?1, ?2, NULL, ?3)
             ON CONFLICT(session_id) DO UPDATE SET
               unread_done = excluded.unread_done,
               updated_at = excluded.updated_at",
            params![session_id, i64::from(unread), ts],
        )?;
        Ok(())
    }

    pub fn set_session_cache_warning_dismissed(
        &self,
        session_id: &str,
        activity_at: Option<i64>,
    ) -> CoreResult<()> {
        let conn = self.lock();
        let ts = now_ms();
        conn.execute(
            "INSERT INTO session_attention (session_id, unread_done, cache_warning_dismissed_at, updated_at)
             VALUES (?1, 0, ?2, ?3)
             ON CONFLICT(session_id) DO UPDATE SET
               cache_warning_dismissed_at = excluded.cache_warning_dismissed_at,
               updated_at = excluded.updated_at",
            params![session_id, activity_at, ts],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ProfileSource, SessionKind, SessionRecord, TitleSource};

    fn sample_profile(name: &str, harness: HarnessKind, cache_warning: Option<CacheWarningConfig>) -> ProfilePublic {
        ProfilePublic {
            name: name.to_string(),
            harness,
            label: name.to_string(),
            binary: harness.as_str().to_string(),
            badge: None,
            source: ProfileSource::Db,
            available: true,
            is_batch_shim: false,
            hook_mode: crate::types::HookMode::EphemeralCli,
            supports_import: true,
            supports_delegation: false,
            allow_delegation: false,
            model: None,
            models: Vec::new(),
            effort: None,
            config_dir: None,
            cache_warning,
        }
    }

    fn sample_session(id: &str, profile: &str, status: SessionStatus, last_activity_at: i64) -> SessionView {
        SessionView {
            session: SessionRecord {
                id: id.to_string(),
                project_id: "p1".to_string(),
                profile_name: profile.to_string(),
                harness: HarnessKind::Claude,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "Session".to_string(),
                title_source: TitleSource::Auto,
                status,
                cwd: "/tmp".to_string(),
                git_branch: None,
                git_dirty_files: None,
                git_insertions: None,
                git_deletions: None,
                native_session_id: None,
                transcript_path: None,
                exit_code: None,
                error_message: None,
                created_at: 0,
                updated_at: last_activity_at,
                last_activity_at,
                settled_at: None,
            },
            pty_alive: true,
            delegation: None,
            active_subagents: 0,
            work: None,
            prs: Vec::new(),
            compacted_at: None,
            unread_done: false,
            cache_warning_dismissed_at: None,
        }
    }

    #[test]
    fn config_overrides_lock_matching_preferences_and_defaults_stay_editable() {
        let mut cfg = ElivConfig::default();
        let mut stored = StoredPreferences::default();

        // Fresh config locks nothing; defaults resolve cleanly.
        let view = resolve_preferences(&cfg, &stored);
        assert_eq!(view.theme, "dark");
        assert_eq!(view.register, "current");
        assert_eq!(view.wide_layout, "center");
        assert_eq!(view.terminal.renderer, "webgl");
        assert!(!view.config.theme);
        assert!(!view.config.renderer);

        // UI edits persist in stored preferences and clamp values.
        apply_preferences_patch(
            &cfg,
            &mut stored,
            PreferencesPatch {
                theme: Some("light".to_string()),
                font_size: Some(99),
                line_height: Some(1.15),
                renderer: Some("dom".to_string()),
                ..PreferencesPatch::default()
            },
        )
        .expect("patch succeeds");
        let view = resolve_preferences(&cfg, &stored);
        assert_eq!(view.theme, "light");
        assert_eq!(view.terminal.font_size, MAX_FONT_SIZE);
        assert_eq!(view.terminal.line_height, 1.15);
        assert_eq!(view.terminal.renderer, "dom");

        // Explicit config.toml field wins and refuses UI edits with Locked.
        cfg.ui.theme = Some("dark".to_string());
        cfg.ui.register = Some("default".to_string());
        let view = resolve_preferences(&cfg, &stored);
        assert_eq!(view.theme, "dark");
        assert_eq!(view.register, "current");
        assert!(view.config.theme);
        assert!(view.config.register);

        let err = apply_preferences_patch(
            &cfg,
            &mut stored,
            PreferencesPatch {
                theme: Some("light".to_string()),
                ..PreferencesPatch::default()
            },
        )
        .unwrap_err();
        assert!(matches!(err, PreferencePatchError::Locked(_)));
    }

    #[test]
    fn recent_models_dedup_case_insensitively_and_cap_at_eight() {
        let mut stored = StoredPreferences::default();
        for i in 1..=10 {
            assert!(record_recent_model(&mut stored, "claude", &format!("model-{i}")));
        }
        assert_eq!(stored.recent_models["claude"].len(), MAX_RECENT_MODELS_PER_PROFILE);
        assert_eq!(stored.recent_models["claude"][0], "model-10");

        // Re-selecting an earlier model moves it to front without duplicating.
        assert!(record_recent_model(&mut stored, "claude", "MODEL-5"));
        assert_eq!(stored.recent_models["claude"][0], "MODEL-5");
        assert_eq!(stored.recent_models["claude"].len(), MAX_RECENT_MODELS_PER_PROFILE);
        // Same front model is a no-op.
        assert!(!record_recent_model(&mut stored, "claude", "MODEL-5"));
    }

    #[test]
    fn evaluates_expiring_sessions_and_skips_dismissed_and_compacted() {
        let now = 60 * 60_000;
        let profiles = vec![sample_profile("claude", HarnessKind::Claude, None)];
        let mut ui_rules = BTreeMap::new();
        ui_rules.insert(
            "claude".to_string(),
            CacheWarningConfig {
                warn_after_mins: 45,
                expire_after_mins: 60,
                notify: true,
            },
        );

        let soon = sample_session("s-soon", "claude", SessionStatus::Idle, now - 55 * 60_000);
        let later = sample_session("s-later", "claude", SessionStatus::Idle, now - 48 * 60_000);
        let mut dismissed = sample_session("s-dismissed", "claude", SessionStatus::Idle, now - 50 * 60_000);
        dismissed.cache_warning_dismissed_at = Some(dismissed.session.last_activity_at);
        let mut compacted = sample_session("s-compacted", "claude", SessionStatus::Idle, now - 50 * 60_000);
        compacted.compacted_at = Some(now - 50 * 60_000);

        let expiring = evaluate_expiring_sessions(
            &[later, soon, dismissed, compacted],
            &profiles,
            &ui_rules,
            now,
        );
        assert_eq!(expiring.len(), 2);
        assert_eq!(expiring[0].session_id, "s-soon");
        assert_eq!(expiring[0].remaining_mins, 5);
        assert_eq!(expiring[1].session_id, "s-later");
        assert_eq!(expiring[1].remaining_mins, 12);
    }

    #[test]
    fn sqlite_round_trips_preferences_ui_state_and_attention_with_cascade() {
        use crate::db::NewSession;
        use crate::git::GitSnapshot;

        let db = Db::open_in_memory().expect("open db");
        db.upsert_project("p1", "Demo", "/tmp/demo", None)
            .expect("project");
        db.create_session(NewSession {
            id: "s1",
            project_id: "p1",
            profile_name: "claude",
            harness: HarnessKind::Claude,
            kind: SessionKind::Interactive,
            parent_session_id: None,
            title: "Test",
            title_source: TitleSource::User,
            status: SessionStatus::Idle,
            cwd: "/tmp/demo",
            native_session_id: None,
            transcript_path: None,
            git: GitSnapshot::default(),
            created_at: None,
            last_activity_at: Some(1234),
        })
        .expect("session");

        let mut prefs = StoredPreferences {
            theme: Some("light".to_string()),
            ..StoredPreferences::default()
        };
        record_recent_model(&mut prefs, "claude", "opus");
        record_last_draft_project(&mut prefs, "p1");
        db.save_stored_preferences(&prefs).expect("save prefs");
        assert_eq!(db.get_stored_preferences().expect("get prefs"), prefs);

        let mut wb = WorkbenchState::default();
        apply_workbench_state_patch(
            &mut wb,
            WorkbenchStatePatch {
                rail_mode: Some("grouped".to_string()),
                rail_width: Some(Some(300)),
                sidebar_collapsed: Some(vec!["details".to_string(), "prs".to_string()]),
                ..WorkbenchStatePatch::default()
            },
        )
        .expect("wb patch");
        db.save_workbench_state(&wb).expect("save wb");
        assert_eq!(db.get_workbench_state().expect("get wb"), wb);

        let mut sui = SessionUiState::default();
        apply_session_ui_patch(
            &mut sui,
            SessionUiPatch {
                preview_open: Some(true),
                mode: Some(Some("transcript".to_string())),
                open_tabs: Some(vec![serde_json::json!({
                    "kind": "file",
                    "id": "file:/tmp/demo/README.md",
                    "path": "/tmp/demo/README.md"
                })]),
                ..SessionUiPatch::default()
            },
            5000,
        )
        .expect("sui patch");
        db.upsert_session_ui_state("s1", &sui).expect("save sui");
        assert_eq!(
            db.list_session_ui_states(MAX_SESSION_UI_ENTRIES)
                .expect("list sui")
                .get("s1"),
            Some(&sui)
        );

        db.set_session_unread_done("s1", true).expect("unread");
        db.set_session_cache_warning_dismissed("s1", Some(1234))
            .expect("dismiss");
        let att = db.list_session_attention().expect("list att");
        assert_eq!(
            att.get("s1"),
            Some(&SessionAttention {
                unread_done: true,
                cache_warning_dismissed_at: Some(1234),
            })
        );

        // Restart reconciliation clears unread_done while preserving cache-warning dismissal.
        db.reconcile_on_startup().expect("reconcile");
        let att = db.list_session_attention().expect("list att after boot");
        assert_eq!(
            att.get("s1"),
            Some(&SessionAttention {
                unread_done: false,
                cache_warning_dismissed_at: Some(1234),
            })
        );

        // Deleting the session cascades both session_ui_state and session_attention.
        db.delete_session("s1").expect("delete");
        assert!(db.list_session_ui_states(10).expect("sui del").is_empty());
        assert!(db.list_session_attention().expect("att del").is_empty());
    }
}
