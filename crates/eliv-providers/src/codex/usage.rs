use crate::import_util::parse_timestamp_ms;
use eliv_core::usage::UsageEvent;
use eliv_core::usage_pricing::TokenCounts;
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};

/// Model and usage can be on different lines, even across incremental index reads.
#[derive(Default)]
pub struct UsageParser {
    pub(super) model: Option<String>,
    last_total: Option<u64>,
}

pub fn is_usage_line(line: &str) -> bool {
    line.contains("\"token_count\"")
        || line.contains("\"turn_context\"")
        || line.contains("\"token_usage_record\"")
        || line.contains("\"token_usage\"")
}

impl UsageParser {
    /// Recover the previous context on append without rereading an unbounded rollout.
    pub fn resume(file: &mut std::fs::File, offset: u64) -> std::io::Result<Self> {
        let mut parser = Self::default();
        let len = offset.min(1024 * 1024);
        file.seek(SeekFrom::Start(offset - len))?;
        let mut bytes = Vec::new();
        file.take(len).read_to_end(&mut bytes)?;
        for line in String::from_utf8_lossy(&bytes)
            .lines()
            .filter(|s| is_usage_line(s))
        {
            if let Ok(v) = serde_json::from_str(line) {
                parser.observe(&v, 0, 0, false);
            }
        }
        Ok(parser)
    }

    pub fn parse(
        &mut self,
        lines: &[String],
        base: u64,
        subagent: bool,
        fallback: i64,
    ) -> Vec<UsageEvent> {
        lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| {
                if !is_usage_line(line) {
                    return None;
                }
                self.observe(
                    &serde_json::from_str(line).ok()?,
                    base + i as u64,
                    fallback,
                    subagent,
                )
            })
            .collect()
    }

    pub(super) fn observe(
        &mut self,
        v: &Value,
        line: u64,
        fallback: i64,
        subagent: bool,
    ) -> Option<UsageEvent> {
        let p = &v["payload"];
        if v["type"] == "turn_context" {
            self.model = p["model"].as_str().map(String::from);
        }
        // Recent rollouts can include both a per-response usage record and
        // a token_count snapshot. Both refer to the same thread total.
        let (info, last, cumulative) = match v["type"].as_str()? {
            "token_usage_record" | "token_usage" => (p, &p["usage"], &p["thread_token_usage"]),
            "event_msg" if p["type"] == "token_count" => {
                let info = &p["info"];
                (info, &info["last_token_usage"], &info["total_token_usage"])
            }
            _ => return None,
        };
        let total = cumulative["total_tokens"].as_u64().filter(|t| *t > 0);
        if total.is_some() && self.last_total == total {
            return None;
        }
        let input = last["input_tokens"].as_u64().unwrap_or_default();
        let cached = last["cached_input_tokens"]
            .as_u64()
            .unwrap_or_default()
            .min(input);
        let tokens = TokenCounts {
            uncached_input: input - cached,
            cache_read: cached,
            output: last["output_tokens"].as_u64().unwrap_or_default(),
            ..Default::default()
        };
        if tokens.total() == 0 {
            return None;
        }
        self.last_total = total;
        Some(UsageEvent {
            // The same response can appear in a forked thread. Only a provider
            // response ID is globally unique. Cumulative totals are file-local.
            event_key: info["response_id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .map(|id| format!("req:{id}"))
                .or_else(|| total.map(|t| format!("codex:{t}")))
                .unwrap_or_else(|| format!("line:{line}")),
            ts_ms: v["timestamp"]
                .as_str()
                .and_then(parse_timestamp_ms)
                .unwrap_or(fallback),
            model: info["model"]
                .as_str()
                .or(self.model.as_deref())
                .unwrap_or("unknown")
                .into(),
            provider_hint: None,
            tokens,
            recorded_cost_usd: None,
            is_subagent: subagent,
        })
    }
}
