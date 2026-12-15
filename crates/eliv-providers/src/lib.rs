pub mod agy;
pub mod claude;
pub mod codex;
pub mod context;
pub mod git_exclude;
pub mod import_util;
pub mod pi;
#[cfg(test)]
mod project_launch_tests;
pub mod shell;
pub mod usage;
pub mod util;

pub use usage::UsageTranscriptFile;

use eliv_core::config::{ProfileConfig, expand_tilde, normalize_path};
use eliv_core::error::Result;
use eliv_core::transcript::TranscriptDocument;
use eliv_core::types::{
    HarnessKind, HookMode, ImportableSession, ProjectProviderStatus, ProviderCapabilities,
    ProviderUsageSnapshot, SessionRecord, SessionStatus, SpawnSpec, now_ms,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// Runtime launch context passed to a provider when constructing interactive, resume, or delegate specs.
pub struct SessionContext<'a> {
    pub session_id: &'a str,
    pub project_id: &'a str,
    pub profile_name: &'a str,
    pub cwd: &'a Path,
    pub eliv_url: &'a str,
    pub data_dir: &'a Path,
    pub eliv_exe: Option<&'a Path>,
    /// Extra launch arguments the project sets for this harness (`docs/providers.md` §1.2). A provider places them
    /// right after the profile's own arguments and before any `--` prompt separator; a shell takes none.
    pub project_args: &'a [String],
    /// Environment variables the project sets, layered over the profile's `env` by `util::base_env`.
    pub project_env: &'a BTreeMap<String, String>,
    /// The absolute folder holding the files attached to the draft the session started from
    /// (`eliv_core::attachments`), while it exists. `claude` lists it in its per-session settings
    /// (`permissions.additionalDirectories`), `agy` adds it with `--add-dir`, so the session reads the files without
    /// asking; `pi` reads the absolute paths in its prompt as they are.
    pub attachment_dir: Option<&'a Path>,
}

impl SessionContext<'_> {
    /// `--add-dir <folder>` for [`SessionContext::attachment_dir`], or nothing, for a harness that takes the flag
    /// (`agy`). It goes after the project's arguments and before any `--` prompt separator.
    pub fn attachment_dir_args(&self) -> Vec<String> {
        self.attachment_dir
            .map(|dir| vec!["--add-dir".to_string(), dir.to_string_lossy().into_owned()])
            .unwrap_or_default()
    }
}

/// How an interactive session's first prompt reaches the harness (`docs/providers.md` §1.1). ELIV never types it
/// into the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchPromptDelivery {
    /// As one of the harness's own launch arguments.
    Argument,
    /// The provider's own extension asks the daemon for it once the harness has started
    /// (`POST /api/sessions/{id}/launch-prompt`).
    Pull,
    /// The program takes no prompt.
    Unsupported,
}

/// Whether a program is a Windows batch shim (`pi.cmd`, `claude.cmd`). Windows runs one through `cmd.exe`, which
/// re-reads the whole command line with its own rules: a line break ends it and a quote in an argument can turn
/// the rest into commands. Free text must never be an argument to one.
pub fn is_batch_shim(program: &Path) -> bool {
    program
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

/// The first character of `arg` that `cmd.exe` could read as syntax when the argument reaches a batch shim
/// (`docs/providers.md` §1.2). `portable-pty` quotes an argument only when it holds a space, tab or quote, so the
/// rest arrive bare: `& | < > ^` split or redirect the line, `%` and `!` expand variables even inside quotes, `"`
/// ends a quote, `( )` close a block in shims that run `%*` inside one, and a control character can end the line.
pub fn batch_shim_unsafe_char(arg: &str) -> Option<char> {
    arg.chars()
        .find(|c| c.is_control() || matches!(c, '"' | '%' | '!' | '^' | '&' | '|' | '<' | '>' | '(' | ')'))
}

/// Query parameters for discovering existing native sessions that can be imported into ELIV.
#[derive(Debug, Clone)]
pub struct ImportDiscoveryQuery<'a> {
    pub profile_name: &'a str,
    pub project_root: &'a Path,
    pub include_other_dirs: bool,
    pub limit: usize,
}

