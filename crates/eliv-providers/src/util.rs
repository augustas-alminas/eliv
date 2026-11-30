use crate::SessionContext;
use eliv_core::config::{ProfileConfig, expand_tilde};
use eliv_core::launch::overlay_env;
use eliv_core::transcript::{TranscriptBlock, TranscriptItem, TranscriptRole};
use serde_json::Value;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

pub const MAX_TOOL_OUTPUT_CHARS: usize = 4000;

/// Session-scoped harness environment markers stripped from every spawned child so
/// starting `eliv serve` inside an existing agent terminal never leaks parent session
/// state (e.g. `CLAUDE_CODE_CHILD_SESSION` disables Claude transcript saving).
/// User configuration variables such as `CLAUDE_CONFIG_DIR`, `CLAUDE_CODE_GIT_BASH_PATH`,
/// and `ANTIGRAVITY_APP_DATA_DIR` are intentionally preserved.
pub const SCRUBBED_SESSION_ENV_VARS: &[&str] = &[
    // Claude Code session-scoped markers
    "CLAUDECODE",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_CHILD_NOTES_DIR",
    "CLAUDE_PID",
    "CLAUDE_EFFORT",
    // Antigravity session-scoped markers
    "ANTIGRAVITY_AGENT",
    "ANTIGRAVITY_AGENTAPI_EXE",
    "ANTIGRAVITY_CONVERSATION_ID",
    "ANTIGRAVITY_CSRF_TOKEN",
    "ANTIGRAVITY_LS_ADDRESS",
    "ANTIGRAVITY_LS_VERSION",
    "ANTIGRAVITY_PROJECT_ID",
    "ANTIGRAVITY_SOURCE_METADATA",
    "ANTIGRAVITY_TRAJECTORY_ID",
    // ELIV internal daemon/delegation markers (never leak into child harnesses or shells)
    "ELIV_DELEGATION_DEPTH",
    "ELIV_LAUNCH_PROMPT",
    "ELIV_SHUTDOWN_TOKEN",
    // Strip inherited NO_COLOR so interactive TUIs (notably Claude Code) keep full color;
    // explicit `[profiles.<name>.env]` NO_COLOR overrides are still applied afterwards.
    "NO_COLOR",
];

pub fn scrub_env_keys() -> Vec<String> {
    SCRUBBED_SESSION_ENV_VARS
        .iter()
        .map(|k| (*k).to_string())
        .collect()
}

pub fn resolve_binary(binary: &str) -> PathBuf {
    let expanded = expand_tilde(binary);
    let direct = PathBuf::from(&expanded);
    if direct.is_file() {
        return direct;
    }
    which::which(&expanded).unwrap_or(direct)
}

pub fn quote_exe(exe: &Path) -> String {
    let raw = exe.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    format!("\"{stripped}\"")
}

/// A spawned child's environment: the profile's `env`, the project's over it (`docs/providers.md` §1.2), then ELIV's
/// own variables, which neither can override. The daemon's `eliv` directory goes first on the resulting `PATH`.
pub fn base_env(
    profile: &ProfileConfig,
    ctx: &SessionContext<'_>,
    is_pty: bool,
) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for (k, v) in &profile.env {
        env.insert(k.clone(), expand_tilde(v));
    }
    overlay_env(
        &mut env,
        ctx.project_env
            .iter()
            .map(|(k, v)| (k.clone(), expand_tilde(v))),
    );
    env.insert("ELIV_URL".to_string(), ctx.eliv_url.to_string());
    env.insert("ELIV_SESSION_ID".to_string(), ctx.session_id.to_string());
    env.insert("ELIV_PROJECT_ID".to_string(), ctx.project_id.to_string());
    env.insert("ELIV_PROFILE".to_string(), ctx.profile_name.to_string());
    if is_pty {
        env.insert("TERM".to_string(), "xterm-256color".to_string());
        env.insert("COLORTERM".to_string(), "truecolor".to_string());
    }
    if let Some(dir) = ctx.eliv_exe.and_then(eliv_bin_dir) {
        prepend_dir_to_path(&mut env, &dir, std::env::var_os("PATH").as_deref());
    }
    env
}

