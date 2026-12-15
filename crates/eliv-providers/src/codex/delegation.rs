use crate::{NormalizedHookEvent, TurnHookEvent};
use eliv_core::SessionStatus;
use serde_json::Value;
use std::path::Path;

pub(super) fn hook_program(exe: &Path) -> String {
    // Only a fixed command goes through the hook shell. The payload and
    // follow-ups travel over stdin/stdout. Codex owns the hook review UI.
    let raw = exe.to_string_lossy();
    let path = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    if cfg!(windows) {
        if path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || r":\/._-".contains(c))
        {
            path.to_owned()
        } else {
            format!("& '{}'", path.replace('\'', "''"))
        }
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

pub(super) fn append_hooks(args: &mut Vec<String>, exe: &Path) {
    let command = hook_program(exe);
    args.extend(["--enable".into(), "hooks".into()]);
    for event in ["UserPromptSubmit", "PostToolUse", "Stop", "Interrupt"] {
        let cmd = Value::String(format!("{command} hook codex {event}"));
        args.extend([
            "-c".into(),
            format!("hooks.{event}=[{{hooks=[{{type=\"command\",command={cmd}}}]}}]"),
        ]);
    }
}

pub(super) fn normalize(event: &str, p: &Value) -> NormalizedHookEvent {
    // A Codex subagent can report its parent's session_id. It must not
    // consume the parent's inbox or complete its turn.
    if !p["agent_id"].is_null()
        || !matches!(
            event,
            "UserPromptSubmit" | "PostToolUse" | "Stop" | "Interrupt"
        )
    {
        return NormalizedHookEvent::default();
    }
    let mut result = NormalizedHookEvent {
        native_session_id: p["session_id"]
            .as_str()
            .filter(|s| uuid::Uuid::parse_str(s).is_ok())
            .map(String::from),
        transcript_path: p["transcript_path"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(String::from),
        record_activity: true,
        ..Default::default()
    };
    match event {
        "UserPromptSubmit" => {
            result.turn_event = Some(TurnHookEvent::TurnStart);
            result.next_status = Some((SessionStatus::Working, None));
        }
        "PostToolUse" => {
            result.is_post_tool_checkpoint = true;
            result.resumes_work = true;
        }
        "Stop" | "Interrupt" => {
            let error = (event == "Interrupt").then(|| "Codex turn interrupted".to_owned());
            if error.is_some() {
                result.next_status = Some((SessionStatus::Error, error.clone()));
            }
            result.turn_event = Some(TurnHookEvent::TurnEnd {
                last_assistant_message: p["last_assistant_message"].as_str().map(String::from),
                stop_hook_active: p["stop_hook_active"].as_bool().unwrap_or_default(),
                error,
            });
        }
        _ => {}
    }
    result
}