/// Turn boundary signals used by delegation tracking (bare SessionStart/idle flips never qualify).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnHookEvent {
    TurnStart,
    TurnEnd {
        last_assistant_message: Option<String>,
        stop_hook_active: bool,
        /// Set when the harness gave up on the turn with a terminal error (e.g. Pi
        /// `stopReason: "error"` after its automatic retries were exhausted).
        error: Option<String>,
    },
}

/// Subagent lifecycle signals emitted by a harness (e.g. Claude `SubagentStart` / `SubagentStop`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubagentHookEvent {
    Started(String),
    Stopped(String),
    ClearAll,
}

/// Distinguishes a harness auto-generated summary (e.g. Claude `ai-title`, Agy summary) from an
/// explicit in-harness rename (e.g. Claude `/rename` `custom-title`, Pi `/name` `session_info`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeTitleKind {
    Auto,
    Custom,
}

impl NativeTitleKind {
    pub fn to_origin(self) -> eliv_core::TitleOrigin {
        match self {
            Self::Auto => eliv_core::TitleOrigin::NativeAuto,
            Self::Custom => eliv_core::TitleOrigin::NativeCustom,
        }
    }
}

/// A title extracted from a harness's native transcript, local index, or hook payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeTitle {
    pub title: String,
    pub kind: NativeTitleKind,
}

/// File or DB cursor (`file_len`, `mtime_ms`) used to skip unchanged backing stores during sweeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TitleCursor {
    pub file_len: i64,
    pub mtime_ms: i64,
}

/// Result of probing a session's native title store when it exists and changed since `known_cursor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeTitleProbe {
    pub title: Option<NativeTitle>,
    pub cursor: TitleCursor,
}

/// Which execution context inside a session emitted a lifecycle hook.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum HookActor {
    /// The main session thread (or a harness without subagent attribution).
    #[default]
    Main,
    /// A specific harness-managed subagent identified by its agent ID.
    Subagent(String),
    /// A subagent/worker event whose payload did not include an `agent_id`
    /// (e.g. Claude `Notification` with `notification_type: "worker_permission_prompt"`).
    AnySubagent,
}

/// Unified lifecycle signal normalized from a provider's raw hook payload.
#[derive(Debug, Default, Clone)]
pub struct NormalizedHookEvent {
    pub native_session_id: Option<String>,
    pub transcript_path: Option<String>,
    pub prompt_text: Option<String>,
    /// Native session title reported directly by a hook (e.g. Pi `session_info_changed` / `sessionName`).
    pub native_title: Option<NativeTitle>,
    pub touched_file: Option<(String, Option<String>)>,
    pub next_status: Option<(SessionStatus, Option<String>)>,
    pub record_activity: bool,
    pub refresh_git: bool,
    pub turn_event: Option<TurnHookEvent>,
    pub is_post_tool_checkpoint: bool,
    pub subagent_event: Option<SubagentHookEvent>,
    /// The harness says it has just finished compacting the conversation. A provider with no such hook leaves this
    /// `false`; ELIV then learns of the compaction from the transcript (`TranscriptBlock::Compaction`).
    pub compacted: bool,
    /// Which execution context inside the session emitted this hook (main thread vs a subagent).
    pub actor: HookActor,
    /// True when this hook proves its `actor` is actively executing again (e.g. tool start, tool
    /// completion/failure, or elicitation response), so a `Waiting` state held by that actor clears
    /// back to `Working` without turning an `Idle` session `Working` or marking the main turn active.
    pub resumes_work: bool,
}

/// Self-contained provider contract for a coding CLI harness.
/// Future per-provider features (usage/quota probes, model catalogs, session importers) extend this trait.
pub trait HarnessProvider: Send + Sync {
    fn kind(&self) -> HarnessKind;
    fn capabilities(&self) -> ProviderCapabilities;

    /// Translate a shared project selection into interactive launch inputs and a public report.
    /// A shell and other providers without support receive nothing.
    fn plan_context(
        &self,
        _request: &context::Request<'_>,
    ) -> std::result::Result<context::Plan, String> {
        Ok(context::Plan::default())
    }

    fn hook_mode(&self) -> HookMode {
        self.capabilities().hook_mode
    }

    /// Writes any ephemeral hook asset inside ELIV's own `data_dir` (never touches global or project files).
    fn prepare_ephemeral(&self, _data_dir: &Path, _eliv_exe: &Path) -> Result<Option<PathBuf>> {
        Ok(None)
    }

