//! Local Codex model discovery from `$CODEX_HOME/models_cache.json`.
use eliv_core::preferences::ModelChoice;
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_MODELS_CACHE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_MODELS: usize = 64;

#[derive(Deserialize)]
struct ModelsCache {
    #[serde(default)]
    models: Vec<CachedModel>,
}

#[derive(Deserialize)]
struct CachedModel {
    #[serde(default)]
    slug: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    visibility: Option<String>,
}

/// Reads visible models from `<codex_home>/models_cache.json` without network access.
pub fn cached_models(home: &Path) -> Vec<ModelChoice> {
    let path = home.join("models_cache.json");
    let Ok(meta) = fs::metadata(&path) else {
        return Vec::new();
    };
    if !meta.is_file() || meta.len() > MAX_MODELS_CACHE_BYTES {
        return Vec::new();
    }
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<ModelsCache>(&raw) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in parsed.models {
        if out.len() >= MAX_MODELS {
            break;
        }
        if !item
            .visibility
            .as_deref()
            .is_none_or(|v| v.eq_ignore_ascii_case("list"))
        {
            continue;
        }
        let slug = item.slug.trim();
        if slug.is_empty() || !seen.insert(slug.to_ascii_lowercase()) {
            continue;
        }
        let label = item
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(slug)
            .to_string();
        let detail = (!label.eq_ignore_ascii_case(slug)).then(|| slug.to_string());
        out.push(ModelChoice {
            value: slug.to_string(),
            label,
            detail,
        });
    }
    out
}

/// Merges visible cached models across one or more `CODEX_HOME` directories, preserving first-seen order.
pub fn discover_models_for_homes(homes: &[PathBuf]) -> Vec<ModelChoice> {
    let mut seen_homes = HashSet::new();
    let mut seen_slugs = HashSet::new();
    let mut out = Vec::new();
    for home in homes {
        let mut key = eliv_core::config::normalize_path(home);
        if cfg!(windows) {
            key.make_ascii_lowercase();
        }
        if !seen_homes.insert(key) {
            continue;
        }
        for choice in cached_models(home) {
            if out.len() >= MAX_MODELS {
                return out;
            }
            if seen_slugs.insert(choice.value.to_ascii_lowercase()) {
                out.push(choice);
            }
        }
    }
    out
}
