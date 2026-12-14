//! Offline API-equivalent model pricing table, `Map to` alias resolution, custom price overrides,
//! and cost / prompt-cache savings estimation.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

/// USD prices per 1,000,000 tokens for a model.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ModelPrice {
    pub input_per_mtok: f64,
    pub output_per_mtok: f64,
    #[serde(default)]
    pub cache_read_per_mtok: f64,
    #[serde(default)]
    pub cache_write_5m_per_mtok: f64,
    #[serde(default)]
    pub cache_write_1h_per_mtok: f64,
}

impl ModelPrice {
    pub const fn new(
        input_per_mtok: f64,
        output_per_mtok: f64,
        cache_read_per_mtok: f64,
        cache_write_5m_per_mtok: f64,
        cache_write_1h_per_mtok: f64,
    ) -> Self {
        Self {
            input_per_mtok,
            output_per_mtok,
            cache_read_per_mtok,
            cache_write_5m_per_mtok,
            cache_write_1h_per_mtok,
        }
    }

    pub const fn free() -> Self {
        Self::new(0.0, 0.0, 0.0, 0.0, 0.0)
    }

    pub fn is_valid(&self) -> bool {
        let vals = [
            self.input_per_mtok,
            self.output_per_mtok,
            self.cache_read_per_mtok,
            self.cache_write_5m_per_mtok,
            self.cache_write_1h_per_mtok,
        ];
        vals.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 10_000.0)
    }

    /// Computes estimated API-equivalent USD cost for disjoint token buckets.
    pub fn compute_cost(&self, tokens: &TokenCounts) -> f64 {
        const MTOK: f64 = 1_000_000.0;
        let write_5m = self.cache_write_5m_per_mtok;
        let write_1h = if self.cache_write_1h_per_mtok > 0.0 || self.input_per_mtok == 0.0 {
            self.cache_write_1h_per_mtok
        } else if write_5m > 0.0 {
            write_5m
        } else {
            self.input_per_mtok
        };
        let eff_write_5m = if write_5m > 0.0 || self.input_per_mtok == 0.0 {
            write_5m
        } else {
            self.input_per_mtok
        };
        (tokens.uncached_input as f64 * self.input_per_mtok
            + tokens.cache_read as f64 * self.cache_read_per_mtok
            + tokens.cache_write_5m as f64 * eff_write_5m
            + tokens.cache_write_1h as f64 * write_1h
            + tokens.output as f64 * self.output_per_mtok)
            / MTOK
    }

    /// Computes estimated USD saved by reading prompt cache instead of paying uncached input rates.
    pub fn compute_cache_savings(&self, cache_read_tokens: u64) -> f64 {
        const MTOK: f64 = 1_000_000.0;
        let delta = (self.input_per_mtok - self.cache_read_per_mtok).max(0.0);
        cache_read_tokens as f64 * delta / MTOK
    }
}

/// Disjoint token counters for one turn or aggregated bucket.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenCounts {
    pub uncached_input: u64,
    pub cache_read: u64,
    pub cache_write_5m: u64,
    pub cache_write_1h: u64,
    pub output: u64,
}

impl TokenCounts {
    pub fn cache_write_total(&self) -> u64 {
        self.cache_write_5m.saturating_add(self.cache_write_1h)
    }

    pub fn total_prompt(&self) -> u64 {
        self.uncached_input
            .saturating_add(self.cache_read)
            .saturating_add(self.cache_write_5m)
            .saturating_add(self.cache_write_1h)
    }

    pub fn total(&self) -> u64 {
        self.total_prompt().saturating_add(self.output)
    }

    pub fn cache_hit_rate(&self) -> f64 {
        let prompt = self.total_prompt();
        if prompt == 0 {
            0.0
        } else {
            self.cache_read as f64 / prompt as f64
        }
    }

