use crate::delegation::DelegationCoordinator;
use crate::watcher::FileWatcher;
use eliv_core::config::{ElivConfig, ProfileConfig};
use eliv_core::db::{Db, SessionCompaction};
use eliv_core::preferences::{PreferencesView, SessionAttention, WorkbenchState, resolve_preferences};
use eliv_core::transcript::TranscriptDocument;
use eliv_core::types::{
    CompanionTerminalView, DelegationSummary, HarnessKind, ProfileDetails, ProfilePublic,
    ProjectLaunchArgs, ProjectRecord, ProjectSettingsView, ServerEvent, SessionRecord, SessionView,
    SessionWork, now_ms,
};
use eliv_core::workspace::{self, WorkspaceLayout};
use eliv_pty::PtyManager;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, broadcast};

const TRANSCRIPT_CACHE_CAPACITY: usize = 24;

/// Per-project launch settings read from SQLite, plus the `.cmd`/`.bat` shim argument guard.
#[derive(Debug, Default, Clone)]
pub(crate) struct ProjectLaunch {
    pub args: ProjectLaunchArgs,
    pub codex_context: Vec<eliv_core::CodexContextSource>,
    pub project_context: eliv_core::ProjectContextSpec,
    pub env: BTreeMap<String, String>,
}

impl ProjectLaunch {
    pub fn from_project(project: &ProjectRecord) -> Self {
        Self {
            args: project.launch_args.clone(),
            codex_context: project.codex_context.clone(),
            project_context: project.project_context.clone(),
            env: project.env.clone(),
        }
    }

    /// Apply only to this copy of an interactive launch. Side terminals, actions and
    /// delegated children retain their existing environment and hook configuration.
    pub async fn prepare_context(
        &mut self,
        profile: &ProfileConfig,
        exe: Option<&Path>,
    ) -> Result<(), String> {
        if !self.has_context(profile) || profile.harness == HarnessKind::Shell {
            return Ok(());
        }
        let launch = self.clone();
        let profile = profile.clone();
        let exe = exe.map(Path::to_owned);
        let (prepared, _) = tokio::task::spawn_blocking(move || {
            eliv_providers::context::discovery::validate_launch(&launch.project_context)?;
            launch.apply_plan(&profile, exe.as_deref())
        })
        .await
        .map_err(|e| e.to_string())??;
        *self = prepared;
        Ok(())
    }

    fn has_context(&self, profile: &ProfileConfig) -> bool {
        self.project_context.folders.iter().any(|f| f.active())
            || (profile.harness == HarnessKind::Codex && !self.codex_context.is_empty())
    }

    fn apply_plan(
        mut self,
        profile: &ProfileConfig,
        exe: Option<&Path>,
    ) -> Result<(Self, Vec<eliv_core::ContextReport>), String> {
        let kind = profile.harness;
        let args: Vec<_> = profile
            .interactive_args
            .iter()
            .chain(self.args_for(kind))
            .cloned()
            .collect();
        let plan =
            eliv_providers::provider_for(kind).plan_context(&eliv_providers::context::Request {
                folders: &self.project_context.folders,
                args: &args,
                env: &[&self.env, &profile.env],
                legacy: &self.codex_context,
                exe,
            })?;
        if !plan.args.is_empty() {
            if args.iter().any(|a| a == "--") {
                return Err(
                    "Remove the -- separator before adding project folder arguments.".into(),
                );
            }
            self.args.entry(kind).or_default().extend(plan.args);
            self.check_shim(profile, "This profile")?;
        }
        self.env.extend(plan.env);
        Ok((self, plan.reports))
    }

    pub fn args_for(&self, harness: HarnessKind) -> &[String] {
        eliv_core::types::project_args_for(&self.args, harness)
    }