/// Directory of the running `eliv` binary, without the Windows `\\?\` verbatim prefix.
fn eliv_bin_dir(eliv_exe: &Path) -> Option<PathBuf> {
    let raw = eliv_exe.to_string_lossy();
    let exe = Path::new(raw.strip_prefix(r"\\?\").unwrap_or(&raw));
    exe.parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(Path::to_path_buf)
}

/// Puts `dir` first on the child's `PATH` so agents inside ELIV can run plain `eliv open` /
/// `eliv delegate` / `eliv runs` and always reach the daemon's own matching build.
/// A profile-level `PATH` override (any casing on Windows) is the base when present; otherwise
/// the daemon's `inherited` `PATH` is. Leaves `env` untouched when `dir` is already first.
fn prepend_dir_to_path(env: &mut BTreeMap<String, String>, dir: &Path, inherited: Option<&OsStr>) {
    let override_key = env.keys().find(|k| is_path_key(k)).cloned();
    let base: Option<OsString> = match &override_key {
        Some(key) => env.get(key).map(OsString::from),
        None => inherited.map(OsStr::to_os_string),
    };
    let mut entries: Vec<PathBuf> = base
        .filter(|b| !b.is_empty())
        .map(|b| std::env::split_paths(&b).collect())
        .unwrap_or_default();
    if entries.first().is_some_and(|first| first == dir) {
        return;
    }
    entries.insert(0, dir.to_path_buf());
    let Some(joined) = std::env::join_paths(entries)
        .ok()
        .and_then(|joined| joined.into_string().ok())
    else {
        return;
    };
    env.insert(override_key.unwrap_or_else(|| "PATH".to_string()), joined);
}

fn is_path_key(key: &str) -> bool {
    if cfg!(windows) {
        key.eq_ignore_ascii_case("PATH")
    } else {
        key == "PATH"
    }
}

pub fn json_str<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    for key in keys {
        if let Some(s) = value.get(*key).and_then(Value::as_str)
            && !s.trim().is_empty()
        {
            return Some(s);
        }
    }
    None
}

pub fn push_or_merge_assistant(
    items: &mut Vec<TranscriptItem>,
    id: String,
    timestamp: Option<String>,
    model: Option<String>,
    blocks: Vec<TranscriptBlock>,
) {
    if let Some(last) = items.last_mut()
        && last.role == TranscriptRole::Assistant
    {
        if last.model.is_none() {
            last.model = model;
        }
        last.blocks.extend(blocks);
        return;
    }
    items.push(TranscriptItem {
        id,
        role: TranscriptRole::Assistant,
        timestamp,
        model,
        blocks,
    });
}

/// The transcript item every provider emits where its harness compacted the conversation.
pub fn compaction_item(id: String, timestamp: Option<String>, block: TranscriptBlock) -> TranscriptItem {
    TranscriptItem {
        id,
        role: TranscriptRole::System,
        timestamp,
        model: None,
        blocks: vec![block],
    }
}

/// Drops ANSI escape sequences (CSI such as `ESC[2m`, and OSC) that harnesses log with a command's output.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('[') => {
                for n in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&n) {
                        break;
                    }
                }
            }
            Some(']') => {
                while let Some(n) = chars.next() {
                    if n == '\u{07}' {
                        break;
                    }
                    if n == '\u{1b}' {
                        chars.next_if_eq(&'\\');
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

pub fn extract_plain_content(content: Option<&Value>) -> String {
    let Some(content) = content else {
        return String::new();
    };
    if let Some(s) = content.as_str() {
        return s.trim().to_string();
    }
    if let Some(arr) = content.as_array() {
        let mut parts = Vec::new();
        for item in arr {
            if let Some(t) = item.get("text").and_then(Value::as_str) {
                parts.push(t.trim());
            }
        }
        return parts.join("\n").trim().to_string();
    }
    String::new()
}

pub fn summarize_tool_args(_name: &str, args: &Value) -> Option<String> {
    let obj = args.as_object()?;
    for key in [
        "toolSummary",
        "Path",
        "file_path",
        "path",
        "TargetFile",
        "CommandLine",
        "command",
        "pattern",
        "query",
    ] {
        if let Some(raw) = obj.get(key).and_then(Value::as_str) {
            let cleaned = raw.trim().trim_matches('"').trim();
            if !cleaned.is_empty() {
                let mut chars = cleaned.chars();
                let short: String = chars.by_ref().take(80).collect();
                return Some(if chars.next().is_some() {
                    format!("{short}...")
                } else {
                    short
                });
            }
        }
    }
    None
}

pub fn truncate_output(raw: &str) -> (String, bool) {
    let trimmed = raw.trim();
    let mut chars = trimmed.chars();
    let out: String = chars.by_ref().take(MAX_TOOL_OUTPUT_CHARS).collect();
    if chars.next().is_some() {
        (format!("{out}\n... [truncated]"), true)
    } else {
        (out, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path_entries(env: &BTreeMap<String, String>, key: &str) -> Vec<PathBuf> {
        std::env::split_paths(env.get(key).expect("PATH set")).collect()
    }

    #[test]
    fn eliv_dir_is_prepended_to_inherited_path() {
        let bin = std::env::temp_dir().join("eliv-bin");
        let other = std::env::temp_dir().join("other-bin");
        let inherited = std::env::join_paths([&other]).unwrap();

        let mut env = BTreeMap::new();
        prepend_dir_to_path(&mut env, &bin, Some(&inherited));
        assert_eq!(path_entries(&env, "PATH"), vec![bin.clone(), other.clone()]);

        // Already first: left untouched (no redundant override).
        let mut unchanged = BTreeMap::new();
        let first = std::env::join_paths([&bin, &other]).unwrap();
        prepend_dir_to_path(&mut unchanged, &bin, Some(&first));
        assert!(unchanged.is_empty());

        // No inherited PATH at all: just the eliv dir, no empty (= cwd) entries.
        let mut bare = BTreeMap::new();
        prepend_dir_to_path(&mut bare, &bin, None);
        assert_eq!(path_entries(&bare, "PATH"), vec![bin]);
    }

    #[test]
    fn eliv_dir_is_prepended_to_profile_path_override() {
        let bin = std::env::temp_dir().join("eliv-bin");
        let custom = std::env::temp_dir().join("custom-bin");
        let key = if cfg!(windows) { "Path" } else { "PATH" };
        let mut env = BTreeMap::new();
        env.insert(
            key.to_string(),
            std::env::join_paths([&custom]).unwrap().into_string().unwrap(),
        );
        prepend_dir_to_path(&mut env, &bin, Some(OsStr::new("ignored")));
        assert_eq!(env.len(), 1, "profile key reused, no duplicate PATH entry");
        assert_eq!(path_entries(&env, key), vec![bin, custom]);
    }

    #[test]
    fn eliv_bin_dir_strips_verbatim_prefix() {
        let dir = eliv_bin_dir(Path::new(r"\\?\C:\workspace\app\target\debug\eliv.exe"));
        if cfg!(windows) {
            assert_eq!(dir, Some(PathBuf::from(r"C:\workspace\app\target\debug")));
        }
        assert_eq!(eliv_bin_dir(Path::new("eliv")), None);
    }

    #[test]
    fn scrub_env_strips_session_markers_and_preserves_user_config() {
        let keys = scrub_env_keys();
        for required in [
            "CLAUDECODE",
            "CLAUDE_CODE_CHILD_SESSION",
            "CLAUDE_CODE_SESSION_ID",
            "CLAUDE_CODE_SESSION_ATTENDED",
            "CLAUDE_CODE_ENTRYPOINT",
            "CLAUDE_CODE_EXECPATH",
            "CLAUDE_CODE_MESSAGING_SOCKET",
            "CLAUDE_CODE_MESSAGING_TOKEN",
            "CLAUDE_CODE_CHILD_NOTES_DIR",
            "CLAUDE_PID",
            "CLAUDE_EFFORT",
            "ANTIGRAVITY_CONVERSATION_ID",
            "ANTIGRAVITY_TRAJECTORY_ID",
            "ELIV_DELEGATION_DEPTH",
            "ELIV_SHUTDOWN_TOKEN",
            "NO_COLOR",
        ] {
            assert!(
                keys.iter().any(|k| k == required),
                "missing scrubbed session var {required}"
            );
        }
        for preserved in [
            "CLAUDE_CONFIG_DIR",
            "CLAUDE_CODE_GIT_BASH_PATH",
            "ANTIGRAVITY_APP_DATA_DIR",
        ] {
            assert!(
                !keys.iter().any(|k| k == preserved),
                "user config var {preserved} must not be scrubbed"
            );
        }
    }
}
