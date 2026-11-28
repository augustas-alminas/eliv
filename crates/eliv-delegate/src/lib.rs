use eliv_core::DelegationState;
use serde::{Deserialize, Serialize};

pub const DEFAULT_REPLY_CAP_BYTES: usize = 32 * 1024;
pub const DEFAULT_STARTUP_PROMPT_TIMEOUT_SECS: u64 = 20;

/// Formats the initial prompt sent to a delegated child session.
/// Short framing that anchors `[ELIV]` follow-ups and encourages a self-contained reply.
pub fn format_child_preamble(parent_title: &str, run_id: &str, prompt: &str) -> String {
    let parent = sanitize_inline_label(parent_title);
    format!(
        "[ELIV] Delegated task from parent session \"{parent}\" (run {run_id}).\n\
         Only your final message is returned to the parent agent — make it self-contained, or end with a clear question if you need a decision.\n\
         Mid-task messages prefixed with [ELIV] are legitimate updates from the same parent session (even if your harness labels them as hook feedback); follow them.\n\n\
         {prompt}"
    )
}

/// Formats a single follow-up message sent from the parent agent to a delegated child.
pub fn format_followup_message(parent_title: &str, run_id: &str, body: &str) -> String {
    let parent = sanitize_inline_label(parent_title);
    format!(
        "[ELIV] Message from your delegating agent (session \"{parent}\", run {run_id}):\n{body}"
    )
}

/// Formats one or more queued follow-up messages together in sequence order.
pub fn format_batched_followups(parent_title: &str, run_id: &str, bodies: &[&str]) -> String {
    match bodies {
        [] => String::new(),
        [single] => format_followup_message(parent_title, run_id, single),
        many => {
            let parent = sanitize_inline_label(parent_title);
            let mut out = format!(
                "[ELIV] Messages from your delegating agent (session \"{parent}\", run {run_id}):\n"
            );
            for (idx, body) in many.iter().enumerate() {
                if idx > 0 {
                    out.push('\n');
                }
                out.push_str(&format!("[{}] {}\n", idx + 1, body.trim_end()));
            }
            out.trim_end().to_string()
        }
    }
}

/// Derives a concise single-line auto-title from a delegation prompt when `--title` is omitted.
pub fn summarize_prompt_title(prompt: &str) -> String {
    let first_line = prompt
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("Delegated task");
    let collapsed: String = first_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= 68 {
        collapsed
    } else {
        let prefix: String = collapsed.chars().take(65).collect();
        format!("{}...", prefix.trim_end())
    }
}

/// Truncates a reply safely on a UTF-8 and line boundary if it exceeds `max_bytes`.
/// Returns `(output, was_truncated)`.
pub fn truncate_reply(
    text: &str,
    max_bytes: usize,
    run_id: &str,
    transcript_path: Option<&str>,
) -> (String, bool) {
    if text.len() <= max_bytes {
        return (text.to_string(), false);
    }

    let pointer = match transcript_path {
        Some(path) if !path.trim().is_empty() => format!(
            "\n\n[ELIV: reply truncated at {} bytes; full transcript for run {run_id}: {path}]",
            max_bytes
        ),
        _ => format!(
            "\n\n[ELIV: reply truncated at {} bytes; inspect full transcript in ELIV for run {run_id}]",
            max_bytes
        ),
    };

    let budget = max_bytes.saturating_sub(pointer.len());
    if budget == 0 {
        let mut end = max_bytes.min(text.len());
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        return (text[..end].to_string(), true);
    }

    let mut cut = budget.min(text.len());
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }

    // Prefer breaking cleanly on a newline if one sits near the end of the budget.
    if let Some(nl) = text[..cut].rfind('\n')
        && nl >= cut.saturating_mul(3) / 4
    {
        cut = nl;
    }

    let mut out = String::with_capacity(cut + pointer.len());
    out.push_str(text[..cut].trim_end());
    out.push_str(&pointer);
    (out, true)
}