    /// Refuses the launch when `profile`'s resolved binary is a `.cmd`/`.bat` shim and a project argument for its
    /// harness holds a character `cmd.exe` could read as syntax (`docs/providers.md` §1.2).
    pub fn check_shim(&self, profile: &ProfileConfig, label: &str) -> Result<(), String> {
        let args = self.args_for(profile.harness);
        if args.is_empty() && profile.harness != HarnessKind::Codex {
            return Ok(());
        }
        let program = eliv_providers::util::resolve_binary(&profile.binary);
        if !eliv_providers::is_batch_shim(&program) {
            return Ok(());
        }
        if profile.harness == HarnessKind::Codex {
            return Err(format!(
                "{label} needs a native Codex executable. Point the profile at codex.exe."
            ));
        }
        for arg in args {
            if let Some(ch) = eliv_providers::batch_shim_unsafe_char(arg) {
                return Err(format!(
                    "{label} runs through a batch file ({}) and cannot safely pass project argument {arg:?} containing {ch:?}. Point the profile's binary at the program itself or remove that character.",
                    program.display()
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
struct CachedTranscript {
    path: String,
    file_len: u64,
    modified_ms: u128,
    doc: TranscriptDocument,
}

#[derive(Default)]
pub struct TranscriptCache {
    entries: Mutex<Vec<CachedTranscript>>,
}

impl TranscriptCache {
    pub fn get(&self, path: &str, file_len: u64, modified_ms: u128) -> Option<TranscriptDocument> {
        let mut guard = self.entries.lock().expect("transcript cache mutex poisoned");
        let pos = guard.iter().position(|e| {
            e.path == path && e.file_len == file_len && e.modified_ms == modified_ms
        })?;
        let item = guard.remove(pos);
        let doc = item.doc.clone();
        guard.push(item);
        Some(doc)
    }

    pub fn put(&self, path: String, file_len: u64, modified_ms: u128, doc: TranscriptDocument) {
        let mut guard = self.entries.lock().expect("transcript cache mutex poisoned");
        guard.retain(|e| e.path != path);
        if guard.len() >= TRANSCRIPT_CACHE_CAPACITY {
            guard.remove(0);
        }
        guard.push(CachedTranscript {
            path,
            file_len,
            modified_ms,
            doc,
        });
    }
}

/// A project's layout as detected, and the one in effect (the stored choice, else detected).
#[derive(Debug, Clone, Copy, Default)]
pub struct ProjectLayout {
    pub detected: WorkspaceLayout,
    pub effective: WorkspaceLayout,
}

/// Runtime subagent, main-turn, and attention-wait tracking for one live session so background
/// subagents keep it `Working` and parallel subagent prompts are not cleared prematurely.
#[derive(Debug, Default)]
pub struct SessionSubagentState {
    pub main_turn_active: bool,
    pub active_subagents: HashSet<String>,
    /// True when the main thread is waiting on a user prompt (e.g. ask/elicitation or permission).
    pub waiting_main: bool,
    /// Specific subagent IDs currently blocked on a permission or input prompt.
    pub waiting_subagents: HashSet<String>,
    /// True when a subagent/worker wait arrived without an `agent_id` (`HookActor::AnySubagent`
    /// or an unattributed prompt while multiple background subagents run with the main turn idle).
    pub waiting_any_subagent: bool,
}

impl SessionSubagentState {
    pub fn has_waiters(&self) -> bool {
        self.waiting_main || !self.waiting_subagents.is_empty() || self.waiting_any_subagent
    }

    fn is_idle_empty(&self) -> bool {
        !self.main_turn_active && self.active_subagents.is_empty() && !self.has_waiters()
    }

    fn clear_all_waiters(&mut self) {
        self.waiting_main = false;
        self.waiting_subagents.clear();
        self.waiting_any_subagent = false;
    }

    fn mark_waiting(&mut self, actor: &eliv_providers::HookActor) {
        use eliv_providers::HookActor;
        match actor {
            HookActor::Subagent(id) => {
                self.waiting_subagents.insert(id.clone());
            }
            HookActor::AnySubagent => {
                self.waiting_any_subagent = true;
            }
            HookActor::Main => {
                if !self.main_turn_active && !self.active_subagents.is_empty() {
                    if self.active_subagents.len() == 1 {
                        if let Some(only) = self.active_subagents.iter().next().cloned() {
                            self.waiting_subagents.insert(only);
                        }
                    } else {
                        self.waiting_any_subagent = true;
                    }
                } else {
                    self.waiting_main = true;
                }
            }
        }
    }

    fn clear_waiter(&mut self, actor: &eliv_providers::HookActor) {
        use eliv_providers::HookActor;
        match actor {
            HookActor::Main => {
                self.waiting_main = false;
            }
            HookActor::Subagent(id) => {
                self.waiting_subagents.remove(id);
                if self.waiting_any_subagent && self.active_subagents.len() <= 1 {
                    self.waiting_any_subagent = false;
                }
            }
            HookActor::AnySubagent => {
                self.waiting_any_subagent = false;
            }
        }
    }
}

/// Pure transition helper for `SessionSubagentState`: returns `(effective_next_status, count_changed)`.
pub fn apply_subagent_transition(
    entry: &mut SessionSubagentState,
    current_status: eliv_core::SessionStatus,
    norm: &eliv_providers::NormalizedHookEvent,
) -> (Option<(eliv_core::SessionStatus, Option<String>)>, bool) {
    use eliv_core::SessionStatus;
    use eliv_providers::SubagentHookEvent;

    let prev_count = entry.active_subagents.len();
    let mut next_status = norm.next_status.clone();

    match &norm.subagent_event {
        Some(SubagentHookEvent::ClearAll) => {
            entry.main_turn_active = false;
            entry.active_subagents.clear();
            entry.clear_all_waiters();
        }
        Some(SubagentHookEvent::Started(agent_id)) => {
            entry.active_subagents.insert(agent_id.clone());
            if current_status == SessionStatus::Waiting {
                // Never let a newly spawned subagent clear an active attention prompt;
                // the waiting actor's own resume hook (`resumes_work`) clears `Waiting`.
                next_status = None;
            } else {
                next_status = Some((SessionStatus::Working, None));
            }
        }
        Some(SubagentHookEvent::Stopped(agent_id)) => {
            entry.active_subagents.remove(agent_id);
            let cleared_specific = entry.waiting_subagents.remove(agent_id);
            let cleared_any = entry.waiting_any_subagent && entry.active_subagents.is_empty();
            if cleared_any {
                entry.waiting_any_subagent = false;
            }
            if current_status == SessionStatus::Waiting {
                if !entry.has_waiters() && next_status.is_none() {
                    if !entry.main_turn_active && entry.active_subagents.is_empty() {
                        next_status = Some((SessionStatus::Idle, None));
                    } else if cleared_specific || cleared_any {
                        next_status = Some((SessionStatus::Working, None));
                    }
                }
            } else if entry.active_subagents.is_empty()
                && !entry.main_turn_active
                && current_status == SessionStatus::Working
                && next_status.is_none()
            {
                next_status = Some((SessionStatus::Idle, None));
            }
        }
        None => match &next_status {
            Some((SessionStatus::Working, _)) => {
                entry.main_turn_active = true;
                entry.clear_all_waiters();
            }
            Some((SessionStatus::Waiting, _)) => {
                entry.mark_waiting(&norm.actor);
            }
            Some((SessionStatus::Idle, _)) => {
                entry.main_turn_active = false;
                entry.waiting_main = false;
                if entry.active_subagents.is_empty() {
                    entry.clear_all_waiters();
                } else if entry.has_waiters() {
                    next_status = if current_status == SessionStatus::Waiting {
                        None
                    } else {
                        Some((SessionStatus::Waiting, None))
                    };
                } else {
                    next_status = Some((SessionStatus::Working, None));
                }
            }
            Some((SessionStatus::Error, _)) => {
                entry.main_turn_active = false;
                entry.active_subagents.clear();
                entry.clear_all_waiters();
            }
            _ if norm.resumes_work => {
                entry.clear_waiter(&norm.actor);
                if current_status == SessionStatus::Waiting
                    && !entry.has_waiters()
                    && next_status.is_none()
                {
                    next_status = Some((SessionStatus::Working, None));
                }
            }
            _ => {}
        },
    }

    (next_status, entry.active_subagents.len() != prev_count)
}

/// Pure transition helper for live OSC 7501 terminal status updates, coordinated with
/// `SessionSubagentState` so terminal status signals never clear active hook-tracked subagent
/// waiters or overwrite `Settled` / `Error` sessions on idle/clear.
pub fn apply_terminal_status_transition(
    entry: &mut SessionSubagentState,
    current_status: eliv_core::SessionStatus,
    osc: &eliv_pty::Osc7501Status,
) -> Option<(eliv_core::SessionStatus, Option<String>)> {
    use eliv_core::SessionStatus;
    use eliv_providers::HookActor;
    use eliv_pty::Osc7501State;

    if current_status == SessionStatus::Settled {
        return None;
    }

    match osc.state {
        Osc7501State::Blocked => {
            entry.mark_waiting(&HookActor::Main);
            (current_status != SessionStatus::Waiting).then_some((SessionStatus::Waiting, None))
        }
        Osc7501State::Working => {
            entry.main_turn_active = true;
            entry.waiting_main = false;
            if entry.has_waiters() {
                (current_status != SessionStatus::Waiting).then_some((SessionStatus::Waiting, None))
            } else {
                (current_status != SessionStatus::Working).then_some((SessionStatus::Working, None))
            }
        }
        Osc7501State::Done => {
            entry.main_turn_active = false;
            entry.waiting_main = false;
            if entry.active_subagents.is_empty() {
                entry.clear_all_waiters();
                (current_status != SessionStatus::Idle).then_some((SessionStatus::Idle, None))
            } else if entry.has_waiters() {
                (current_status != SessionStatus::Waiting).then_some((SessionStatus::Waiting, None))
            } else {
                (current_status != SessionStatus::Working).then_some((SessionStatus::Working, None))
            }
        }
        Osc7501State::Idle | Osc7501State::Clear => {
            entry.main_turn_active = false;
            entry.waiting_main = false;
            if current_status == SessionStatus::Error {
                return None;
            }
            if entry.active_subagents.is_empty() {
                entry.clear_all_waiters();
                (current_status != SessionStatus::Idle).then_some((SessionStatus::Idle, None))
            } else if entry.has_waiters() {
                (current_status != SessionStatus::Waiting).then_some((SessionStatus::Waiting, None))
            } else {
                (current_status != SessionStatus::Working).then_some((SessionStatus::Working, None))
            }
        }
        Osc7501State::Error => {
            entry.main_turn_active = false;
            entry.active_subagents.clear();
            entry.clear_all_waiters();
            let err_msg = osc.message.clone();
            if current_status == SessionStatus::Error && err_msg.is_none() {
                None
            } else {
                Some((SessionStatus::Error, err_msg))
            }
        }
    }
}

pub struct AppState {
    pub config: ElivConfig,
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub eliv_exe: Option<PathBuf>,
    pub db: Db,
    pub pty: PtyManager,
    pub delegations: DelegationCoordinator,
    pub transcripts: TranscriptCache,
    pub watcher: FileWatcher,
    pub approved_preview_paths: Mutex<HashSet<String>>,
    /// Sessions whose git state is refreshing, each with the start of a request that queued behind it (one more run).
    pub git_refresh_queue: Mutex<HashMap<String, Option<Instant>>>,
    /// Per-repo git probes shared by sessions, the rail card and the Session sidebar (`git_probes.rs`).
    pub git_probes: crate::git_probes::RepoProbes,
    /// One-shot handoff from a `changes_mode` UI patch to the immediately following `GET /changes` so mode switches
    /// reuse a single probe instead of probing twice.
    pub changes_mode_refreshes: Mutex<HashMap<String, (eliv_core::git::DiffMode, Instant)>>,
    /// The pull-request base each Branch-mode session's repos were compared against at its last refresh.
    pub work_pr_bases: Mutex<HashMap<String, Vec<Option<String>>>>,
    pub transcript_activity_scanned: Mutex<HashSet<String>>,
    /// Active harness-managed subagents per live session (`SubagentStart` / `SubagentStop`).
    pub session_subagents: Mutex<HashMap<String, SessionSubagentState>>,
    /// Lightweight companion side-terminal PTYs scoped to parent sessions (keyed by `pty_id`).
    pub companions: Mutex<HashMap<String, CompanionTerminalView>>,
    /// Each project's workspace layout (`docs/workspaces.md`), detected and in effect.
    pub project_layouts: Mutex<HashMap<String, ProjectLayout>>,
    /// Wrapper-workspace sessions' own work summaries, mirrored from SQLite.
    pub session_work: Mutex<HashMap<String, SessionWork>>,
    /// Each session's compaction state and the transcript cursor it was read at, mirrored from SQLite
    /// (`compaction.rs`).
    pub compactions: Mutex<HashMap<String, SessionCompaction>>,
    /// Per-session generation counters for coalesced background native-title probes (`titles.rs`).
    pub title_probe_gen: Mutex<HashMap<String, u64>>,
    /// Server-owned per-session attention flags (`unread_done`, `cache_warning_dismissed_at`), mirrored from SQLite.
    pub session_attention: Mutex<HashMap<String, SessionAttention>>,
    /// The transcript search index and its worker's queue (`search.rs`).
    pub search: crate::search::SearchService,
    /// Local token usage & estimated API cost index and its worker's queue (`usage.rs`).
    pub usage: crate::usage::UsageService,
    /// Sessions' pull requests, fetched through `gh` (`pulls.rs`).
    pub prs: crate::pulls::PullRequestCache,
    /// First prompts waiting for a harness's extension to collect them (`drafts.rs`).
    pub launch_prompts: Arc<crate::drafts::LaunchPrompts>,
    /// Stat-cached installed CLI versions keyed by canonical binary path (`profile_versions.rs`).
    pub binary_versions: crate::profile_versions::BinaryVersionCache,
    /// Ephemeral in-app harness CLI update PTYs (`profile_versions.rs`).
    pub profile_updates: crate::profile_versions::ProfileUpdateManager,
    /// CLI version captured in memory when each live session's PTY spawned (cleared on exit).
    pub session_spawned_versions: Mutex<HashMap<String, String>>,
    pub events_tx: broadcast::Sender<ServerEvent>,
    pub started_at: Instant,
    pub eliv_url: String,
    pub shutdown_token: Option<String>,
    pub shutdown_notify: Arc<Notify>,
}

impl AppState {
    pub fn new(
        config: ElivConfig,
        config_path: PathBuf,
        data_dir: PathBuf,
        eliv_exe: Option<PathBuf>,
        db: Db,
        pty: PtyManager,
        eliv_url: String,
    ) -> Self {
        let (events_tx, _) = broadcast::channel(512);
        let watcher = FileWatcher::new(events_tx.clone());
        let shutdown_token = std::env::var("ELIV_SHUTDOWN_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let session_work = db.list_session_work().unwrap_or_default();
        let compactions = db.list_session_compactions().unwrap_or_default();
        let session_attention = db.list_session_attention().unwrap_or_default();
        let search = crate::search::SearchService::new(&data_dir);
        let usage = crate::usage::UsageService::new(&data_dir);
        Self {
            config,
            config_path,
            data_dir,
            eliv_exe,
            db,
            pty,
            delegations: DelegationCoordinator::default(),
            transcripts: TranscriptCache::default(),
            watcher,
            approved_preview_paths: Mutex::new(HashSet::new()),
            git_refresh_queue: Mutex::new(HashMap::new()),
            git_probes: crate::git_probes::RepoProbes::default(),
            changes_mode_refreshes: Mutex::new(HashMap::new()),
            work_pr_bases: Mutex::new(HashMap::new()),
            transcript_activity_scanned: Mutex::new(HashSet::new()),
            session_subagents: Mutex::new(HashMap::new()),
            companions: Mutex::new(HashMap::new()),
            project_layouts: Mutex::new(HashMap::new()),
            session_work: Mutex::new(session_work),
            compactions: Mutex::new(compactions),
            title_probe_gen: Mutex::new(HashMap::new()),
            session_attention: Mutex::new(session_attention),
            search,
            usage,
            prs: crate::pulls::PullRequestCache::default(),
            launch_prompts: Arc::new(crate::drafts::LaunchPrompts::default()),
            binary_versions: crate::profile_versions::BinaryVersionCache::default(),
            profile_updates: crate::profile_versions::ProfileUpdateManager::default(),
            session_spawned_versions: Mutex::new(HashMap::new()),
            events_tx,
            started_at: Instant::now(),
            eliv_url,
            shutdown_token,
            shutdown_notify: Arc::new(Notify::new()),
        }
    }

    /// Returns every active profile stored in SQLite, keyed by profile name.
    pub fn profiles_map(&self) -> BTreeMap<String, ProfileConfig> {
        let db_profiles = self.db.list_profiles().unwrap_or_default();
        eliv_core::profiles::profiles_map(&db_profiles)
    }

    pub fn profile_config(&self, name: &str) -> Option<ProfileConfig> {
        self.db
            .get_profile(name)
            .ok()
            .flatten()
            .map(|rec| rec.config)
    }

    pub fn has_profile(&self, name: &str) -> bool {
        self.profile_config(name).is_some()
    }

    pub fn enrich_profile_public(&self, mut profile: ProfilePublic) -> ProfilePublic {
        if let Some(resolved) = profile.resolved_path.as_deref() {
            profile.version = self.binary_versions.peek_cached(Path::new(resolved));
        }
        profile
    }

    pub fn enrich_profile_details(&self, mut details: ProfileDetails) -> ProfileDetails {
        if let Some(resolved) = details.resolved_path.as_deref() {
            details.version = self.binary_versions.peek_cached(Path::new(resolved));
        }
        details
    }

    pub fn public_profiles(&self) -> Vec<ProfilePublic> {
        let profiles = self.profiles_map();
        eliv_core::profiles::public_profiles_from(&profiles)
            .into_iter()
            .map(|p| self.enrich_profile_public(p))
            .collect()
    }

    /// Settles every project's layout before the server answers, so no client sees a layout change mid-session.
    pub async fn detect_project_layouts(self: &Arc<Self>) {
        for project in self.db.list_projects(true).unwrap_or_default() {
            self.refresh_project_layout(&project).await;
        }
    }

    /// Detects a project's layout with a bounded stat-only walk off the async runtime (always, so the Projects screen
    /// can say what detection found), then applies any stored layout choice.
    pub async fn refresh_project_layout(&self, project: &ProjectRecord) {
        let root = project.root_path.clone();
        let detected = tokio::task::spawn_blocking(move || workspace::detect_layout(Path::new(&root)))
            .await
            .unwrap_or_default();
        let effective = project
            .layout
            .as_deref()
            .and_then(WorkspaceLayout::parse)
            .unwrap_or(detected);
        self.project_layouts
            .lock()
            .expect("project layouts mutex poisoned")
            .insert(project.id.clone(), ProjectLayout { detected, effective });
    }

    fn project_layout(&self, project_id: &str) -> ProjectLayout {
        self.project_layouts
            .lock()
            .expect("project layouts mutex poisoned")
            .get(project_id)
            .copied()
            .unwrap_or_default()
    }

    pub fn layout_of(&self, project_id: &str) -> WorkspaceLayout {
        self.project_layout(project_id).effective
    }

    /// Kills and removes every companion side terminal attached to `session_id`.
    pub fn kill_session_companions(&self, session_id: &str) {
        let ids: Vec<String> = {
            let mut map = self.companions.lock().expect("companions mutex poisoned");
            let doomed: Vec<String> = map
                .iter()
                .filter(|(_, v)| v.session_id == session_id)
                .map(|(id, _)| id.clone())
                .collect();
            for id in &doomed {
                map.remove(id);
            }
            doomed
        };
        for pty_id in ids {
            self.pty.kill(&pty_id);
        }
    }

    /// A project's settings as the Projects screen shows them.
    pub async fn project_settings(
        &self,
        project: ProjectRecord,
    ) -> Result<ProjectSettingsView, String> {
        let layout = self.project_layout(&project.id);
        let profiles = self.profiles_map();
        let exe = self.eliv_exe.clone();
        tokio::task::spawn_blocking(move || {
            let folder_info = eliv_providers::context::discovery::inspect(&project.project_context);
            let mut context_reports = BTreeMap::new();
            let checked =
                eliv_providers::context::discovery::validate_launch(&project.project_context);
            if !folder_info.is_empty() {
                for (name, profile) in profiles {
                    if profile.harness == HarnessKind::Shell {
                        continue;
                    }
                    let reports = match checked.clone().and_then(|()| {
                        ProjectLaunch::from_project(&project).apply_plan(&profile, exe.as_deref())
                    }) {
                        Ok((_, reports)) => reports,
                        Err(detail) => vec![eliv_core::ContextReport {
                            root: String::new(),
                            feature: eliv_core::ContextFeature::Launch,
                            readiness: eliv_core::ContextReadiness::Conflict,
                            delivery: eliv_core::ContextDelivery::None,
                            detail,
                        }],
                    };
                    context_reports.insert(name, reports);
                }
            }
            ProjectSettingsView {
                folder_info,
                context_reports,
                layout: layout.effective.as_str().to_string(),
                layout_detected: layout.detected.as_str().to_string(),
                base_branches: project.base_branches.clone(),
                actions: project.actions.clone(),
                launch_args: project.launch_args.clone(),
                codex_context: project.codex_context.clone(),
                project_context: project.project_context.clone(),
                env: project.env.clone(),
                project,
            }
        })
        .await
        .map_err(|e| e.to_string())
    }

    pub(crate) fn project_launch_of(&self, project: &ProjectRecord) -> ProjectLaunch {
        ProjectLaunch::from_project(project)
    }

    pub(crate) fn project_launch(&self, project_id: &str) -> ProjectLaunch {
        self.db
            .get_project(project_id)
            .ok()
            .flatten()
            .map(|p| ProjectLaunch::from_project(&p))
            .unwrap_or_default()
    }

    /// Refreshes a session's git state off the request path, so large repos never block HTTP or hook latency. A
    /// wrapper-workspace session gets its own work summary instead of the wrapper root's state.
    pub fn spawn_git_refresh(self: &Arc<Self>, session_id: String, cwd: String) {
        self.spawn_git_refresh_since(session_id, cwd, Instant::now());
    }

    /// Like `spawn_git_refresh`, reusing repo probes that started at or after `since` (the Changes route passes when
    /// its own probes started, so opening the sidebar probes once for both). A request for a session that is already
    /// refreshing is never dropped: it queues one more run after the current one.
    pub fn spawn_git_refresh_since(self: &Arc<Self>, session_id: String, cwd: String, since: Instant) {
        {
            let mut queue = self.git_refresh_queue.lock().expect("git refresh mutex poisoned");
            if let Some(queued) = queue.get_mut(&session_id) {
                *queued = Some(queued.map_or(since, |earlier| earlier.max(since)));
                return;
            }
            queue.insert(session_id.clone(), None);
        }
        let state = Arc::clone(self);
        tokio::spawn(async move {
            let mut since = since;
            loop {
                state.refresh_git_once(&session_id, &cwd, since).await;
                let mut queue = state.git_refresh_queue.lock().expect("git refresh mutex poisoned");
                match queue.get_mut(&session_id).and_then(Option::take) {
                    Some(next) => since = next,
                    None => {
                        queue.remove(&session_id);
                        break;
                    }
                }
            }
        });
    }

    /// Default Changes comparison mode for a workspace layout (`Branch` in a wrapper, `Working` in a single repo).
    pub fn default_changes_mode(layout: WorkspaceLayout) -> eliv_core::git::DiffMode {
        match layout {
            WorkspaceLayout::Wrapper => eliv_core::git::DiffMode::Branch,
            WorkspaceLayout::Single => eliv_core::git::DiffMode::Working,
        }
    }

    /// The session's persisted Changes mode (`session_ui_state.changes_mode`), falling back to its project's layout
    /// default when unset.
    pub fn effective_changes_mode(&self, session_id: &str, project_id: &str) -> eliv_core::git::DiffMode {
        let stored = self
            .db
            .get_session_ui_state(session_id)
            .ok()
            .flatten()
            .and_then(|ui| ui.changes_mode)
            .and_then(|raw| eliv_core::git::DiffMode::parse_strict(&raw));
        stored.unwrap_or_else(|| Self::default_changes_mode(self.layout_of(project_id)))
    }

    /// Records a one-shot probe start time for a `changes_mode` switch so the immediate `GET /changes` shares its probe.
    pub fn record_changes_mode_refresh(
        &self,
        session_id: &str,
        mode: eliv_core::git::DiffMode,
        since: Instant,
    ) {
        self.changes_mode_refreshes
            .lock()
            .expect("changes mode refreshes mutex poisoned")
            .insert(session_id.to_string(), (mode, since));
    }

    /// Consumes an in-flight mode-switch handoff timestamp matching `mode`, returning `None` otherwise.
    pub fn take_changes_mode_refresh(
        &self,
        session_id: &str,
        mode: eliv_core::git::DiffMode,
    ) -> Option<Instant> {
        const HANDOFF_TTL: Duration = Duration::from_secs(2);
        let mut map = self
            .changes_mode_refreshes
            .lock()
            .expect("changes mode refreshes mutex poisoned");
        match map.get(session_id).copied() {
            Some((recorded_mode, since)) if recorded_mode == mode && since.elapsed() < HANDOFF_TTL => {
                map.remove(session_id);
                Some(since)
            }
            Some((_, since)) if since.elapsed() >= HANDOFF_TTL => {
                map.remove(session_id);
                None
            }
            _ => None,
        }
    }

    /// Clears a mode-switch handoff entry once its background refresh finishes, so later `GET /changes` calls
    /// after subsequent file edits never reuse a finished probe.
    fn clear_changes_mode_refresh_if(&self, session_id: &str, since: Instant) {
        let mut map = self
            .changes_mode_refreshes
            .lock()
            .expect("changes mode refreshes mutex poisoned");
        if map.get(session_id).is_some_and(|&(_, recorded)| recorded == since) {
            map.remove(session_id);
        }
    }

    /// Drops in-memory git summary/probe metadata for a deleted session.
    pub fn clear_session_git_caches(&self, session_id: &str) {
        self.changes_mode_refreshes
            .lock()
            .expect("changes mode refreshes mutex poisoned")
            .remove(session_id);
        self.work_pr_bases
            .lock()
            .expect("work pr bases mutex poisoned")
            .remove(session_id);
        self.session_work
            .lock()
            .expect("session work mutex poisoned")
            .remove(session_id);
    }

    async fn refresh_git_once(self: &Arc<Self>, session_id: &str, _cwd: &str, since: Instant) {
        struct ClearModeRefresh<'a> {
            state: &'a AppState,
            session_id: &'a str,
            since: Instant,
        }
        impl Drop for ClearModeRefresh<'_> {
            fn drop(&mut self) {
                self.state
                    .clear_changes_mode_refresh_if(self.session_id, self.since);
            }
        }
        let _clear_handoff = ClearModeRefresh {
            state: self,
            session_id,
            since,
        };
        let Ok(Some(session)) = self.db.get_session(session_id) else {
            return;
        };
        let mode = self.effective_changes_mode(&session.id, &session.project_id);
        let changes = crate::git_probes::session_changes(self, &session, mode, since).await;
        self.clear_changes_mode_refresh_if(session_id, since);
        // Re-check effective mode after the async probe so a superseded mode never overwrites a newer switch.
        if self.effective_changes_mode(&session.id, &session.project_id) != mode {
            return;
        }
        let Ok(Some(fresh_session)) = self.db.get_session(session_id) else {
            return;
        };
        self.apply_session_changes(fresh_session, mode, changes);
    }

    /// Re-probes a Branch-mode session's git summary when the pull-request bases its repos are compared against
    /// changed since its last refresh (a pull request was opened or retargeted). Sessions in Working mode or not
    /// refreshed since startup are skipped.
    pub fn reprobe_if_pr_bases_changed(self: &Arc<Self>, session_id: &str) {
        let Some(used) = self
            .work_pr_bases
            .lock()
            .expect("work pr bases mutex poisoned")
            .get(session_id)
            .cloned()
        else {
            return;
        };
        let Ok(Some(session)) = self.db.get_session(session_id) else {
            return;
        };
        if self.effective_changes_mode(&session.id, &session.project_id)
            != eliv_core::git::DiffMode::Branch
        {
            return;
        }
        let layout = self.layout_of(&session.project_id);
        let (roots, _, _) = crate::git_probes::session_probe_roots(self, &session, layout);
        let now: Vec<Option<String>> = roots
            .iter()
            .map(|repo| crate::git_probes::pr_base_for_repo(self, repo))
            .collect();
        if now != used {
            self.spawn_git_refresh(session.id, session.cwd);
        }
    }

    pub fn approve_preview_path(&self, normalized_key: String) {
        self.approved_preview_paths
            .lock()
            .expect("approved paths mutex poisoned")
            .insert(normalized_key);
    }

    pub fn is_preview_path_approved(&self, normalized_key: &str) -> bool {
        self.approved_preview_paths
            .lock()
            .expect("approved paths mutex poisoned")
            .contains(normalized_key)
    }

    /// Marks `session_id` as scanned for transcript-derived repos/outputs; returns `true` only once.
    pub fn claim_transcript_activity_scan(&self, session_id: &str) -> bool {
        self.transcript_activity_scanned
            .lock()
            .expect("transcript scan mutex poisoned")
            .insert(session_id.to_string())
    }

    /// Applies probed `SessionChanges` to the session's rail-card summary (`session_work` in a wrapper, `sessions.git_*`
    /// in a single repo), updates PR-base tracking, and broadcasts `SessionUpsert` when anything changed.
    pub fn apply_session_changes(
        self: &Arc<Self>,
        session: SessionRecord,
        mode: eliv_core::git::DiffMode,
        changes: crate::git_probes::SessionChanges,
    ) {
        {
            let mut bases = self
                .work_pr_bases
                .lock()
                .expect("work pr bases mutex poisoned");
            if mode == eliv_core::git::DiffMode::Branch {
                bases.insert(session.id.clone(), changes.pr_bases);
            } else {
                bases.remove(&session.id);
            }
        }
        match changes.layout {
            WorkspaceLayout::Wrapper => {
                let work = workspace::summarize_work(&changes.repos, now_ms());
                let changed = {
                    let mut cache = self.session_work.lock().expect("session work mutex poisoned");
                    let key = |w: &SessionWork| {
                        (w.label.clone(), w.extra, w.files, w.insertions, w.deletions)
                    };
                    let before = cache.get(&session.id).map(key);
                    let after = work.as_ref().map(key);
                    match &work {
                        Some(w) => {
                            cache.insert(session.id.clone(), w.clone());
                        }
                        None => {
                            cache.remove(&session.id);
                        }
                    }
                    before != after
                };
                let _ = self.db.set_session_work(&session.id, work.as_ref());
                if changed {
                    self.broadcast(ServerEvent::SessionUpsert {
                        session: self.session_view(session),
                    });
                }
            }
            WorkspaceLayout::Single => {
                let branch = changes
                    .cwd_branch
                    .or_else(|| changes.repos.first().and_then(|r| r.branch.clone()));
                let git = if branch.is_none() && changes.repos.is_empty() {
                    eliv_core::git::GitSnapshot::default()
                } else {
                    let files: i64 = changes
                        .repos
                        .iter()
                        .map(|r| i64::try_from(r.files.len()).unwrap_or(0))
                        .sum();
                    let insertions: i64 = changes.repos.iter().map(|r| r.total_insertions).sum();
                    let deletions: i64 = changes.repos.iter().map(|r| r.total_deletions).sum();
                    eliv_core::git::GitSnapshot {
                        branch,
                        dirty_files: Some(files),
                        insertions: Some(insertions),
                        deletions: Some(deletions),
                    }
                };
                let changed = session.git_branch != git.branch
                    || session.git_dirty_files != git.dirty_files
                    || session.git_insertions != git.insertions
                    || session.git_deletions != git.deletions;
                if changed && let Ok(Some(updated)) = self.db.update_session_git(&session.id, &git) {
                    let view = self.session_view(updated);
                    self.broadcast(ServerEvent::SessionUpsert { session: view });
                }
            }
        }
    }

    pub fn session_view(&self, session: SessionRecord) -> SessionView {
        let pty_alive = self.pty.is_alive(&session.id);
        let delegation = if session.kind == eliv_core::SessionKind::Delegated {
            self.db.get_delegation_summary(&session.id).ok().flatten()
        } else {
            None
        };
        self.view(session, pty_alive, delegation)
    }

    /// Every session view goes through here. In a wrapper workspace the stored git fields describe the wrapper root,
    /// not the session, so they are cleared and the session's own work summary takes their place.
    pub fn view(
        &self,
        mut session: SessionRecord,
        pty_alive: bool,
        delegation: Option<DelegationSummary>,
    ) -> SessionView {
        let work = if self.layout_of(&session.project_id) == WorkspaceLayout::Wrapper {
            session.git_branch = None;
            session.git_dirty_files = None;
            session.git_insertions = None;
            session.git_deletions = None;
            self.session_work
                .lock()
                .expect("session work mutex poisoned")
                .get(&session.id)
                .cloned()
        } else {
            None
        };
        let prs = self.prs.for_session(&session.id);
        let active_subagents = if pty_alive {
            self.active_subagent_count(&session.id)
        } else {
            0
        };
        let compacted_at = self.compaction_of(&session.id).and_then(|c| c.compacted_at);
        let attention = self.session_attention_of(&session.id);
        let unread_done = attention.unread_done
            && pty_alive
            && session.status == eliv_core::SessionStatus::Idle
            && session.parent_session_id.is_none();
        let spawned_version = if pty_alive {
            self.session_spawned_version_of(&session.id)
        } else {
            None
        };
        SessionView {
            session,
            pty_alive,
            delegation,
            active_subagents,
            work,
            prs,
            compacted_at,
            unread_done,
            cache_warning_dismissed_at: attention.cache_warning_dismissed_at,
            spawned_version,
        }
    }

    pub fn session_spawned_version_of(&self, session_id: &str) -> Option<String> {
        self.session_spawned_versions
            .lock()
            .expect("session spawned versions mutex poisoned")
            .get(session_id)
            .cloned()
    }

    pub fn set_session_spawned_version_if_unset(&self, session_id: &str, version: String) {
        self.session_spawned_versions
            .lock()
            .expect("session spawned versions mutex poisoned")
            .entry(session_id.to_string())
            .or_insert(version);
    }

    pub fn clear_session_spawned_version(&self, session_id: &str) {
        self.session_spawned_versions
            .lock()
            .expect("session spawned versions mutex poisoned")
            .remove(session_id);
    }

    pub fn preferences_view(&self) -> PreferencesView {
        let stored = self.db.get_stored_preferences().unwrap_or_default();
        resolve_preferences(&stored)
    }

    pub fn workbench_state(&self) -> WorkbenchState {
        self.db.get_workbench_state().unwrap_or_default()
    }

    pub fn session_attention_of(&self, session_id: &str) -> SessionAttention {
        self.session_attention
            .lock()
            .expect("session attention mutex poisoned")
            .get(session_id)
            .copied()
            .unwrap_or_default()
    }

    pub fn set_unread_done(&self, session_id: &str, unread: bool) -> bool {
        let mut map = self
            .session_attention
            .lock()
            .expect("session attention mutex poisoned");
        let prev = map.get(session_id).copied().unwrap_or_default();
        if prev.unread_done == unread {
            return false;
        }
        let next = SessionAttention {
            unread_done: unread,
            cache_warning_dismissed_at: prev.cache_warning_dismissed_at,
        };
        if next.unread_done || next.cache_warning_dismissed_at.is_some() {
            map.insert(session_id.to_string(), next);
        } else {
            map.remove(session_id);
        }
        drop(map);
        let _ = self.db.set_session_unread_done(session_id, unread);
        true
    }

    pub fn set_cache_warning_dismissed(&self, session_id: &str, activity_at: Option<i64>) -> bool {
        let mut map = self
            .session_attention
            .lock()
            .expect("session attention mutex poisoned");
        let prev = map.get(session_id).copied().unwrap_or_default();
        if prev.cache_warning_dismissed_at == activity_at {
            return false;
        }
        let next = SessionAttention {
            unread_done: prev.unread_done,
            cache_warning_dismissed_at: activity_at,
        };
        if next.unread_done || next.cache_warning_dismissed_at.is_some() {
            map.insert(session_id.to_string(), next);
        } else {
            map.remove(session_id);
        }
        drop(map);
        let _ = self
            .db
            .set_session_cache_warning_dismissed(session_id, activity_at);
        true
    }

    pub fn clear_session_attention_cache(&self, session_id: &str) {
        self.session_attention
            .lock()
            .expect("session attention mutex poisoned")
            .remove(session_id);
    }

    pub fn compaction_of(&self, session_id: &str) -> Option<SessionCompaction> {
        self.compactions
            .lock()
            .expect("compactions mutex poisoned")
            .get(session_id)
            .copied()
    }

    pub fn active_subagent_count(&self, session_id: &str) -> u32 {
        self.session_subagents
            .lock()
            .expect("session subagents mutex poisoned")
            .get(session_id)
            .map_or(0, |s| u32::try_from(s.active_subagents.len()).unwrap_or(u32::MAX))
    }

    pub fn clear_session_subagents(&self, session_id: &str) {
        self.session_subagents
            .lock()
            .expect("session subagents mutex poisoned")
            .remove(session_id);
    }

    pub fn apply_subagent_hook(
        &self,
        session_id: &str,
        current_status: eliv_core::SessionStatus,
        norm: &eliv_providers::NormalizedHookEvent,
    ) -> (Option<(eliv_core::SessionStatus, Option<String>)>, bool) {
        let mut map = self
            .session_subagents
            .lock()
            .expect("session subagents mutex poisoned");
        let entry = map.entry(session_id.to_string()).or_default();
        let result = apply_subagent_transition(entry, current_status, norm);
        if entry.is_idle_empty() {
            map.remove(session_id);
        }
        result
    }

    /// Applies a live OSC 7501 terminal status update to `session_id`, persisting and broadcasting
    /// when the effective session status changes. Returns `true` if a `SessionUpsert` was broadcast.
    /// Only the providers that report OSC 7501 are eligible.
    pub fn apply_terminal_status(
        self: &Arc<Self>,
        session_id: &str,
        osc: &eliv_pty::Osc7501Status,
        pty_alive: bool,
    ) -> bool {
        use eliv_core::{SessionKind, SessionStatus};
        use eliv_pty::Osc7501State;

        let Ok(Some(mut session)) = self.db.get_session(session_id) else {
            return false;
        };
        if !matches!(session.harness, HarnessKind::Agy | HarnessKind::Codex)
            || session.status == SessionStatus::Settled
        {
            return false;
        }

        if session.harness == HarnessKind::Codex
            && osc.app.as_deref().is_some_and(|app| app != "codex")
        {
            return false;
        }
        let prev_status = session.status;
        let effective = {
            let mut map = self
                .session_subagents
                .lock()
                .expect("session subagents mutex poisoned");
            let entry = map.entry(session_id.to_string()).or_default();
            let next = apply_terminal_status_transition(entry, prev_status, osc);
            if entry.is_idle_empty() {
                map.remove(session_id);
            }
            next
        };

        let Some((next_status, err_msg)) = effective else {
            return false;
        };
        if next_status == prev_status && err_msg.as_deref() == session.error_message.as_deref() {
            return false;
        }

        let touch_activity = matches!(
            osc.state,
            Osc7501State::Working | Osc7501State::Blocked | Osc7501State::Done | Osc7501State::Error
        );
        let Ok(Some(updated)) = self.db.update_session_status(
            session_id,
            next_status,
            None,
            err_msg.as_deref(),
            touch_activity,
        ) else {
            return false;
        };
        session = updated;

        if session.kind == SessionKind::Interactive && session.parent_session_id.is_none() {
            let finished_work = osc.state == Osc7501State::Done
                && matches!(prev_status, SessionStatus::Working | SessionStatus::Starting)
                && session.status == SessionStatus::Idle
                && pty_alive;
            if finished_work {
                self.set_unread_done(session_id, true);
            } else if session.status != SessionStatus::Idle || !pty_alive {
                self.set_unread_done(session_id, false);
            }
        }

        self.delegations.on_status_change(self, &session, prev_status);
        let view = self.session_view(session);
        self.broadcast(ServerEvent::SessionUpsert { session: view });
        true
    }

    /// Attach a live status scanner for harnesses that report OSC 7501.
    pub fn spawn_session_pty(
        self: &Arc<Self>,
        session_id: String,
        harness: HarnessKind,
        spec: &eliv_core::SpawnSpec,
        cols: u16,
        rows: u16,
    ) -> anyhow::Result<()> {
        let spawn_result = if matches!(harness, HarnessKind::Agy | HarnessKind::Codex) {
            self.pty.spawn_with_status(
                session_id.clone(),
                spec,
                cols,
                rows,
                self.spawn_exit_handler(),
                self.spawn_status_handler(session_id.clone(), harness, spec),
            )
        } else {
            self.pty
                .spawn(session_id.clone(), spec, cols, rows, self.spawn_exit_handler())
        };
        spawn_result?;

        if harness != HarnessKind::Shell {
            match self.binary_versions.lookup_fresh(&spec.program) {
                Some(Some(version)) => {
                    if self.pty.is_alive(&session_id) {
                        self.session_spawned_versions
                            .lock()
                            .expect("session spawned versions mutex poisoned")
                            .insert(session_id, version);
                    }
                }
                Some(None) => {}
                None => {
                    crate::profile_versions::schedule_session_version_backfill(
                        self,
                        session_id,
                        harness,
                        spec.program.clone(),
                        spec.env.clone(),
                    );
                }
            }
        }
        Ok(())
    }

    fn spawn_status_handler(
        self: &Arc<Self>,
        session_id: String,
        harness: HarnessKind,
        spec: &eliv_core::SpawnSpec,
    ) -> impl FnMut(eliv_pty::TerminalEvent) + Send + 'static {
        let state = Arc::clone(self);
        let mut codex = (harness == HarnessKind::Codex)
            .then(|| crate::codex::Tracker::new(self, &session_id, spec));
        move |event| {
            if !state.pty.is_alive(&session_id) {
                return;
            }
            match event {
                eliv_pty::TerminalEvent::Title(title) => {
                    if let Some(tracker) = &mut codex {
                        tracker.title(&title);
                    }
                }
                eliv_pty::TerminalEvent::Status(osc) => {
                    let changed = state.apply_terminal_status(&session_id, &osc, true);
                    if let Some(tracker) = &codex {
                        tracker.on_status(&osc, changed);
                    }
                }
            }
        }
    }

    pub fn broadcast(&self, event: ServerEvent) {
        let _ = self.events_tx.send(event);
    }

    pub fn spawn_exit_handler(self: &Arc<Self>) -> impl FnOnce(eliv_pty::PtyExitInfo) + Send + 'static {
        let state = Arc::clone(self);
        let runtime = tokio::runtime::Handle::try_current().ok();
        move |info| {
            // PTY exit runs on a native thread. Title probes schedule asynchronous work.
            let _guard = runtime.as_ref().map(|rt| rt.enter());
            // If a newer PTY was already spawned for this session (e.g. Stop & Resume), this
            // exit belongs to the superseded process and must not wipe the replacement's state.
            if state.pty.is_alive(&info.session_id) {
                return;
            }
            state.clear_session_subagents(&info.session_id);
            state.clear_session_spawned_version(&info.session_id);
            state.set_unread_done(&info.session_id, false);
            crate::drafts::on_session_exited(&state, &info.session_id);
            crate::titles::on_session_exit(&state, &info.session_id);
            // Explicit user kill/settle/delete already persisted the intended status.
            if info.killed || state.delegations.is_restarting_for_resume(&info.session_id) {
                return;
            }
            if let Ok(Some(existing)) = state.db.get_session(&info.session_id)
                && existing.kind == eliv_core::SessionKind::Delegated
            {
                state
                    .delegations
                    .on_process_exit(&state, &info.session_id, info.exit_code);
                if let Ok(Some(updated)) = state.db.get_session(&info.session_id) {
                    state.broadcast(ServerEvent::SessionUpsert {
                        session: state.session_view(updated),
                    });
                }
                return;
            }
            let status = if info.exit_code == 0 {
                eliv_core::SessionStatus::Idle
            } else {
                eliv_core::SessionStatus::Error
            };
            let err_msg = if info.exit_code == 0 {
                None
            } else {
                match info.output_excerpt {
                    Some(excerpt) => Some(format!("{excerpt} (exit code {})", info.exit_code)),
                    None => Some(format!("Process exited with code {}", info.exit_code)),
                }
            };
            if let Ok(Some(record)) = state.db.update_session_status(
                &info.session_id,
                status,
                Some(info.exit_code),
                err_msg.as_deref(),
                false,
            ) {
                let view = state.session_view(record);
                state.broadcast(ServerEvent::SessionUpsert { session: view });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eliv_core::SessionStatus;
    use eliv_providers::{NormalizedHookEvent, SubagentHookEvent};

    fn hook(status: Option<SessionStatus>, subagent_event: Option<SubagentHookEvent>) -> NormalizedHookEvent {
        NormalizedHookEvent {
            next_status: status.map(|s| (s, None)),
            subagent_event,
            ..NormalizedHookEvent::default()
        }
    }

    #[test]
    fn background_subagents_keep_session_working_until_last_subagent_stops() {
        let mut st = SessionSubagentState::default();

        // Main turn starts, spawns two subagents, then main turn yields (`Stop` -> Idle).
        let (s, c) = apply_subagent_transition(&mut st, SessionStatus::Idle, &hook(Some(SessionStatus::Working), None));
        assert_eq!(s, Some((SessionStatus::Working, None)));
        assert!(!c);

        let (s, c) = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(Some(SessionStatus::Working), Some(SubagentHookEvent::Started("a1".into()))),
        );
        assert_eq!(s, Some((SessionStatus::Working, None)));
        assert!(c);
        assert_eq!(st.active_subagents.len(), 1);

        let (_, c) = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(Some(SessionStatus::Working), Some(SubagentHookEvent::Started("a2".into()))),
        );
        assert!(c);
        assert_eq!(st.active_subagents.len(), 2);

        // Main turn Stop arrives while 2 background subagents remain: must stay Working.
        let (s, c) = apply_subagent_transition(&mut st, SessionStatus::Working, &hook(Some(SessionStatus::Idle), None));
        assert_eq!(s, Some((SessionStatus::Working, None)));
        assert!(!c);
        assert!(!st.main_turn_active);

        // First subagent finishes: still 1 active, stays Working.
        let (s, c) = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(None, Some(SubagentHookEvent::Stopped("a1".into()))),
        );
        assert_eq!(s, None);
        assert!(c);
        assert_eq!(st.active_subagents.len(), 1);

        // Last subagent finishes with main turn inactive: transitions to Idle.
        let (s, c) = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(None, Some(SubagentHookEvent::Stopped("a2".into()))),
        );
        assert_eq!(s, Some((SessionStatus::Idle, None)));
        assert!(c);
        assert!(st.active_subagents.is_empty());
    }

    #[test]
    fn foreground_subagent_stop_does_not_end_active_main_turn_and_waiting_wins() {
        let mut st = SessionSubagentState::default();
        let _ = apply_subagent_transition(&mut st, SessionStatus::Idle, &hook(Some(SessionStatus::Working), None));
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(Some(SessionStatus::Working), Some(SubagentHookEvent::Started("fg".into()))),
        );

        // Permission prompt always surfaces as Waiting even with active subagent.
        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Working, &hook(Some(SessionStatus::Waiting), None));
        assert_eq!(s, Some((SessionStatus::Waiting, None)));

        // Subagent finishes while main turn is still active: must not flip to Idle prematurely.
        let (s, c) = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(None, Some(SubagentHookEvent::Stopped("fg".into()))),
        );
        assert_eq!(s, None);
        assert!(c);