    /// Inspects hook readiness for a specific project root.
    fn inspect_project_hooks(
        &self,
        project_root: &Path,
        data_dir: &Path,
        eliv_exe: Option<&Path>,
    ) -> ProjectProviderStatus;

    /// Installs or syncs a project-local hook file (no-op for ephemeral/none providers).
    fn install_project_hooks(
        &self,
        project_root: &Path,
        data_dir: &Path,
        eliv_exe: &Path,
    ) -> Result<ProjectProviderStatus> {
        let _ = self.prepare_ephemeral(data_dir, eliv_exe)?;
        Ok(self.inspect_project_hooks(project_root, data_dir, Some(eliv_exe)))
    }

    /// Cleanly removes ELIV's project-local hook entry without disturbing user/other-tool hooks.
    fn uninstall_project_hooks(
        &self,
        project_root: &Path,
        data_dir: &Path,
        eliv_exe: Option<&Path>,
    ) -> Result<ProjectProviderStatus> {
        Ok(self.inspect_project_hooks(project_root, data_dir, eliv_exe))
    }

    /// How `build_interactive_spec` hands over a first prompt.
    fn launch_prompt_delivery(&self) -> LaunchPromptDelivery {
        LaunchPromptDelivery::Unsupported
    }

    /// The spec for a new interactive session. `prompt` is the first message, when the session starts with one;
    /// a provider delivers it as `launch_prompt_delivery` says, or ignores it when it takes none.
    fn build_interactive_spec(
        &self,
        profile: &ProfileConfig,
        ctx: &SessionContext<'_>,
        prompt: Option<&str>,
    ) -> SpawnSpec;

    fn build_resume_spec(
        &self,
        profile: &ProfileConfig,
        session: &SessionRecord,
        ctx: &SessionContext<'_>,
    ) -> SpawnSpec;

    /// Whether a delegated child pulls its initial prompt (`seq 0`) from the daemon inbox
    /// instead of receiving it via launch CLI arguments (`true` for Pi, `false` for Claude).
    fn initial_prompt_via_inbox(&self) -> bool {
        false
    }

    fn build_delegate_spec(
        &self,
        profile: &ProfileConfig,
        ctx: &SessionContext<'_>,
        prompt: &str,
        model_override: Option<&str>,
        effort_override: Option<&str>,
        depth: u32,
    ) -> SpawnSpec;

    fn build_delegate_resume_spec(
        &self,
        profile: &ProfileConfig,
        session: &SessionRecord,
        ctx: &SessionContext<'_>,
        _followup_prompt: Option<&str>,
        depth: u32,
    ) -> SpawnSpec {
        let mut spec = self.build_resume_spec(profile, session, ctx);
        spec.env.insert("ELIV_DELEGATED".to_string(), "1".to_string());
        spec.env
            .insert("ELIV_DELEGATION_DEPTH".to_string(), depth.to_string());
        spec
    }

    fn normalize_hook(&self, event_name: &str, payload: &Value) -> NormalizedHookEvent;

    fn resolve_transcript_path(
        &self,
        session: &SessionRecord,
        profile: Option<&ProfileConfig>,
    ) -> Option<PathBuf>;

    fn parse_transcript_lines(
        &self,
        session_id: &str,
        native_session_id: Option<String>,
        lines: &[String],
    ) -> TranscriptDocument;

    /// Discovers existing native sessions on disk (read-only) for import into ELIV.
    fn discover_importable_sessions(
        &self,
        _profile: &ProfileConfig,
        _query: &ImportDiscoveryQuery<'_>,
    ) -> Vec<ImportableSession> {
        Vec::new()
    }

    /// Lightweight read-only probe for a session's native title/summary on disk.
    /// Returns `None` when no backing store exists or when `known_cursor` already matches it.
    fn probe_native_title(
        &self,
        _session: &SessionRecord,
        _profile: Option<&ProfileConfig>,
        _known_cursor: Option<TitleCursor>,
    ) -> Option<NativeTitleProbe> {
        None
    }