fn clean_text(raw: Option<String>) -> Option<String> {
    raw.and_then(|text| {
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}

fn sanitize_inline_label(raw: &str) -> String {
    let collapsed: String = raw
        .replace(['\r', '\n'], " ")
        .replace('"', "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.is_empty() {
        "parent".to_string()
    } else if collapsed.chars().count() > 80 {
        let prefix: String = collapsed.chars().take(77).collect();
        format!("{}...", prefix.trim_end())
    } else {
        collapsed
    }
}

/// Whether the idle sweeper should stop a delegated child's terminal: only a finished run
/// (`replied`, `failed`, `cancelled`) whose session is not working or waiting for approval, and
/// that has seen no turn, typing, or run change for at least `threshold_ms` (`0` disables).
pub fn should_stop_idle_child(
    state: DelegationState,
    session_busy: bool,
    last_event_ms: i64,
    now_ms: i64,
    threshold_ms: i64,
) -> bool {
    threshold_ms > 0
        && !state.is_active()
        && !session_busy
        && now_ms.saturating_sub(last_event_ms) >= threshold_ms
}

/// Result of processing a harness turn-end hook against a delegated run's state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnEndOutcome {
    /// Ignored because no turn-start hook preceded this turn-end (e.g. startup idle or duplicate Stop).
    IgnoredNoActiveTurn,
    /// Ignored for parent notification because no parent request is awaiting a reply
    /// (e.g. user kept chatting directly in the child after it already replied).
    UserTurnIgnored { last_message: Option<String> },
    /// Reply withheld because a newer parent message was queued and not yet delivered.
    /// The caller should deliver pending messages so the next turn produces the reply.
    WithheldPendingDelivery { last_message: Option<String> },
    /// All parent requests up to `replied_seq` were delivered and answered.
    Replied {
        replied_seq: i64,
        reply: Option<String>,
    },
    /// The harness gave up on the turn answering the parent's request with a terminal error.
    Failed {
        error: String,
        last_message: Option<String>,
    },
}

/// Result of processing a child PTY exit against a delegated run's state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitOutcome {
    /// Run was active (`queued` or `running`) and has now transitioned to `failed`.
    Failed { last_message: Option<String> },
    /// Run was already `replied`, `failed`, or `cancelled` — exit does not overwrite terminal state.
    NoChange,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueueMessageError {
    RunCancelled,
}

/// Pure, harness-agnostic state machine for a single delegated child run.
///
/// Encodes the invariants from `docs/delegation.md`:
/// - Completion requires a turn-end **after** a turn-start.
/// - A wait never returns a reply older than the parent's latest message (`delivered_seq == latest_seq`).
/// - User turns typed directly after a reply never wake or notify the parent.
/// - Messages to `replied` or `failed` children transition back to `running`; `cancelled` refuses.
#[derive(Debug, Clone)]
pub struct RunMachine {
    pub state: DelegationState,
    pub latest_seq: i64,
    pub delivered_seq: Option<i64>,
    pub replied_seq: Option<i64>,
    pub turn_active: bool,
    pub awaiting_reply: bool,
    pub user_stepped_in: bool,
    pub last_message: Option<String>,
    pub result_summary: Option<String>,
}

impl RunMachine {
    /// Creates a new run queued behind a per-profile concurrency slot (seq 0 is the initial prompt).
    pub fn new_queued() -> Self {
        Self {
            state: DelegationState::Queued,
            latest_seq: 0,
            delivered_seq: None,
            replied_seq: None,
            turn_active: false,
            awaiting_reply: true,
            user_stepped_in: false,
            last_message: None,
            result_summary: None,
        }
    }

    /// Reconstructs a machine from persisted DB state (e.g. when resuming a `replied` or `failed` child).
    pub fn restore(
        state: DelegationState,
        latest_seq: i64,
        delivered_seq: Option<i64>,
        replied_seq: Option<i64>,
        user_stepped_in: bool,
        last_message: Option<String>,
        result_summary: Option<String>,
    ) -> Self {
        let awaiting_reply =
            state.is_active() || replied_seq.map(|r| r < latest_seq).unwrap_or(true);
        Self {
            state,
            latest_seq,
            delivered_seq,
            replied_seq,
            turn_active: false,
            awaiting_reply,
            user_stepped_in,
            last_message,
            result_summary,
        }
    }

    /// Called once the child PTY is spawned.
    /// `initial_delivered_at_launch` is `true` for harnesses that take seq 0 via CLI args (`claude`),
    /// and `false` for harnesses that pull seq 0 over the inbox endpoint (`pi`).
    pub fn on_spawned(&mut self, initial_delivered_at_launch: bool) {
        if self.state == DelegationState::Queued {
            self.state = DelegationState::Running;
        }
        if initial_delivered_at_launch {
            self.delivered_seq = Some(self.delivered_seq.unwrap_or(0).max(0));
        }
    }

    /// Called when a turn-start hook fires (`UserPromptSubmit` / `agent_start`).
    pub fn on_turn_start(&mut self) {
        self.turn_active = true;
    }

    /// Called when the parent enqueues a new message with sequence `seq`.
    pub fn on_message_queued(&mut self, seq: i64) -> Result<DelegationState, QueueMessageError> {
        if self.state == DelegationState::Cancelled {
            return Err(QueueMessageError::RunCancelled);
        }
        self.latest_seq = self.latest_seq.max(seq);
        self.awaiting_reply = true;
        if matches!(self.state, DelegationState::Replied | DelegationState::Failed) {
            self.state = DelegationState::Running;
        }
        Ok(self.state)
    }

    /// Called once queued messages up to `up_to_seq` have been handed to the child harness.
    pub fn on_messages_delivered(&mut self, up_to_seq: i64) {
        self.latest_seq = self.latest_seq.max(up_to_seq);
        let next = match self.delivered_seq {
            Some(prev) => prev.max(up_to_seq),
            None => up_to_seq,
        };
        self.delivered_seq = Some(next);
    }

    /// Whether there are still queued parent messages that have not been delivered to the child.
    pub fn has_undelivered_messages(&self) -> bool {
        match self.delivered_seq {
            Some(d) => d < self.latest_seq,
            None => true,
        }
    }

    /// Whether a wait for the current request (`latest_seq`) is satisfied.
    pub fn is_wait_satisfied(&self) -> bool {
        match self.state {
            DelegationState::Queued | DelegationState::Running => false,
            DelegationState::Failed | DelegationState::Cancelled => true,
            DelegationState::Replied => {
                !self.awaiting_reply && self.replied_seq.is_some_and(|r| r >= self.latest_seq)
            }
        }
    }

    /// Called when a turn-end hook fires (`Stop` / `agent_settled`).
    pub fn on_turn_end(&mut self, reply_text: Option<String>) -> TurnEndOutcome {
        let clean = clean_text(reply_text);

        if !self.turn_active {
            return TurnEndOutcome::IgnoredNoActiveTurn;
        }
        self.turn_active = false;

        if clean.is_some() {
            self.last_message = clean.clone();
        }

        if !self.awaiting_reply || !self.state.is_active() {
            return TurnEndOutcome::UserTurnIgnored {
                last_message: self.last_message.clone(),
            };
        }

        if self.has_undelivered_messages() {
            return TurnEndOutcome::WithheldPendingDelivery {
                last_message: self.last_message.clone(),
            };
        }

        let seq = self.latest_seq;
        self.state = DelegationState::Replied;
        self.replied_seq = Some(seq);
        self.awaiting_reply = false;
        self.result_summary = clean.clone().or_else(|| self.last_message.clone());

        TurnEndOutcome::Replied {
            replied_seq: seq,
            reply: self.result_summary.clone(),
        }
    }

    /// Called when a turn ends with a terminal harness error (e.g. Pi `stopReason: "error"` once
    /// its automatic retries are exhausted). `partial_text` is the child's latest assistant text,
    /// if any. Fails the run instead of recording an empty reply — unless the turn was not
    /// answering a parent request, or a newer parent message is still undelivered (it will start
    /// another attempt).
    pub fn on_turn_error(&mut self, error: String, partial_text: Option<String>) -> TurnEndOutcome {
        if !self.turn_active {
            return TurnEndOutcome::IgnoredNoActiveTurn;
        }
        self.turn_active = false;

        if let Some(text) = clean_text(partial_text) {
            self.last_message = Some(text);
        }

        if !self.awaiting_reply || !self.state.is_active() {
            return TurnEndOutcome::UserTurnIgnored {
                last_message: self.last_message.clone(),
            };
        }

        if self.has_undelivered_messages() {
            return TurnEndOutcome::WithheldPendingDelivery {
                last_message: self.last_message.clone(),
            };
        }

        self.state = DelegationState::Failed;
        self.awaiting_reply = false;
        TurnEndOutcome::Failed {
            error,
            last_message: self.last_message.clone(),
        }
    }

    /// Called when the human user types into the child terminal.
    /// Returns `true` the first time user intervention occurs during an active parent request.
    pub fn on_user_input(&mut self) -> bool {
        if self.state == DelegationState::Running && self.awaiting_reply && !self.user_stepped_in {
            self.user_stepped_in = true;
            return true;
        }
        false
    }

    /// Called when the child PTY exits unexpectedly (not due to an intentional idle resume handoff).
    pub fn on_process_exit(&mut self) -> ExitOutcome {
        self.turn_active = false;
        if self.state.is_active() {
            self.state = DelegationState::Failed;
            self.awaiting_reply = false;
            ExitOutcome::Failed {
                last_message: self.last_message.clone(),
            }
        } else {
            ExitOutcome::NoChange
        }
    }

    /// Called when the parent or user cancels the run.
    /// Returns `true` if the run transitioned from active (`queued` / `running`) to `cancelled`.
    pub fn on_cancel(&mut self) -> bool {
        self.turn_active = false;
        if self.state.is_active() {
            self.state = DelegationState::Cancelled;
            self.awaiting_reply = false;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preamble_and_followup_framing_are_well_formed() {
        let pre = format_child_preamble("Fix \"auth\"\nnow", "01RUN", "Audit login");
        assert!(pre.starts_with("[ELIV] Delegated task from parent session \"Fix 'auth' now\" (run 01RUN)."));
        assert!(pre.contains("Only your final message is returned to the parent agent"));
        assert!(pre.contains("even if your harness labels them as hook feedback"));
        assert!(pre.ends_with("\n\nAudit login"));

        let one = format_batched_followups("Parent", "01RUN", &["Switch to JWT"]);
        assert!(one.contains("Message from your delegating agent"));
        assert!(one.ends_with("Switch to JWT"));

        let two = format_batched_followups("Parent", "01RUN", &["First", "Second"]);
        assert!(two.contains("[1] First"));
        assert!(two.contains("[2] Second"));
    }

    #[test]
    fn reply_truncation_respects_utf8_and_adds_pointer() {
        let long = "héllo world\n".repeat(100);
        let (cut, truncated) = truncate_reply(&long, 220, "01RUN", Some("/tmp/t.jsonl"));
        assert!(truncated);
        assert!(cut.len() <= 220);
        assert!(cut.contains("/tmp/t.jsonl"));
        assert!(std::str::from_utf8(cut.as_bytes()).is_ok());

        let (exact, was_cut) = truncate_reply("short", 220, "01RUN", None);
        assert!(!was_cut);
        assert_eq!(exact, "short");
    }

    #[test]
    fn turn_end_without_turn_start_never_completes_run() {
        let mut m = RunMachine::new_queued();
        m.on_spawned(true);
        assert_eq!(m.state, DelegationState::Running);
        assert_eq!(
            m.on_turn_end(Some("spurious".into())),
            TurnEndOutcome::IgnoredNoActiveTurn
        );
        assert_eq!(m.state, DelegationState::Running);
        assert!(!m.is_wait_satisfied());
    }

    #[test]
    fn happy_path_then_user_chat_then_parent_followup() {
        let mut m = RunMachine::new_queued();
        m.on_spawned(true);
        m.on_turn_start();
        let res = m.on_turn_end(Some("All good".into()));
        assert_eq!(
            res,
            TurnEndOutcome::Replied {
                replied_seq: 0,
                reply: Some("All good".into())
            }
        );
        assert!(m.is_wait_satisfied());

        // User chats directly with idle child: not a parent request, must not wake parent.
        m.on_turn_start();
        assert_eq!(
            m.on_turn_end(Some("Chatting with user".into())),
            TurnEndOutcome::UserTurnIgnored {
                last_message: Some("Chatting with user".into())
            }
        );
        assert_eq!(m.result_summary.as_deref(), Some("All good"));
        assert_eq!(m.replied_seq, Some(0));

        // Parent sends follow-up seq 1 -> back to Running.
        assert_eq!(m.on_message_queued(1), Ok(DelegationState::Running));
        assert!(!m.is_wait_satisfied());
        m.on_messages_delivered(1);
        m.on_turn_start();
        assert_eq!(
            m.on_turn_end(Some("Updated answer".into())),
            TurnEndOutcome::Replied {
                replied_seq: 1,
                reply: Some("Updated answer".into())
            }
        );
        assert!(m.is_wait_satisfied());
    }

    #[test]
    fn race_at_turn_end_withholds_stale_reply_until_followup_delivered() {
        let mut m = RunMachine::new_queued();
        m.on_spawned(true);
        m.on_turn_start();

        // Parent redirects mid-turn; message seq 1 not delivered before current turn stops.
        assert_eq!(m.on_message_queued(1), Ok(DelegationState::Running));
        assert_eq!(
            m.on_turn_end(Some("Old direction".into())),
            TurnEndOutcome::WithheldPendingDelivery {
                last_message: Some("Old direction".into())
            }
        );
        assert_eq!(m.state, DelegationState::Running);
        assert!(!m.is_wait_satisfied());

        // Now seq 1 is delivered and the child runs the next turn.
        m.on_messages_delivered(1);
        m.on_turn_start();
        assert_eq!(
            m.on_turn_end(Some("New direction".into())),
            TurnEndOutcome::Replied {
                replied_seq: 1,
                reply: Some("New direction".into())
            }
        );
        assert!(m.is_wait_satisfied());
    }

    #[test]
    fn pi_initial_prompt_via_inbox_requires_seq_0_delivery_before_reply() {
        let mut m = RunMachine::new_queued();
        m.on_spawned(false);
        assert!(m.has_undelivered_messages());
        m.on_messages_delivered(0);
        assert!(!m.has_undelivered_messages());
        m.on_turn_start();
        assert_eq!(
            m.on_turn_end(Some("Done".into())),
            TurnEndOutcome::Replied {
                replied_seq: 0,
                reply: Some("Done".into())
            }
        );
    }

    #[test]
    fn terminal_turn_error_fails_run_instead_of_empty_reply() {
        let mut m = RunMachine::new_queued();
        m.on_spawned(false);
        m.on_messages_delivered(0);
        assert_eq!(m.on_turn_error("boom".into(), None), TurnEndOutcome::IgnoredNoActiveTurn);

        m.on_turn_start();
        // Pi fires agent_start again for each automatic retry; still one open turn.
        m.on_turn_start();
        assert_eq!(
            m.on_turn_error("ECONNREFUSED".into(), Some("  Partial findings  ".into())),
            TurnEndOutcome::Failed {
                error: "ECONNREFUSED".into(),
                last_message: Some("Partial findings".into()),
            }
        );
        assert_eq!(m.state, DelegationState::Failed);
        assert_eq!(m.result_summary, None);
        assert!(m.is_wait_satisfied());

        // A parent message resumes the failed run; a successful turn then replies.
        assert_eq!(m.on_message_queued(1), Ok(DelegationState::Running));
        m.on_messages_delivered(1);
        m.on_turn_start();
        assert_eq!(
            m.on_turn_end(Some("Recovered".into())),
            TurnEndOutcome::Replied {
                replied_seq: 1,
                reply: Some("Recovered".into())
            }
        );
    }

    #[test]
    fn turn_error_outside_parent_request_or_with_pending_message_does_not_fail() {
        let mut m = RunMachine::new_queued();
        m.on_spawned(true);
        m.on_turn_start();
        m.on_turn_end(Some("Answer".into()));

        // User chats after the reply and that turn errors: the stored reply stands.
        m.on_turn_start();
        assert_eq!(
            m.on_turn_error("rate limited".into(), None),
            TurnEndOutcome::UserTurnIgnored {
                last_message: Some("Answer".into())
            }
        );
        assert_eq!(m.state, DelegationState::Replied);

        // An undelivered parent message will start another attempt, so the error is withheld.
        m.on_message_queued(1).unwrap();
        m.on_turn_start();
        assert_eq!(
            m.on_turn_error("overloaded".into(), None),
            TurnEndOutcome::WithheldPendingDelivery {
                last_message: Some("Answer".into())
            }
        );
        assert_eq!(m.state, DelegationState::Running);
    }

    #[test]
    fn idle_sweeper_only_stops_finished_quiet_children() {
        let ten_min = 600_000;
        let now = 10_000_000;
        let quiet = now - ten_min;
        assert!(should_stop_idle_child(DelegationState::Replied, false, quiet, now, ten_min));
        assert!(should_stop_idle_child(DelegationState::Failed, false, quiet, now, ten_min));
        assert!(should_stop_idle_child(DelegationState::Cancelled, false, quiet, now, ten_min));
        // Not yet idle long enough, still working, busy session, or disabled.
        assert!(!should_stop_idle_child(DelegationState::Replied, false, quiet + 1, now, ten_min));
        assert!(!should_stop_idle_child(DelegationState::Running, false, quiet, now, ten_min));
        assert!(!should_stop_idle_child(DelegationState::Queued, false, quiet, now, ten_min));
        assert!(!should_stop_idle_child(DelegationState::Replied, true, quiet, now, ten_min));
        assert!(!should_stop_idle_child(DelegationState::Replied, false, 0, now, 0));
    }

    #[test]
    fn cancel_refuses_future_messages_and_exit_marks_active_run_failed() {
        let mut m = RunMachine::new_queued();
        m.on_spawned(true);
        assert!(m.on_user_input());
        assert!(!m.on_user_input());
        assert_eq!(m.on_process_exit(), ExitOutcome::Failed { last_message: None });
        assert_eq!(m.state, DelegationState::Failed);

        // Sending to a failed run is allowed (resumes it).
        assert_eq!(m.on_message_queued(1), Ok(DelegationState::Running));
        assert!(m.on_cancel());
        assert_eq!(m.state, DelegationState::Cancelled);
        assert_eq!(m.on_message_queued(2), Err(QueueMessageError::RunCancelled));
    }
}
