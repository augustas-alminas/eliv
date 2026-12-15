use crate::{SessionContext, provider_for};
use eliv_core::config::{ProfileConfig, expand_tilde};
use eliv_core::launch::overlay_env;
use eliv_core::transcript::{TranscriptBlock, TranscriptItem, TranscriptRole};
use eliv_core::types::{HarnessKind, SpawnSpec};
use serde_json::Value;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const MAX_TOOL_OUTPUT_CHARS: usize = 4000;

/// Session-scoped harness environment markers stripped from every spawned child so
/// starting `eliv serve` inside an existing agent terminal never leaks parent session
/// state (e.g. `CLAUDE_CODE_CHILD_SESSION` disables Claude transcript saving).
/// User configuration variables such as `CLAUDE_CONFIG_DIR`, `CLAUDE_CODE_GIT_BASH_PATH`,
/// and `ANTIGRAVITY_APP_DATA_DIR` are intentionally preserved.
pub const SCRUBBED_SESSION_ENV_VARS: &[&str] = &[
    // Codex thread markers. Keep CODEX_HOME and account selection intact.
    "CODEX_MANAGED_PACKAGE_ROOT",
    "CODEX_MANAGED_BY_NPM",
    "CODEX_MANAGED_BY_BUN",
    "CODEX_MANAGED_BY_PNPM",
    "CODEX_MANAGED_BY_VITE_PLUS",
    "CODEX_THREAD_ID",
    "CODEX_SESSION_ID",
    "CODEX_SHELL",
    "CODEX_INTERNAL_ORIGINATOR_OVERRIDE",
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
    crate::codex::context::ENV_KEY,
    crate::context::ENV_KEY,
    crate::claude::DIRECTORIES_KEY,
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

pub use eliv_core::profiles::resolve_binary;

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

/// Environment for an ephemeral CLI update PTY: keeps the profile's own `env` (e.g. `CLAUDE_CONFIG_DIR`,
/// `PI_CODING_AGENT_DIR`, proxy vars) with `~` expanded and color terminal defaults, while intentionally
/// omitting `ELIV_SESSION_ID` / `ELIV_URL` so session lifecycle hooks never fire for the updater.
pub fn update_env(profile: &ProfileConfig) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for (k, v) in &profile.env {
        env.insert(k.clone(), expand_tilde(v));
    }
    env.insert("TERM".to_string(), "xterm-256color".to_string());
    env.insert("COLORTERM".to_string(), "truecolor".to_string());
    env
}

/// Builds a direct, shell-free `SpawnSpec` for running a harness's official `<binary> update` command.
pub fn build_standard_update_spec(
    profile: &ProfileConfig,
    cwd: &Path,
    display_name: &str,
) -> (SpawnSpec, String) {
    let mut env_remove = scrub_env_keys();
    for key in ["ELIV_URL", "ELIV_SESSION_ID", "ELIV_PROJECT_ID", "ELIV_PROFILE"] {
        env_remove.push(key.to_string());
    }
    let spec = SpawnSpec {
        program: resolve_binary(&profile.binary),
        args: vec!["update".to_string()],
        cwd: cwd.to_path_buf(),
        env: update_env(profile),
        env_remove,
        assigned_native_id: None,
    };
    (spec, format!("{display_name} update"))
}

/// Extracts the first semver-like version token (e.g. `2.1.334`, `1.5.21`, `1.7.0-beta.1`) from CLI output.
pub fn extract_semver_token(text: &str) -> Option<String> {
    let cleaned = strip_ansi(text);
    for line in cleaned.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        for raw_tok in trimmed.split_whitespace() {
            let tok = raw_tok
                .trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ',' | ';' | ':' | '"' | '\''))
                .trim_start_matches(['v', 'V']);
            if is_semver_like(tok) {
                return Some(tok.to_string());
            }
        }
    }
    None
}

