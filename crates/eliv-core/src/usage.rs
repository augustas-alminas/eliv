//! Local-only token usage, prompt-cache hit rate, and estimated API-equivalent cost storage
//! (`<data_dir>/usage.db`) and user configuration (`kv_state["usage_config"]`).

use crate::db::Db;
use crate::error::{CoreError, Result};
use crate::preferences::deserialize_double_option;
use crate::types::{HarnessKind, now_ms};
use crate::usage_pricing::{
    CostSource, ModelPrice, TokenCounts, estimate_cost, resolve_model_pricing,
};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

const KV_KEY_USAGE_CONFIG: &str = "usage_config";
const USAGE_DB_VERSION: i64 = 1;
const MS_PER_BUCKET_15M: i64 = 900_000;
const MS_PER_HOUR: i64 = 3_600_000;
const MS_PER_DAY: i64 = 86_400_000;
const MAX_RETENTION_DAYS: u32 = 3_650;
const MAX_CUSTOM_PRICE_ENTRIES: usize = 256;
const MAX_MODEL_KEY_CHARS: usize = 160;
const TOP_SESSIONS_LIMIT: usize = 25;

const SCHEMA_V1: &str = r#"
CREATE TABLE usage_files (
    file_id           INTEGER PRIMARY KEY AUTOINCREMENT,
    file_path         TEXT NOT NULL UNIQUE,
    harness           TEXT NOT NULL,
    config_dir        TEXT NOT NULL,
    native_session_id TEXT,
    eliv_session_id   TEXT,
    profile_name      TEXT NOT NULL,
    source            TEXT NOT NULL,
    title             TEXT,
    is_subagent       INTEGER NOT NULL DEFAULT 0,
    file_len          INTEGER NOT NULL DEFAULT 0,
    byte_offset       INTEGER NOT NULL DEFAULT 0,
    mtime_ms          INTEGER NOT NULL DEFAULT 0,
    line_count        INTEGER NOT NULL DEFAULT 0,
    scanned_at        INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_usage_files_native ON usage_files(harness, native_session_id);
CREATE INDEX idx_usage_files_eliv ON usage_files(eliv_session_id);
CREATE INDEX idx_usage_files_profile ON usage_files(profile_name, source);

CREATE TABLE usage_events (
    file_id           INTEGER NOT NULL REFERENCES usage_files(file_id) ON DELETE CASCADE,
    event_key         TEXT NOT NULL,
    global_key        TEXT,
    ts_ms             INTEGER NOT NULL,
    model             TEXT NOT NULL,
    provider_hint     TEXT NOT NULL DEFAULT '',
    uncached_input    INTEGER NOT NULL DEFAULT 0,
    cache_read        INTEGER NOT NULL DEFAULT 0,
    cache_write_5m    INTEGER NOT NULL DEFAULT 0,
    cache_write_1h    INTEGER NOT NULL DEFAULT 0,
    output            INTEGER NOT NULL DEFAULT 0,
    recorded_cost_usd REAL,
    PRIMARY KEY (file_id, event_key)
);
CREATE UNIQUE INDEX idx_usage_events_global_key
    ON usage_events(global_key) WHERE global_key IS NOT NULL;
CREATE INDEX idx_usage_events_ts ON usage_events(ts_ms);

CREATE TABLE usage_rollups (
    file_id           INTEGER NOT NULL REFERENCES usage_files(file_id) ON DELETE CASCADE,
    bucket_15m        INTEGER NOT NULL,
    model             TEXT NOT NULL,
    provider_hint     TEXT NOT NULL DEFAULT '',
    has_rec           INTEGER NOT NULL DEFAULT 0,
    uncached_input    INTEGER NOT NULL DEFAULT 0,
    cache_read        INTEGER NOT NULL DEFAULT 0,
    cache_write_5m    INTEGER NOT NULL DEFAULT 0,
    cache_write_1h    INTEGER NOT NULL DEFAULT 0,
    output            INTEGER NOT NULL DEFAULT 0,
    recorded_cost_usd REAL NOT NULL DEFAULT 0.0,
    turns             INTEGER NOT NULL DEFAULT 0,
    min_ts_ms         INTEGER NOT NULL,
    max_ts_ms         INTEGER NOT NULL,
    PRIMARY KEY (file_id, bucket_15m, model, provider_hint, has_rec)
);
CREATE INDEX idx_usage_rollups_bucket ON usage_rollups(bucket_15m);
"#;

/// Whether a scanned transcript came from a session tracked in ELIV or an external CLI run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsageSource {
    Eliv,
    External,
}

impl UsageSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Eliv => "eliv",
            Self::External => "external",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "eliv" => Some(Self::Eliv),
            "external" => Some(Self::External),
            _ => None,
        }
    }
}

/// Time window filter for the Usage dashboard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsageRange {
    #[serde(rename = "24h")]
    H24,
    #[serde(rename = "7d")]
    D7,
    #[default]
    #[serde(rename = "30d")]
    D30,
    #[serde(rename = "90d")]
    D90,
    All,
}

impl UsageRange {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "24h" => Some(Self::H24),
            "7d" => Some(Self::D7),
            "30d" => Some(Self::D30),
            "90d" => Some(Self::D90),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::H24 => "24h",
            Self::D7 => "7d",
            Self::D30 => "30d",
            Self::D90 => "90d",
            Self::All => "all",
        }
    }
}

/// Session-origin filter for the Usage dashboard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsageSourceFilter {
    #[default]
    All,
    Eliv,
    External,
}

impl UsageSourceFilter {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" => Some(Self::All),
            "eliv" => Some(Self::Eliv),
            "external" => Some(Self::External),
            _ => None,
        }
    }
}

/// One normalized model-turn usage event parsed from a local harness JSONL transcript.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageEvent {
    pub event_key: String,
    pub ts_ms: i64,
    pub model: String,
    pub provider_hint: Option<String>,
    pub tokens: TokenCounts,
    pub recorded_cost_usd: Option<f64>,
    pub is_subagent: bool,
}

/// Ownership metadata for one scanned transcript file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageFileMeta {
    pub file_path: String,
    pub harness: HarnessKind,
    pub config_dir: String,
    pub native_session_id: Option<String>,
    pub eliv_session_id: Option<String>,
    pub profile_name: String,
    pub source: UsageSource,
    pub title: Option<String>,
    pub is_subagent: bool,
}

/// Incremental scan cursor persisted in `usage_files`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageFileCursor {
    pub file_path: String,
    pub file_len: u64,
    pub byte_offset: u64,
    pub mtime_ms: i64,
    pub line_count: u64,
    pub profile_name: String,
    pub eliv_session_id: Option<String>,
    pub source: UsageSource,
}

/// User-managed Usage settings stored in `eliv.db` `kv_state["usage_config"]`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageConfig {
    /// Optional retention window in days (`None` = unlimited).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention_days: Option<u32>,
    /// Per-profile opt-in for scanning external local transcripts outside ELIV-tracked sessions.
    #[serde(default)]
    pub external_log_access: BTreeMap<String, bool>,
    /// User-defined USD per 1M token overrides (`Set price`).
    #[serde(default)]
    pub custom_prices: BTreeMap<String, ModelPrice>,
    /// User-defined model aliases (`Map to`).
    #[serde(default)]
    pub model_aliases: BTreeMap<String, String>,
}

impl UsageConfig {
    pub fn allows_external_for(&self, profile_name: &str) -> bool {
        self.external_log_access.get(profile_name).copied().unwrap_or(false)
    }
}

/// Partial update body for `PATCH /api/usage/config`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UsageConfigPatch {
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub retention_days: Option<Option<u32>>,
    pub external_log_access: Option<BTreeMap<String, bool>>,
    pub custom_prices: Option<BTreeMap<String, Option<ModelPrice>>>,
    pub model_aliases: Option<BTreeMap<String, Option<String>>>,
}

