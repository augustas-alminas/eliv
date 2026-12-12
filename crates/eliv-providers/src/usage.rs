//! Local-only, read-only transcript discovery and token usage extraction across
//! `claude`, `agy`, and `pi` harnesses.

use crate::agy::{agy_usage_app_data_dirs, open_agy_summaries_ro, resolve_agy_brain_transcript};
use crate::claude::claude_config_dir;
use crate::import_util::{file_mtime_ms, parse_timestamp_ms, read_tail_lines};
use crate::pi::pi_sessions_dir;
use crate::util::json_str;
use eliv_core::config::{ProfileConfig, normalize_path};
use eliv_core::titles::{clean_native_title, extract_live_prompt_title, extract_prompt_title};
use eliv_core::types::HarnessKind;
use eliv_core::usage::UsageEvent;
use eliv_core::usage_pricing::TokenCounts;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// One discovered on-disk transcript file belonging to a profile's harness data directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageTranscriptFile {
    pub path: PathBuf,
    pub harness: HarnessKind,
    pub config_dir: String,
    /// Root native session ID (for subagent files, the parent session's native ID when known).
    pub native_session_id: Option<String>,
    pub title: Option<String>,
    pub is_subagent: bool,
    pub file_len: u64,
    pub mtime_ms: i64,
}

/// Returns the canonical local data/config root directory for a profile's transcripts.
pub fn usage_config_dir_for(harness: HarnessKind, profile: &ProfileConfig) -> Option<PathBuf> {
    match harness {
        HarnessKind::Claude => claude_config_dir(Some(profile)),
        HarnessKind::Pi => pi_sessions_dir(Some(profile)).and_then(|s| s.parent().map(Path::to_path_buf)),
        HarnessKind::Agy => {
            let dirs = agy_usage_app_data_dirs(Some(profile));
            dirs.iter()
                .find(|d| d.is_dir())
                .cloned()
                .or_else(|| dirs.into_iter().next())
        }
        HarnessKind::Codex => crate::codex::home(Some(profile)),
        HarnessKind::Shell => None,
    }
}

/// Discovers all Claude main session logs and nested `subagents/**/agent-*.jsonl` files.
pub fn discover_claude_usage_files(profile: &ProfileConfig) -> Vec<UsageTranscriptFile> {
    let Some(cfg_dir) = claude_config_dir(Some(profile)) else {
        return Vec::new();
    };
    discover_claude_usage_files_in(&cfg_dir)
}

pub fn discover_claude_usage_files_in(cfg_dir: &Path) -> Vec<UsageTranscriptFile> {
    let projects_dir = cfg_dir.join("projects");
    if !projects_dir.is_dir() {
        return Vec::new();
    }
    let cfg_norm = normalize_path(cfg_dir);
    let titles = load_claude_history_titles(cfg_dir);
    let mut out = Vec::new();
    let Ok(proj_dirs) = std::fs::read_dir(&projects_dir) else {
        return out;
    };
    for proj_entry in proj_dirs.flatten() {
        let proj_path = proj_entry.path();
        if !proj_path.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&proj_path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                    continue;
                }
                let Some(native_id) = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty() && !s.starts_with("agent-"))
                    .map(String::from)
                else {
                    continue;
                };
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.len() < 20 {
                    continue;
                }
                let title = titles.get(&native_id).cloned();
                out.push(UsageTranscriptFile {
                    path,
                    harness: HarnessKind::Claude,
                    config_dir: cfg_norm.clone(),
                    native_session_id: Some(native_id),
                    title,
                    is_subagent: false,
                    file_len: meta.len(),
                    mtime_ms: file_mtime_ms(&meta),
                });
            } else if path.is_dir() {
                let parent_native_id = entry.file_name().to_string_lossy().into_owned();
                let subagents_dir = path.join("subagents");
                if subagents_dir.is_dir() {
                    let title = titles.get(&parent_native_id).cloned();
                    collect_claude_subagents_recursive(
                        &subagents_dir,
                        &cfg_norm,
                        &parent_native_id,
                        title.as_deref(),
                        0,
                        &mut out,
                    );
                }
            }
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.mtime_ms));
    out
}