fn is_semver_like(token: &str) -> bool {
    if token.is_empty() || token.len() > 64 {
        return false;
    }
    let core = token
        .split_once(['-', '+'])
        .map_or(token, |(head, _)| head);
    let mut parts = core.split('.');
    let Some(major) = parts.next() else {
        return false;
    };
    let Some(minor) = parts.next() else {
        return false;
    };
    let rest: Vec<&str> = parts.collect();
    if rest.len() > 2 {
        return false;
    }
    let numeric_ok = [major, minor]
        .into_iter()
        .chain(rest)
        .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()));
    if !numeric_ok {
        return false;
    }
    if let Some((_, suffix)) = token.split_once(['-', '+']) {
        !suffix.is_empty()
            && suffix
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
    } else {
        true
    }
}

fn build_probe_command(
    program: &Path,
    args: &[&str],
    profile_env: &BTreeMap<String, String>,
) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in profile_env {
        cmd.env(k, expand_tilde(v));
    }
    // Strip session-scoped markers after applying profile_env so callers passing a full SpawnSpec
    // environment cannot re-inject ELIV_* or parent-session markers into a version probe.
    for key in SCRUBBED_SESSION_ENV_VARS {
        cmd.env_remove(key);
    }
    for key in [
        "ELIV_URL",
        "ELIV_SESSION_ID",
        "ELIV_PROJECT_ID",
        "ELIV_PROFILE",
        "ELIV_DELEGATED",
        "AGY_CLI_OSC7501",
    ] {
        cmd.env_remove(key);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn read_bounded_and_drain<R: Read>(mut reader: R, cap: usize) -> String {
    let mut captured = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if captured.len() < cap {
                    let take = n.min(cap - captured.len());
                    captured.extend_from_slice(&chunk[..take]);
                }
            }
        }
    }
    String::from_utf8_lossy(&captured).into_owned()
}