/// Validates and applies a `UsageConfigPatch` onto `config`.
pub fn apply_usage_config_patch(config: &mut UsageConfig, patch: UsageConfigPatch) -> Result<()> {
    if let Some(retention_opt) = patch.retention_days {
        config.retention_days = match retention_opt {
            None => None,
            Some(days) => {
                if days == 0 || days > MAX_RETENTION_DAYS {
                    return Err(CoreError::InvalidInput(format!(
                        "retention_days must be between 1 and {MAX_RETENTION_DAYS} (or null for unlimited)"
                    )));
                }
                Some(days)
            }
        };
    }
    if let Some(access) = patch.external_log_access {
        for (profile, allowed) in access {
            let key = profile.trim();
            if key.is_empty() || key.chars().count() > 80 {
                return Err(CoreError::InvalidInput("Invalid profile name in external_log_access".into()));
            }
            config.external_log_access.insert(key.to_string(), allowed);
        }
    }
    if let Some(prices) = patch.custom_prices {
        for (raw_model, maybe_price) in prices {
            let key = raw_model.trim();
            if key.is_empty() || key.chars().count() > MAX_MODEL_KEY_CHARS {
                return Err(CoreError::InvalidInput("Invalid model key in custom_prices".into()));
            }
            match maybe_price {
                None => {
                    config.custom_prices.remove(key);
                }
                Some(price) => {
                    if !price.is_valid() {
                        return Err(CoreError::InvalidInput(format!(
                            "Invalid price values for model '{key}'"
                        )));
                    }
                    if !config.custom_prices.contains_key(key)
                        && config.custom_prices.len() >= MAX_CUSTOM_PRICE_ENTRIES
                    {
                        return Err(CoreError::InvalidInput("Too many custom model prices".into()));
                    }
                    config.custom_prices.insert(key.to_string(), price);
                }
            }
        }
    }
    if let Some(aliases) = patch.model_aliases {
        for (raw_model, maybe_target) in aliases {
            let key = raw_model.trim();
            if key.is_empty() || key.chars().count() > MAX_MODEL_KEY_CHARS {
                return Err(CoreError::InvalidInput("Invalid model key in model_aliases".into()));
            }
            match maybe_target.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
                None => {
                    config.model_aliases.remove(key);
                }
                Some(target) => {
                    if target.chars().count() > MAX_MODEL_KEY_CHARS {
                        return Err(CoreError::InvalidInput("Alias target model name too long".into()));
                    }
                    if target.eq_ignore_ascii_case(key) {
                        config.model_aliases.remove(key);
                        continue;
                    }
                    if !config.model_aliases.contains_key(key)
                        && config.model_aliases.len() >= MAX_CUSTOM_PRICE_ENTRIES
                    {
                        return Err(CoreError::InvalidInput("Too many model aliases".into()));
                    }
                    config.model_aliases.insert(key.to_string(), target);
                }
            }
        }
    }
    Ok(())
}

impl Db {
    pub fn get_usage_config(&self) -> Result<UsageConfig> {
        let conn = self.lock();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM kv_state WHERE key = ?1",
                params![KV_KEY_USAGE_CONFIG],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default())
    }

    pub fn save_usage_config(&self, config: &UsageConfig) -> Result<()> {
        let conn = self.lock();
        let json = serde_json::to_string(config)?;
        conn.execute(
            "INSERT INTO kv_state (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET
               value_json = excluded.value_json,
               updated_at = excluded.updated_at",
            params![KV_KEY_USAGE_CONFIG, json, now_ms()],
        )?;
        Ok(())
    }
}

/// Display metadata passed into summary queries so profile rows show labels and badges.
#[derive(Debug, Clone)]
pub struct ProfileDisplayMeta {
    pub name: String,
    pub label: String,
    pub harness: HarnessKind,
    pub badge: Option<String>,
}

/// Query parameters for `GET /api/usage/summary`.
#[derive(Debug, Clone)]
pub struct UsageQuery {
    pub range: UsageRange,
    pub source: UsageSourceFilter,
    pub profile: Option<String>,
    /// Client local timezone offset from UTC in minutes (e.g. `+60` for UTC+1, `-300` for UTC-5).
    pub tz_offset_mins: i32,
}

/// Aggregated token, cache, and estimated API cost totals.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageTotals {
    pub uncached_input_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_5m_tokens: u64,
    pub cache_write_1h_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub cache_hit_rate: f64,
    pub cost_usd: f64,
    pub cache_savings_usd: f64,
    pub unpriced_tokens: u64,
    pub unpriced_turns: u64,
    pub turns: u64,
    pub sessions: u64,
    pub active_days: u64,
}

impl UsageTotals {
    fn from_acc(acc: &TotalsAcc, sessions: u64, active_days: u64) -> Self {
        Self {
            uncached_input_tokens: acc.tokens.uncached_input,
            cache_read_tokens: acc.tokens.cache_read,
            cache_write_5m_tokens: acc.tokens.cache_write_5m,
            cache_write_1h_tokens: acc.tokens.cache_write_1h,
            cache_write_tokens: acc.tokens.cache_write_total(),
            output_tokens: acc.tokens.output,
            total_tokens: acc.tokens.total(),
            cache_hit_rate: acc.tokens.cache_hit_rate(),
            cost_usd: round_usd(acc.cost_usd),
            cache_savings_usd: round_usd(acc.cache_savings_usd),
            unpriced_tokens: acc.unpriced_tokens,
            unpriced_turns: acc.unpriced_turns,
            turns: acc.turns,
            sessions,
            active_days,
        }
    }
}

/// One bucket (hour, day, or week) in the Usage time-series chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageBucketPoint {
    pub key: String,
    pub label: String,
    pub is_current: bool,
    pub uncached_input_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub cache_hit_rate: f64,
    pub cost_usd: f64,
    pub cache_savings_usd: f64,
    pub unpriced_tokens: u64,
    pub turns: u64,
}

/// Per-profile rollup row for the Usage dashboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileUsageSummary {
    pub profile_name: String,
    pub label: String,
    pub harness: HarnessKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    pub totals: UsageTotals,
    pub models_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_activity_at: Option<i64>,
}

/// Per-model rollup row for the Usage dashboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelUsageSummary {
    pub model: String,
    pub effective_model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    pub cost_source: CostSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_hint: Option<String>,
    pub harnesses: Vec<HarnessKind>,
    pub profiles: Vec<String>,
    pub totals: UsageTotals,
    pub has_custom_price: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias_target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_price: Option<ModelPrice>,
}

/// Top-session rollup row for the Usage dashboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionUsageRow {
    pub session_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eliv_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_session_id: Option<String>,
    pub title: String,
    pub profile_name: String,
    pub harness: HarnessKind,
    pub source: UsageSource,
    pub primary_model: String,
    pub last_activity_at: i64,
    pub totals: UsageTotals,
}

/// Background usage indexer status surfaced in `UsageSummaryResponse`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageIndexerStatus {
    pub indexing: bool,
    pub pending_files: usize,
    pub indexed_files: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_scanned_at: Option<i64>,
}

/// Full response returned by `GET /api/usage/summary`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageSummaryResponse {
    pub range: UsageRange,
    pub source: UsageSourceFilter,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    pub granularity: String,
    pub totals: UsageTotals,
    pub series: Vec<UsageBucketPoint>,
    pub profiles: Vec<ProfileUsageSummary>,
    pub models: Vec<ModelUsageSummary>,
    pub top_sessions: Vec<SessionUsageRow>,
    pub unpriced_models: Vec<String>,
    pub indexer: UsageIndexerStatus,
}

/// Compact per-session usage response returned by `GET /api/sessions/{id}/usage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionUsageSummary {
    pub session_id: String,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_model: Option<String>,
    pub totals: UsageTotals,
    pub models: Vec<ModelUsageSummary>,
}

#[derive(Default)]
struct TotalsAcc {
    tokens: TokenCounts,
    cost_usd: f64,
    cache_savings_usd: f64,
    unpriced_tokens: u64,
    unpriced_turns: u64,
    turns: u64,
}

impl TotalsAcc {
    fn add_priced(
        &mut self,
        tokens: &TokenCounts,
        cost_usd: Option<f64>,
        cache_savings_usd: f64,
        turns: u64,
    ) {
        self.tokens.add_assign(tokens);
        self.turns = self.turns.saturating_add(turns);
        match cost_usd {
            Some(c) => {
                self.cost_usd += c;
                self.cache_savings_usd += cache_savings_usd;
            }
            None => {
                self.unpriced_tokens = self.unpriced_tokens.saturating_add(tokens.total());
                self.unpriced_turns = self.unpriced_turns.saturating_add(turns);
            }
        }
    }
}

fn round_usd(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 1_000_000.0).round() / 1_000_000.0
}

/// Queued incremental write for one transcript file chunk (used to commit multiple files per transaction).
#[derive(Debug, Clone)]
pub struct UsageFileWrite {
    pub meta: UsageFileMeta,
    pub events: Vec<UsageEvent>,
    pub file_len: u64,
    pub byte_offset: u64,
    pub mtime_ms: i64,
    pub line_count: u64,
    pub reset_file: bool,
}

/// Returns a cross-file unique key for provider-issued event IDs (`msg:`, `req:`, `pi:`),
/// so resumed/forked sessions that copy older messages into new files never double-count tokens.
fn provider_global_key(harness: HarnessKind, event_key: &str) -> Option<String> {
    if event_key.starts_with("msg:")
        || event_key.starts_with("req:")
        || event_key.starts_with("pi:")
    {
        Some(format!("{}:{event_key}", harness.as_str()))
    } else {
        None
    }
}

fn rebuild_file_rollup_in_tx(tx: &rusqlite::Transaction<'_>, file_id: i64) -> Result<()> {
    tx.prepare_cached("DELETE FROM usage_rollups WHERE file_id = ?1")?
        .execute(params![file_id])?;
    tx.prepare_cached(
        "INSERT INTO usage_rollups (
            file_id, bucket_15m, model, provider_hint, has_rec,
            uncached_input, cache_read, cache_write_5m, cache_write_1h, output,
            recorded_cost_usd, turns, min_ts_ms, max_ts_ms
         )
         SELECT file_id,
                (MAX(ts_ms, 0) / 900000) AS bucket_15m,
                model,
                provider_hint,
                CASE WHEN recorded_cost_usd IS NOT NULL AND recorded_cost_usd >= 0.0 THEN 1 ELSE 0 END AS has_rec,
                SUM(uncached_input), SUM(cache_read), SUM(cache_write_5m), SUM(cache_write_1h), SUM(output),
                SUM(COALESCE(recorded_cost_usd, 0.0)), COUNT(*), MIN(ts_ms), MAX(ts_ms)
         FROM usage_events
         WHERE file_id = ?1
         GROUP BY bucket_15m, model, provider_hint, has_rec",
    )?
    .execute(params![file_id])?;
    Ok(())
}