fn load_claude_history_titles(cfg_dir: &Path) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    let history_path = cfg_dir.join("history.jsonl");
    let Ok(lines) = read_tail_lines(&history_path, 8 * 1024 * 1024) else {
        return map;
    };
    for line in lines {
        if !line.contains("\"sessionId\"") && !line.contains("\"session_id\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(sid) = json_str(&v, &["sessionId", "session_id"]) else {
            continue;
        };
        if map.contains_key(sid) {
            continue;
        }
        if let Some(display) = json_str(&v, &["display"])
            && let Some(clean) = extract_live_prompt_title(display)
        {
            map.insert(sid.to_string(), clean);
        }
    }
    map
}

/// Discovers nested subagent JSONL logs belonging to one known Claude session transcript path.
pub fn discover_claude_session_subagents(
    main_transcript_path: &Path,
    native_session_id: &str,
    config_dir: &str,
) -> Vec<UsageTranscriptFile> {
    let Some(proj_dir) = main_transcript_path.parent() else {
        return Vec::new();
    };
    let subagents_dir = proj_dir.join(native_session_id).join("subagents");
    if !subagents_dir.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    collect_claude_subagents_recursive(
        &subagents_dir,
        config_dir,
        native_session_id,
        None,
        0,
        &mut out,
    );
    out
}

fn collect_claude_subagents_recursive(
    dir: &Path,
    cfg_norm: &str,
    parent_native_id: &str,
    title: Option<&str>,
    depth: usize,
    out: &mut Vec<UsageTranscriptFile>,
) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_claude_subagents_recursive(
                &path,
                cfg_norm,
                parent_native_id,
                title,
                depth + 1,
                out,
            );
            continue;
        }
        if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() < 20 {
            continue;
        }
        out.push(UsageTranscriptFile {
            path,
            harness: HarnessKind::Claude,
            config_dir: cfg_norm.to_string(),
            native_session_id: Some(parent_native_id.to_string()),
            title: title.map(String::from),
            is_subagent: true,
            file_len: meta.len(),
            mtime_ms: file_mtime_ms(&meta),
        });
    }
}

/// Discovers all Pi session JSONL files under `<PI_CODING_AGENT_DIR or ~/.pi/agent>/sessions/`.
pub fn discover_pi_usage_files(profile: &ProfileConfig) -> Vec<UsageTranscriptFile> {
    let Some(sessions_dir) = pi_sessions_dir(Some(profile)) else {
        return Vec::new();
    };
    discover_pi_usage_files_in(&sessions_dir)
}

pub fn discover_pi_usage_files_in(sessions_dir: &Path) -> Vec<UsageTranscriptFile> {
    if !sessions_dir.is_dir() {
        return Vec::new();
    }
    let cfg_norm = normalize_path(sessions_dir.parent().unwrap_or(sessions_dir));
    let mut out = Vec::new();
    let Ok(buckets) = std::fs::read_dir(sessions_dir) else {
        return out;
    };
    for bucket in buckets.flatten() {
        let bucket_path = bucket.path();
        if !bucket_path.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&bucket_path) else {
            continue;
        };
        for file_entry in files.flatten() {
            let path = file_entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let Ok(meta) = file_entry.metadata() else {
                continue;
            };
            if meta.len() < 20 {
                continue;
            }
            let native_id = pi_native_id_from_path(&path);
            let title = pi_quick_title(&path);
            out.push(UsageTranscriptFile {
                path,
                harness: HarnessKind::Pi,
                config_dir: cfg_norm.clone(),
                native_session_id: native_id,
                title,
                is_subagent: false,
                file_len: meta.len(),
                mtime_ms: file_mtime_ms(&meta),
            });
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.mtime_ms));
    out
}