    pub fn add_assign(&mut self, other: &Self) {
        self.uncached_input = self.uncached_input.saturating_add(other.uncached_input);
        self.cache_read = self.cache_read.saturating_add(other.cache_read);
        self.cache_write_5m = self.cache_write_5m.saturating_add(other.cache_write_5m);
        self.cache_write_1h = self.cache_write_1h.saturating_add(other.cache_write_1h);
        self.output = self.output.saturating_add(other.output);
    }
}

/// One entry in ELIV's bundled offline pricing catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PricingCatalogEntry {
    pub id: String,
    pub label: String,
    pub family: String,
    pub price: ModelPrice,
}

/// Provenance of a model's estimated USD cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostSource {
    Custom,
    Recorded,
    Catalog,
    Unpriced,
}

/// Resolved pricing rule for a raw model string.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPricing {
    /// Target model after following `model_aliases` (`Map to`), or the raw model if unmapped.
    pub effective_model: String,
    /// Matched bundled catalog entry ID, when resolved through the built-in catalog.
    pub catalog_id: Option<String>,
    /// True when the user configured a custom price or explicit alias for this model.
    pub is_user_override: bool,
    pub price: Option<ModelPrice>,
    pub source: CostSource,
}

/// Pricing output for a token bucket.
#[derive(Debug, Clone, PartialEq)]
pub struct CostEstimate {
    pub cost_usd: Option<f64>,
    pub cache_savings_usd: f64,
    pub source: CostSource,
    pub effective_model: String,
    pub catalog_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ModelPricesFile {
    #[allow(dead_code)]
    schema_version: u32,
    #[allow(dead_code)]
    updated_at: String,
    models: Vec<CatalogSpec>,
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogSpec {
    id: String,
    label: String,
    family: String,
    prefixes: Vec<String>,
    price: ModelPrice,
}

const BUNDLED_MODEL_PRICES_JSON: &str = include_str!("../data/model_prices.json");

fn catalog_specs() -> &'static [CatalogSpec] {
    static CATALOG: OnceLock<Vec<CatalogSpec>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let parsed: ModelPricesFile = serde_json::from_str(BUNDLED_MODEL_PRICES_JSON)
            .expect("bundled data/model_prices.json must be valid JSON");
        parsed.models
    })
}

/// Returns ELIV's repo-bundled offline pricing catalog for UI display and `Map to` target pickers.
pub fn bundled_pricing_catalog() -> Vec<PricingCatalogEntry> {
    catalog_specs()
        .iter()
        .map(|spec| PricingCatalogEntry {
            id: spec.id.clone(),
            label: spec.label.clone(),
            family: spec.family.clone(),
            price: spec.price,
        })
        .collect()
}

/// Canonicalizes dots between ASCII digits into dashes (e.g. `claude-fable-5.2` -> `claude-fable-5-2`,
/// `qwen3.8-flash` -> `qwen3-8-flash`, `gpt-5.4` -> `gpt-5-4`) so version separator variations match cleanly.
fn canonicalize_version_dots(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    for (i, ch) in input.char_indices() {
        if ch == '.'
            && i > 0
            && i + 1 < bytes.len()
            && bytes[i - 1].is_ascii_digit()
            && bytes[i + 1].is_ascii_digit()
        {
            out.push('-');
        } else {
            out.push(ch);
        }
    }
    out
}

fn normalize_model_base(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_provider = trimmed.rsplit_once('/').map_or(trimmed, |(_, rhs)| rhs);
    let mut norm = without_provider.to_ascii_lowercase();
    for cloud_prefix in [
        "us.anthropic.",
        "eu.anthropic.",
        "ap.anthropic.",
        "global.anthropic.",
        "anthropic.",
        "us.meta.",
        "amazon.",
    ] {
        if let Some(rest) = norm.strip_prefix(cloud_prefix) {
            norm = rest.to_string();
            break;
        }
    }
    for tag in ["[1m]", "[200k]", "[256k]", "[128k]", ":thinking", ":exacto", ":nitro", ":floor"] {
        if let Some(base) = norm.strip_suffix(tag)
            && !base.is_empty()
        {
            norm = base.trim_end().to_string();
        }
    }
    canonicalize_version_dots(&norm)
}