/// Returns `true` when an incoming file should take ownership of a shared provider event
/// from an existing owner: ELIV-tracked sessions always beat external logs, and ties break
/// in favor of the earlier-modified file so originals beat forks regardless of scan order.
fn incoming_wins_global_key(
    incoming_source: UsageSource,
    incoming_mtime: i64,
    owner_source: UsageSource,
    owner_mtime: i64,
) -> bool {
    let inc_eliv = incoming_source == UsageSource::Eliv;
    let own_eliv = owner_source == UsageSource::Eliv;
    (inc_eliv && !own_eliv) || (inc_eliv == own_eliv && incoming_mtime < owner_mtime)
}

fn write_file_batch_in_tx(
    tx: &rusqlite::Transaction<'_>,
    write: &UsageFileWrite,
    scanned_at: i64,
) -> Result<()> {
    let meta = &write.meta;
    let file_id: i64 = tx
        .prepare_cached(
            "INSERT INTO usage_files (
                file_path, harness, config_dir, native_session_id, eliv_session_id,
                profile_name, source, title, is_subagent, file_len, byte_offset, mtime_ms,
                line_count, scanned_at
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
            ON CONFLICT(file_path) DO UPDATE SET
                native_session_id = COALESCE(excluded.native_session_id, usage_files.native_session_id),
                eliv_session_id   = excluded.eliv_session_id,
                profile_name      = excluded.profile_name,
                source            = excluded.source,
                title             = COALESCE(excluded.title, usage_files.title),
                is_subagent       = excluded.is_subagent,
                file_len          = excluded.file_len,
                byte_offset       = excluded.byte_offset,
                mtime_ms          = excluded.mtime_ms,
                line_count        = excluded.line_count,
                scanned_at        = excluded.scanned_at
            RETURNING file_id",
        )?
        .query_row(
            params![
                meta.file_path,
                meta.harness.as_str(),
                meta.config_dir,
                meta.native_session_id,
                meta.eliv_session_id,
                meta.profile_name,
                meta.source.as_str(),
                meta.title,
                i64::from(meta.is_subagent),
                write.file_len as i64,
                write.byte_offset as i64,
                write.mtime_ms,
                write.line_count as i64,
                scanned_at,
            ],
            |r| r.get(0),
        )?;

    if write.reset_file {
        tx.prepare_cached("DELETE FROM usage_events WHERE file_id = ?1")?
            .execute(params![file_id])?;
    }

    let mut wrote_any = write.reset_file;
    let mut displaced_owners: BTreeSet<i64> = BTreeSet::new();
    if !write.events.is_empty() {
        let mut owner_stmt = tx.prepare_cached(
            "SELECT e.file_id, f.source, f.mtime_ms
             FROM usage_events e
             JOIN usage_files f ON f.file_id = e.file_id
             WHERE e.global_key = ?1",
        )?;
        let mut delete_global_stmt =
            tx.prepare_cached("DELETE FROM usage_events WHERE global_key = ?1")?;
        let mut upsert_stmt = tx.prepare_cached(
            "INSERT INTO usage_events (
                file_id, event_key, global_key, ts_ms, model, provider_hint,
                uncached_input, cache_read, cache_write_5m, cache_write_1h, output,
                recorded_cost_usd
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
            ON CONFLICT(file_id, event_key) DO UPDATE SET
                ts_ms             = MAX(usage_events.ts_ms, excluded.ts_ms),
                model             = excluded.model,
                provider_hint     = excluded.provider_hint,
                uncached_input    = MAX(usage_events.uncached_input, excluded.uncached_input),
                cache_read        = MAX(usage_events.cache_read, excluded.cache_read),
                cache_write_5m    = MAX(usage_events.cache_write_5m, excluded.cache_write_5m),
                cache_write_1h    = MAX(usage_events.cache_write_1h, excluded.cache_write_1h),
                output            = MAX(usage_events.output, excluded.output),
                recorded_cost_usd = COALESCE(excluded.recorded_cost_usd, usage_events.recorded_cost_usd)",
        )?;
        for ev in &write.events {
            let global_key = provider_global_key(meta.harness, &ev.event_key);
            if let Some(ref gk) = global_key
                && let Some((owner_id, owner_src_raw, owner_mtime)) = owner_stmt
                    .query_row(params![gk], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
                    })
                    .optional()?
                && owner_id != file_id
            {
                let owner_source =
                    UsageSource::parse(&owner_src_raw).unwrap_or(UsageSource::External);
                if !incoming_wins_global_key(meta.source, write.mtime_ms, owner_source, owner_mtime)
                {
                    continue;
                }
                delete_global_stmt.execute(params![gk])?;
                displaced_owners.insert(owner_id);
            }
            upsert_stmt.execute(params![
                file_id,
                ev.event_key,
                global_key,
                ev.ts_ms,
                ev.model,
                ev.provider_hint.as_deref().unwrap_or(""),
                ev.tokens.uncached_input as i64,
                ev.tokens.cache_read as i64,
                ev.tokens.cache_write_5m as i64,
                ev.tokens.cache_write_1h as i64,
                ev.tokens.output as i64,
                ev.recorded_cost_usd,
            ])?;
            wrote_any = true;
        }
    }

    if wrote_any {
        rebuild_file_rollup_in_tx(tx, file_id)?;
    }
    for owner_id in displaced_owners {
        rebuild_file_rollup_in_tx(tx, owner_id)?;
    }
    Ok(())
}

pub struct UsageStore {
    conn: Connection,
}