fn pi_quick_title(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let reader = BufReader::with_capacity(8 * 1024, file);
    let mut first_prompt: Option<String> = None;
    for line in reader.lines().take(24).flatten() {
        if !line.contains("\"session_info\"") && !line.contains("\"user\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match v.get("type").and_then(Value::as_str) {
            Some("session_info") => {
                if let Some(name) = json_str(&v, &["name"]).and_then(clean_native_title) {
                    return Some(name);
                }
            }
            Some("message") if first_prompt.is_none() => {
                if let Some(msg) = v.get("message")
                    && msg.get("role").and_then(Value::as_str) == Some("user")
                {
                    let raw = match msg.get("content") {
                        Some(Value::String(s)) => Some(s.as_str()),
                        Some(Value::Array(arr)) => arr.iter().find_map(|b| {
                            (b.get("type").and_then(Value::as_str) == Some("text"))
                                .then(|| b.get("text").and_then(Value::as_str))
                                .flatten()
                        }),
                        _ => None,
                    };
                    if let Some(t) = raw.and_then(extract_prompt_title) {
                        first_prompt = Some(t);
                    }
                }
            }
            _ => {}
        }
    }
    first_prompt
}

fn pi_native_id_from_path(path: &Path) -> Option<String> {
    let stem = path.file_stem().and_then(|s| s.to_str())?;
    if let Some((_, rhs)) = stem.rsplit_once('_')
        && !rhs.is_empty()
    {
        return Some(rhs.to_string());
    }
    let file = File::open(path).ok()?;
    let mut first = String::new();
    let mut reader = BufReader::new(file);
    reader.read_line(&mut first).ok()?;
    let header: Value = serde_json::from_str(first.trim()).ok()?;
    json_str(&header, &["id"]).map(String::from)
}

#[derive(Debug, Default)]
struct AgySummaryIndex {
    parents: HashMap<String, String>,
    titles: HashMap<String, String>,
}

/// Per-sweep cache for Antigravity `conversation_summaries.db` parent/title maps so a sweep
/// opens and reads each summary database at most once instead of once per session.
#[derive(Debug, Default)]
pub struct AgySummaryCache {
    by_dir: HashMap<PathBuf, AgySummaryIndex>,
}

impl AgySummaryCache {
    fn get_or_load(&mut self, app_dir: &Path) -> &AgySummaryIndex {
        self.by_dir.entry(app_dir.to_path_buf()).or_insert_with(|| {
            let (parents, titles) = load_agy_summary_index(app_dir);
            AgySummaryIndex { parents, titles }
        })
    }
}

/// Discovers canonical Antigravity transcripts (exactly one file per `brain/<id>` folder,
/// never recursing into `chunks/`) and maps child subagents to their root conversation ID.
pub fn discover_agy_usage_files(profile: &ProfileConfig) -> Vec<UsageTranscriptFile> {
    let mut cache = AgySummaryCache::default();
    discover_agy_usage_files_cached(profile, &mut cache)
}

pub fn discover_agy_usage_files_cached(
    profile: &ProfileConfig,
    cache: &mut AgySummaryCache,
) -> Vec<UsageTranscriptFile> {
    let mut seen_conv = HashSet::new();
    let mut out = Vec::new();
    for app_dir in agy_usage_app_data_dirs(Some(profile)) {
        if !app_dir.is_dir() {
            continue;
        }
        for item in discover_agy_usage_files_in_cached(&app_dir, cache) {
            let key = item
                .path
                .to_string_lossy()
                .to_ascii_lowercase();
            if seen_conv.insert(key) {
                out.push(item);
            }
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.mtime_ms));
    out
}

pub fn discover_agy_usage_files_in(app_dir: &Path) -> Vec<UsageTranscriptFile> {
    let mut cache = AgySummaryCache::default();
    discover_agy_usage_files_in_cached(app_dir, &mut cache)
}

