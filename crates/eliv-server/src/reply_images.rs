//! A live terminal may receive only image captions. Read a bounded tail for the
//! active session, leaving Markdown parsing to the same renderer as Transcript.
use crate::{routes::ApiError, state::AppState};
use axum::Json;
use axum::extract::{Path, State};
use eliv_core::{HarnessKind, TranscriptBlock, TranscriptItem, TranscriptRole};
use std::sync::Arc;

const TAIL_BYTES: u64 = 512 * 1024;
const MARKDOWN_BYTES: usize = 64 * 1024;

pub(crate) async fn reply_images(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<Vec<String>>, ApiError> {
    let session = state
        .db
        .get_session(&id)
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("Session not found"))?;
    if session.harness == HarnessKind::Shell {
        return Ok(Json(Vec::new()));
    }
    let profile = state.profile_config(&session.profile_name);
    let blocks = tokio::task::spawn_blocking(move || {
        let path = eliv_providers::resolve_transcript_path(&session, profile.as_ref())?;
        let len = path.metadata().ok()?.len();
        let lines =
            crate::compaction::read_lines_from(&path, len.saturating_sub(TAIL_BYTES), TAIL_BYTES)?;
        if !lines.iter().any(|line| line.contains("![")) {
            return None;
        }
        let doc = eliv_providers::provider_for(session.harness).parse_transcript_lines(
            &session.id,
            session.native_session_id,
            &lines,
        );
        Some(image_markdown(doc.items))
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(blocks.unwrap_or_default()))
}

// Never send tool results, reasoning, or an earlier answer across a prompt boundary.
// Keep whole blocks so code fences and reference definitions retain their meaning.
fn image_markdown(items: Vec<TranscriptItem>) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut remaining = MARKDOWN_BYTES;
    for item in items.into_iter().rev() {
        if item.role == TranscriptRole::User
            || item
                .blocks
                .iter()
                .any(|b| matches!(b, TranscriptBlock::Compaction { .. }))
        {
            break;
        }
        if item.role != TranscriptRole::Assistant {
            continue;
        }
        for block in item.blocks.into_iter().rev() {
            if let TranscriptBlock::Text { text } = block
                && text.contains("![")
                && text.len() <= remaining
            {
                remaining -= text.len();
                blocks.push(text);
            }
        }
    }
    blocks.reverse();
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(lines: &[&str]) -> Vec<String> {
        let lines: Vec<_> = lines.iter().map(|s| s.to_string()).collect();
        let doc = eliv_providers::provider_for(HarnessKind::Codex)
            .parse_transcript_lines("sample", None, &lines);
        image_markdown(doc.items)
    }

    const IMAGE: &str = r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"![First](C:/shots/one.png)"}]}}"#;
    const USER: &str =
        r#"{"type":"event_msg","payload":{"type":"user_message","message":"![User](input.png)"}}"#;

    #[test]
    fn only_latest_assistant_prose_supplies_images() {
        let results = collect(&[
            IMAGE,
            USER,
            r#"{"type":"response_item","payload":{"type":"function_call_output","output":"![Output](tool.png)"}}"#,
            r#"{"type":"response_item","payload":{"type":"reasoning","summary":"![Reason](private.png)"}}"#,
            IMAGE,
            r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"![Second][x]\n\n[x]: two.png"}]}}"#,
        ]);
        assert_eq!(
            results,
            ["![First](C:/shots/one.png)", "![Second][x]\n\n[x]: two.png"]
        );
        assert!(collect(&[IMAGE, USER]).is_empty());
        assert!(collect(&[IMAGE, r#"{"type":"compacted","payload":{}}"#]).is_empty());
    }

    #[test]
    fn drops_oversized_blocks_without_splitting_markdown() {
        let huge = IMAGE.replace("First", &"x".repeat(MARKDOWN_BYTES));
        assert_eq!(collect(&[&huge, IMAGE]), ["![First](C:/shots/one.png)"]);
    }
}