/// Activates WAL mode, retrying brief `SQLITE_BUSY` errors when two connections open a brand-new
/// database simultaneously (SQLite does not invoke `busy_timeout` during the initial journal-mode switch).
fn enable_wal_with_retry(conn: &Connection) -> Result<()> {
    for attempt in 0..30 {
        match conn.pragma_update(None, "journal_mode", "WAL") {
            Ok(()) => return Ok(()),
            Err(rusqlite::Error::SqliteFailure(err, _))
                if attempt < 29
                    && matches!(
                        err.code,
                        rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
                    ) =>
            {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

impl UsageStore {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "busy_timeout", 5000)?;
        enable_wal_with_retry(&conn)?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "cache_size", -32_000)?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        let _ = conn.pragma_update(None, "mmap_size", 134_217_728_i64);

        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version == USAGE_DB_VERSION {
            return Ok(Self { conn });
        }

        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let locked_version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match locked_version {
            0 => {
                tx.execute_batch(SCHEMA_V1)?;
                tx.pragma_update(None, "user_version", USAGE_DB_VERSION)?;
            }
            USAGE_DB_VERSION => {}
            other => {
                return Err(CoreError::Config(format!(
                    "usage.db schema version {other} is newer than supported version {USAGE_DB_VERSION}"
                )));
            }
        }
        tx.commit()?;
        Ok(Self { conn })
    }

    pub fn file_cursors(&self) -> Result<HashMap<String, UsageFileCursor>> {
        let mut stmt = self.conn.prepare(
            "SELECT file_path, file_len, byte_offset, mtime_ms, line_count,
                    profile_name, eliv_session_id, source
             FROM usage_files",
        )?;
        let mut out = HashMap::new();
        for row in stmt.query_map([], |r| {
            let source_raw: String = r.get(7)?;
            Ok(UsageFileCursor {
                file_path: r.get(0)?,
                file_len: r.get::<_, i64>(1)?.max(0) as u64,
                byte_offset: r.get::<_, i64>(2)?.max(0) as u64,
                mtime_ms: r.get(3)?,
                line_count: r.get::<_, i64>(4)?.max(0) as u64,
                profile_name: r.get(5)?,
                eliv_session_id: r.get(6)?,
                source: UsageSource::parse(&source_raw).unwrap_or(UsageSource::External),
            })
        })? {
            let cursor = row?;
            out.insert(cursor.file_path.clone(), cursor);
        }
        Ok(out)
    }

    pub fn file_cursor(&self, file_path: &str) -> Result<Option<UsageFileCursor>> {
        self.conn
            .query_row(
                "SELECT file_path, file_len, byte_offset, mtime_ms, line_count,
                        profile_name, eliv_session_id, source
                 FROM usage_files WHERE file_path = ?1",
                params![file_path],
                |r| {
                    let source_raw: String = r.get(7)?;
                    Ok(UsageFileCursor {
                        file_path: r.get(0)?,
                        file_len: r.get::<_, i64>(1)?.max(0) as u64,
                        byte_offset: r.get::<_, i64>(2)?.max(0) as u64,
                        mtime_ms: r.get(3)?,
                        line_count: r.get::<_, i64>(4)?.max(0) as u64,
                        profile_name: r.get(5)?,
                        eliv_session_id: r.get(6)?,
                        source: UsageSource::parse(&source_raw).unwrap_or(UsageSource::External),
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn indexed_file_count(&self) -> Result<usize> {
        let count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM usage_files", [], |r| r.get(0))?;
        Ok(count.max(0) as usize)
    }

    /// Commits one incremental batch of usage events for `write.meta.file_path`.
    /// When `write.reset_file` is true, existing events for that file are cleared first.
    pub fn upsert_file_batch(&mut self, write: &UsageFileWrite) -> Result<()> {
        let tx = self.conn.transaction()?;
        write_file_batch_in_tx(&tx, write, now_ms())?;
        tx.commit()?;
        Ok(())
    }

    /// Commits multiple file batches inside a single SQLite transaction so large initial
    /// backfills avoid per-file WAL commit overhead.
    pub fn upsert_file_batches(&mut self, batches: &[UsageFileWrite]) -> Result<()> {
        if batches.is_empty() {
            return Ok(());
        }
        let scanned_at = now_ms();
        let tx = self.conn.transaction()?;
        for batch in batches {
            write_file_batch_in_tx(&tx, batch, scanned_at)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Updates attribution for a file whose ELIV session or profile ownership changed without re-reading it.
    pub fn update_file_attribution(
        &mut self,
        file_path: &str,
        profile_name: &str,
        eliv_session_id: Option<&str>,
        source: UsageSource,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE usage_files
             SET profile_name = ?2, eliv_session_id = ?3, source = ?4
             WHERE file_path = ?1",
            params![file_path, profile_name, eliv_session_id, source.as_str()],
        )?;
        Ok(())
    }

    /// Deletes usage events older than `retention_days` and refreshes affected file rollups
    /// (file cursors stay so old files are not re-imported).
    pub fn prune_retention(&mut self, retention_days: u32, now_ms: i64) -> Result<usize> {
        let cutoff = now_ms.saturating_sub(i64::from(retention_days) * MS_PER_DAY);
        let tx = self.conn.transaction()?;
        let affected_files: Vec<i64> = {
            let mut stmt =
                tx.prepare("SELECT DISTINCT file_id FROM usage_rollups WHERE min_ts_ms < ?1")?;
            let rows = stmt.query_map(params![cutoff], |r| r.get::<_, i64>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let deleted = tx.execute("DELETE FROM usage_events WHERE ts_ms < ?1", params![cutoff])?;
        for file_id in affected_files {
            rebuild_file_rollup_in_tx(&tx, file_id)?;
        }
        tx.commit()?;
        Ok(deleted)
    }

    /// Queries rolled-up dashboard stats across time buckets, profiles, models, and top sessions.
    pub fn query_summary(
        &self,
        query: &UsageQuery,
        config: &UsageConfig,
        profiles: &[ProfileDisplayMeta],
        session_titles: &HashMap<String, String>,
        indexer: UsageIndexerStatus,
        now_ms: i64,
    ) -> Result<UsageSummaryResponse> {
        let offset_ms = i64::from(query.tz_offset_mins.clamp(-720, 840)) * 60_000;
        let enabled_external: BTreeSet<&str> = config
            .external_log_access
            .iter()
            .filter_map(|(k, &v)| v.then_some(k.as_str()))
            .collect();

        let bounds = self.compute_summary_bounds(
            query,
            offset_ms,
            now_ms,
            &enabled_external,
        )?;
        let (where_sql, bind_values) = build_filter_where(
            bounds.min_ts_ms,
            query.source,
            query.profile.as_deref(),
            &enabled_external,
        );

        let agg = self.query_bucket_rollups(&bounds, &where_sql, &bind_values, config)?;
        let (top_sessions, overall_sessions, profile_session_counts, model_session_counts) =
            self.query_sessions_rollup(&where_sql, &bind_values, config, session_titles)?;

        let profile_meta_by_name: HashMap<&str, &ProfileDisplayMeta> =
            profiles.iter().map(|p| (p.name.as_str(), p)).collect();
        let series = build_series(&bounds, &agg.bucket_accs);
        let profile_rows = build_profile_rows(
            agg.profile_accs,
            &profile_meta_by_name,
            &profile_session_counts,
        );
        let (model_rows, unpriced_models) =
            build_model_rows(agg.model_accs, config, &model_session_counts);

        Ok(UsageSummaryResponse {
            range: query.range,
            source: query.source,
            profile: query.profile.clone(),
            granularity: bounds.granularity.to_string(),
            totals: UsageTotals::from_acc(
                &agg.overall_acc,
                overall_sessions,
                agg.active_days_all.len() as u64,
            ),
            series,
            profiles: profile_rows,
            models: model_rows,
            top_sessions,
            unpriced_models,
            indexer,
        })
    }

    fn compute_summary_bounds(
        &self,
        query: &UsageQuery,
        offset_ms: i64,
        now_ms: i64,
        enabled_external: &BTreeSet<&str>,
    ) -> Result<SummaryBounds> {
        let now_shifted = now_ms.saturating_add(offset_ms);
        let today_day = now_shifted.div_euclid(MS_PER_DAY);
        let now_hour = now_shifted.div_euclid(MS_PER_HOUR);

        let (min_ts_ms, bucket_ms, start_bucket, end_bucket, granularity) = match query.range {
            UsageRange::H24 => {
                let start_hour = now_hour - 23;
                (
                    Some(start_hour * MS_PER_HOUR - offset_ms),
                    MS_PER_HOUR,
                    start_hour,
                    now_hour,
                    "hour",
                )
            }
            UsageRange::D7 => {
                let start_day = today_day - 6;
                (
                    Some(start_day * MS_PER_DAY - offset_ms),
                    MS_PER_DAY,
                    start_day,
                    today_day,
                    "day",
                )
            }
            UsageRange::D30 => {
                let start_day = today_day - 29;
                (
                    Some(start_day * MS_PER_DAY - offset_ms),
                    MS_PER_DAY,
                    start_day,
                    today_day,
                    "day",
                )
            }
            UsageRange::D90 => {
                let start_day = today_day - 89;
                (
                    Some(start_day * MS_PER_DAY - offset_ms),
                    MS_PER_DAY,
                    start_day,
                    today_day,
                    "day",
                )
            }
            UsageRange::All => {
                let (where_sql, bind_values) = build_filter_where(
                    None,
                    query.source,
                    query.profile.as_deref(),
                    enabled_external,
                );
                let min_ev_ts: Option<i64> = self
                    .conn
                    .query_row(
                        &format!(
                            "SELECT MIN(r.min_ts_ms)
                             FROM usage_rollups r
                             JOIN usage_files f ON f.file_id = r.file_id
                             WHERE {where_sql}"
                        ),
                        params_from_iter(bind_values.iter()),
                        |r| r.get(0),
                    )
                    .optional()?
                    .flatten();
                let first_day = min_ev_ts
                    .map(|ts| ts.saturating_add(offset_ms).div_euclid(MS_PER_DAY))
                    .unwrap_or(today_day)
                    .min(today_day);
                if today_day - first_day + 1 > 120 {
                    (
                        None,
                        7 * MS_PER_DAY,
                        week_bucket(first_day),
                        week_bucket(today_day),
                        "week",
                    )
                } else {
                    (None, MS_PER_DAY, first_day, today_day, "day")
                }
            }
        };

        Ok(SummaryBounds {
            offset_ms,
            min_ts_ms,
            bucket_ms,
            start_bucket,
            end_bucket,
            granularity,
        })
    }

    fn query_bucket_rollups(
        &self,
        bounds: &SummaryBounds,
        where_sql: &str,
        bind_values: &[rusqlite::types::Value],
        config: &UsageConfig,
    ) -> Result<RollupAggregates> {
        let offset_ms = bounds.offset_ms;
        let bucket_ts_expr = format!("(r.bucket_15m * {MS_PER_BUCKET_15M} + {offset_ms})");
        let bucket_expr = if bounds.granularity == "week" {
            // Monday-aligned week bucket from local day index (1970-01-01 was Thursday, +3 aligns Monday to 0).
            format!("((({bucket_ts_expr} / {MS_PER_DAY}) + 3) / 7)")
        } else {
            format!("({bucket_ts_expr} / {})", bounds.bucket_ms)
        };
        let sql = format!(
            "SELECT {bucket_expr} AS bucket,
                    ({bucket_ts_expr} / {MS_PER_DAY}) AS local_day,
                    f.profile_name, f.harness, r.model, r.provider_hint, r.has_rec,
                    SUM(r.uncached_input), SUM(r.cache_read), SUM(r.cache_write_5m), SUM(r.cache_write_1h),
                    SUM(r.output), SUM(r.recorded_cost_usd), SUM(r.turns), MAX(r.max_ts_ms)
             FROM usage_rollups r
             JOIN usage_files f ON f.file_id = r.file_id
             WHERE {where_sql}
             GROUP BY bucket, local_day, f.profile_name, f.harness, r.model, r.provider_hint, r.has_rec"
        );

        let mut agg = RollupAggregates::default();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind_values.iter()), |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)? != 0,
                TokenCounts {
                    uncached_input: r.get::<_, i64>(7)?.max(0) as u64,
                    cache_read: r.get::<_, i64>(8)?.max(0) as u64,
                    cache_write_5m: r.get::<_, i64>(9)?.max(0) as u64,
                    cache_write_1h: r.get::<_, i64>(10)?.max(0) as u64,
                    output: r.get::<_, i64>(11)?.max(0) as u64,
                },
                r.get::<_, f64>(12)?,
                r.get::<_, i64>(13)?.max(0) as u64,
                r.get::<_, i64>(14)?,
            ))
        })?;

        for row in rows {
            let (
                bucket,
                local_day,
                profile_name,
                harness_str,
                raw_model,
                provider_hint,
                has_rec,
                tokens,
                rec_cost,
                turns,
                max_ts,
            ) = row?;
            let harness = HarnessKind::parse(&harness_str).unwrap_or(HarnessKind::Claude);
            let pricing =
                resolve_model_pricing(&raw_model, &config.custom_prices, &config.model_aliases);
            let est = estimate_cost(&tokens, has_rec.then_some(rec_cost), &pricing);

            agg.overall_acc
                .add_priced(&tokens, est.cost_usd, est.cache_savings_usd, turns);
            agg.active_days_all.insert(local_day);
            agg.bucket_accs
                .entry(bucket)
                .or_default()
                .add_priced(&tokens, est.cost_usd, est.cache_savings_usd, turns);

            let p_entry = agg
                .profile_accs
                .entry(profile_name.clone())
                .or_insert_with(|| ProfileAcc {
                    harness,
                    acc: TotalsAcc::default(),
                    models: BTreeSet::new(),
                    days: BTreeSet::new(),
                    last_activity_at: 0,
                });
            p_entry
                .acc
                .add_priced(&tokens, est.cost_usd, est.cache_savings_usd, turns);
            p_entry.models.insert(raw_model.clone());
            p_entry.days.insert(local_day);
            p_entry.last_activity_at = p_entry.last_activity_at.max(max_ts);

            let m_entry = agg.model_accs.entry(raw_model).or_default();
            m_entry
                .acc
                .add_priced(&tokens, est.cost_usd, est.cache_savings_usd, turns);
            m_entry.harnesses.insert(harness);
            m_entry.profiles.insert(profile_name);
            if m_entry.provider_hint.is_none() && !provider_hint.is_empty() {
                m_entry.provider_hint = Some(provider_hint);
            }
            m_entry.days.insert(local_day);
            if est.source == CostSource::Recorded {
                m_entry.saw_recorded = true;
            }
        }
        Ok(agg)
    }

    #[allow(clippy::type_complexity)]
    fn query_sessions_rollup(
        &self,
        where_sql: &str,
        bind_values: &[rusqlite::types::Value],
        config: &UsageConfig,
        session_titles: &HashMap<String, String>,
    ) -> Result<(
        Vec<SessionUsageRow>,
        u64,
        HashMap<String, u64>,
        HashMap<String, u64>,
    )> {
        let sql = format!(
            "SELECT COALESCE(f.eliv_session_id, f.native_session_id, f.file_path) AS skey,
                    MAX(f.eliv_session_id), MAX(f.native_session_id),
                    f.profile_name, f.harness, f.source, r.model, r.has_rec,
                    SUM(r.uncached_input), SUM(r.cache_read), SUM(r.cache_write_5m), SUM(r.cache_write_1h),
                    SUM(r.output), SUM(r.recorded_cost_usd), SUM(r.turns), MAX(r.max_ts_ms),
                    MAX(CASE WHEN f.title IS NOT NULL AND f.title != '' THEN f.title END)
             FROM usage_rollups r
             JOIN usage_files f ON f.file_id = r.file_id
             WHERE {where_sql}
             GROUP BY skey, f.profile_name, f.harness, f.source, r.model, r.has_rec"
        );
        struct SessAcc {
            eliv_session_id: Option<String>,
            native_session_id: Option<String>,
            file_title: Option<String>,
            profile_name: String,
            harness: HarnessKind,
            source: UsageSource,
            last_activity_at: i64,
            acc: TotalsAcc,
            model_tokens: HashMap<String, u64>,
        }
        let mut by_session: HashMap<String, SessAcc> = HashMap::new();
        let mut profile_skeys: HashMap<String, HashSet<String>> = HashMap::new();
        let mut model_skeys: HashMap<String, HashSet<String>> = HashMap::new();
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind_values.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)? != 0,
                TokenCounts {
                    uncached_input: r.get::<_, i64>(8)?.max(0) as u64,
                    cache_read: r.get::<_, i64>(9)?.max(0) as u64,
                    cache_write_5m: r.get::<_, i64>(10)?.max(0) as u64,
                    cache_write_1h: r.get::<_, i64>(11)?.max(0) as u64,
                    output: r.get::<_, i64>(12)?.max(0) as u64,
                },
                r.get::<_, f64>(13)?,
                r.get::<_, i64>(14)?.max(0) as u64,
                r.get::<_, i64>(15)?,
                r.get::<_, Option<String>>(16)?,
            ))
        })?;
        for row in rows {
            let (
                skey,
                eliv_sid,
                native_sid,
                profile_name,
                harness_str,
                source_str,
                model,
                has_rec,
                tokens,
                rec_cost,
                turns,
                max_ts,
                file_title,
            ) = row?;
            profile_skeys
                .entry(profile_name.clone())
                .or_default()
                .insert(skey.clone());
            model_skeys
                .entry(model.clone())
                .or_default()
                .insert(skey.clone());
            let harness = HarnessKind::parse(&harness_str).unwrap_or(HarnessKind::Claude);
            let source = UsageSource::parse(&source_str).unwrap_or(UsageSource::External);
            let pricing =
                resolve_model_pricing(&model, &config.custom_prices, &config.model_aliases);
            let est = estimate_cost(&tokens, has_rec.then_some(rec_cost), &pricing);
            let entry = by_session.entry(skey).or_insert_with(|| SessAcc {
                eliv_session_id: eliv_sid.clone(),
                native_session_id: native_sid.clone(),
                file_title: file_title.clone(),
                profile_name,
                harness,
                source,
                last_activity_at: 0,
                acc: TotalsAcc::default(),
                model_tokens: HashMap::new(),
            });
            if entry.eliv_session_id.is_none() {
                entry.eliv_session_id = eliv_sid;
            }
            if entry.native_session_id.is_none() {
                entry.native_session_id = native_sid;
            }
            if entry.file_title.is_none() && file_title.is_some() {
                entry.file_title = file_title;
            }
            if source == UsageSource::Eliv {
                entry.source = UsageSource::Eliv;
            }
            entry.last_activity_at = entry.last_activity_at.max(max_ts);
            entry
                .acc
                .add_priced(&tokens, est.cost_usd, est.cache_savings_usd, turns);
            *entry.model_tokens.entry(model).or_insert(0) += tokens.total();
        }

        let overall_sessions = by_session.len() as u64;
        let profile_counts: HashMap<String, u64> = profile_skeys
            .into_iter()
            .map(|(k, s)| (k, s.len() as u64))
            .collect();
        let model_counts: HashMap<String, u64> = model_skeys
            .into_iter()
            .map(|(k, s)| (k, s.len() as u64))
            .collect();

        let mut out: Vec<SessionUsageRow> = by_session
            .into_iter()
            .map(|(session_key, s)| {
                let primary_model = s
                    .model_tokens
                    .into_iter()
                    .max_by_key(|(_, t)| *t)
                    .map(|(m, _)| m)
                    .unwrap_or_default();
                let title = s
                    .eliv_session_id
                    .as_deref()
                    .and_then(|id| session_titles.get(id))
                    .cloned()
                    .or(s.file_title)
                    .unwrap_or_else(|| {
                        let short = s
                            .native_session_id
                            .as_deref()
                            .unwrap_or(&session_key);
                        let prefix: String = short.chars().take(12).collect();
                        format!("Session {prefix}")
                    });
                SessionUsageRow {
                    session_key,
                    eliv_session_id: s.eliv_session_id,
                    native_session_id: s.native_session_id,
                    title,
                    profile_name: s.profile_name,
                    harness: s.harness,
                    source: s.source,
                    primary_model,
                    last_activity_at: s.last_activity_at,
                    totals: UsageTotals::from_acc(&s.acc, 1, 1),
                }
            })
            .collect();
        out.sort_by(|a, b| {
            b.totals
                .cost_usd
                .total_cmp(&a.totals.cost_usd)
                .then_with(|| b.totals.total_tokens.cmp(&a.totals.total_tokens))
                .then_with(|| b.last_activity_at.cmp(&a.last_activity_at))
        });
        out.truncate(TOP_SESSIONS_LIMIT);
        Ok((out, overall_sessions, profile_counts, model_counts))
    }

    /// Queries usage rollup for a single ELIV session (matching either `eliv_session_id` or `native_session_id`).
    pub fn query_session_usage(
        &self,
        eliv_session_id: &str,
        native_session_id: Option<&str>,
        harness: HarnessKind,
        config: &UsageConfig,
    ) -> Result<SessionUsageSummary> {
        let mut stmt = self.conn.prepare(
            "SELECT r.model, r.provider_hint, f.profile_name, r.has_rec,
                    SUM(r.uncached_input), SUM(r.cache_read), SUM(r.cache_write_5m), SUM(r.cache_write_1h),
                    SUM(r.output), SUM(r.recorded_cost_usd), SUM(r.turns)
             FROM usage_rollups r
             JOIN usage_files f ON f.file_id = r.file_id
             WHERE f.eliv_session_id = ?1
                OR (?2 IS NOT NULL AND f.harness = ?3 AND f.native_session_id = ?2)
             GROUP BY r.model, r.provider_hint, f.profile_name, r.has_rec",
        )?;
        let rows = stmt.query_map(params![eliv_session_id, native_session_id, harness.as_str()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)? != 0,
                TokenCounts {
                    uncached_input: r.get::<_, i64>(4)?.max(0) as u64,
                    cache_read: r.get::<_, i64>(5)?.max(0) as u64,
                    cache_write_5m: r.get::<_, i64>(6)?.max(0) as u64,
                    cache_write_1h: r.get::<_, i64>(7)?.max(0) as u64,
                    output: r.get::<_, i64>(8)?.max(0) as u64,
                },
                r.get::<_, f64>(9)?,
                r.get::<_, i64>(10)?.max(0) as u64,
            ))
        })?;

        let mut overall = TotalsAcc::default();
        struct ModAcc {
            acc: TotalsAcc,
            provider_hint: Option<String>,
            profiles: BTreeSet<String>,
            saw_recorded: bool,
        }
        let mut by_model: HashMap<String, ModAcc> = HashMap::new();
        for row in rows {
            let (model, provider_hint, profile_name, has_rec, tokens, rec_cost, turns) = row?;
            let pricing =
                resolve_model_pricing(&model, &config.custom_prices, &config.model_aliases);
            let est = estimate_cost(&tokens, has_rec.then_some(rec_cost), &pricing);
            overall.add_priced(&tokens, est.cost_usd, est.cache_savings_usd, turns);
            let entry = by_model.entry(model).or_insert_with(|| ModAcc {
                acc: TotalsAcc::default(),
                provider_hint: None,
                profiles: BTreeSet::new(),
                saw_recorded: false,
            });
            entry
                .acc
                .add_priced(&tokens, est.cost_usd, est.cache_savings_usd, turns);
            entry.profiles.insert(profile_name);
            if entry.provider_hint.is_none() && !provider_hint.is_empty() {
                entry.provider_hint = Some(provider_hint);
            }
            if est.source == CostSource::Recorded {
                entry.saw_recorded = true;
            }
        }

        let mut models: Vec<ModelUsageSummary> = by_model
            .into_iter()
            .map(|(model, m)| {
                let pricing =
                    resolve_model_pricing(&model, &config.custom_prices, &config.model_aliases);
                let cost_source = if pricing.is_user_override {
                    CostSource::Custom
                } else if m.saw_recorded {
                    CostSource::Recorded
                } else {
                    pricing.source
                };
                let has_custom_price = config
                    .custom_prices
                    .keys()
                    .any(|k| k.eq_ignore_ascii_case(&model));
                let alias_target = config
                    .model_aliases
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&model))
                    .map(|(_, v)| v.clone());
                ModelUsageSummary {
                    model,
                    effective_model: pricing.effective_model,
                    catalog_id: pricing.catalog_id,
                    cost_source,
                    provider_hint: m.provider_hint,
                    harnesses: vec![harness],
                    profiles: m.profiles.into_iter().collect(),
                    totals: UsageTotals::from_acc(&m.acc, 1, 1),
                    has_custom_price,
                    alias_target,
                    active_price: pricing.price,
                }
            })
            .collect();
        models.sort_by(|a, b| b.totals.total_tokens.cmp(&a.totals.total_tokens));
        let primary_model = models.first().map(|m| m.model.clone());
        let available = overall.turns > 0;
        Ok(SessionUsageSummary {
            session_id: eliv_session_id.to_string(),
            available,
            primary_model,
            totals: UsageTotals::from_acc(&overall, u64::from(available), u64::from(available)),
            models,
        })
    }
}

