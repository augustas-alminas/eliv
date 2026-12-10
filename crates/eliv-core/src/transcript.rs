use crate::types::HarnessKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TranscriptRole {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TranscriptBlock {
    Text {
        text: String,
    },
    Thinking {
        text: String,
    },
    ToolCall {
        id: Option<String>,
        name: String,
        summary: Option<String>,
        args: Value,
    },
    ToolResult {
        call_id: Option<String>,
        name: Option<String>,
        output: String,
        is_error: bool,
        truncated: bool,
    },
    Notice {
        text: String,
    },
    /// A command the user ran in the harness itself (`/model`, `/compact`), not a prompt for the model.
    Command {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<String>,
    },
    /// The harness compacted the conversation here. Every provider maps its own marker onto this block, and
    /// [`compaction_tail`] reads it back, so nothing else in ELIV knows a harness's compaction format.
    Compaction {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// `manual` or `auto`, when the harness says which.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trigger: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens_before: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens_after: Option<u64>,
    },
}

/// How the end of a transcript stands relative to its last compaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompactionTail {
    /// The last thing that happened was a compaction: nothing was asked or answered after it.
    Compacted { timestamp: Option<String> },
    /// A prompt or a reply came after the last compaction, or there was none.
    Continued,
    /// The items hold neither a compaction nor a turn (the caller read too short a tail).
    Unknown,
}

