//! Per-launch Codex session context hook. Trust stays with Codex.
use eliv_core::CodexContextSource;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
pub use crate::context::sources::{session_start, validate};

pub const ENV_KEY: &str = "ELIV_CODEX_CONTEXT";
// Codex displays statusMessage in /hooks and includes it in the trust hash.
// Keep this label stable across projects and sessions.
pub(super) const HOOK_TITLE: &str = "ELIV · Load project context";

fn conflicts(args: &[&str]) -> bool {
    let mut it = args.iter().copied();
    while let Some(arg) = it.next() {
        if arg == "--" {
            break;
        }
        if arg == "--disable=hooks" || (arg == "--disable" && it.next() == Some("hooks")) {
            return true;
        }
        let pair = match arg {
            "-c" | "--config" => it.next(),
            _ => arg
                .strip_prefix("--config=")
                .or_else(|| arg.strip_prefix("-c")),
        };
        if let Some((key, value)) = pair.and_then(|s| s.trim_start_matches('=').split_once('=')) {
            let key = key.trim().replace(['"', '\''], "");
            if matches!(key.as_str(), "hooks" | "hooks.SessionStart")
                || (key == "features.hooks" && value.trim() == "false")
            {
                return true;
            }
        }
    }
    false
}

pub fn configure(
    sources: &[CodexContextSource],
    profile_args: &[String],
    args: &mut Vec<String>,
    env: &mut BTreeMap<String, String>,
    exe: &Path,
) -> Result<(), String> {
    if sources.is_empty() {
        return Ok(());
    }
    validate(sources)?;
    let user_args: Vec<_> = profile_args
        .iter()
        .chain(args.iter())
        .map(String::as_str)
        .collect();
    if user_args.contains(&"--") {
        return Err(
            "Remove the -- separator from Codex launch flags to allow the context hook".into(),
        );
    }
    if conflicts(&user_args) {
        return Err("Codex extra context conflicts with a SessionStart override or disabled hooks. Remove the conflicting launch flag or clear extra context.".into());
    }
    let command = Value::String(format!(
        "{} hook codex SessionStart",
        super::delegation::hook_program(exe)
    ));
    // Bound the serialized context ourselves. Keep hook trust and feature settings native.
    let hook = format!(
        r#"hooks.SessionStart=[{{matcher="^(startup|resume|clear|compact|fork)$",hooks=[{{type="command",command={command},statusMessage="{HOOK_TITLE}",timeout=5,additionalContextLimit=0}}]}}]"#
    );
    args.extend(["-c".into(), hook]);
    env.insert(
        ENV_KEY.into(),
        serde_json::to_string(sources).map_err(|e| e.to_string())?,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respects_user_hook_flags() {
        for args in [
            vec!["-c", "hooks.SessionStart=[]"],
            vec!["--config=hooks.SessionStart=[]"],
            vec!["--disable", "hooks"],
            vec!["-cfeatures.hooks=false"],
            vec!["--config", "hooks={}"],
        ] {
            assert!(conflicts(&args));
        }
        assert!(!conflicts(&[
            "-c",
            "hooks.Stop=[]",
            "--",
            "--disable=hooks"
        ]));
    }
}