struct SummaryBounds {
    offset_ms: i64,
    min_ts_ms: Option<i64>,
    bucket_ms: i64,
    start_bucket: i64,
    end_bucket: i64,
    granularity: &'static str,
}

struct ProfileAcc {
    harness: HarnessKind,
    acc: TotalsAcc,
    models: BTreeSet<String>,
    days: BTreeSet<i64>,
    last_activity_at: i64,
}

#[derive(Default)]
struct ModelAcc {
    acc: TotalsAcc,
    harnesses: BTreeSet<HarnessKind>,
    profiles: BTreeSet<String>,
    provider_hint: Option<String>,
    days: BTreeSet<i64>,
    saw_recorded: bool,
}

#[derive(Default)]
struct RollupAggregates {
    overall_acc: TotalsAcc,
    active_days_all: BTreeSet<i64>,
    bucket_accs: HashMap<i64, TotalsAcc>,
    profile_accs: HashMap<String, ProfileAcc>,
    model_accs: HashMap<String, ModelAcc>,
}

fn build_series(
    bounds: &SummaryBounds,
    bucket_accs: &HashMap<i64, TotalsAcc>,
) -> Vec<UsageBucketPoint> {
    let mut series = Vec::new();
    for b in bounds.start_bucket..=bounds.end_bucket {
        let acc = bucket_accs.get(&b);
        let (key, label) = format_bucket_label(b, bounds.granularity);
        let is_current = b == bounds.end_bucket;
        let tokens = acc.map(|a| a.tokens).unwrap_or_default();
        series.push(UsageBucketPoint {
            key,
            label,
            is_current,
            uncached_input_tokens: tokens.uncached_input,
            cache_read_tokens: tokens.cache_read,
            cache_write_tokens: tokens.cache_write_total(),
            output_tokens: tokens.output,
            total_tokens: tokens.total(),
            cache_hit_rate: tokens.cache_hit_rate(),
            cost_usd: round_usd(acc.map(|a| a.cost_usd).unwrap_or(0.0)),
            cache_savings_usd: round_usd(acc.map(|a| a.cache_savings_usd).unwrap_or(0.0)),
            unpriced_tokens: acc.map(|a| a.unpriced_tokens).unwrap_or(0),
            turns: acc.map(|a| a.turns).unwrap_or(0),
        });
    }
    series
}