fn discover_agy_usage_files_in_cached(
    app_dir: &Path,
    cache: &mut AgySummaryCache,
) -> Vec<UsageTranscriptFile> {
    let brain_dir = app_dir.join("brain");
    if !brain_dir.is_dir() {
        return Vec::new();
    }
    let cfg_norm = normalize_path(app_dir);
    let summary = cache.get_or_load(app_dir);
    let parent_map = &summary.parents;
    let title_map = &summary.titles;
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&brain_dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let conv_dir = entry.path();
        if !conv_dir.is_dir() {
            continue;
        }
        let conv_id = entry.file_name().to_string_lossy().into_owned();
        if conv_id.is_empty() {
            continue;
        }
        // Always choose exactly one file per conversation (`transcript.jsonl` preferred over
        // `transcript_full.jsonl`), never scanning `chunks/`.
        let Some(transcript) = resolve_agy_brain_transcript(app_dir, &conv_id) else {
            continue;
        };
        let Ok(meta) = std::fs::metadata(&transcript) else {
            continue;
        };
        if meta.len() < 20 {
            continue;
        }
        let (root_id, is_subagent) = resolve_agy_root_conversation(&conv_id, parent_map);
        let title = title_map
            .get(&root_id)
            .or_else(|| title_map.get(&conv_id))
            .cloned();
        out.push(UsageTranscriptFile {
            path: transcript,
            harness: HarnessKind::Agy,
            config_dir: cfg_norm.clone(),
            native_session_id: Some(root_id),
            title,
            is_subagent,
            file_len: meta.len(),
            mtime_ms: file_mtime_ms(&meta),
        });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.mtime_ms));
    out
}

/// Discovers child subagent transcripts belonging to one known Antigravity root conversation,
/// reusing a per-sweep `AgySummaryCache`.
pub fn discover_agy_session_subagents_cached(
    profile: Option<&ProfileConfig>,
    root_conversation_id: &str,
    cache: &mut AgySummaryCache,
) -> Vec<UsageTranscriptFile> {
    let mut out = Vec::new();
    for app_dir in agy_usage_app_data_dirs(profile) {
        if !app_dir.is_dir() {
            continue;
        }
        let cfg_norm = normalize_path(&app_dir);
        let summary = cache.get_or_load(&app_dir);
        let parent_map = &summary.parents;
        let title_map = &summary.titles;
        let root_title = title_map.get(root_conversation_id).cloned();
        for child_id in parent_map.keys() {
            let (root_id, is_sub) = resolve_agy_root_conversation(child_id, parent_map);
            if !is_sub || root_id != root_conversation_id {
                continue;
            }
            let Some(transcript) = resolve_agy_brain_transcript(&app_dir, child_id) else {
                continue;
            };
            let Ok(meta) = std::fs::metadata(&transcript) else {
                continue;
            };
            if meta.len() < 20 {
                continue;
            }
            out.push(UsageTranscriptFile {
                path: transcript,
                harness: HarnessKind::Agy,
                config_dir: cfg_norm.clone(),
                native_session_id: Some(root_conversation_id.to_string()),
                title: root_title.clone(),
                is_subagent: true,
                file_len: meta.len(),
                mtime_ms: file_mtime_ms(&meta),
            });
        }
    }
    out
}

fn load_agy_summary_index(app_dir: &Path) -> (HashMap<String, String>, HashMap<String, String>) {
    let mut parents = HashMap::new();
    let mut titles = HashMap::new();
    let db_path = app_dir.join("conversation_summaries.db");
    if !db_path.is_file() {
        return (parents, titles);
    }
    let Some(conn) = open_agy_summaries_ro(&db_path) else {
        return (parents, titles);
    };
    if let Ok(mut stmt) = conn.prepare(
        "SELECT conversation_id, COALESCE(parent_conversation_id, ''), COALESCE(title, '')
         FROM conversation_summaries",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        }) {
            for (conv, parent, raw_title) in rows.flatten() {
                let c = conv.trim();
                if c.is_empty() {
                    continue;
                }
                let p = parent.trim();
                if !p.is_empty() && c != p {
                    parents.insert(c.to_string(), p.to_string());
                }
                if let Some(clean) = clean_native_title(&raw_title) {
                    titles.insert(c.to_string(), clean);
                }
            }
        }
        return (parents, titles);
    }
    if let Ok(mut stmt) = conn.prepare(
        "SELECT conversation_id, COALESCE(parent_conversation_id, '')
         FROM conversation_summaries",
    ) && let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
    {
        for (conv, parent) in rows.flatten() {
            let c = conv.trim();
            let p = parent.trim();
            if !c.is_empty() && !p.is_empty() && c != p {
                parents.insert(c.to_string(), p.to_string());
            }
        }
    }
    (parents, titles)
}