    /// Batch variant of [`Self::probe_native_title`] used during startup sweeps so DB-backed providers
    /// (such as Antigravity's `conversation_summaries.db`) can open their index once per batch.
    fn probe_native_titles_batch(
        &self,
        jobs: &[(&SessionRecord, Option<&ProfileConfig>, Option<TitleCursor>)],
    ) -> Vec<Option<NativeTitleProbe>> {
        jobs.iter()
            .map(|(session, profile, cursor)| self.probe_native_title(session, *profile, *cursor))
            .collect()
    }

    /// Extension point for per-provider usage/quota probes.
    fn probe_usage(&self, _profile: &ProfileConfig) -> ProviderUsageSnapshot {
        ProviderUsageSnapshot {
            harness: self.kind(),
            available: false,
            summary: None,
            checked_at: now_ms(),
        }
    }

    /// Canonical local config/data directory where this profile stores transcripts.
    fn usage_config_dir(&self, profile: &ProfileConfig) -> Option<PathBuf> {
        usage::usage_config_dir_for(self.kind(), profile)
    }

    /// Read-only discovery of all local transcript files (including subagent logs) for usage indexing.
    fn discover_usage_files(&self, _profile: &ProfileConfig) -> Vec<UsageTranscriptFile> {
        Vec::new()
    }

    /// Parses one slice of transcript lines into deduplicated local usage events.
    fn parse_usage_lines(
        &self,
        _lines: &[String],
        _base_line: u64,
        _is_subagent: bool,
        _fallback_ts_ms: i64,
    ) -> Vec<eliv_core::usage::UsageEvent> {
        Vec::new()
    }

    /// CLI arguments used to query the installed binary version (e.g. `["--version"]`), or `None` when unsupported.
    fn version_args(&self) -> Option<&'static [&'static str]> {
        None
    }

    /// Parses the installed version from the output of [`Self::version_args`].
    fn parse_version(&self, stdout: &str, stderr: &str) -> Option<String> {
        util::extract_semver_token(stdout).or_else(|| util::extract_semver_token(stderr))
    }

    /// Run a private copy when the updater would otherwise lock the file it replaces.
    fn stage_update_binary(&self, _spec: &SpawnSpec) -> bool {
        false
    }

    /// Recognize non-fatal diagnostics without sending raw terminal output as a status message.
    fn update_warning(&self, _output: &[u8]) -> Option<String> {
        None
    }

    /// Builds the direct `SpawnSpec` and display command for running this harness's official CLI updater,
    /// or `None` when the harness does not support self-updates (e.g. `shell`).
    fn build_update_spec(
        &self,
        _profile: &ProfileConfig,
        _cwd: &Path,
    ) -> Option<(SpawnSpec, String)> {
        None
    }
}

pub use util::probe_binary_version;

static CODEX: codex::CodexProvider = codex::CodexProvider;
static CLAUDE: claude::ClaudeProvider = claude::ClaudeProvider;
static AGY: agy::AgyProvider = agy::AgyProvider;
static PI: pi::PiProvider = pi::PiProvider;
static SHELL: shell::ShellProvider = shell::ShellProvider;

pub fn provider_for(kind: HarnessKind) -> &'static dyn HarnessProvider {
    match kind {
        HarnessKind::Claude => &CLAUDE,
        HarnessKind::Codex => &CODEX,
        HarnessKind::Agy => &AGY,
        HarnessKind::Pi => &PI,
        HarnessKind::Shell => &SHELL,
    }
}

pub fn all_providers() -> [&'static dyn HarnessProvider; 5] {
    [&CLAUDE, &CODEX, &AGY, &PI, &SHELL]
}

/// Refreshes all ephemeral CLI hook assets inside ELIV's own `data_dir` on daemon startup.
pub fn prepare_all_ephemeral(data_dir: &Path, eliv_exe: &Path) {
    for provider in all_providers() {
        let _ = provider.prepare_ephemeral(data_dir, eliv_exe);
    }
}

/// Inspects provider hook readiness for one registered project.
pub fn inspect_project_all(
    project_root: &Path,
    data_dir: &Path,
    eliv_exe: Option<&Path>,
) -> Vec<ProjectProviderStatus> {
    all_providers()
        .into_iter()
        .map(|p| p.inspect_project_hooks(project_root, data_dir, eliv_exe))
        .collect()
}

