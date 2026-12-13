use super::UsageParser;
use crate::util::{
    compaction_item, extract_plain_content, push_or_merge_assistant, summarize_tool_args,
    truncate_output,
};
use eliv_core::HarnessKind;
use eliv_core::transcript::{
    TranscriptBlock as Block, TranscriptDocument, TranscriptItem, TranscriptRole as Role,
};
use serde_json::Value;

pub(super) fn user_text(row: &Value) -> Option<String> {
    // The model input also contains AGENTS.md, environment context and injected
    // instructions as role=user. Only the UI event denotes a real prompt.
    let p = &row["payload"];
    if row["type"] != "event_msg" {
        return None;
    }
    let text = match p["type"].as_str()? {
        "user_message" => p["message"].as_str()?.trim().to_owned(),
        "item_completed" if p["item"]["type"] == "UserMessage" => {
            extract_plain_content(p["item"].get("content"))
        }
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

fn response(p: &Value) -> Option<Block> {
    match p["type"].as_str()? {
        "message" if p["role"] == "assistant" => {
            let text = extract_plain_content(p.get("content"));
            (!text.is_empty()).then_some(Block::Text { text })
        }
        "reasoning" => {
            let text = extract_plain_content(p.get("summary"));
            (!text.is_empty()).then_some(Block::Thinking { text })
        }
        "function_call" | "custom_tool_call" | "web_search_call" => {
            let name = p["name"].as_str().unwrap_or("web_search").to_string();
            let args = match p.get("arguments") {
                Some(Value::String(s)) => {
                    serde_json::from_str(s).unwrap_or_else(|_| Value::String(s.clone()))
                }
                Some(v) => v.clone(),
                None => p
                    .get("action")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!({"input": p["input"]})),
            };
            let summary = summarize_tool_args(&name, &args)
                .or_else(|| args["cmd"].as_str().map(|s| s.chars().take(80).collect()));
            Some(Block::ToolCall {
                id: p["call_id"].as_str().map(String::from),
                name,
                summary,
                args,
            })
        }
        "function_call_output" | "custom_tool_call_output" => {
            let raw = extract_plain_content(p.get("output"));
            let (output, truncated) = truncate_output(&raw);
            let is_error = raw
                .lines()
                .find_map(|l| l.strip_prefix("Process exited with code "))
                .is_some_and(|code| code.trim() != "0");
            Some(Block::ToolResult {
                call_id: p["call_id"].as_str().map(String::from),
                name: None,
                output,
                is_error,
                truncated,
            })
        }
        _ => None,
    }
}

fn completed_compaction(row: &Value) -> bool {
    let payload = &row["payload"];
    row["type"] == "event_msg"
        && (payload["type"] == "context_compacted"
            || (payload["type"] == "item_completed"
                && payload["item"]["type"] == "ContextCompaction"))
}

pub(super) fn parse(session: &str, native: Option<String>, lines: &[String]) -> TranscriptDocument {
    let mut doc = TranscriptDocument::empty(session.to_owned(), HarnessKind::Codex, native);
    let mut usage = UsageParser::default();
    for (n, line) in lines.iter().enumerate() {
        if line.contains("data:image/") && line.len() > 256 * 1024 {
            continue;
        }
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let p = &row["payload"];
        if let Some(sample) = usage.observe(&row, n as u64, 0, false) {
            doc.total_input_tokens = doc
                .total_input_tokens
                .saturating_add(sample.tokens.total_prompt());
            doc.total_cache_read_tokens = doc
                .total_cache_read_tokens
                .saturating_add(sample.tokens.cache_read);
            doc.total_output_tokens = doc.total_output_tokens.saturating_add(sample.tokens.output);
        }
        let id = format!("codex-{n}");
        let timestamp = row["timestamp"].as_str().map(String::from);
        if let Some(text) = user_text(&row) {
            doc.items.push(TranscriptItem {
                id,
                timestamp,
                role: Role::User,
                model: None,
                blocks: vec![Block::Text { text }],
            });
        } else if row["type"] == "response_item" {
            if let Some(block) = response(p) {
                push_or_merge_assistant(
                    &mut doc.items,
                    id,
                    timestamp,
                    usage.model.clone(),
                    vec![block],
                );
            }
        } else if row["type"] == "compacted" || completed_compaction(&row) {
            // A paginated rollout echoes the boundary after the (potentially huge)
            // replacement history. A tail read may contain just the small completion.
            if row["type"] == "event_msg"
                && doc.items.last().is_some_and(|item| {
                    matches!(item.blocks.first(), Some(Block::Compaction { .. }))
                })
            {
                continue;
            }
            doc.items.push(compaction_item(
                id,
                timestamp,
                Block::Compaction {
                    summary: p["message"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(String::from),
                    trigger: None,
                    tokens_before: None,
                    tokens_after: None,
                },
            ));
        } else if row["type"] == "event_msg"
            && matches!(p["type"].as_str(), Some("turn_aborted" | "error"))
        {
            let text = p["message"]
                .as_str()
                .unwrap_or("Turn interrupted")
                .to_owned();
            doc.items.push(TranscriptItem {
                id,
                timestamp,
                role: Role::System,
                model: None,
                blocks: vec![Block::Notice { text }],
            });
        }
    }
    doc.model = usage.model;
    doc.total_items = doc.items.len();
    doc
}