fn strip_effort_suffix(norm: &str) -> Option<String> {
    for suffix in ["-xhigh", "-high", "-medium", "-med", "-low", "-minimal", "-max", "-thinking"] {
        if let Some(base) = norm.strip_suffix(suffix)
            && !base.is_empty()
        {
            return Some(base.to_string());
        }
    }
    None
}

/// Normalizes a model identifier for catalog lookup (strips provider/cloud prefixes, `[1m]` context tags,
/// routing/effort suffixes such as `-high` / `-xhigh`, and unifies `.` vs `-` in version numbers).
pub fn normalize_model_for_lookup(raw: &str) -> String {
    let base = normalize_model_base(raw);
    strip_effort_suffix(&base).unwrap_or(base)
}

const DISALLOWED_PREFIX_TIERS: &[&str] = &[
    "pro", "ultra", "max", "mini", "nano", "lite", "flash", "fast", "turbo", "coder", "reasoner",
    "omni", "audio", "image", "realtime", "codex",
];

/// Guards prefix matching so a bare older prefix (e.g. `claude-opus-4` or `o3`) never silently
/// matches an unknown newer minor version (`claude-opus-4-9`) or a different pricing tier (`o3-pro`).
fn is_valid_prefix_rest(rest: &str) -> bool {
    let Some(first) = rest.chars().next() else {
        return true;
    };
    if !matches!(first, '-' | '.' | '@' | ':') {
        return false;
    }
    let after = &rest[first.len_utf8()..];
    let token = after
        .split(['-', '.', '@', ':'])
        .next()
        .unwrap_or("");
    if token.is_empty() {
        return false;
    }
    // Reject 1..=3 digit minor/patch version numbers (e.g. `-9`, `-1`, `-10`), while allowing
    // 4+ digit year/date snapshots (`-20250805`, `-2025-08-07`, `@20260501`).
    if token.len() <= 3 && token.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    !DISALLOWED_PREFIX_TIERS.contains(&token)
}

fn match_catalog_normalized(norm: &str) -> Option<&'static CatalogSpec> {
    if norm.is_empty() {
        return None;
    }
    let specs = catalog_specs();
    if let Some(exact) = specs
        .iter()
        .find(|spec| spec.id == norm || canonicalize_version_dots(&spec.id) == norm)
    {
        return Some(exact);
    }
    let mut best: Option<(&'static CatalogSpec, usize)> = None;
    for spec in specs {
        for prefix in &spec.prefixes {
            let p = canonicalize_version_dots(prefix);
            let matched = norm == p
                || norm
                    .strip_prefix(&p)
                    .is_some_and(is_valid_prefix_rest);
            if matched && best.is_none_or(|(_, len)| p.len() > len) {
                best = Some((spec, p.len()));
            }
        }
    }
    best.map(|(spec, _)| spec)
}

fn match_catalog(model: &str) -> Option<&'static CatalogSpec> {
    let trimmed = model.trim();
    if trimmed.to_ascii_lowercase().ends_with(":free") {
        return catalog_specs().iter().find(|spec| spec.id == "free");
    }
    let full = normalize_model_base(trimmed);
    if let Some(spec) = match_catalog_normalized(&full) {
        return Some(spec);
    }
    strip_effort_suffix(&full).and_then(|stripped| match_catalog_normalized(&stripped))
}

/// Follows user-configured `Map to` aliases with cycle protection (max depth 8).
pub fn resolve_alias<'a>(raw_model: &'a str, aliases: &'a BTreeMap<String, String>) -> String {
    let mut current = raw_model.trim();
    let mut visited = HashSet::new();
    for _ in 0..8 {
        if !visited.insert(current.to_ascii_lowercase()) {
            break;
        }
        let next = aliases.get(current).or_else(|| {
            aliases
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(current))
                .map(|(_, v)| v)
        });
        match next.map(String::as_str).map(str::trim).filter(|s| !s.is_empty()) {
            Some(target) => current = target,
            None => break,
        }
    }
    current.to_string()
}