        // Main turn finally stops: now goes Idle.
        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Working, &hook(Some(SessionStatus::Idle), None));
        assert_eq!(s, Some((SessionStatus::Idle, None)));
    }

    fn waiting_hook(actor: eliv_providers::HookActor) -> NormalizedHookEvent {
        NormalizedHookEvent {
            next_status: Some((SessionStatus::Waiting, None)),
            actor,
            ..NormalizedHookEvent::default()
        }
    }

    fn resume_hook(actor: eliv_providers::HookActor) -> NormalizedHookEvent {
        NormalizedHookEvent {
            actor,
            resumes_work: true,
            ..NormalizedHookEvent::default()
        }
    }

    #[test]
    fn answering_main_prompt_returns_waiting_to_working_without_marking_idle_working() {
        use eliv_providers::HookActor;

        let mut st = SessionSubagentState::default();
        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Idle, &hook(Some(SessionStatus::Working), None));
        assert_eq!(s, Some((SessionStatus::Working, None)));

        // Ask/elicitation prompt on main thread puts session in Waiting.
        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Working, &waiting_hook(HookActor::Main));
        assert_eq!(s, Some((SessionStatus::Waiting, None)));
        assert!(st.waiting_main);

        // Answering the prompt fires PostToolUse/ElicitationResult/PreToolUse on Main -> Working.
        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Waiting, &resume_hook(HookActor::Main));
        assert_eq!(s, Some((SessionStatus::Working, None)));
        assert!(!st.has_waiters());

        // Turn finishes -> Idle.
        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Working, &hook(Some(SessionStatus::Idle), None));
        assert_eq!(s, Some((SessionStatus::Idle, None)));

        // A stray late PostToolUse while Idle must not flip Idle back to Working or reopen main turn.
        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Idle, &resume_hook(HookActor::Main));
        assert_eq!(s, None);
        assert!(!st.main_turn_active);
    }

    #[test]
    fn parallel_subagent_permission_prompt_is_not_cleared_by_sibling_or_main_activity() {
        use eliv_providers::HookActor;

        let mut st = SessionSubagentState::default();
        let _ = apply_subagent_transition(&mut st, SessionStatus::Idle, &hook(Some(SessionStatus::Working), None));
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(Some(SessionStatus::Working), Some(SubagentHookEvent::Started("a1".into()))),
        );
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(Some(SessionStatus::Working), Some(SubagentHookEvent::Started("a2".into()))),
        );

        // Subagent a1 blocks on a permission prompt.
        let (s, _) = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &waiting_hook(HookActor::Subagent("a1".into())),
        );
        assert_eq!(s, Some((SessionStatus::Waiting, None)));

        // Sibling a2 running tools must NOT clear a1's Waiting state.
        let (s, _) = apply_subagent_transition(
            &mut st,
            SessionStatus::Waiting,
            &resume_hook(HookActor::Subagent("a2".into())),
        );
        assert_eq!(s, None);
        assert!(st.waiting_subagents.contains("a1"));

        // Main thread running tools or spawning a3 must NOT clear a1's Waiting state.
        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Waiting, &resume_hook(HookActor::Main));
        assert_eq!(s, None);

        let (s, c) = apply_subagent_transition(
            &mut st,
            SessionStatus::Waiting,
            &hook(Some(SessionStatus::Working), Some(SubagentHookEvent::Started("a3".into()))),
        );
        assert_eq!(s, None, "SubagentStart must not override Waiting");
        assert!(c);
        assert_eq!(st.active_subagents.len(), 3);

        // Sibling a2 stopping must NOT clear a1's Waiting state.
        let (s, c) = apply_subagent_transition(
            &mut st,
            SessionStatus::Waiting,
            &hook(None, Some(SubagentHookEvent::Stopped("a2".into()))),
        );
        assert_eq!(s, None);
        assert!(c);

        // Main turn yielding (`Stop`) while a1 is still Waiting must keep Waiting (not flip to Working).
        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Waiting, &hook(Some(SessionStatus::Idle), None));
        assert_eq!(s, None);
        assert!(!st.main_turn_active);

        // Now user approves a1: a1's PostToolUse clears a1 -> Working, without reopening main_turn_active.
        let (s, _) = apply_subagent_transition(
            &mut st,
            SessionStatus::Waiting,
            &resume_hook(HookActor::Subagent("a1".into())),
        );
        assert_eq!(s, Some((SessionStatus::Working, None)));
        assert!(!st.has_waiters());
        assert!(!st.main_turn_active);

        // Remaining background subagents finish -> cleanly returns to Idle.
        let (s, _) = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(None, Some(SubagentHookEvent::Stopped("a1".into()))),
        );
        assert_eq!(s, None);
        let (s, _) = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(None, Some(SubagentHookEvent::Stopped("a3".into()))),
        );
        assert_eq!(s, Some((SessionStatus::Idle, None)));
        assert!(st.is_idle_empty());
    }

    #[test]
    fn simultaneous_subagent_and_main_waiters_and_unattributed_worker_prompts_behave_safely() {
        use eliv_providers::HookActor;

        // 1. Main waiting on AskUserQuestion while background subagent bg1 works and finishes.
        let mut st = SessionSubagentState::default();
        let _ = apply_subagent_transition(&mut st, SessionStatus::Idle, &hook(Some(SessionStatus::Working), None));
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(Some(SessionStatus::Working), Some(SubagentHookEvent::Started("bg1".into()))),
        );
        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Working, &waiting_hook(HookActor::Main));
        assert_eq!(s, Some((SessionStatus::Waiting, None)));

        let (s, _) = apply_subagent_transition(
            &mut st,
            SessionStatus::Waiting,
            &resume_hook(HookActor::Subagent("bg1".into())),
        );
        assert_eq!(s, None);
        let (s, _) = apply_subagent_transition(
            &mut st,
            SessionStatus::Waiting,
            &hook(None, Some(SubagentHookEvent::Stopped("bg1".into()))),
        );
        assert_eq!(s, None);

        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Waiting, &resume_hook(HookActor::Main));
        assert_eq!(s, Some((SessionStatus::Working, None)));

        // 2. Two subagents simultaneously waiting: resolving one keeps Waiting until both resolve.
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(Some(SessionStatus::Working), Some(SubagentHookEvent::Started("w1".into()))),
        );
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(Some(SessionStatus::Working), Some(SubagentHookEvent::Started("w2".into()))),
        );
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &waiting_hook(HookActor::Subagent("w1".into())),
        );
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Waiting,
            &waiting_hook(HookActor::Subagent("w2".into())),
        );
        let (s, _) = apply_subagent_transition(
            &mut st,
            SessionStatus::Waiting,
            &resume_hook(HookActor::Subagent("w1".into())),
        );
        assert_eq!(s, None);
        let (s, _) = apply_subagent_transition(
            &mut st,
            SessionStatus::Waiting,
            &hook(None, Some(SubagentHookEvent::Stopped("w2".into()))),
        );
        assert_eq!(s, Some((SessionStatus::Working, None)));

        // 3. Unattributed worker_permission_prompt (AnySubagent) with 2 active subagents is not
        // cleared by sibling activity until only 1 subagent remains or all subagents stop.
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(Some(SessionStatus::Working), Some(SubagentHookEvent::Started("w3".into()))),
        );
        let (s, _) = apply_subagent_transition(&mut st, SessionStatus::Working, &waiting_hook(HookActor::AnySubagent));
        assert_eq!(s, Some((SessionStatus::Waiting, None)));
        assert_eq!(
            apply_subagent_transition(&mut st, SessionStatus::Waiting, &resume_hook(HookActor::Main)).0,
            None
        );
        assert_eq!(
            apply_subagent_transition(&mut st, SessionStatus::Waiting, &resume_hook(HookActor::Subagent("w3".into()))).0,
            None
        );
        // Once w3 finishes, only w1 remains; w1 resuming clears AnySubagent -> Working.
        assert_eq!(
            apply_subagent_transition(
                &mut st,
                SessionStatus::Waiting,
                &hook(None, Some(SubagentHookEvent::Stopped("w3".into())))
            )
            .0,
            None
        );
        assert_eq!(
            apply_subagent_transition(&mut st, SessionStatus::Waiting, &resume_hook(HookActor::Subagent("w1".into()))).0,
            Some((SessionStatus::Working, None))
        );

        // 4. Last background subagent stopping while Waiting with main turn ended transitions to Idle.
        let _ = apply_subagent_transition(&mut st, SessionStatus::Working, &hook(Some(SessionStatus::Idle), None));
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &waiting_hook(HookActor::Main), // unattributed while main_turn_active=false and 1 subagent -> tracks w1
        );
        assert!(st.waiting_subagents.contains("w1"));
        let (s, _) = apply_subagent_transition(
            &mut st,
            SessionStatus::Waiting,
            &hook(None, Some(SubagentHookEvent::Stopped("w1".into()))),
        );
        assert_eq!(s, Some((SessionStatus::Idle, None)));
        assert!(st.is_idle_empty());
    }

    #[tokio::test]
    async fn codex_context_is_scoped_to_the_configured_interactive_launch() {
        use eliv_providers::codex::context::ENV_KEY;
        let mut launch = ProjectLaunch::default();
        let codex = ProfileConfig::starter_for(HarnessKind::Codex);
        launch.prepare_context(&codex, None).await.unwrap();
        assert!(launch.args.is_empty() && launch.env.is_empty());

        launch.codex_context.push(eliv_core::CodexContextSource {
            root: std::env::temp_dir()
                .join("Guide & Skills")
                .to_string_lossy()
                .into_owned(),
            guide: Some("GUIDE.md".into()),
            skills: None,
        });
        launch
            .prepare_context(&ProfileConfig::starter_for(HarnessKind::Pi), None)
            .await
            .unwrap();
        assert!(launch.args.is_empty() && launch.env.is_empty());
        let original = launch.clone();
        let exe = std::env::temp_dir().join("With spaces").join("eliv");
        launch.prepare_context(&codex, Some(&exe)).await.unwrap();
        let args = launch.args_for(HarnessKind::Codex);
        assert_eq!(args.len(), 2);
        assert_eq!(args[0], "-c");
        assert!(
            args[1].contains("hooks.SessionStart") && args[1].contains("hook codex SessionStart")
        );
        assert!(args[1].contains(r#"statusMessage="ELIV · Load project context""#));
        assert!(!args[1].contains("Guide & Skills"));
        assert!(launch.env[ENV_KEY].contains("GUIDE.md"));
        assert!(original.args.is_empty() && original.env.is_empty());
    }

    #[test]
    fn shim_check_refuses_unsafe_project_args_only_for_batch_files() {
        let dir = std::env::temp_dir().join(format!("eliv-shim-test-{}", ulid::Ulid::new()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let shim = dir.join("pi.cmd");
        let exe = dir.join("pi.exe");
        std::fs::write(&shim, "@echo off").expect("shim");
        std::fs::write(&exe, "").expect("exe");

        let mut profile = ProfileConfig::starter_for(HarnessKind::Pi);
        let unsafe_launch = ProjectLaunch {
            args: ProjectLaunchArgs::from([(
                HarnessKind::Pi,
                vec!["--skill".to_string(), r"C:\R&D\skills".to_string()],
            )]),
            ..ProjectLaunch::default()
        };
        profile.binary = shim.to_string_lossy().into_owned();
        let err = unsafe_launch.check_shim(&profile, "Pi").expect_err("refused");
        assert!(err.contains("'&'") && err.contains("batch file"), "{err}");

        profile.binary = exe.to_string_lossy().into_owned();
        assert!(unsafe_launch.check_shim(&profile, "Pi").is_ok());
        profile.binary = shim.to_string_lossy().into_owned();
        let safe_launch = ProjectLaunch {
            args: ProjectLaunchArgs::from([(
                HarnessKind::Pi,
                vec!["--skill".to_string(), r"C:\shared\docs\skills".to_string()],
            )]),
            ..ProjectLaunch::default()
        };
        assert!(safe_launch.check_shim(&profile, "Pi").is_ok());
        profile.harness = HarnessKind::Claude;
        assert!(unsafe_launch.check_shim(&profile, "Claude").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn osc7501_transitions_cover_trust_permission_resume_error_and_subagent_guards() {
        use eliv_providers::{HookActor, SubagentHookEvent};
        use eliv_pty::{Osc7501State, Osc7501Status};

        let osc = |state: Osc7501State, message: Option<&str>| Osc7501Status {
            state,
            kind: (state == Osc7501State::Blocked).then(|| "permission".to_string()),
            app: Some("antigravity".to_string()),
            id: None,
            progress: None,
            message: message.map(String::from),
        };

        let mut st = SessionSubagentState::default();

        // 1. Untrusted folder on startup: Idle -> Blocked -> Idle.
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Idle, &osc(Osc7501State::Idle, None)),
            None
        );
        assert_eq!(
            apply_terminal_status_transition(
                &mut st,
                SessionStatus::Idle,
                &osc(Osc7501State::Blocked, Some("Trust this folder?"))
            ),
            Some((SessionStatus::Waiting, None))
        );
        assert!(st.waiting_main);
        // Repeated Blocked does not emit duplicate transitions.
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Waiting, &osc(Osc7501State::Blocked, None)),
            None
        );
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Waiting, &osc(Osc7501State::Idle, None)),
            Some((SessionStatus::Idle, None))
        );
        assert!(st.is_idle_empty());

        // 2. Mid-turn prompt: Working -> Blocked -> Working -> Done.
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Idle, &osc(Osc7501State::Working, None)),
            Some((SessionStatus::Working, None))
        );
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Working, &osc(Osc7501State::Working, None)),
            None
        );
        assert_eq!(
            apply_terminal_status_transition(
                &mut st,
                SessionStatus::Working,
                &osc(Osc7501State::Blocked, Some("Approve Bash: echo hi"))
            ),
            Some((SessionStatus::Waiting, None))
        );
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Waiting, &osc(Osc7501State::Working, None)),
            Some((SessionStatus::Working, None))
        );
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Working, &osc(Osc7501State::Done, Some("DONE"))),
            Some((SessionStatus::Idle, None))
        );
        assert!(st.is_idle_empty());

        // 3. Error persists across Idle/Clear, clears on Working or Done.
        assert_eq!(
            apply_terminal_status_transition(
                &mut st,
                SessionStatus::Working,
                &osc(Osc7501State::Error, Some("rate limit"))
            ),
            Some((SessionStatus::Error, Some("rate limit".to_string())))
        );
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Error, &osc(Osc7501State::Idle, None)),
            None
        );
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Error, &osc(Osc7501State::Clear, None)),
            None
        );
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Error, &osc(Osc7501State::Working, None)),
            Some((SessionStatus::Working, None))
        );

        // 4. Settled sessions never reopen from terminal status escapes.
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Settled, &osc(Osc7501State::Blocked, None)),
            None
        );
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Settled, &osc(Osc7501State::Working, None)),
            None
        );

        // 5. OSC 7501 Working/Done from the main thread never clears an active Claude subagent waiter.
        let mut st = SessionSubagentState::default();
        let _ = apply_subagent_transition(&mut st, SessionStatus::Idle, &hook(Some(SessionStatus::Working), None));
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &hook(Some(SessionStatus::Working), Some(SubagentHookEvent::Started("a1".into()))),
        );
        let _ = apply_subagent_transition(
            &mut st,
            SessionStatus::Working,
            &NormalizedHookEvent {
                next_status: Some((SessionStatus::Waiting, None)),
                actor: HookActor::Subagent("a1".into()),
                ..NormalizedHookEvent::default()
            },
        );
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Waiting, &osc(Osc7501State::Working, None)),
            None
        );
        assert_eq!(
            apply_terminal_status_transition(&mut st, SessionStatus::Waiting, &osc(Osc7501State::Done, None)),
            None
        );
        assert!(st.waiting_subagents.contains("a1"));
    }
}