/// Reads items newest first until it meets a compaction or a turn. A user item made only of harness commands is not
/// a turn: `/compact` itself is logged after the compaction it caused.
pub fn compaction_tail(items: &[TranscriptItem]) -> CompactionTail {
    for item in items.iter().rev() {
        if item
            .blocks
            .iter()
            .any(|b| matches!(b, TranscriptBlock::Compaction { .. }))
        {
            return CompactionTail::Compacted {
                timestamp: item.timestamp.clone(),
            };
        }
        let is_turn = match item.role {
            TranscriptRole::Assistant => true,
            TranscriptRole::User => item
                .blocks
                .iter()
                .any(|b| !matches!(b, TranscriptBlock::Command { .. })),
            TranscriptRole::System => false,
        };
        if is_turn {
            return CompactionTail::Continued;
        }
    }
    CompactionTail::Unknown
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptItem {
    pub id: String,
    pub role: TranscriptRole,
    pub timestamp: Option<String>,
    pub model: Option<String>,
    pub blocks: Vec<TranscriptBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptDocument {
    pub session_id: String,
    pub harness: HarnessKind,
    pub native_session_id: Option<String>,
    pub source_path: Option<String>,
    pub model: Option<String>,
    pub suggested_title: Option<String>,
    /// True when `suggested_title` came from an explicit in-harness rename (Claude `custom-title`, Pi `session_info`)
    /// rather than a harness auto-summary (Claude `ai-title`). Not serialized over HTTP.
    #[serde(skip)]
    pub suggested_title_is_custom: bool,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    #[serde(default)]
    pub total_cache_read_tokens: u64,
    #[serde(default)]
    pub total_cache_write_tokens: u64,
    pub total_items: usize,
    pub start_index: usize,
    pub has_more: bool,
    /// The item a window was opened at (an index into the whole transcript), when it was opened at a line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_index: Option<usize>,
    pub items: Vec<TranscriptItem>,
}

/// The transcript line an item starts at. Every provider ends its item IDs in that line's index (`cl-12`,
/// `agy-tr-7`), which is how a search hit finds its item again, and how a slice parsed from the middle of a file is
/// placed in the whole.
pub fn item_line(id: &str) -> Option<usize> {
    id.rsplit('-').next()?.parse().ok()
}

impl TranscriptDocument {
    pub fn empty(
        session_id: String,
        harness: HarnessKind,
        native_session_id: Option<String>,
    ) -> Self {
        Self {
            session_id,
            harness,
            native_session_id,
            source_path: None,
            model: None,
            suggested_title: None,
            suggested_title_is_custom: false,
            total_input_tokens: 0,
            total_output_tokens: 0,
            total_cache_read_tokens: 0,
            total_cache_write_tokens: 0,
            total_items: 0,
            start_index: 0,
            has_more: false,
            anchor_index: None,
            items: Vec::new(),
        }
    }

    /// Returns a paginated slice of turns ending at `before` (exclusive), keeping newest `limit` turns.
    pub fn window(&self, limit: usize, before: Option<usize>) -> Self {
        let total = self.items.len();
        let end = before.map(|b| b.min(total)).unwrap_or(total);
        let take = limit.clamp(1, 200);
        self.slice(end.saturating_sub(take), end, None)
    }

    /// Up to `limit` turns starting at `after` (inclusive), for reading on from a window opened mid-transcript.
    pub fn window_from(&self, limit: usize, after: usize) -> Self {
        let start = after.min(self.items.len());
        let end = (start + limit.clamp(1, 200)).min(self.items.len());
        self.slice(start, end, None)
    }

    /// A window opened at the item that holds `line` (the last item starting at or before it), with a few turns of
    /// context above it.
    pub fn window_at_line(&self, limit: usize, line: usize) -> Self {
        let anchor = self
            .items
            .iter()
            .rposition(|item| item_line(&item.id).is_some_and(|l| l <= line))
            .unwrap_or(0);
        let start = anchor.saturating_sub(2);
        let end = (start + limit.clamp(1, 200)).min(self.items.len());
        self.slice(start, end, (!self.items.is_empty()).then_some(anchor))
    }

    fn slice(&self, start: usize, end: usize, anchor_index: Option<usize>) -> Self {
        let total = self.items.len();
        Self {
            session_id: self.session_id.clone(),
            harness: self.harness,
            native_session_id: self.native_session_id.clone(),
            source_path: self.source_path.clone(),
            model: self.model.clone(),
            suggested_title: self.suggested_title.clone(),
            suggested_title_is_custom: self.suggested_title_is_custom,
            total_input_tokens: self.total_input_tokens,
            total_output_tokens: self.total_output_tokens,
            total_cache_read_tokens: self.total_cache_read_tokens,
            total_cache_write_tokens: self.total_cache_write_tokens,
            total_items: total,
            start_index: start,
            has_more: start > 0,
            anchor_index,
            items: self.items[start..end].to_vec(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(role: TranscriptRole, blocks: Vec<TranscriptBlock>) -> TranscriptItem {
        TranscriptItem {
            id: "x".to_string(),
            role,
            timestamp: Some("2026-05-10T10:00:00Z".to_string()),
            model: None,
            blocks,
        }
    }

    fn text(s: &str) -> TranscriptBlock {
        TranscriptBlock::Text { text: s.to_string() }
    }

    fn compaction() -> TranscriptBlock {
        TranscriptBlock::Compaction {
            summary: None,
            trigger: None,
            tokens_before: None,
            tokens_after: None,
        }
    }

    #[test]
    fn a_compaction_with_nothing_after_it_is_compacted() {
        let items = vec![
            item(TranscriptRole::User, vec![text("do the thing")]),
            item(TranscriptRole::Assistant, vec![text("done")]),
            item(TranscriptRole::System, vec![compaction()]),
        ];
        assert_eq!(
            compaction_tail(&items),
            CompactionTail::Compacted {
                timestamp: Some("2026-05-10T10:00:00Z".to_string())
            }
        );
    }

    #[test]
    fn harness_commands_and_notices_after_a_compaction_are_not_turns() {
        let items = vec![
            item(TranscriptRole::System, vec![compaction()]),
            item(
                TranscriptRole::User,
                vec![TranscriptBlock::Command {
                    name: "/model".to_string(),
                    args: None,
                }],
            ),
            item(
                TranscriptRole::System,
                vec![TranscriptBlock::Notice {
                    text: "Set model".to_string(),
                }],
            ),
        ];
        assert!(matches!(compaction_tail(&items), CompactionTail::Compacted { .. }));
    }

    #[test]
    fn a_prompt_or_a_reply_after_a_compaction_continues_the_session() {
        let prompted = vec![
            item(TranscriptRole::System, vec![compaction()]),
            item(TranscriptRole::User, vec![text("carry on")]),
        ];
        assert_eq!(compaction_tail(&prompted), CompactionTail::Continued);

        // An automatic compaction in the middle of a turn: the agent kept working.
        let auto = vec![
            item(TranscriptRole::System, vec![compaction()]),
            item(TranscriptRole::Assistant, vec![text("continuing")]),
        ];
        assert_eq!(compaction_tail(&auto), CompactionTail::Continued);
    }

    #[test]
    fn a_window_opens_at_the_item_holding_a_line_and_reads_on_from_there() {
        let mut doc = TranscriptDocument::empty("s".to_string(), HarnessKind::Claude, None);
        // Items start at lines 0, 10, 20 … 90; a merged assistant item covers the lines up to the next one.
        doc.items = (0..10)
            .map(|i| TranscriptItem {
                id: format!("cl-{}", i * 10),
                role: TranscriptRole::Assistant,
                timestamp: None,
                model: None,
                blocks: vec![text("x")],
            })
            .collect();
        assert_eq!(item_line("cl-tr-42"), Some(42));
        assert_eq!(item_line("odd"), None);

        // Line 57 belongs to the item that starts at line 50 (index 5); two turns of context sit above it.
        let at = doc.window_at_line(4, 57);
        assert_eq!((at.anchor_index, at.start_index, at.items.len()), (Some(5), 3, 4));
        assert!(at.has_more);
        assert_eq!(at.total_items, 10);

        // Reading on from the end of that window reaches the last item.
        let on = doc.window_from(40, at.start_index + at.items.len());
        assert_eq!((on.start_index, on.items.len(), on.anchor_index), (7, 3, None));
        assert_eq!(doc.window_from(40, 99).items.len(), 0);
        assert_eq!(doc.window_at_line(4, 0).anchor_index, Some(0));
    }

    #[test]
    fn a_tail_without_turns_or_compactions_is_unknown() {
        assert_eq!(compaction_tail(&[]), CompactionTail::Unknown);
        let notices = vec![item(
            TranscriptRole::System,
            vec![TranscriptBlock::Notice {
                text: "n".to_string(),
            }],
        )];
        assert_eq!(compaction_tail(&notices), CompactionTail::Unknown);
    }
}