fn find_custom_price(model: &str, custom_prices: &BTreeMap<String, ModelPrice>) -> Option<ModelPrice> {
    custom_prices.get(model).copied().or_else(|| {
        custom_prices
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(model))
            .map(|(_, v)| *v)
    })
}

/// Resolves the pricing rule for `raw_model` given user overrides and aliases.
pub fn resolve_model_pricing(
    raw_model: &str,
    custom_prices: &BTreeMap<String, ModelPrice>,
    aliases: &BTreeMap<String, String>,
) -> ResolvedPricing {
    let effective_model = resolve_alias(raw_model, aliases);
    let was_aliased = !effective_model.eq_ignore_ascii_case(raw_model.trim());

    if let Some(price) = find_custom_price(raw_model.trim(), custom_prices) {
        return ResolvedPricing {
            effective_model,
            catalog_id: None,
            is_user_override: true,
            price: Some(price),
            source: CostSource::Custom,
        };
    }
    if was_aliased && let Some(price) = find_custom_price(&effective_model, custom_prices) {
        return ResolvedPricing {
            effective_model,
            catalog_id: None,
            is_user_override: true,
            price: Some(price),
            source: CostSource::Custom,
        };
    }
    if let Some(spec) = match_catalog(&effective_model) {
        return ResolvedPricing {
            effective_model,
            catalog_id: Some(spec.id.to_string()),
            is_user_override: was_aliased,
            price: Some(spec.price),
            source: if was_aliased {
                CostSource::Custom
            } else {
                CostSource::Catalog
            },
        };
    }
    ResolvedPricing {
        effective_model,
        catalog_id: None,
        is_user_override: false,
        price: None,
        source: CostSource::Unpriced,
    }
}