fn resolve_agy_root_conversation(
    conv_id: &str,
    parent_map: &HashMap<String, String>,
) -> (String, bool) {
    let mut current = conv_id;
    let mut is_subagent = false;
    let mut visited = HashSet::new();
    visited.insert(current);
    for _ in 0..8 {
        match parent_map.get(current) {
            Some(parent) if visited.insert(parent.as_str()) => {
                current = parent.as_str();
                is_subagent = true;
            }
            _ => break,
        }
    }
    (current.to_string(), is_subagent)
}

/// Parses Claude JSONL transcript lines into deduplicated `UsageEvent`s.
pub fn parse_claude_usage_lines(
    lines: &[String],
    base_line: u64,
    is_subagent_file: bool,
    fallback_ts_ms: i64,
) -> Vec<UsageEvent> {
    let mut by_key: HashMap<String, UsageEvent> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    for (idx, line) in lines.iter().enumerate() {
        if !line.contains("\"usage\"") || !line.contains("\"assistant\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v.get("type").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let is_sidechain = v
            .get("isSidechain")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !is_subagent_file && is_sidechain {
            continue;
        }
        let Some(msg) = v.get("message") else {
            continue;
        };
        let Some(usage) = msg.get("usage") else {
            continue;
        };
        let model = msg
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if model.is_empty() || model.eq_ignore_ascii_case("<synthetic>") {
            continue;
        }

        let tokens = extract_claude_tokens(usage);
        if tokens.total() == 0 {
            continue;
        }

        let ts_ms = json_str(&v, &["timestamp"])
            .and_then(parse_timestamp_ms)
            .unwrap_or(fallback_ts_ms);
        let event_key = if let Some(mid) = msg.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            format!("msg:{mid}")
        } else if let Some(rid) = json_str(&v, &["requestId"]).filter(|s| !s.is_empty()) {
            format!("req:{rid}")
        } else {
            format!("line:{}", base_line + idx as u64)
        };

        if let Some(existing) = by_key.get_mut(&event_key) {
            existing.ts_ms = existing.ts_ms.max(ts_ms);
            existing.tokens.uncached_input = existing.tokens.uncached_input.max(tokens.uncached_input);
            existing.tokens.cache_read = existing.tokens.cache_read.max(tokens.cache_read);
            existing.tokens.cache_write_5m = existing.tokens.cache_write_5m.max(tokens.cache_write_5m);
            existing.tokens.cache_write_1h = existing.tokens.cache_write_1h.max(tokens.cache_write_1h);
            existing.tokens.output = existing.tokens.output.max(tokens.output);
        } else {
            order.push(event_key.clone());
            by_key.insert(
                event_key.clone(),
                UsageEvent {
                    event_key,
                    ts_ms,
                    model: model.to_string(),
                    provider_hint: None,
                    tokens,
                    recorded_cost_usd: None,
                    is_subagent: is_subagent_file || is_sidechain,
                },
            );
        }
    }

    order
        .into_iter()
        .filter_map(|k| by_key.remove(&k))
        .collect()
}