pub fn resolve_transcript_path(
    session: &SessionRecord,
    profile: Option<&ProfileConfig>,
) -> Option<PathBuf> {
    if let Some(explicit) = &session.transcript_path {
        let p = PathBuf::from(expand_tilde(explicit));
        if p.is_file() {
            return Some(p);
        }
    }
    provider_for(session.harness).resolve_transcript_path(session, profile)
}

/// Reads a regular file's `(file_len, mtime_ms)` cursor without opening it.
pub fn file_title_cursor(path: &Path) -> Option<TitleCursor> {
    let meta = std::fs::metadata(path).ok()?;
    let file_len = i64::try_from(meta.len()).ok()?;
    let mtime_ms = import_util::file_mtime_ms(&meta);
    Some(TitleCursor { file_len, mtime_ms })
}

pub fn parse_transcript_file(
    harness: HarnessKind,
    session_id: &str,
    native_session_id: Option<String>,
    path: &Path,
) -> Result<TranscriptDocument> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let lines: Vec<String> = reader.lines().map_while(std::result::Result::ok).collect();
    let mut doc = provider_for(harness).parse_transcript_lines(session_id, native_session_id, &lines);
    doc.source_path = Some(normalize_path(path));
    Ok(doc)
}

/// Extracts the latest non-empty assistant text reply from a session's native transcript file.
pub fn extract_last_assistant_reply(
    session: &SessionRecord,
    profile: Option<&ProfileConfig>,
) -> Option<String> {
    let path = resolve_transcript_path(session, profile)?;
    let doc = parse_transcript_file(
        session.harness,
        &session.id,
        session.native_session_id.clone(),
        &path,
    )
    .ok()?;
    for item in doc.items.iter().rev() {
        if item.role != eliv_core::TranscriptRole::Assistant {
            continue;
        }
        let texts: Vec<&str> = item
            .blocks
            .iter()
            .filter_map(|b| match b {
                eliv_core::TranscriptBlock::Text { text } => {
                    let trimmed = text.trim();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed)
                    }
                }
                _ => None,
            })
            .collect();
        if !texts.is_empty() {
            return Some(texts.join("\n\n"));
        }
    }
    None
}

/// Formats a harness-native PostToolUse hook JSON output delivering a queued parent message.
pub fn format_post_tool_context_output(harness: HarnessKind, message: &str) -> Option<Value> {
    match harness {
        HarnessKind::Claude | HarnessKind::Codex => Some(serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "PostToolUse",
                "additionalContext": message,
            }
        })),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hook_activity_excludes_session_start_and_includes_agent_turns() {
        let empty = json!({});
        assert!(!provider_for(HarnessKind::Claude).normalize_hook("SessionStart", &empty).record_activity);
        assert!(provider_for(HarnessKind::Claude).normalize_hook("UserPromptSubmit", &empty).record_activity);
        assert!(provider_for(HarnessKind::Claude).normalize_hook("PreToolUse", &empty).record_activity);
        assert!(provider_for(HarnessKind::Claude).normalize_hook("PostToolUse", &empty).record_activity);
        assert!(provider_for(HarnessKind::Claude).normalize_hook("PostToolUseFailure", &empty).record_activity);
        assert!(provider_for(HarnessKind::Claude).normalize_hook("ElicitationResult", &empty).record_activity);
        assert!(provider_for(HarnessKind::Claude).normalize_hook("Stop", &empty).record_activity);

        assert!(!provider_for(HarnessKind::Pi).normalize_hook("session_start", &empty).record_activity);
        assert!(provider_for(HarnessKind::Pi).normalize_hook("agent_start", &empty).record_activity);
        assert!(provider_for(HarnessKind::Pi).normalize_hook("tool_result", &empty).record_activity);
        assert!(provider_for(HarnessKind::Pi).normalize_hook("agent_settled", &empty).record_activity);
        assert!(!provider_for(HarnessKind::Pi).normalize_hook("agent_end", &empty).record_activity);

        assert!(!provider_for(HarnessKind::Agy).normalize_hook("SessionStart", &empty).record_activity);
        assert!(provider_for(HarnessKind::Agy).normalize_hook("PreInvocation", &empty).record_activity);
        assert!(provider_for(HarnessKind::Agy).normalize_hook("PostToolUse", &empty).record_activity);
        assert!(provider_for(HarnessKind::Agy).normalize_hook("Stop", &empty).record_activity);
    }
}
