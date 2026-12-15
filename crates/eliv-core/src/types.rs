use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HarnessKind {
    Claude,
    Codex,
    Agy,
    Pi,
    Shell,
}

impl HarnessKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Agy => "agy",
            Self::Pi => "pi",
            Self::Shell => "shell",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "agy" => Some(Self::Agy),
            "pi" => Some(Self::Pi),
            "shell" => Some(Self::Shell),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionKind {
    Interactive,
    Delegated,
    External,
}

impl SessionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Interactive => "interactive",
            Self::Delegated => "delegated",
            Self::External => "external",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "interactive" => Some(Self::Interactive),
            "delegated" => Some(Self::Delegated),
            "external" => Some(Self::External),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionStatus {
    Starting,
    Working,
    Waiting,
    Idle,
    Settled,
    Error,
}

impl SessionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Idle => "idle",
            Self::Settled => "settled",
            Self::Error => "error",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "starting" => Some(Self::Starting),
            "working" => Some(Self::Working),
            "waiting" => Some(Self::Waiting),
            "idle" => Some(Self::Idle),
            "settled" => Some(Self::Settled),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TitleSource {
    Auto,
    User,
}

impl TitleSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::User => "user",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "user" => Some(Self::User),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileSource {
    Hook,
    CliOpen,
    TerminalLink,
}

impl FileSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hook => "hook",
            Self::CliOpen => "cli_open",
            Self::TerminalLink => "terminal_link",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "hook" => Some(Self::Hook),
            "cli_open" => Some(Self::CliOpen),
            "terminal_link" => Some(Self::TerminalLink),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectActionMode {
    #[default]
    Terminal,
    Background,
}

/// A user-configured runnable command scoped to a project (e.g. test runner, dev server).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectAction {
    #[serde(default)]
    pub id: String,
    pub label: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default)]
    pub mode: ProjectActionMode,
}

/// A lightweight companion shell PTY attached to a session (hosted inside the Files workspace, never in the rail).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanionTerminalView {
    pub pty_id: String,
    pub session_id: String,
    pub title: String,
    pub cwd: String,
    pub alive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

/// Output summary of a background project action run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectActionRunResult {
    pub action_id: String,
    pub label: String,
    pub exit_code: i32,
    pub ok: bool,
    pub output: String,
}

/// Compatibility with Codex-only project settings.
pub type CodexContextSource = ContextSource;

/// Explicitly selected guide and skill paths, relative to one folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextSource {
    pub root: String,
    pub guide: Option<String>,
    pub skills: Option<String>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderAccess {
    #[default]
    Inherit,
    Workspace,
}

/// User intent. Keep provider flags, file contents and discovery results out of SQLite.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectFolder {
    pub root: String,
    #[serde(default)]
    pub access: FolderAccess,
    pub instructions: Option<String>,
    pub skills: Option<String>,
}