/// Computes cost and prompt-cache savings for a token bucket, respecting user overrides first,
/// then native provider-recorded costs (including recorded `$0` from local/self-hosted Pi endpoints),
/// then the repo-bundled catalog.
pub fn estimate_cost(
    tokens: &TokenCounts,
    recorded_cost_usd: Option<f64>,
    pricing: &ResolvedPricing,
) -> CostEstimate {
    let recorded = recorded_cost_usd.filter(|v| v.is_finite() && *v >= 0.0);
    if pricing.is_user_override
        && let Some(price) = pricing.price
    {
        return CostEstimate {
            cost_usd: Some(price.compute_cost(tokens)),
            cache_savings_usd: price.compute_cache_savings(tokens.cache_read),
            source: CostSource::Custom,
            effective_model: pricing.effective_model.clone(),
            catalog_id: pricing.catalog_id.clone(),
        };
    }
    if let Some(cost) = recorded {
        let savings = if cost > 0.0 {
            pricing
                .price
                .map(|p| p.compute_cache_savings(tokens.cache_read))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        return CostEstimate {
            cost_usd: Some(cost),
            cache_savings_usd: savings,
            source: CostSource::Recorded,
            effective_model: pricing.effective_model.clone(),
            catalog_id: pricing.catalog_id.clone(),
        };
    }
    if let Some(price) = pricing.price {
        return CostEstimate {
            cost_usd: Some(price.compute_cost(tokens)),
            cache_savings_usd: price.compute_cache_savings(tokens.cache_read),
            source: CostSource::Catalog,
            effective_model: pricing.effective_model.clone(),
            catalog_id: pricing.catalog_id.clone(),
        };
    }
    CostEstimate {
        cost_usd: None,
        cache_savings_usd: 0.0,
        source: CostSource::Unpriced,
        effective_model: pricing.effective_model.clone(),
        catalog_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_json_catalog_is_valid_and_has_unique_ids() {
        let catalog = bundled_pricing_catalog();
        assert!(catalog.len() >= 30);
        let mut ids = HashSet::new();
        for entry in &catalog {
            assert!(ids.insert(entry.id.clone()), "duplicate id {}", entry.id);
            assert!(entry.price.is_valid(), "invalid price for {}", entry.id);
        }
    }

    #[test]
    fn codex_standard_rates_match_each_model_and_keep_tiers_separate() {
        let lookup = |id| resolve_model_pricing(id, &BTreeMap::new(), &BTreeMap::new());
        for (model, input, cached, output) in [
            ("gpt-6.3-astra", 8.0, 0.4, 40.0),
            ("gpt-6.2-sol", 2.0, 0.1, 10.0),
            ("gpt-6.2-astra", 8.0, 0.4, 40.0),
            ("gpt-6-astra", 10.0, 1.0, 50.0),
            ("gpt-6.1-sol", 2.0, 0.1, 10.0),
            ("gpt-6.1-terra", 1.0, 0.05, 5.0),
            ("gpt-6-sol", 2.0, 0.2, 10.0),
            ("gpt-6-luna", 0.1, 0.01, 0.5),
            ("gpt-5.6-sol", 5.0, 0.5, 30.0),
            ("gpt-5.6-terra", 2.0, 0.2, 12.0),
            ("gpt-5.6-luna", 0.2, 0.02, 1.2),
            ("gpt-5.5", 5.0, 0.5, 30.0),
            ("gpt-5.4-mini", 0.75, 0.075, 4.5),
            ("gpt-5.4-nano", 0.2, 0.02, 1.25),
        ] {
            let resolved = lookup(model);
            assert_eq!(resolved.catalog_id.as_deref(), Some(model));
            let price = resolved.price.expect("standard price");
            assert_eq!(
                (price.input_per_mtok, price.cache_read_per_mtok, price.output_per_mtok),
                (input, cached, output),
                "{model}"
            );
        }
        for name in ["openai/gpt-6.2-sol-high", "gpt-6-2-sol-2026-12-01"] {
            assert_eq!(lookup(name).catalog_id.as_deref(), Some("gpt-6.2-sol"));
        }
        for name in ["gpt-6.4-astra", "gpt-6.2-sol-mini", "gpt-5.6", "gpt-5.5-pro"] {
            assert_eq!(lookup(name).source, CostSource::Unpriced, "{name}");
        }
    }

    #[test]
    fn matches_claude_gemini_openai_qwen_families_and_leaves_unknown_unpriced() {
        let prices = BTreeMap::new();
        let aliases = BTreeMap::new();

        let opus55 = resolve_model_pricing("claude-opus-5-5", &prices, &aliases);
        assert_eq!(opus55.catalog_id.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(opus55.source, CostSource::Catalog);

        let opus5 = resolve_model_pricing("claude-opus-5", &prices, &aliases);
        assert_eq!(opus5.catalog_id.as_deref(), Some("claude-opus-5"));

        for m in ["claude-opus-4-7", "claude-opus-4-8"] {
            let p = resolve_model_pricing(m, &prices, &aliases);
            assert_eq!(p.catalog_id.as_deref(), Some("claude-opus-5"), "{m}");
            assert_eq!(p.price.unwrap().input_per_mtok, 5.0);
        }
        // Unknown newer minor version must NOT silently inherit Opus 4 ($15/$75).
        assert_eq!(
            resolve_model_pricing("claude-opus-4-9", &prices, &aliases).source,
            CostSource::Unpriced
        );
        assert_eq!(
            resolve_model_pricing("claude-fable-5-3", &prices, &aliases).source,
            CostSource::Unpriced
        );

        let fable52 = resolve_model_pricing("claude-fable-5-2", &prices, &aliases);
        assert_eq!(fable52.catalog_id.as_deref(), Some("claude-fable-5-2"));
        assert_eq!(fable52.price.unwrap().input_per_mtok, 8.0);
        assert_eq!(fable52.price.unwrap().cache_read_per_mtok, 0.2);

        let fable52_dot = resolve_model_pricing("us.anthropic.claude-fable-5.2-20261101", &prices, &aliases);
        assert_eq!(fable52_dot.catalog_id.as_deref(), Some("claude-fable-5-2"));

        let fable51 = resolve_model_pricing("claude-fable-5-1", &prices, &aliases);
        assert_eq!(fable51.catalog_id.as_deref(), Some("claude-fable-5-1"));
        assert_eq!(fable51.price.unwrap().cache_read_per_mtok, 0.25);

        let fable5 = resolve_model_pricing("claude-fable-5", &prices, &aliases);
        assert_eq!(fable5.catalog_id.as_deref(), Some("claude-fable-5"));
        assert_eq!(fable5.price.unwrap().cache_read_per_mtok, 1.0);

        let mythos52 = resolve_model_pricing("claude-mythos-5-2", &prices, &aliases);
        assert_eq!(mythos52.catalog_id.as_deref(), Some("claude-mythos-5-2"));

        let mythos51 = resolve_model_pricing("claude-mythos-5-1", &prices, &aliases);
        assert_eq!(mythos51.catalog_id.as_deref(), Some("claude-mythos-5-1"));
        assert_eq!(mythos51.price.unwrap().cache_read_per_mtok, 0.25);

        let mythos5 = resolve_model_pricing("claude-mythos-5", &prices, &aliases);
        assert_eq!(mythos5.catalog_id.as_deref(), Some("claude-mythos-5"));
        assert_eq!(mythos5.price.unwrap().cache_read_per_mtok, 1.0);

        let opus41 = resolve_model_pricing("anthropic/claude-opus-4-1-20250805", &prices, &aliases);
        assert_eq!(opus41.catalog_id.as_deref(), Some("claude-opus-4"));

        let sonnet55 = resolve_model_pricing("claude-sonnet-5-5[1m]", &prices, &aliases);
        assert_eq!(sonnet55.catalog_id.as_deref(), Some("claude-sonnet-5-5"));
        assert_eq!(sonnet55.price.unwrap().cache_read_per_mtok, 0.1);

        let sonnet5 = resolve_model_pricing("claude-sonnet-5", &prices, &aliases);
        assert_eq!(sonnet5.catalog_id.as_deref(), Some("claude-sonnet-5"));
        assert_eq!(sonnet5.price.unwrap().input_per_mtok, 2.0);
        assert_eq!(sonnet5.price.unwrap().cache_read_per_mtok, 0.2);

        let haiku = resolve_model_pricing("claude-haiku-5-5", &prices, &aliases);
        assert_eq!(haiku.catalog_id.as_deref(), Some("claude-haiku-5-5"));

        for variant in ["gemini-4-neon-xhigh", "gemini-4-neon-high", "gemini-4-neon-low"] {
            let neon = resolve_model_pricing(variant, &prices, &aliases);
            assert_eq!(neon.catalog_id.as_deref(), Some("gemini-4-neon"), "{variant}");
            assert_eq!(neon.source, CostSource::Catalog);
        }

        let gem = resolve_model_pricing("gemini-2.5-pro-high", &prices, &aliases);
        assert_eq!(gem.catalog_id.as_deref(), Some("gemini-2.5-pro"));

        let qwen_flash = resolve_model_pricing("qwen3.8-flash-next", &prices, &aliases);
        assert_eq!(qwen_flash.catalog_id.as_deref(), Some("qwen3.8-flash"));

        let qwen_max = resolve_model_pricing("qwen3.8-max", &prices, &aliases);
        assert_eq!(qwen_max.catalog_id.as_deref(), Some("qwen3.8-max"));
        assert_eq!(qwen_max.price.unwrap().input_per_mtok, 2.0);

        let o3_pro = resolve_model_pricing("o3-pro", &prices, &aliases);
        assert_eq!(o3_pro.catalog_id.as_deref(), Some("o3-pro"));
        assert_eq!(o3_pro.price.unwrap().input_per_mtok, 20.0);

        let o3 = resolve_model_pricing("o3", &prices, &aliases);
        assert_eq!(o3.catalog_id.as_deref(), Some("o3"));
        assert_eq!(o3.price.unwrap().input_per_mtok, 2.0);

        let free_model = resolve_model_pricing("deepseek/deepseek-r1:free", &prices, &aliases);
        assert_eq!(free_model.catalog_id.as_deref(), Some("free"));
        assert_eq!(free_model.price.unwrap(), ModelPrice::free());

        let gpt54 = resolve_model_pricing("gpt-5.4", &prices, &aliases);
        assert_eq!(gpt54.catalog_id.as_deref(), Some("gpt-5.4"));

        let unknown = resolve_model_pricing("custom-internal-model-v1", &prices, &aliases);
        assert_eq!(unknown.source, CostSource::Unpriced);
        assert!(unknown.price.is_none());
    }

    #[test]
    fn preserves_recorded_zero_cost_from_local_providers() {
        let prices = BTreeMap::new();
        let aliases = BTreeMap::new();
        let pricing = resolve_model_pricing("qwen3.8-flash-next", &prices, &aliases);
        let tokens = TokenCounts {
            uncached_input: 1_000_000,
            cache_read: 500_000,
            output: 200_000,
            ..Default::default()
        };
        let est = estimate_cost(&tokens, Some(0.0), &pricing);
        assert_eq!(est.source, CostSource::Recorded);
        assert_eq!(est.cost_usd, Some(0.0));
        assert_eq!(est.cache_savings_usd, 0.0);
    }

    #[test]
    fn computes_distinct_5m_and_1h_cache_write_costs_and_cache_savings() {
        let prices = BTreeMap::new();
        let aliases = BTreeMap::new();
        let pricing = resolve_model_pricing("claude-opus-5-5", &prices, &aliases);
        let tokens = TokenCounts {
            uncached_input: 1_000_000,
            cache_read: 2_000_000,
            cache_write_5m: 1_000_000,
            cache_write_1h: 1_000_000,
            output: 1_000_000,
        };
        let est = estimate_cost(&tokens, None, &pricing);
        // 4.0 + (2 * 0.2) + 5.0 + 8.0 + 20.0 = 37.40
        assert!((est.cost_usd.unwrap() - 37.40).abs() < 1e-6);
        // Cache savings: 2M * (4.0 - 0.2) = 7.60
        assert!((est.cache_savings_usd - 7.60).abs() < 1e-6);
    }

    #[test]
    fn alias_and_custom_price_precedence_with_cycle_guard() {
        let mut aliases = BTreeMap::new();
        aliases.insert("my-preview-model".to_string(), "gemini-3-pro".to_string());
        aliases.insert("loop-a".to_string(), "loop-b".to_string());
        aliases.insert("loop-b".to_string(), "loop-a".to_string());

        let prices = BTreeMap::new();
        let mapped = resolve_model_pricing("my-preview-model", &prices, &aliases);
        assert_eq!(mapped.effective_model, "gemini-3-pro");
        assert_eq!(mapped.catalog_id.as_deref(), Some("gemini-3-pro"));
        assert!(mapped.is_user_override);

        // Cycle terminates safely as unpriced.
        let cyclic = resolve_model_pricing("loop-a", &prices, &aliases);
        assert_eq!(cyclic.source, CostSource::Unpriced);

        // Pi recorded cost wins over catalog when no user override exists, but loses to user override.
        let plain = resolve_model_pricing("gpt-5", &prices, &BTreeMap::new());
        let tokens = TokenCounts {
            uncached_input: 1_000_000,
            output: 0,
            ..Default::default()
        };
        let rec = estimate_cost(&tokens, Some(0.42), &plain);
        assert_eq!(rec.source, CostSource::Recorded);
        assert!((rec.cost_usd.unwrap() - 0.42).abs() < 1e-9);

        let mut custom = BTreeMap::new();
        custom.insert("gpt-5".to_string(), ModelPrice::new(9.0, 18.0, 0.9, 9.0, 9.0));
        let overridden = resolve_model_pricing("gpt-5", &custom, &BTreeMap::new());
        let est = estimate_cost(&tokens, Some(0.42), &overridden);
        assert_eq!(est.source, CostSource::Custom);
        assert!((est.cost_usd.unwrap() - 9.0).abs() < 1e-9);
    }
}