fn build_profile_rows(
    profile_accs: HashMap<String, ProfileAcc>,
    profile_meta_by_name: &HashMap<&str, &ProfileDisplayMeta>,
    profile_session_counts: &HashMap<String, u64>,
) -> Vec<ProfileUsageSummary> {
    let mut profile_rows: Vec<ProfileUsageSummary> = profile_accs
        .into_iter()
        .map(|(name, p)| {
            let meta = profile_meta_by_name.get(name.as_str());
            let sessions = profile_session_counts.get(&name).copied().unwrap_or(0);
            ProfileUsageSummary {
                label: meta.map(|m| m.label.clone()).unwrap_or_else(|| name.clone()),
                harness: meta.map(|m| m.harness).unwrap_or(p.harness),
                badge: meta.and_then(|m| m.badge.clone()),
                profile_name: name,
                totals: UsageTotals::from_acc(&p.acc, sessions, p.days.len() as u64),
                models_count: p.models.len(),
                last_activity_at: (p.last_activity_at > 0).then_some(p.last_activity_at),
            }
        })
        .collect();
    profile_rows.sort_by(|a, b| {
        b.totals
            .cost_usd
            .total_cmp(&a.totals.cost_usd)
            .then_with(|| b.totals.total_tokens.cmp(&a.totals.total_tokens))
            .then_with(|| a.profile_name.cmp(&b.profile_name))
    });
    profile_rows
}

fn build_model_rows(
    model_accs: HashMap<String, ModelAcc>,
    config: &UsageConfig,
    model_session_counts: &HashMap<String, u64>,
) -> (Vec<ModelUsageSummary>, Vec<String>) {
    let mut unpriced_models = Vec::new();
    let mut model_rows: Vec<ModelUsageSummary> = model_accs
        .into_iter()
        .map(|(model, m)| {
            let pricing =
                resolve_model_pricing(&model, &config.custom_prices, &config.model_aliases);
            let cost_source = if pricing.is_user_override {
                CostSource::Custom
            } else if m.saw_recorded {
                CostSource::Recorded
            } else {
                pricing.source
            };
            if cost_source == CostSource::Unpriced {
                unpriced_models.push(model.clone());
            }
            let sessions = model_session_counts.get(&model).copied().unwrap_or(0);
            let has_custom_price = config
                .custom_prices
                .keys()
                .any(|k| k.eq_ignore_ascii_case(&model));
            let alias_target = config
                .model_aliases
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&model))
                .map(|(_, v)| v.clone());
            ModelUsageSummary {
                model,
                effective_model: pricing.effective_model,
                catalog_id: pricing.catalog_id,
                cost_source,
                provider_hint: m.provider_hint,
                harnesses: m.harnesses.into_iter().collect(),
                profiles: m.profiles.into_iter().collect(),
                totals: UsageTotals::from_acc(&m.acc, sessions, m.days.len() as u64),
                has_custom_price,
                alias_target,
                active_price: pricing.price,
            }
        })
        .collect();
    unpriced_models.sort();
    model_rows.sort_by(|a, b| {
        b.totals
            .cost_usd
            .total_cmp(&a.totals.cost_usd)
            .then_with(|| b.totals.total_tokens.cmp(&a.totals.total_tokens))
            .then_with(|| a.model.cmp(&b.model))
    });
    (model_rows, unpriced_models)
}