impl ProjectFolder {
    pub fn active(&self) -> bool {
        self.access == FolderAccess::Workspace
            || self.instructions.is_some()
            || self.skills.is_some()
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectContextSpec {
    pub folders: Vec<ProjectFolder>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillDirectory {
    pub path: String,
    pub count: usize,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct FolderInfo {
    pub root: String,
    pub guides: Vec<String>,
    pub skills: Vec<SkillDirectory>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextFeature {
    Access,
    Instructions,
    Skills,
    Launch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextReadiness {
    Ready,
    NeedsAction,
    Unavailable,
    Conflict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextDelivery {
    Native,
    ProviderSupplied,
    IndexOnly,
    None,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextReport {
    pub root: String,
    pub feature: ContextFeature,
    pub readiness: ContextReadiness,
    pub delivery: ContextDelivery,
    pub detail: String,
}

/// Extra CLI arguments a project attaches per harness (`claude`, `codex`, `agy`, `pi`).
pub type ProjectLaunchArgs = BTreeMap<HarnessKind, Vec<String>>;

/// Extra arguments a project sets for `harness`; shells take none.
pub fn project_args_for(args: &ProjectLaunchArgs, harness: HarnessKind) -> &[String] {
    if harness == HarnessKind::Shell {
        return &[];
    }
    args.get(&harness).map(Vec::as_slice).unwrap_or(&[])
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub root_path: String,
    pub default_profile: Option<String>,
    pub archived: bool,
    pub created_at: i64,
    pub updated_at: i64,
    /// `single` or `wrapper` as chosen in Settings; `None` means detected (`docs/workspaces.md`).
    #[serde(default)]
    pub layout: Option<String>,
    /// Extra base refs for Branch diffs.
    #[serde(default)]
    pub base_branches: Vec<String>,
    /// Runnable project actions.
    #[serde(default)]
    pub actions: Vec<ProjectAction>,
    /// Extra launch arguments per harness; omitted from broadcast records and served by `ProjectSettingsView`.
    #[serde(default, skip_serializing)]
    pub launch_args: ProjectLaunchArgs,
    #[serde(default, skip_serializing)]
    pub project_context: ProjectContextSpec,
    /// Local paths belong only in the settings view.
    #[serde(default, skip_serializing)]
    pub codex_context: Vec<CodexContextSource>,
    /// Project environment variables; omitted from broadcast records and served by `ProjectSettingsView`.
    #[serde(default, skip_serializing)]
    pub env: BTreeMap<String, String>,
}

/// A change to a project's settings; `None` leaves a field as it is.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProjectPatch {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub default_profile: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub layout: Option<Option<String>>,
    pub base_branches: Option<Vec<String>>,
    pub actions: Option<Vec<ProjectAction>>,
    pub launch_args: Option<ProjectLaunchArgs>,
    pub project_context: Option<ProjectContextSpec>,
    pub codex_context: Option<Vec<CodexContextSource>>,
    pub env: Option<BTreeMap<String, String>>,
}

/// Tells a missing field (`None`) from an explicit `null` (`Some(None)`).
pub(crate) fn double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// A project's settings as the Projects screen shows them.
#[derive(Debug, Clone, Serialize)]
pub struct ProjectSettingsView {
    pub project: ProjectRecord,
    /// The layout in effect: the stored choice, else detected.
    pub layout: String,
    pub layout_detected: String,
    /// The base refs in effect for Branch diffs.
    pub base_branches: Vec<String>,
    /// The runnable actions for this project.
    pub actions: Vec<ProjectAction>,
    /// Extra CLI arguments per harness (`claude`, `codex`, `agy`, `pi`).
    pub launch_args: ProjectLaunchArgs,
    pub codex_context: Vec<CodexContextSource>,
    pub project_context: ProjectContextSpec,
    pub folder_info: Vec<FolderInfo>,
    pub context_reports: BTreeMap<String, Vec<ContextReport>>,
    /// Project environment variables applied over profile env.
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub project_id: String,
    pub profile_name: String,
    pub harness: HarnessKind,
    pub kind: SessionKind,
    pub parent_session_id: Option<String>,
    pub title: String,
    pub title_source: TitleSource,
    pub status: SessionStatus,
    pub cwd: String,
    pub git_branch: Option<String>,
    pub git_dirty_files: Option<i64>,
    pub git_insertions: Option<i64>,
    pub git_deletions: Option<i64>,
    pub native_session_id: Option<String>,
    pub transcript_path: Option<String>,
    pub exit_code: Option<i32>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_activity_at: i64,
    pub settled_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DelegationState {
    Queued,
    Running,
    Replied,
    Failed,
    Cancelled,
}

impl DelegationState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Replied => "replied",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "replied" => Some(Self::Replied),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }

    pub fn is_wait_done(self) -> bool {
        matches!(self, Self::Replied | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegationSummary {
    pub state: DelegationState,
    pub prompt: String,
    pub result_summary: Option<String>,
    pub last_message: Option<String>,
    pub replied_seq: Option<i64>,
    pub queued_messages: usize,
    pub user_stepped_in: bool,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionView {
    #[serde(flatten)]
    pub session: SessionRecord,
    pub pty_alive: bool,
    #[serde(default)]
    pub delegation: Option<DelegationSummary>,
    /// Live harness-managed subagents currently running inside this session (e.g. Claude `SubagentStart`/`SubagentStop`).
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub active_subagents: u32,
    /// A wrapper-workspace session's own work (its git fields describe the wrapper root, so they are cleared).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<SessionWork>,
    /// The session's pull requests, open ones first, once fetched (`docs/workspaces.md`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prs: Vec<PullRequest>,
    /// When the harness last compacted the conversation, while nothing has been asked or answered since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compacted_at: Option<i64>,
    /// One-shot "done / needs input" attention flag owned by the daemon across all connected UIs.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unread_done: bool,
    /// `last_activity_at` timestamp for which the prompt-cache expiry warning was dismissed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_warning_dismissed_at: Option<i64>,
    /// CLI version captured in memory when the session's live PTY started (never persisted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spawned_version: Option<String>,
}

/// A pull request as ELIV shows it, read through `gh`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    /// `owner/name`.
    pub repo: String,
    pub number: i64,
    pub title: String,
    pub url: String,
    /// `open`, `draft`, `merged` or `closed`.
    pub state: String,
    /// `passing`, `failing`, `pending` or `none`.
    pub checks: String,
    /// `approved`, `changes_requested` or `review_required`, when GitHub has a decision.
    pub review: Option<String>,
    pub head_branch: String,
    /// The branch it merges into (GitHub's `baseRefName`): what Branch mode compares its head branch against.
    #[serde(default)]
    pub base_branch: Option<String>,
    pub updated_at: String,
    /// `true` when matched via the session's own branch or authored by the user; `false` for someone else's PR only
    /// mentioned in the transcript (shown in the Session sidebar, never on rail cards or Overview).
    #[serde(default)]
    pub own: bool,
}

/// One line of a session's own work in a wrapper workspace: its latest task (or branch, or repo), how many others it
/// touched, and the totals. See `docs/workspaces.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWork {
    pub label: String,
    pub extra: i64,
    pub files: i64,
    pub insertions: i64,
    pub deletions: i64,
    pub probed_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionFileRecord {
    pub id: i64,
    pub session_id: String,
    pub path: String,
    pub rel_path: Option<String>,
    pub source: FileSource,
    pub tool_name: Option<String>,
    pub line: Option<i64>,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegationRunRecord {
    pub session_id: String,
    pub prompt: String,
    pub state: DelegationState,
    pub model_override: Option<String>,
    pub effort_override: Option<String>,
    pub result_summary: Option<String>,
    pub last_message: Option<String>,
    pub replied_seq: Option<i64>,
    pub user_stepped_in: bool,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegationMessageRecord {
    pub id: i64,
    pub session_id: String,
    pub seq: i64,
    pub body: String,
    pub created_at: i64,
    pub delivered_at: Option<i64>,
    pub delivered_via: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DelegationRunView {
    pub run_id: String,
    pub parent_session_id: Option<String>,
    pub project_id: String,
    pub profile_name: String,
    pub harness: HarnessKind,
    pub title: String,
    pub session_status: SessionStatus,
    pub pty_alive: bool,
    pub state: DelegationState,
    pub prompt: String,
    pub model_override: Option<String>,
    pub effort_override: Option<String>,
    pub result_summary: Option<String>,
    pub last_message: Option<String>,
    pub replied_seq: Option<i64>,
    pub latest_seq: i64,
    pub queued_messages: usize,
    pub user_stepped_in: bool,
    pub exit_code: Option<i32>,
    pub error_message: Option<String>,
    pub transcript_path: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub messages: Vec<DelegationMessageRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookMode {
    None,
    EphemeralCli,
    ProjectLocal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnSpec {
    pub program: std::path::PathBuf,
    pub args: Vec<String>,
    pub cwd: std::path::PathBuf,
    pub env: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub env_remove: Vec<String>,
    pub assigned_native_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub hook_mode: HookMode,
    pub supports_resume: bool,
    pub supports_transcript: bool,
    pub supports_delegation: bool,
    pub supports_import: bool,
    pub supports_usage: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportableSession {
    pub native_session_id: String,
    pub harness: HarnessKind,
    pub profile_name: String,
    pub title: String,
    pub preview: Option<String>,
    pub cwd: Option<String>,
    pub git_branch: Option<String>,
    pub transcript_path: Option<String>,
    pub message_count: Option<u64>,
    pub created_at: Option<i64>,
    pub updated_at: i64,
    pub active_externally: bool,
    pub matches_project: bool,
    pub already_imported_session_id: Option<String>,
    pub already_imported_settled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportableSessionsResponse {
    pub project_id: String,
    pub project_root: String,
    pub total_available: usize,
    pub sessions: Vec<ImportableSession>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportBatchResult {
    pub imported: Vec<SessionView>,
    pub created_count: usize,
    pub existing_count: usize,
    pub skipped_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderUsageSnapshot {
    pub harness: HarnessKind,
    pub available: bool,
    pub summary: Option<String>,
    pub checked_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectProviderStatus {
    pub harness: HarnessKind,
    pub mode: HookMode,
    pub ready: bool,
    pub installed: bool,
    pub stale: bool,
    pub path: Option<String>,
    pub git_tracked: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectHooksView {
    pub project_id: String,
    pub providers: Vec<ProjectProviderStatus>,
}

fn default_true() -> bool {
    true
}

/// Prompt-cache expiry warning policy for a harness or profile (`warn_after_mins = 0` disables).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheWarningConfig {
    /// Minutes of idle inactivity before promoting a live idle session with a warning (`0` = disabled).
    #[serde(default)]
    pub warn_after_mins: u32,
    /// Minutes of idle inactivity after which the cache is considered expired and the warning clears.
    #[serde(default)]
    pub expire_after_mins: u32,
    /// Send a one-shot OS desktop notification when the warning triggers.
    #[serde(default = "default_true")]
    pub notify: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfilePublic {
    pub name: String,
    pub harness: HarnessKind,
    pub label: String,
    pub binary: String,
    /// Optional explicit 1–2 char alphanumeric icon corner badge (e.g. `A`, `2`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    pub available: bool,
    /// Resolved executable path on disk when `available` is true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_path: Option<String>,
    /// Cached installed CLI version (e.g. `2.1.334`), when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Whether this harness supports an official in-app CLI update command.
    #[serde(default)]
    pub supports_update: bool,
    /// Whether `binary` resolves to a `.cmd`/`.bat` shim (cannot take free-text prompts as arguments).
    #[serde(default)]
    pub is_batch_shim: bool,
    pub hook_mode: HookMode,
    pub supports_import: bool,
    #[serde(default)]
    pub supports_usage: bool,
    pub supports_delegation: bool,
    pub allow_delegation: bool,
    pub model: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    pub effort: Option<String>,
    /// Configured isolation directory (e.g. `CLAUDE_CONFIG_DIR`), when explicitly set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
    /// Optional per-profile prompt-cache expiry warning override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_warning: Option<CacheWarningConfig>,
}

/// Full editable view returned by `GET /api/profiles/:name` (includes `env`, args, and raw overrides).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileDetails {
    pub name: String,
    pub harness: HarnessKind,
    pub label: String,
    pub binary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub interactive_args: Vec<String>,
    #[serde(default)]
    pub delegate_args: Vec<String>,
    pub allow_delegation: Option<bool>,
    pub supports_delegation: bool,
    pub effective_allow_delegation: bool,
    pub model: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_warning: Option<CacheWarningConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default)]
    pub supports_update: bool,
    pub is_batch_shim: bool,
    pub hook_mode: HookMode,
}

/// Lifecycle state of an ephemeral in-app CLI update run (`POST /api/profiles/{name}/update`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileUpdateState {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

/// Live view of an ephemeral harness CLI update PTY run (never persisted to SQLite).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileUpdateView {
    pub run_id: String,
    pub pty_id: String,
    pub profile_name: String,
    pub profile_label: String,
    pub harness: HarnessKind,
    pub binary_path: String,
    /// All configured profile names whose resolved binary matches `binary_path`.
    #[serde(default)]
    pub shared_profiles: Vec<String>,
    /// Human-readable command shown in the modal PTY bar (e.g. `claude update`).
    pub command_display: String,
    pub state: ProfileUpdateState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_after: Option<String>,
    /// Provider diagnostic from the updater output, independent of its process exit code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
}

/// Single profile entry inside a `profile.versions_updated` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileVersionUpdate {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// A `PATH`-probed starter profile preset offered when adding profiles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfilePreset {
    pub id: String,
    pub harness: HarnessKind,
    pub label: String,
    pub binary: String,
    pub detected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_path: Option<String>,
    pub already_configured: bool,
    pub supports_delegation: bool,
    pub default_allow_delegation: bool,
    #[serde(default)]
    pub delegate_args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiPublic {
    pub theme: String,
    pub register: String,
    pub font_size: u16,
    pub font_family: String,
    pub line_height: f32,
    pub renderer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapResponse {
    pub version: String,
    pub config_path: String,
    pub ui: UiPublic,
    pub preferences: crate::preferences::PreferencesView,
    pub workbench_state: crate::preferences::WorkbenchState,
    #[serde(default)]
    pub session_ui: std::collections::BTreeMap<String, crate::preferences::SessionUiState>,
    pub model_catalog: crate::preferences::ModelCatalog,
    pub profiles: Vec<ProfilePublic>,
    pub projects: Vec<ProjectRecord>,
    pub project_hooks: std::collections::BTreeMap<String, Vec<ProjectProviderStatus>>,
    pub sessions: Vec<SessionView>,
    /// New sessions being composed, the most recently edited first.
    #[serde(default)]
    pub drafts: Vec<crate::drafts::DraftRecord>,
    /// Active or recently finished ephemeral CLI update runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profile_updates: Vec<ProfileUpdateView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub uptime_ms: u64,
    pub platform: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
#[allow(clippy::large_enum_variant)]
pub enum ServerEvent {
    #[serde(rename = "session.upsert")]
    SessionUpsert { session: SessionView },
    #[serde(rename = "sessions.refresh")]
    SessionsRefresh,
    #[serde(rename = "session.removed")]
    SessionRemoved { session_id: String },
    #[serde(rename = "draft.upsert")]
    DraftUpsert { draft: crate::drafts::DraftRecord },
    /// The draft was discarded, or sent: `session_id` then names the session that took its place.
    #[serde(rename = "draft.removed")]
    DraftRemoved {
        draft_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
    },
    #[serde(rename = "project.upsert")]
    ProjectUpsert { project: ProjectRecord },
    #[serde(rename = "project.removed")]
    ProjectRemoved { project_id: String },
    #[serde(rename = "profile.upsert")]
    ProfileUpsert { profile: ProfilePublic },
    #[serde(rename = "profile.removed")]
    ProfileRemoved { name: String },
    #[serde(rename = "profile.versions_updated")]
    ProfileVersionsUpdated { updates: Vec<ProfileVersionUpdate> },
    #[serde(rename = "profile.update_changed")]
    ProfileUpdateChanged { update: ProfileUpdateView },
    #[serde(rename = "project.hooks_updated")]
    ProjectHooksUpdated {
        project_id: String,
        providers: Vec<ProjectProviderStatus>,
    },
    #[serde(rename = "session.file_added")]
    SessionFileAdded {
        session_id: String,
        file: SessionFileRecord,
    },
    #[serde(rename = "session.file_removed")]
    SessionFileRemoved { session_id: String, file_id: i64 },
    #[serde(rename = "session.files_cleared")]
    SessionFilesCleared { session_id: String },
    #[serde(rename = "preview.open")]
    PreviewOpen {
        session_id: String,
        path: String,
        line: Option<u32>,
    },
    #[serde(rename = "preview.file_changed")]
    PreviewFileChanged { path: String, mtime_ms: i64 },
    #[serde(rename = "delegation.updated")]
    DelegationUpdated {
        session_id: String,
        parent_session_id: Option<String>,
        state: DelegationState,
        status: SessionStatus,
        result_summary: Option<String>,
        queued_messages: usize,
        user_stepped_in: bool,
        finished_at: Option<i64>,
    },
    #[serde(rename = "preferences.updated")]
    PreferencesUpdated {
        preferences: crate::preferences::PreferencesView,
    },
    #[serde(rename = "ui_state.updated")]
    UiStateUpdated {
        workbench_state: crate::preferences::WorkbenchState,
    },
    #[serde(rename = "session.ui_state_updated")]
    SessionUiStateUpdated {
        session_id: String,
        state: crate::preferences::SessionUiState,
    },
    #[serde(rename = "usage.updated")]
    UsageUpdated,
}