/// Extracts disjoint token counters from an Anthropic/Claude `message.usage` JSON object.
pub(crate) fn extract_claude_tokens(usage: &Value) -> TokenCounts {
    let uncached_input = usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
    let cache_read = usage
        .get("cache_read_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_creation_total = usage
        .get("cache_creation_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let nested = usage.get("cache_creation");
    let nested_5m = nested
        .and_then(|c| c.get("ephemeral_5m_input_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let nested_1h = nested
        .and_then(|c| c.get("ephemeral_1h_input_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let (cache_write_5m, cache_write_1h) = if nested_5m > 0 || nested_1h > 0 {
        // If total exceeds nested sum (unexpected future tier), fold remainder into 5m.
        let extra = cache_creation_total.saturating_sub(nested_5m.saturating_add(nested_1h));
        (nested_5m.saturating_add(extra), nested_1h)
    } else {
        (cache_creation_total, 0)
    };
    let output = usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
    TokenCounts {
        uncached_input,
        cache_read,
        cache_write_5m,
        cache_write_1h,
        output,
    }
}

/// Parses Pi JSONL transcript lines into `UsageEvent`s (preserving Pi's native `usage.cost.total`).
pub fn parse_pi_usage_lines(
    lines: &[String],
    base_line: u64,
    fallback_ts_ms: i64,
) -> Vec<UsageEvent> {
    let mut out = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        if !line.contains("\"usage\"") || !line.contains("\"assistant\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v.get("type").and_then(Value::as_str) != Some("message") {
            continue;
        }
        let Some(msg) = v.get("message") else {
            continue;
        };
        if msg.get("role").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let Some(usage) = msg.get("usage") else {
            continue;
        };
        let model = msg
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if model.is_empty() {
            continue;
        }
        let tokens = extract_pi_tokens(usage);
        if tokens.total() == 0 {
            continue;
        }
        let recorded_cost_usd = usage
            .pointer("/cost/total")
            .and_then(Value::as_f64)
            .filter(|c| c.is_finite() && *c >= 0.0);
        let provider_hint = msg
            .get("provider")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let ts_ms = json_str(&v, &["timestamp"])
            .and_then(parse_timestamp_ms)
            .or_else(|| msg.get("timestamp").and_then(Value::as_i64))
            .unwrap_or(fallback_ts_ms);
        let event_key = if let Some(id) = json_str(&v, &["id"]).filter(|s| !s.is_empty()) {
            format!("pi:{id}")
        } else {
            format!("line:{}", base_line + idx as u64)
        };
        out.push(UsageEvent {
            event_key,
            ts_ms,
            model: model.to_string(),
            provider_hint,
            tokens,
            recorded_cost_usd,
            is_subagent: false,
        });
    }
    out
}

pub(crate) fn extract_pi_tokens(usage: &Value) -> TokenCounts {
    let uncached_input = usage.get("input").and_then(Value::as_u64).unwrap_or(0);
    let cache_read = usage.get("cacheRead").and_then(Value::as_u64).unwrap_or(0);
    let cache_write_5m = usage.get("cacheWrite").and_then(Value::as_u64).unwrap_or(0);
    let output = usage.get("output").and_then(Value::as_u64).unwrap_or(0);
    TokenCounts {
        uncached_input,
        cache_read,
        cache_write_5m,
        cache_write_1h: 0,
        output,
    }
}

/// Parses Antigravity `transcript.jsonl` lines into `UsageEvent`s, subtracting `cache_read_tokens`
/// from `input_tokens` so prompt token buckets remain disjoint.
pub fn parse_agy_usage_lines(
    lines: &[String],
    base_line: u64,
    is_subagent_file: bool,
    fallback_ts_ms: i64,
) -> Vec<UsageEvent> {
    let mut out = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        if !line.contains("\"PLANNER_RESPONSE\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if v.get("type").and_then(Value::as_str) != Some("PLANNER_RESPONSE") {
            continue;
        }
        let model = v
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if model.is_empty() {
            continue;
        }
        let raw_input = v.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
        let cache_read = v
            .get("cache_read_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(raw_input);
        let uncached_input = raw_input.saturating_sub(cache_read);
        let output = v.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
        let tokens = TokenCounts {
            uncached_input,
            cache_read,
            cache_write_5m: 0,
            cache_write_1h: 0,
            output,
        };
        if tokens.total() == 0 {
            continue;
        }
        let ts_ms = json_str(&v, &["created_at"])
            .and_then(parse_timestamp_ms)
            .unwrap_or(fallback_ts_ms);
        let event_key = if let Some(step) = v.get("step_index").and_then(Value::as_u64) {
            format!("step:{step}")
        } else {
            format!("line:{}", base_line + idx as u64)
        };
        out.push(UsageEvent {
            event_key,
            ts_ms,
            model: model.to_string(),
            provider_hint: None,
            tokens,
            recorded_cost_usd: None,
            is_subagent: is_subagent_file,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use serde_json::json;

    #[test]
    fn claude_usage_parser_dedups_message_ids_and_splits_1h_5m_cache_writes() {
        let lines = vec![
            json!({
                "type": "assistant",
                "isSidechain": false,
                "timestamp": "2026-12-09T10:00:00Z",
                "requestId": "req_1",
                "message": {
                    "id": "msg_1",
                    "model": "claude-opus-5-5",
                    "usage": {
                        "input_tokens": 2,
                        "cache_creation_input_tokens": 22105,
                        "cache_read_input_tokens": 25999,
                        "output_tokens": 161,
                        "cache_creation": {
                            "ephemeral_1h_input_tokens": 22105,
                            "ephemeral_5m_input_tokens": 0
                        }
                    }
                }
            })
            .to_string(),
            // Duplicate line for second content block of the same message ID.
            json!({
                "type": "assistant",
                "isSidechain": false,
                "timestamp": "2026-12-09T10:00:01Z",
                "requestId": "req_1",
                "message": {
                    "id": "msg_1",
                    "model": "claude-opus-5-5",
                    "usage": {
                        "input_tokens": 2,
                        "cache_creation_input_tokens": 22105,
                        "cache_read_input_tokens": 25999,
                        "output_tokens": 161,
                        "cache_creation": {
                            "ephemeral_1h_input_tokens": 22105,
                            "ephemeral_5m_input_tokens": 0
                        }
                    }
                }
            })
            .to_string(),
            // Sidechain line inside a main file is ignored (counted via subagent file).
            json!({
                "type": "assistant",
                "isSidechain": true,
                "timestamp": "2026-12-09T10:00:02Z",
                "message": {
                    "id": "msg_sub",
                    "model": "claude-sonnet-5-5",
                    "usage": { "input_tokens": 500, "output_tokens": 100 }
                }
            })
            .to_string(),
        ];

        let main_events = parse_claude_usage_lines(&lines, 0, false, 0);
        assert_eq!(main_events.len(), 1);
        assert_eq!(main_events[0].event_key, "msg:msg_1");
        assert_eq!(main_events[0].tokens.uncached_input, 2);
        assert_eq!(main_events[0].tokens.cache_read, 25999);
        assert_eq!(main_events[0].tokens.cache_write_1h, 22105);
        assert_eq!(main_events[0].tokens.cache_write_5m, 0);
        assert_eq!(main_events[0].tokens.output, 161);

        // When scanning a subagent file, `isSidechain: true` entries ARE included.
        let sub_events = parse_claude_usage_lines(&lines[2..], 2, true, 0);
        assert_eq!(sub_events.len(), 1);
        assert!(sub_events[0].is_subagent);
        assert_eq!(sub_events[0].tokens.uncached_input, 500);
    }

    #[test]
    fn pi_usage_parser_extracts_tokens_and_native_cost() {
        let lines = vec![
            json!({
                "type": "message",
                "id": "7b225bf3",
                "timestamp": "2026-12-05T12:27:55Z",
                "message": {
                    "role": "assistant",
                    "model": "qwen3.8-flash-next",
                    "provider": "spark",
                    "usage": {
                        "input": 683,
                        "output": 239,
                        "cacheRead": 3049,
                        "cacheWrite": 0,
                        "cost": { "total": 0 }
                    }
                }
            })
            .to_string(),
            json!({
                "type": "message",
                "id": "99aa11bb",
                "timestamp": "2026-12-05T12:28:10Z",
                "message": {
                    "role": "assistant",
                    "model": "claude-sonnet-4-5",
                    "provider": "anthropic",
                    "usage": {
                        "input": 1000,
                        "output": 500,
                        "cacheRead": 5000,
                        "cacheWrite": 200,
                        "cost": { "total": 0.01275 }
                    }
                }
            })
            .to_string(),
        ];

        let events = parse_pi_usage_lines(&lines, 0, 0);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_key, "pi:7b225bf3");
        assert_eq!(events[0].provider_hint.as_deref(), Some("spark"));
        assert_eq!(events[0].recorded_cost_usd, Some(0.0));
        assert_eq!(events[0].tokens.cache_read, 3049);

        assert_eq!(events[1].recorded_cost_usd, Some(0.01275));
        assert_eq!(events[1].tokens.cache_write_5m, 200);
    }

    #[test]
    fn agy_usage_parser_subtracts_cache_read_from_input_tokens() {
        let lines = vec![
            json!({
                "step_index": 7,
                "source": "MODEL",
                "type": "PLANNER_RESPONSE",
                "created_at": "2026-12-07T09:44:29Z",
                "model": "gemini-4-neon-xhigh",
                "input_tokens": 17865,
                "cache_read_tokens": 15529,
                "output_tokens": 580
            })
            .to_string(),
        ];

        let events = parse_agy_usage_lines(&lines, 0, false, 0);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_key, "step:7");
        assert_eq!(events[0].tokens.uncached_input, 2336);
        assert_eq!(events[0].tokens.cache_read, 15529);
        assert_eq!(events[0].tokens.output, 580);
    }

    #[test]
    fn discovers_claude_nested_subagents_and_agy_single_canonical_transcript() {
        let dir = std::env::temp_dir().join(format!("eliv-usage-disc-{}", uuid::Uuid::new_v4()));

        // Claude layout with nested workflow subagent.
        let cl_cfg = dir.join("claude");
        let cl_proj = cl_cfg.join("projects").join("D--dev-eliv");
        let cl_wf = cl_proj
            .join("sess-1")
            .join("subagents")
            .join("workflows")
            .join("wf_1");
        std::fs::create_dir_all(&cl_wf).unwrap();
        std::fs::write(cl_proj.join("sess-1.jsonl"), "{\"type\":\"assistant\",\"k\":1}\n").unwrap();
        std::fs::write(cl_wf.join("agent-a1.jsonl"), "{\"type\":\"assistant\",\"k\":2}\n").unwrap();

        let cl_files = discover_claude_usage_files_in(&cl_cfg);
        assert_eq!(cl_files.len(), 2);
        assert!(cl_files.iter().any(|f| !f.is_subagent && f.native_session_id.as_deref() == Some("sess-1")));
        assert!(cl_files.iter().any(|f| f.is_subagent && f.native_session_id.as_deref() == Some("sess-1")));

        // Agy layout with duplicate transcript_full + chunks + child subagent in summaries DB.
        let agy_dir = dir.join("agy");
        let main_logs = agy_dir
            .join("brain")
            .join("conv-main")
            .join(".system_generated")
            .join("logs");
        let chunk_dir = main_logs.join("chunks").join("transcript");
        let sub_logs = agy_dir
            .join("brain")
            .join("conv-sub")
            .join(".system_generated")
            .join("logs");
        std::fs::create_dir_all(&chunk_dir).unwrap();
        std::fs::create_dir_all(&sub_logs).unwrap();
        std::fs::write(main_logs.join("transcript.jsonl"), "{\"type\":\"PLANNER_RESPONSE\"}\n").unwrap();
        std::fs::write(main_logs.join("transcript_full.jsonl"), "{\"type\":\"PLANNER_RESPONSE\"}\n").unwrap();
        std::fs::write(chunk_dir.join("00000001.jsonl"), "{\"type\":\"PLANNER_RESPONSE\"}\n").unwrap();
        std::fs::write(sub_logs.join("transcript.jsonl"), "{\"type\":\"PLANNER_RESPONSE\"}\n").unwrap();

        let conn = Connection::open(agy_dir.join("conversation_summaries.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (
                conversation_id TEXT PRIMARY KEY,
                parent_conversation_id TEXT NOT NULL DEFAULT ''
            );
            INSERT INTO conversation_summaries VALUES ('conv-main', '');
            INSERT INTO conversation_summaries VALUES ('conv-sub', 'conv-main');",
        )
        .unwrap();
        drop(conn);

        let agy_files = discover_agy_usage_files_in(&agy_dir);
        assert_eq!(agy_files.len(), 2, "must pick one file per conv and skip full/chunks");
        assert!(agy_files.iter().any(|f| !f.is_subagent && f.native_session_id.as_deref() == Some("conv-main")));
        assert!(agy_files.iter().any(|f| f.is_subagent && f.native_session_id.as_deref() == Some("conv-main")));

        // Explicit ANTIGRAVITY_APP_DATA_DIR scans ONLY that folder, never default ~/.gemini/* dirs.
        let mut isolated_profile = ProfileConfig::starter_for(HarnessKind::Agy);
        isolated_profile.env.insert(
            "ANTIGRAVITY_APP_DATA_DIR".into(),
            normalize_path(&agy_dir),
        );
        let isolated_files = discover_agy_usage_files(&isolated_profile);
        assert_eq!(isolated_files.len(), 2);
        assert!(isolated_files.iter().all(|f| f.path.starts_with(&agy_dir)));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