fn kill_probe_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let pid = child.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Runs a harness binary's version flag with strict timeout, bounded output capture, and no console window.
pub fn probe_binary_version(
    harness: HarnessKind,
    program: &Path,
    profile_env: &BTreeMap<String, String>,
    timeout: Duration,
) -> Option<String> {
    let provider = provider_for(harness);
    let args = provider.version_args()?;
    let mut cmd = build_probe_command(program, args, profile_env);

    let mut child = cmd.spawn().ok()?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    const MAX_CAPTURE_BYTES: usize = 8 * 1024;
    let out_handle = std::thread::spawn(move || {
        stdout_pipe
            .map(|pipe| read_bounded_and_drain(pipe, MAX_CAPTURE_BYTES))
            .unwrap_or_default()
    });
    let err_handle = std::thread::spawn(move || {
        stderr_pipe
            .map(|pipe| read_bounded_and_drain(pipe, MAX_CAPTURE_BYTES))
            .unwrap_or_default()
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_probe_tree(&mut child);
                    break None;
                }
                std::thread::sleep(Duration::from_millis(12));
            }
            Err(_) => {
                kill_probe_tree(&mut child);
                break None;
            }
        }
    };

    // Bail before joining reader threads on timeout or failure so an orphaned grandchild holding
    // inherited pipe handles can never block the caller indefinitely.
    if !status.is_some_and(|st| st.success()) {
        return None;
    }
    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    provider.parse_version(&stdout, &stderr)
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

    #[test]
    fn extract_semver_parses_all_harness_formats_and_ignores_noise() {
        assert_eq!(
            extract_semver_token("2.1.334 (Claude Code)\n"),
            Some("2.1.334".to_string())
        );
        assert_eq!(extract_semver_token("1.5.21\r\n"), Some("1.5.21".to_string()));
        assert_eq!(extract_semver_token("1.7.0\n"), Some("1.7.0".to_string()));
        assert_eq!(
            extract_semver_token("\x1b[32mv2.4.0-beta.1\x1b[0m"),
            Some("2.4.0-beta.1".to_string())
        );
        assert_eq!(
            extract_semver_token("\x1b]0;title 9.9.9\x071.5.21\n"),
            Some("1.5.21".to_string())
        );
        assert_eq!(extract_semver_token("Error: command not found"), None);
        assert_eq!(extract_semver_token("   \n  "), None);
    }

    #[test]
    fn build_probe_command_scrubs_eliv_session_vars_even_from_profile_env() {
        let mut env = BTreeMap::new();
        env.insert("CLAUDE_CONFIG_DIR".to_string(), "~/.claude-api".to_string());
        env.insert("ELIV_SESSION_ID".to_string(), "sess-123".to_string());
        env.insert("ELIV_URL".to_string(), "http://127.0.0.1:7420".to_string());
        env.insert("ELIV_LAUNCH_PROMPT".to_string(), "1".to_string());
        env.insert(crate::codex::context::ENV_KEY.into(), "[]".into());
        env.insert("ELIV_DELEGATED".to_string(), "1".to_string());
        env.insert("AGY_CLI_OSC7501".to_string(), "on".to_string());

        let cmd = build_probe_command(Path::new("claude"), &["--version"], &env);
        let envs: BTreeMap<_, _> = cmd.get_envs().collect();
        assert!(envs.get(OsStr::new("CLAUDE_CONFIG_DIR")).and_then(|v| *v).is_some());
        for forbidden in [
            "ELIV_SESSION_ID",
            "ELIV_URL",
            "ELIV_LAUNCH_PROMPT",
            crate::codex::context::ENV_KEY,
            "ELIV_DELEGATED",
            "AGY_CLI_OSC7501",
        ] {
            assert_eq!(
                envs.get(OsStr::new(forbidden)).copied(),
                Some(None),
                "{forbidden} must be removed from probe env"
            );
        }
    }

    #[test]
    fn probe_binary_version_returns_promptly_on_timeout_without_hanging() {
        let dir = std::env::temp_dir().join(format!("eliv-probe-timeout-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(windows)]
        let script = {
            let path = dir.join("hang.cmd");
            std::fs::write(&path, "@echo off\r\nping -n 10 127.0.0.1 >nul\r\n").unwrap();
            path
        };
        #[cfg(not(windows))]
        let script = {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join("hang.sh");
            std::fs::write(&path, "#!/bin/sh\nsleep 10\n").unwrap();
            let mut perms = std::fs::metadata(&path).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&path, perms).unwrap();
            path
        };

        let start = Instant::now();
        let ver = probe_binary_version(
            HarnessKind::Claude,
            &script,
            &BTreeMap::new(),
            Duration::from_millis(120),
        );
        let elapsed = start.elapsed();
        assert_eq!(ver, None);
        assert!(
            elapsed < Duration::from_secs(4),
            "timeout probe should bail quickly, took {elapsed:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_spec_preserves_profile_env_and_strips_session_markers() {
        let mut profile = ProfileConfig::starter_for(HarnessKind::Claude);
        profile
            .env
            .insert("CLAUDE_CONFIG_DIR".to_string(), "~/.claude-api".to_string());
        let cwd = std::env::temp_dir();

        let (spec, display) = provider_for(HarnessKind::Claude)
            .build_update_spec(&profile, &cwd)
            .expect("claude update spec");
        assert_eq!(spec.args, vec!["update"]);
        assert_eq!(display, "claude update");
        assert!(spec.env.contains_key("CLAUDE_CONFIG_DIR"));
        assert!(!spec.env.contains_key("ELIV_SESSION_ID"));
        assert!(spec.env_remove.iter().any(|k| k == "ELIV_SESSION_ID"));
        assert!(spec.env_remove.iter().any(|k| k == "CLAUDECODE"));

        assert!(
            provider_for(HarnessKind::Shell)
                .build_update_spec(&ProfileConfig::starter_for(HarnessKind::Shell), &cwd)
                .is_none()
        );
    }
}