fn build_filter_where(
    min_ts_ms: Option<i64>,
    source: UsageSourceFilter,
    profile: Option<&str>,
    enabled_external: &BTreeSet<&str>,
) -> (String, Vec<rusqlite::types::Value>) {
    let mut clauses: Vec<String> = vec!["1 = 1".to_string()];
    let mut values: Vec<rusqlite::types::Value> = Vec::new();

    if let Some(min_ts) = min_ts_ms {
        let min_bucket = min_ts.max(0).div_euclid(MS_PER_BUCKET_15M);
        clauses.push("r.bucket_15m >= ? AND r.max_ts_ms >= ?".to_string());
        values.push(rusqlite::types::Value::Integer(min_bucket));
        values.push(rusqlite::types::Value::Integer(min_ts));
    }
    if let Some(prof) = profile.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push("f.profile_name = ?".to_string());
        values.push(rusqlite::types::Value::Text(prof.to_string()));
    }
    match source {
        UsageSourceFilter::Eliv => {
            clauses.push("f.source = 'eliv'".to_string());
        }
        UsageSourceFilter::External => {
            if enabled_external.is_empty() {
                clauses.push("1 = 0".to_string());
            } else {
                let placeholders = vec!["?"; enabled_external.len()].join(", ");
                clauses.push(format!(
                    "f.source = 'external' AND f.profile_name IN ({placeholders})"
                ));
                for name in enabled_external {
                    values.push(rusqlite::types::Value::Text((*name).to_string()));
                }
            }
        }
        UsageSourceFilter::All => {
            if enabled_external.is_empty() {
                clauses.push("f.source = 'eliv'".to_string());
            } else {
                let placeholders = vec!["?"; enabled_external.len()].join(", ");
                clauses.push(format!(
                    "(f.source = 'eliv' OR (f.source = 'external' AND f.profile_name IN ({placeholders})))"
                ));
                for name in enabled_external {
                    values.push(rusqlite::types::Value::Text((*name).to_string()));
                }
            }
        }
    }
    (clauses.join(" AND "), values)
}

fn week_bucket(day_index: i64) -> i64 {
    (day_index + 3).div_euclid(7)
}

/// Howard Hinnant's civil-from-days algorithm (UTC days since 1970-01-01 -> `(year, month, day)`).
pub fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

fn month_short(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "???",
    }
}

fn format_bucket_label(bucket: i64, granularity: &str) -> (String, String) {
    match granularity {
        "hour" => {
            let day = bucket.div_euclid(24);
            let hour = bucket.rem_euclid(24);
            let (y, m, d) = civil_from_days(day);
            (
                format!("{y:04}-{m:02}-{d:02}T{hour:02}:00"),
                format!("{hour:02}:00"),
            )
        }
        "week" => {
            let monday_day = bucket * 7 - 3;
            let (y, m, d) = civil_from_days(monday_day);
            (
                format!("{y:04}-{m:02}-{d:02}"),
                format!("{} {d}", month_short(m)),
            )
        }
        _ => {
            let (y, m, d) = civil_from_days(bucket);
            (
                format!("{y:04}-{m:02}-{d:02}"),
                format!("{} {d}", month_short(m)),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_date_conversion_matches_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_797), (2026, 12, 10));
    }

    #[test]
    fn usage_store_dedups_incremental_updates_and_aggregates_by_profile_and_model() {
        let mut store = UsageStore::open_in_memory().unwrap();
        let now = 20_797 * MS_PER_DAY + 10 * MS_PER_HOUR;

        let meta_claude = UsageFileMeta {
            file_path: "/logs/claude-1.jsonl".into(),
            harness: HarnessKind::Claude,
            config_dir: "/cfg/.claude".into(),
            native_session_id: Some("nat-1".into()),
            eliv_session_id: Some("eliv-s1".into()),
            profile_name: "claude".into(),
            source: UsageSource::Eliv,
            title: None,
            is_subagent: false,
        };
        let ev1 = UsageEvent {
            event_key: "msg:m1".into(),
            ts_ms: now - MS_PER_HOUR,
            model: "claude-opus-5-5".into(),
            provider_hint: None,
            tokens: TokenCounts {
                uncached_input: 100,
                cache_read: 900,
                cache_write_5m: 0,
                cache_write_1h: 500,
                output: 200,
            },
            recorded_cost_usd: None,
            is_subagent: false,
        };
        store
            .upsert_file_batch(&UsageFileWrite {
                meta: meta_claude.clone(),
                events: vec![ev1.clone()],
                file_len: 500,
                byte_offset: 500,
                mtime_ms: now,
                line_count: 2,
                reset_file: false,
            })
            .unwrap();
        // Second chunk repeats the same message ID (streamed content block) -> must not double count.
        store
            .upsert_file_batch(&UsageFileWrite {
                meta: meta_claude,
                events: vec![ev1.clone()],
                file_len: 900,
                byte_offset: 900,
                mtime_ms: now,
                line_count: 4,
                reset_file: false,
            })
            .unwrap();
        // Forked/resumed file copies the same provider `msg:m1` -> first owner keeps it, no double count.
        let meta_fork = UsageFileMeta {
            file_path: "/logs/claude-fork.jsonl".into(),
            harness: HarnessKind::Claude,
            config_dir: "/cfg/.claude".into(),
            native_session_id: Some("nat-fork".into()),
            eliv_session_id: None,
            profile_name: "claude".into(),
            source: UsageSource::External,
            title: None,
            is_subagent: false,
        };
        store
            .upsert_file_batch(&UsageFileWrite {
                meta: meta_fork,
                events: vec![ev1],
                file_len: 500,
                byte_offset: 500,
                mtime_ms: now,
                line_count: 2,
                reset_file: false,
            })
            .unwrap();

        let meta_ext = UsageFileMeta {
            file_path: "/logs/agy-ext.jsonl".into(),
            harness: HarnessKind::Agy,
            config_dir: "/cfg/.agy".into(),
            native_session_id: Some("conv-ext".into()),
            eliv_session_id: None,
            profile_name: "agy".into(),
            source: UsageSource::External,
            title: Some("Agy Refactor".into()),
            is_subagent: false,
        };
        let ev2 = UsageEvent {
            event_key: "step:1".into(),
            ts_ms: now - 2 * MS_PER_DAY,
            model: "custom-preview-model".into(),
            provider_hint: None,
            tokens: TokenCounts {
                uncached_input: 2_000,
                cache_read: 8_000,
                cache_write_5m: 0,
                cache_write_1h: 0,
                output: 1_000,
            },
            recorded_cost_usd: None,
            is_subagent: false,
        };
        store
            .upsert_file_batch(&UsageFileWrite {
                meta: meta_ext,
                events: vec![ev2],
                file_len: 400,
                byte_offset: 400,
                mtime_ms: now,
                line_count: 1,
                reset_file: false,
            })
            .unwrap();

        // Without external opt-in, only the ELIV Claude session appears.
        let mut cfg = UsageConfig::default();
        let profiles = vec![
            ProfileDisplayMeta {
                name: "claude".into(),
                label: "Claude".into(),
                harness: HarnessKind::Claude,
                badge: None,
            },
            ProfileDisplayMeta {
                name: "agy".into(),
                label: "Antigravity".into(),
                harness: HarnessKind::Agy,
                badge: None,
            },
        ];
        let mut titles = HashMap::new();
        titles.insert("eliv-s1".into(), "Build usage dashboard".into());

        let summary_eliv_only = store
            .query_summary(
                &UsageQuery {
                    range: UsageRange::D7,
                    source: UsageSourceFilter::All,
                    profile: None,
                    tz_offset_mins: 0,
                },
                &cfg,
                &profiles,
                &titles,
                UsageIndexerStatus::default(),
                now,
            )
            .unwrap();
        assert_eq!(summary_eliv_only.totals.turns, 1);
        assert_eq!(summary_eliv_only.totals.cache_read_tokens, 900);
        assert_eq!(summary_eliv_only.totals.cache_write_1h_tokens, 500);
        assert_eq!(summary_eliv_only.series.len(), 7);
        assert!(summary_eliv_only.series.last().unwrap().is_current);
        assert_eq!(summary_eliv_only.top_sessions[0].title, "Build usage dashboard");

        // Enabling external log access for `agy` exposes the unpriced preview model immediately.
        cfg.external_log_access.insert("agy".into(), true);
        let summary_all = store
            .query_summary(
                &UsageQuery {
                    range: UsageRange::D7,
                    source: UsageSourceFilter::All,
                    profile: None,
                    tz_offset_mins: 0,
                },
                &cfg,
                &profiles,
                &titles,
                UsageIndexerStatus::default(),
                now,
            )
            .unwrap();
        assert_eq!(summary_all.totals.turns, 2);
        assert_eq!(summary_all.profiles.len(), 2);
        assert_eq!(summary_all.unpriced_models, vec!["custom-preview-model"]);

        // Mapping `custom-preview-model` -> `gemini-3-pro` prices it retroactively without rescanning.
        cfg.model_aliases
            .insert("custom-preview-model".into(), "gemini-3-pro".into());
        let summary_mapped = store
            .query_summary(
                &UsageQuery {
                    range: UsageRange::D7,
                    source: UsageSourceFilter::All,
                    profile: None,
                    tz_offset_mins: 0,
                },
                &cfg,
                &profiles,
                &titles,
                UsageIndexerStatus::default(),
                now,
            )
            .unwrap();
        assert!(summary_mapped.unpriced_models.is_empty());
        assert!(summary_mapped.totals.cost_usd > summary_eliv_only.totals.cost_usd);

        // Per-session query finds the ELIV session.
        let sess = store
            .query_session_usage("eliv-s1", Some("nat-1"), HarnessKind::Claude, &cfg)
            .unwrap();
        assert!(sess.available);
        assert_eq!(sess.primary_model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(sess.totals.turns, 1);

        // Retention pruning drops older events while keeping recent ones.
        let pruned = store.prune_retention(1, now).unwrap();
        assert_eq!(pruned, 1);
    }

    #[test]
    fn usage_config_patch_validates_and_persists_in_db() {
        let db = Db::open_in_memory().unwrap();
        let mut cfg = db.get_usage_config().unwrap();
        assert!(cfg.external_log_access.is_empty());
        assert!(cfg.retention_days.is_none());

        apply_usage_config_patch(
            &mut cfg,
            UsageConfigPatch {
                retention_days: Some(Some(92)),
                external_log_access: Some(BTreeMap::from([("claude".into(), true)])),
                custom_prices: Some(BTreeMap::from([(
                    "my-model".into(),
                    Some(ModelPrice::new(1.0, 2.0, 0.1, 1.0, 1.0)),
                )])),
                model_aliases: Some(BTreeMap::from([(
                    "gemini-4-neon-xhigh".into(),
                    Some("gemini-3-pro".into()),
                )])),
            },
        )
        .unwrap();
        db.save_usage_config(&cfg).unwrap();

        let loaded = db.get_usage_config().unwrap();
        assert_eq!(loaded, cfg);

        // Reset retention to unlimited (`Some(None)`) and clear custom price.
        let mut next = loaded;
        apply_usage_config_patch(
            &mut next,
            UsageConfigPatch {
                retention_days: Some(None),
                custom_prices: Some(BTreeMap::from([("my-model".into(), None)])),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(next.retention_days.is_none());
        assert!(!next.custom_prices.contains_key("my-model"));

        // Invalid retention_days = 0 is rejected.
        let err = apply_usage_config_patch(
            &mut next,
            UsageConfigPatch {
                retention_days: Some(Some(0)),
                ..Default::default()
            },
        );
        assert!(err.is_err());
    }

    #[test]
    fn shared_provider_keys_prefer_eliv_owner_and_earlier_file_regardless_of_scan_order() {
        let mut store = UsageStore::open_in_memory().unwrap();
        let now = 20_797 * MS_PER_DAY + 10 * MS_PER_HOUR;
        let shared = UsageEvent {
            event_key: "msg:shared1".into(),
            ts_ms: now - MS_PER_HOUR,
            model: "claude-opus-5-5".into(),
            provider_hint: None,
            tokens: TokenCounts {
                uncached_input: 100,
                cache_read: 900,
                cache_write_5m: 0,
                cache_write_1h: 0,
                output: 50,
            },
            recorded_cost_usd: None,
            is_subagent: false,
        };
        let fork_only = UsageEvent {
            event_key: "msg:fork2".into(),
            ts_ms: now,
            model: "claude-opus-5-5".into(),
            provider_hint: None,
            tokens: TokenCounts {
                uncached_input: 200,
                cache_read: 800,
                cache_write_5m: 0,
                cache_write_1h: 0,
                output: 60,
            },
            recorded_cost_usd: None,
            is_subagent: false,
        };

        // Case 1: newer external fork scanned BEFORE older ELIV session.
        let ext_fork = UsageFileMeta {
            file_path: "/ext-fork.jsonl".into(),
            harness: HarnessKind::Claude,
            config_dir: "/c".into(),
            native_session_id: Some("nat-fork".into()),
            eliv_session_id: None,
            profile_name: "claude".into(),
            source: UsageSource::External,
            title: Some("Fork".into()),
            is_subagent: false,
        };
        let eliv_orig = UsageFileMeta {
            file_path: "/eliv-orig.jsonl".into(),
            harness: HarnessKind::Claude,
            config_dir: "/c".into(),
            native_session_id: Some("nat-orig".into()),
            eliv_session_id: Some("eliv-1".into()),
            profile_name: "claude".into(),
            source: UsageSource::Eliv,
            title: Some("Orig".into()),
            is_subagent: false,
        };
        store
            .upsert_file_batch(&UsageFileWrite {
                meta: ext_fork,
                events: vec![shared.clone(), fork_only],
                file_len: 200,
                byte_offset: 200,
                mtime_ms: now,
                line_count: 2,
                reset_file: false,
            })
            .unwrap();
        store
            .upsert_file_batch(&UsageFileWrite {
                meta: eliv_orig,
                events: vec![shared.clone()],
                file_len: 100,
                byte_offset: 100,
                mtime_ms: now - MS_PER_HOUR,
                line_count: 1,
                reset_file: false,
            })
            .unwrap();

        let mut cfg = UsageConfig::default();
        cfg.external_log_access.insert("claude".into(), true);
        let sum = store
            .query_summary(
                &UsageQuery {
                    range: UsageRange::D7,
                    source: UsageSourceFilter::All,
                    profile: None,
                    tz_offset_mins: 330, // UTC+5:30 half-hour timezone
                },
                &cfg,
                &[],
                &HashMap::new(),
                UsageIndexerStatus::default(),
                now,
            )
            .unwrap();
        assert_eq!(sum.totals.turns, 2);
        assert_eq!(sum.totals.uncached_input_tokens, 300);

        // ELIV original reclaimed `msg:shared1`, and the fork's rollup dropped it cleanly.
        let orig_sess = store
            .query_session_usage("eliv-1", Some("nat-orig"), HarnessKind::Claude, &cfg)
            .unwrap();
        assert_eq!(orig_sess.totals.turns, 1);
        assert_eq!(orig_sess.totals.uncached_input_tokens, 100);
        let eliv_only = store
            .query_summary(
                &UsageQuery {
                    range: UsageRange::D7,
                    source: UsageSourceFilter::Eliv,
                    profile: None,
                    tz_offset_mins: 0,
                },
                &cfg,
                &[],
                &HashMap::new(),
                UsageIndexerStatus::default(),
                now,
            )
            .unwrap();
        assert_eq!(eliv_only.totals.turns, 1);
        assert_eq!(eliv_only.totals.uncached_input_tokens, 100);

        // Case 2: between two external files, older mtime wins even when scanned second.
        let ext_newer = UsageFileMeta {
            file_path: "/ext-b.jsonl".into(),
            harness: HarnessKind::Claude,
            config_dir: "/c".into(),
            native_session_id: Some("nat-b".into()),
            eliv_session_id: None,
            profile_name: "claude".into(),
            source: UsageSource::External,
            title: None,
            is_subagent: false,
        };
        let ext_older = UsageFileMeta {
            file_path: "/ext-a.jsonl".into(),
            harness: HarnessKind::Claude,
            config_dir: "/c".into(),
            native_session_id: Some("nat-a".into()),
            eliv_session_id: None,
            profile_name: "claude".into(),
            source: UsageSource::External,
            title: None,
            is_subagent: false,
        };
        let shared_ext = UsageEvent {
            event_key: "msg:ext-shared".into(),
            ..shared
        };
        store
            .upsert_file_batch(&UsageFileWrite {
                meta: ext_newer,
                events: vec![shared_ext.clone()],
                file_len: 50,
                byte_offset: 50,
                mtime_ms: now,
                line_count: 1,
                reset_file: false,
            })
            .unwrap();
        store
            .upsert_file_batch(&UsageFileWrite {
                meta: ext_older,
                events: vec![shared_ext],
                file_len: 50,
                byte_offset: 50,
                mtime_ms: now - 2 * MS_PER_HOUR,
                line_count: 1,
                reset_file: false,
            })
            .unwrap();
        let owner_path: String = store
            .conn
            .query_row(
                "SELECT f.file_path FROM usage_events e JOIN usage_files f ON f.file_id = e.file_id
                 WHERE e.global_key = 'claude:msg:ext-shared'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(owner_path, "/ext-a.jsonl");
    }

    #[test]
    fn atomic_schema_init_handles_concurrent_opens_and_rejects_newer_versions() {
        let dir = std::env::temp_dir().join(format!(
            "eliv-usage-init-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("usage.db");

        // Two threads racing to open a brand-new database both succeed cleanly.
        let p1 = db_path.clone();
        let p2 = db_path.clone();
        let h1 = std::thread::spawn(move || UsageStore::open(&p1).unwrap().indexed_file_count().unwrap());
        let h2 = std::thread::spawn(move || UsageStore::open(&p2).unwrap().indexed_file_count().unwrap());
        assert_eq!(h1.join().unwrap(), 0);
        assert_eq!(h2.join().unwrap(), 0);

        // Unknown future schema version is refused instead of dropping user history.
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "user_version", USAGE_DB_VERSION + 1)
            .unwrap();
        drop(conn);
        assert!(UsageStore::open(&db_path).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
