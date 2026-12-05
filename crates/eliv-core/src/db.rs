use crate::error::{CoreError, Result};
use crate::git::GitSnapshot;
use crate::titles::TitleOrigin;
use crate::types::{
    DelegationMessageRecord, DelegationRunRecord, DelegationState, DelegationSummary, FileSource,
    HarnessKind, ProjectPatch, ProjectRecord, SessionFileRecord, SessionKind, SessionRecord, SessionStatus,
    SessionWork, TitleSource, now_ms,
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

const MIGRATION_V1: &str = r#"
CREATE TABLE IF NOT EXISTS schema_migrations (
    version    INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS projects (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    root_path       TEXT NOT NULL UNIQUE,
    default_profile TEXT,
    archived        INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    layout          TEXT,
    base_branches   TEXT,
    actions         TEXT
);

CREATE TABLE IF NOT EXISTS sessions (
    id                TEXT PRIMARY KEY,
    project_id        TEXT NOT NULL REFERENCES projects(id),
    profile_name      TEXT NOT NULL,
    harness           TEXT NOT NULL,
    kind              TEXT NOT NULL,
    parent_session_id TEXT REFERENCES sessions(id),

    title             TEXT NOT NULL,
    title_source      TEXT NOT NULL DEFAULT 'auto',
    status            TEXT NOT NULL,
    cwd               TEXT NOT NULL,

    git_branch        TEXT,
    git_dirty_files   INTEGER,
    git_insertions    INTEGER,
    git_deletions     INTEGER,

    native_session_id TEXT,
    transcript_path   TEXT,

    exit_code         INTEGER,
    error_message     TEXT,

    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL,
    last_activity_at  INTEGER NOT NULL,
    settled_at        INTEGER
);

CREATE INDEX IF NOT EXISTS idx_sessions_project_status
    ON sessions(project_id, status, last_activity_at DESC);
CREATE INDEX IF NOT EXISTS idx_sessions_activity
    ON sessions(last_activity_at DESC);
CREATE INDEX IF NOT EXISTS idx_sessions_parent
    ON sessions(parent_session_id);
CREATE INDEX IF NOT EXISTS idx_sessions_native
    ON sessions(harness, native_session_id);

CREATE TABLE IF NOT EXISTS session_files (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id    TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    path          TEXT NOT NULL,
    rel_path      TEXT,
    source        TEXT NOT NULL,
    tool_name     TEXT,
    line          INTEGER,
    first_seen_at INTEGER NOT NULL,
    last_seen_at  INTEGER NOT NULL,
    UNIQUE(session_id, path)
);

CREATE INDEX IF NOT EXISTS idx_session_files_session
    ON session_files(session_id, last_seen_at DESC);

CREATE TABLE IF NOT EXISTS delegation_runs (
    session_id      TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    prompt          TEXT NOT NULL,
    model_override  TEXT,
    effort_override TEXT,
    notify_parent   INTEGER NOT NULL DEFAULT 0,
    log_path        TEXT NOT NULL,
    result_summary  TEXT,
    started_at      INTEGER NOT NULL,
    finished_at     INTEGER,
    state           TEXT NOT NULL DEFAULT 'queued',
    last_message    TEXT,
    replied_seq     INTEGER,
    user_stepped_in INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS delegation_messages (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id    TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    seq           INTEGER NOT NULL,
    body          TEXT NOT NULL,
    created_at    INTEGER NOT NULL,
    delivered_at  INTEGER,
    delivered_via TEXT,
    UNIQUE(session_id, seq)
);

CREATE INDEX IF NOT EXISTS idx_delegation_messages_session_seq
    ON delegation_messages(session_id, seq ASC);

CREATE TABLE IF NOT EXISTS session_repos (
    session_id    TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    repo_root     TEXT NOT NULL,
    last_seen_at  INTEGER NOT NULL,
    repo_slug     TEXT,
    branch        TEXT,
    PRIMARY KEY (session_id, repo_root)
);

CREATE INDEX IF NOT EXISTS idx_session_repos_session
    ON session_repos(session_id, last_seen_at DESC);

CREATE TABLE IF NOT EXISTS session_touched_paths (
    session_id    TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    path          TEXT NOT NULL,
    last_seen_at  INTEGER NOT NULL,
    PRIMARY KEY (session_id, path)
);

CREATE INDEX IF NOT EXISTS idx_session_touched_paths_session
    ON session_touched_paths(session_id, last_seen_at DESC);

CREATE TABLE IF NOT EXISTS session_work (
    session_id  TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    label       TEXT NOT NULL,
    extra       INTEGER NOT NULL,
    files       INTEGER NOT NULL,
    insertions  INTEGER NOT NULL,
    deletions   INTEGER NOT NULL,
    probed_at   INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS session_pr_links (
    session_id   TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    pr_url       TEXT NOT NULL,
    last_seen_at INTEGER NOT NULL,
    PRIMARY KEY (session_id, pr_url)
);

CREATE INDEX IF NOT EXISTS idx_session_pr_links_url
    ON session_pr_links(pr_url);

CREATE TABLE IF NOT EXISTS session_transcript_scans (
    session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    file_len   INTEGER NOT NULL,
    mtime_ms   INTEGER NOT NULL,
    scanned_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS session_compactions (
    session_id   TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    compacted_at INTEGER,
    file_len     INTEGER NOT NULL,
    mtime_ms     INTEGER NOT NULL,
    scanned_at   INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS session_drafts (
    id           TEXT PRIMARY KEY,
    project_id   TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    profile_name TEXT NOT NULL,
    model        TEXT,
    effort       TEXT,
    cwd          TEXT,
    body         TEXT NOT NULL,
    editor_state TEXT,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_session_drafts_updated
    ON session_drafts(updated_at DESC);

CREATE TABLE IF NOT EXISTS profiles (
    name             TEXT PRIMARY KEY,
    harness          TEXT NOT NULL,
    label            TEXT,
    binary           TEXT NOT NULL,
    badge            TEXT,
    env              TEXT NOT NULL DEFAULT '{}',
    interactive_args TEXT NOT NULL DEFAULT '[]',
    delegate_args    TEXT NOT NULL DEFAULT '[]',
    allow_delegation INTEGER,
    model            TEXT,
    models           TEXT NOT NULL DEFAULT '[]',
    effort           TEXT,
    cache_warning    TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS kv_state (
    key        TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS session_ui_state (
    session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    state_json TEXT NOT NULL,
    touched_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_session_ui_state_touched
    ON session_ui_state(touched_at DESC);

CREATE TABLE IF NOT EXISTS session_attention (
    session_id                 TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    unread_done                INTEGER NOT NULL DEFAULT 0,
    cache_warning_dismissed_at INTEGER,
    updated_at                 INTEGER NOT NULL
);
"#;

/// Per-project extra launch arguments (JSON object keyed by harness) and environment variables (JSON object).
const MIGRATION_V2: &str = r#"
ALTER TABLE projects ADD COLUMN launch_args TEXT;
ALTER TABLE projects ADD COLUMN env TEXT;
"#;

/// Per-session title provenance (`TitleOrigin`) and read cursor for native harness title syncing.
const MIGRATION_V3: &str = r#"
CREATE TABLE IF NOT EXISTS session_titles (
    session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    origin     TEXT NOT NULL,
    file_len   INTEGER NOT NULL DEFAULT 0,
    mtime_ms   INTEGER NOT NULL DEFAULT 0,
    scanned_at INTEGER NOT NULL
);
"#;

/// Workflow engine tables: API backends, reusable templates, custom tools, per-project bindings,
/// trigger dedup cursors, durable runs, per-node step checkpoints, and human approval gates.
const MIGRATION_V4: &str = r#"
CREATE TABLE IF NOT EXISTS api_backends (
    id                    TEXT PRIMARY KEY,
    name                  TEXT NOT NULL UNIQUE,
    kind                  TEXT NOT NULL,
    base_url              TEXT,
    secret_ref            TEXT,
    default_model         TEXT,
    models_json           TEXT NOT NULL DEFAULT '[]',
    max_concurrent        INTEGER NOT NULL DEFAULT 2,
    daily_spend_cap_cents INTEGER,
    pricing_json          TEXT NOT NULL DEFAULT '{}',
    provider_config_json  TEXT NOT NULL DEFAULT '{}',
    created_at            INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS workflow_templates (
    id             TEXT PRIMARY KEY,
    slug           TEXT NOT NULL UNIQUE,
    name           TEXT NOT NULL,
    description    TEXT NOT NULL DEFAULT '',
    graph_json     TEXT NOT NULL,
    schema_version INTEGER NOT NULL DEFAULT 1,
    builtin        INTEGER NOT NULL DEFAULT 0,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS workflow_tools (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE,
    description TEXT NOT NULL,
    kind        TEXT NOT NULL,
    read_only   INTEGER NOT NULL DEFAULT 1,
    config_json TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS project_workflows (
    id             TEXT PRIMARY KEY,
    project_id     TEXT REFERENCES projects(id) ON DELETE CASCADE,
    template_id    TEXT NOT NULL REFERENCES workflow_templates(id) ON DELETE CASCADE,
    name           TEXT NOT NULL,
    enabled        INTEGER NOT NULL DEFAULT 0,
    pinned_action  INTEGER NOT NULL DEFAULT 0,
    agent_callable INTEGER NOT NULL DEFAULT 0,
    params_json    TEXT NOT NULL DEFAULT '{}',
    autonomy_json  TEXT NOT NULL DEFAULT '{}',
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_project_workflows_project
    ON project_workflows(project_id, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_project_workflows_template
    ON project_workflows(template_id);

CREATE TABLE IF NOT EXISTS trigger_cursors (
    binding_id   TEXT NOT NULL REFERENCES project_workflows(id) ON DELETE CASCADE,
    dedup_key    TEXT NOT NULL,
    state        TEXT NOT NULL,
    payload_json TEXT,
    seen_at      INTEGER NOT NULL,
    PRIMARY KEY (binding_id, dedup_key)
);

CREATE TABLE IF NOT EXISTS workflow_runs (
    id                  TEXT PRIMARY KEY,
    binding_id          TEXT REFERENCES project_workflows(id) ON DELETE SET NULL,
    template_id         TEXT NOT NULL,
    project_id          TEXT REFERENCES projects(id) ON DELETE SET NULL,
    trigger_kind        TEXT NOT NULL,
    trigger_summary     TEXT NOT NULL DEFAULT '',
    trigger_payload     TEXT NOT NULL DEFAULT '{}',
    attachments_json    TEXT NOT NULL DEFAULT '[]',
    handoff_session_id  TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    dry_run             INTEGER NOT NULL DEFAULT 0,
    status              TEXT NOT NULL,
    error_message       TEXT,
    graph_snapshot      TEXT NOT NULL,
    total_input_tokens  INTEGER NOT NULL DEFAULT 0,
    total_output_tokens INTEGER NOT NULL DEFAULT 0,
    est_cost_cents      INTEGER NOT NULL DEFAULT 0,
    started_at          INTEGER NOT NULL,
    finished_at         INTEGER
);

CREATE INDEX IF NOT EXISTS idx_workflow_runs_status
    ON workflow_runs(status, started_at DESC);
CREATE INDEX IF NOT EXISTS idx_workflow_runs_project
    ON workflow_runs(project_id, started_at DESC);
CREATE INDEX IF NOT EXISTS idx_workflow_runs_binding
    ON workflow_runs(binding_id, started_at DESC);

CREATE TABLE IF NOT EXISTS workflow_run_steps (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id         TEXT NOT NULL REFERENCES workflow_runs(id) ON DELETE CASCADE,
    node_id        TEXT NOT NULL,
    node_kind      TEXT NOT NULL,
    attempt        INTEGER NOT NULL DEFAULT 1,
    status         TEXT NOT NULL,
    selected_ports TEXT NOT NULL DEFAULT '[]',
    input_json     TEXT,
    output_json    TEXT,
    trace_json     TEXT,
    session_id     TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    turns_used     INTEGER NOT NULL DEFAULT 0,
    input_tokens   INTEGER NOT NULL DEFAULT 0,
    output_tokens  INTEGER NOT NULL DEFAULT 0,
    est_cost_cents INTEGER NOT NULL DEFAULT 0,
    error_message  TEXT,
    started_at     INTEGER,
    finished_at    INTEGER,
    UNIQUE(run_id, node_id, attempt)
);

CREATE INDEX IF NOT EXISTS idx_workflow_run_steps_run
    ON workflow_run_steps(run_id, id ASC);

CREATE TABLE IF NOT EXISTS workflow_approvals (
    id             TEXT PRIMARY KEY,
    run_id         TEXT NOT NULL REFERENCES workflow_runs(id) ON DELETE CASCADE,
    step_id        INTEGER NOT NULL REFERENCES workflow_run_steps(id) ON DELETE CASCADE,
    node_id        TEXT NOT NULL,
    title          TEXT NOT NULL,
    action_kind    TEXT NOT NULL,
    preview_json   TEXT NOT NULL,
    status         TEXT NOT NULL DEFAULT 'pending',
    edited_payload TEXT,
    created_at     INTEGER NOT NULL,
    decided_at     INTEGER
);

CREATE INDEX IF NOT EXISTS idx_workflow_approvals_status
    ON workflow_approvals(status, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_workflow_approvals_run
    ON workflow_approvals(run_id);
"#;

/// One `session_titles` row: how the current title was produced and the backing file/DB cursor last checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionTitleMeta {
    pub origin: TitleOrigin,
    pub file_len: i64,
    pub mtime_ms: i64,
}

/// Outcome of an atomic [`Db::apply_session_title`] attempt.
#[derive(Debug, Clone)]
pub enum TitleApplyResult {
    NotFound,
    LockedByUser(SessionRecord),
    Unchanged(SessionRecord),
    Updated(SessionRecord),
}

/// One `session_compactions` row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionCompaction {
    pub compacted_at: Option<i64>,
    pub file_len: i64,
    pub mtime_ms: i64,
}

/// One persisted `session_repos` row, including the GitHub `owner/name` slug and own branch when known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRepoRecord {
    pub session_id: String,
    pub repo_root: String,
    pub repo_slug: Option<String>,
    pub branch: Option<String>,
    pub last_seen_at: i64,
}

const PROJECT_COLUMNS: &str =
    "id, name, root_path, default_profile, archived, created_at, updated_at, layout, base_branches, actions, launch_args, env";

pub struct NewSession<'a> {
    pub id: &'a str,
    pub project_id: &'a str,
    pub profile_name: &'a str,
    pub harness: HarnessKind,
    pub kind: SessionKind,
    pub parent_session_id: Option<&'a str>,
    pub title: &'a str,
    pub title_source: TitleSource,
    pub status: SessionStatus,
    pub cwd: &'a str,
    pub native_session_id: Option<&'a str>,
    pub transcript_path: Option<&'a str>,
    pub git: GitSnapshot,
    pub created_at: Option<i64>,
    pub last_activity_at: Option<i64>,
}

pub struct Db {
    conn: Mutex<Connection>,
}

fn ensure_api_backend_provider_config_column(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(api_backends)")?;
    let mut has_col = false;
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    for name in rows.flatten() {
        if name == "provider_config_json" {
            has_col = true;
            break;
        }
    }
    if !has_col {
        conn.execute(
            "ALTER TABLE api_backends ADD COLUMN provider_config_json TEXT NOT NULL DEFAULT '{}'",
            [],
        )?;
    }
    Ok(())
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "cache_size", -16000)?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        conn.execute_batch(MIGRATION_V1)?;
        conn.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (1, ?1)",
            params![now_ms()],
        )?;
        let current_version: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);
        if current_version < 2 {
            conn.execute_batch(MIGRATION_V2)?;
            conn.execute(
                "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (2, ?1)",
                params![now_ms()],
            )?;
        }
        if current_version < 3 {
            conn.execute_batch(MIGRATION_V3)?;
            conn.execute(
                "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (3, ?1)",
                params![now_ms()],
            )?;
        }
        if current_version < 4 {
            conn.execute_batch(MIGRATION_V4)?;
            conn.execute(
                "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (4, ?1)",
                params![now_ms()],
            )?;
        }
        ensure_api_backend_provider_config_column(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().expect("sqlite mutex poisoned")
    }

    /// Reconciles active states after a daemon restart (no live PTYs exist on boot).
    pub fn reconcile_on_startup(&self) -> Result<()> {
        let conn = self.lock();
        let ts = now_ms();
        conn.execute(
            "UPDATE sessions
             SET status = 'idle', updated_at = ?1
             WHERE kind = 'interactive' AND status IN ('starting', 'working', 'waiting')",
            params![ts],
        )?;
        conn.execute(
            "UPDATE sessions
             SET status = 'error',
                 error_message = COALESCE(error_message, 'Daemon restarted while run was active'),
                 updated_at = ?1
             WHERE kind IN ('delegated', 'workflow') AND status IN ('starting', 'working', 'waiting')",
            params![ts],
        )?;
        conn.execute(
            "UPDATE delegation_runs
             SET state = 'failed',
                 finished_at = COALESCE(finished_at, ?1)
             WHERE state IN ('queued', 'running')",
            params![ts],
        )?;
        // Mid-flight non-resumable workflow runs and steps reconcile to failed; waiting_approval
        // runs/steps/approvals and managed cloud agent steps with a persisted remote session ID
        // (`"managed_resumable":true`) intentionally survive daemon restarts intact so the server
        // can resume polling them on boot.
        conn.execute(
            "UPDATE workflow_run_steps
             SET status = 'failed',
                 error_message = COALESCE(error_message, 'Daemon restarted while step was running'),
                 finished_at = COALESCE(finished_at, ?1)
             WHERE status = 'running'
               AND COALESCE(trace_json, '') NOT LIKE '%\"managed_resumable\":true%'",
            params![ts],
        )?;
        conn.execute(
            "UPDATE workflow_runs
             SET status = 'failed',
                 error_message = COALESCE(error_message, 'Daemon restarted while workflow run was active'),
                 finished_at = COALESCE(finished_at, ?1)
             WHERE status IN ('queued', 'running')
               AND NOT EXISTS (
                   SELECT 1 FROM workflow_run_steps s
                   WHERE s.run_id = workflow_runs.id
                     AND s.status = 'running'
                     AND COALESCE(s.trace_json, '') LIKE '%\"managed_resumable\":true%'
               )",
            params![ts],
        )?;
        // Only live PTY sessions carry an unread "Done" badge; clear stale flags on boot.
        conn.execute(
            "UPDATE session_attention
             SET unread_done = 0, updated_at = ?1
             WHERE unread_done != 0",
            params![ts],
        )?;
        Ok(())
    }

    pub fn upsert_project(
        &self,
        id: &str,
        name: &str,
        root_path: &str,
        default_profile: Option<&str>,
    ) -> Result<ProjectRecord> {
        let conn = self.lock();
        let ts = now_ms();

        // If a project with the same root_path already exists, update and unarchive it.
        if let Some(existing_id) = conn
            .query_row(
                "SELECT id FROM projects WHERE root_path = ?1",
                params![root_path],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            conn.execute(
                "UPDATE projects
                 SET name = ?1, default_profile = COALESCE(?2, default_profile), archived = 0, updated_at = ?3
                 WHERE id = ?4",
                params![name, default_profile, ts, existing_id],
            )?;
            return query_project_by_id(&conn, &existing_id)?
                .ok_or_else(|| CoreError::NotFound(format!("project {existing_id}")));
        }

        // Ensure id does not collide with another path.
        let mut final_id = id.to_string();
        if conn
            .query_row(
                "SELECT 1 FROM projects WHERE id = ?1",
                params![final_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
        {
            final_id = format!("{}-{}", id, ulid::Ulid::new().to_string()[20..].to_lowercase());
        }

        conn.execute(
            "INSERT INTO projects (id, name, root_path, default_profile, archived, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?5)",
            params![final_id, name, root_path, default_profile, ts],
        )?;
        query_project_by_id(&conn, &final_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {final_id}")))
    }

    pub fn list_projects(&self, include_archived: bool) -> Result<Vec<ProjectRecord>> {
        let conn = self.lock();
        let filter = if include_archived { "" } else { "WHERE archived = 0" };
        let sql = format!("SELECT {PROJECT_COLUMNS} FROM projects {filter} ORDER BY name COLLATE NOCASE ASC");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], map_project)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_project(&self, id: &str) -> Result<Option<ProjectRecord>> {
        let conn = self.lock();
        query_project_by_id(&conn, id)
    }

    /// Applies a settings change; `None` when the project does not exist.
    pub fn update_project(&self, id: &str, patch: &ProjectPatch) -> Result<Option<ProjectRecord>> {
        let conn = self.lock();
        let Some(current) = query_project_by_id(&conn, id)? else {
            return Ok(None);
        };
        let name = patch.name.clone().unwrap_or(current.name);
        let default_profile = patch.default_profile.clone().unwrap_or(current.default_profile);
        let layout = patch.layout.clone().unwrap_or(current.layout);
        let base_branches = patch.base_branches.clone().unwrap_or(current.base_branches);
        let bases_json = (!base_branches.is_empty())
            .then(|| serde_json::to_string(&base_branches))
            .transpose()
            .map_err(|e| CoreError::InvalidInput(e.to_string()))?;
        let actions = patch.actions.clone().unwrap_or(current.actions);
        let actions_json = (!actions.is_empty())
            .then(|| serde_json::to_string(&actions))
            .transpose()
            .map_err(|e| CoreError::InvalidInput(e.to_string()))?;
        let launch_args = patch.launch_args.clone().unwrap_or(current.launch_args);
        let launch_args_json = (!launch_args.is_empty())
            .then(|| serde_json::to_string(&launch_args))
            .transpose()
            .map_err(|e| CoreError::InvalidInput(e.to_string()))?;
        let env = patch.env.clone().unwrap_or(current.env);
        let env_json = (!env.is_empty())
            .then(|| serde_json::to_string(&env))
            .transpose()
            .map_err(|e| CoreError::InvalidInput(e.to_string()))?;
        conn.execute(
            "UPDATE projects
             SET name = ?1, default_profile = ?2, layout = ?3, base_branches = ?4, actions = ?5,
                 launch_args = ?6, env = ?7, updated_at = ?8
             WHERE id = ?9",
            params![
                name,
                default_profile,
                layout,
                bases_json,
                actions_json,
                launch_args_json,
                env_json,
                now_ms(),
                id
            ],
        )?;
        query_project_by_id(&conn, id)
    }

    pub fn archive_project(&self, id: &str) -> Result<bool> {
        let conn = self.lock();
        let updated = conn.execute(
            "UPDATE projects SET archived = 1, updated_at = ?1 WHERE id = ?2",
            params![now_ms(), id],
        )?;
        Ok(updated > 0)
    }

    pub fn create_session(&self, input: NewSession<'_>) -> Result<SessionRecord> {
        let conn = self.lock();
        let ts = now_ms();
        let created_at = input.created_at.unwrap_or(ts).min(ts);
        let last_activity_at = input.last_activity_at.unwrap_or(ts).min(ts);
        let settled_at = (input.status == SessionStatus::Settled).then_some(last_activity_at);
        conn.execute(
            "INSERT INTO sessions (
                id, project_id, profile_name, harness, kind, parent_session_id,
                title, title_source, status, cwd,
                git_branch, git_dirty_files, git_insertions, git_deletions,
                native_session_id, transcript_path,
                created_at, updated_at, last_activity_at, settled_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
            params![
                input.id,
                input.project_id,
                input.profile_name,
                input.harness.as_str(),
                input.kind.as_str(),
                input.parent_session_id,
                input.title,
                input.title_source.as_str(),
                input.status.as_str(),
                input.cwd,
                input.git.branch,
                input.git.dirty_files,
                input.git.insertions,
                input.git.deletions,
                input.native_session_id,
                input.transcript_path,
                created_at,
                ts,
                last_activity_at,
                settled_at,
            ],
        )?;
        query_session_by_id(&conn, input.id)?
            .ok_or_else(|| CoreError::NotFound(format!("session {}", input.id)))
    }

    pub fn get_session(&self, id: &str) -> Result<Option<SessionRecord>> {
        let conn = self.lock();
        query_session_by_id(&conn, id)
    }

    pub fn find_session_by_native(
        &self,
        harness: HarnessKind,
        native_session_id: &str,
        profile_name: Option<&str>,
    ) -> Result<Option<SessionRecord>> {
        let conn = self.lock();
        if let Some(profile) = profile_name
            && let Some(found) = conn
                .query_row(
                    "SELECT id, project_id, profile_name, harness, kind, parent_session_id,
                            title, title_source, status, cwd,
                            git_branch, git_dirty_files, git_insertions, git_deletions,
                            native_session_id, transcript_path, exit_code, error_message,
                            created_at, updated_at, last_activity_at, settled_at
                     FROM sessions
                     WHERE harness = ?1 AND native_session_id = ?2 AND profile_name = ?3
                     ORDER BY last_activity_at DESC
                     LIMIT 1",
                    params![harness.as_str(), native_session_id, profile],
                    map_session,
                )
                .optional()?
        {
            return Ok(Some(found));
        }

        conn.query_row(
            "SELECT id, project_id, profile_name, harness, kind, parent_session_id,
                    title, title_source, status, cwd,
                    git_branch, git_dirty_files, git_insertions, git_deletions,
                    native_session_id, transcript_path, exit_code, error_message,
                    created_at, updated_at, last_activity_at, settled_at
             FROM sessions
             WHERE harness = ?1 AND native_session_id = ?2
             ORDER BY last_activity_at DESC
             LIMIT 1",
            params![harness.as_str(), native_session_id],
            map_session,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_sessions_by_harness(&self, harness: HarnessKind) -> Result<Vec<SessionRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, project_id, profile_name, harness, kind, parent_session_id,
                    title, title_source, status, cwd,
                    git_branch, git_dirty_files, git_insertions, git_deletions,
                    native_session_id, transcript_path, exit_code, error_message,
                    created_at, updated_at, last_activity_at, settled_at
             FROM sessions
             WHERE harness = ?1 AND native_session_id IS NOT NULL
             ORDER BY last_activity_at DESC",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map(params![harness.as_str()], map_session)? {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_sessions(&self, project_id: Option<&str>) -> Result<Vec<SessionRecord>> {
        let conn = self.lock();
        let mut out = Vec::new();
        if let Some(pid) = project_id {
            let mut stmt = conn.prepare(
                "SELECT id, project_id, profile_name, harness, kind, parent_session_id,
                        title, title_source, status, cwd,
                        git_branch, git_dirty_files, git_insertions, git_deletions,
                        native_session_id, transcript_path, exit_code, error_message,
                        created_at, updated_at, last_activity_at, settled_at
                 FROM sessions
                 WHERE project_id = ?1
                 ORDER BY last_activity_at DESC",
            )?;
            for row in stmt.query_map(params![pid], map_session)? {
                out.push(row?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, project_id, profile_name, harness, kind, parent_session_id,
                        title, title_source, status, cwd,
                        git_branch, git_dirty_files, git_insertions, git_deletions,
                        native_session_id, transcript_path, exit_code, error_message,
                        created_at, updated_at, last_activity_at, settled_at
                 FROM sessions
                 ORDER BY last_activity_at DESC",
            )?;
            for row in stmt.query_map([], map_session)? {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn update_session_status(
        &self,
        id: &str,
        status: SessionStatus,
        exit_code: Option<i32>,
        error_message: Option<&str>,
        touch_activity: bool,
    ) -> Result<Option<SessionRecord>> {
        let conn = self.lock();
        let ts = now_ms();
        let settled_at = if status == SessionStatus::Settled {
            Some(ts)
        } else {
            None
        };
        let changed = if touch_activity {
            conn.execute(
                "UPDATE sessions
                 SET status = ?1,
                     exit_code = COALESCE(?2, exit_code),
                     error_message = ?3,
                     settled_at = CASE WHEN ?1 = 'settled' THEN COALESCE(settled_at, ?4) ELSE NULL END,
                     updated_at = ?5,
                     last_activity_at = ?5
                 WHERE id = ?6",
                params![status.as_str(), exit_code, error_message, settled_at, ts, id],
            )?
        } else {
            conn.execute(
                "UPDATE sessions
                 SET status = ?1,
                     exit_code = COALESCE(?2, exit_code),
                     error_message = ?3,
                     settled_at = CASE WHEN ?1 = 'settled' THEN COALESCE(settled_at, ?4) ELSE NULL END,
                     updated_at = ?5
                 WHERE id = ?6",
                params![status.as_str(), exit_code, error_message, settled_at, ts, id],
            )?
        };
        if changed == 0 {
            return Ok(None);
        }
        query_session_by_id(&conn, id)
    }

    pub fn touch_session_activity(&self, id: &str) -> Result<Option<SessionRecord>> {
        let conn = self.lock();
        let ts = now_ms();
        let changed = conn.execute(
            "UPDATE sessions
             SET updated_at = ?1, last_activity_at = ?1
             WHERE id = ?2",
            params![ts, id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        query_session_by_id(&conn, id)
    }

    pub fn update_session_title(
        &self,
        id: &str,
        title: &str,
        source: TitleSource,
    ) -> Result<Option<SessionRecord>> {
        let origin = TitleOrigin::infer(title, source);
        match self.apply_session_title(id, title, origin, None, true)? {
            TitleApplyResult::NotFound => Ok(None),
            TitleApplyResult::LockedByUser(rec)
            | TitleApplyResult::Unchanged(rec)
            | TitleApplyResult::Updated(rec) => Ok(Some(rec)),
        }
    }

    /// Atomically applies a session title update under the SQLite lock, enforcing [`TitleOrigin`] precedence
    /// and a strict `TitleSource::User` lock (unless `force` is `true`). Never modifies `last_activity_at`.
    pub fn apply_session_title(
        &self,
        id: &str,
        title: &str,
        origin: TitleOrigin,
        cursor: Option<(i64, i64)>,
        force: bool,
    ) -> Result<TitleApplyResult> {
        let conn = self.lock();
        let Some(session) = query_session_by_id(&conn, id)? else {
            return Ok(TitleApplyResult::NotFound);
        };
        let existing_meta = query_session_title_meta(&conn, id)?;
        let current_origin = if session.title_source == TitleSource::User {
            TitleOrigin::User
        } else {
            existing_meta
                .map(|m| m.origin)
                .unwrap_or_else(|| TitleOrigin::infer(&session.title, session.title_source))
        };

        let ts = now_ms();

        if !force && current_origin == TitleOrigin::User && origin != TitleOrigin::User {
            return Ok(TitleApplyResult::LockedByUser(session));
        }

        if !force && !current_origin.can_be_replaced_by(origin) {
            if let Some((file_len, mtime_ms)) = cursor {
                upsert_session_title_meta(
                    &conn,
                    id,
                    SessionTitleMeta {
                        origin: current_origin,
                        file_len,
                        mtime_ms,
                    },
                    ts,
                )?;
            }
            return Ok(TitleApplyResult::Unchanged(session));
        }

        let next_source = origin.to_title_source();
        let (file_len, mtime_ms) = cursor.unwrap_or_else(|| {
            existing_meta
                .map(|m| (m.file_len, m.mtime_ms))
                .unwrap_or((0, 0))
        });

        upsert_session_title_meta(
            &conn,
            id,
            SessionTitleMeta {
                origin,
                file_len,
                mtime_ms,
            },
            ts,
        )?;

        if session.title == title && session.title_source == next_source {
            return Ok(TitleApplyResult::Unchanged(session));
        }

        conn.execute(
            "UPDATE sessions
             SET title = ?1, title_source = ?2, updated_at = ?3
             WHERE id = ?4",
            params![title, next_source.as_str(), ts, id],
        )?;
        let updated = query_session_by_id(&conn, id)?
            .ok_or_else(|| CoreError::NotFound(format!("session {id}")))?;
        Ok(TitleApplyResult::Updated(updated))
    }

    pub fn list_session_titles(&self) -> Result<HashMap<String, SessionTitleMeta>> {
        let conn = self.lock();
        let mut stmt =
            conn.prepare("SELECT session_id, origin, file_len, mtime_ms FROM session_titles")?;
        let mut out = HashMap::new();
        for row in stmt.query_map([], |r| {
            let origin_str: String = r.get(1)?;
            Ok((
                r.get::<_, String>(0)?,
                SessionTitleMeta {
                    origin: TitleOrigin::parse(&origin_str).unwrap_or(TitleOrigin::Prompt),
                    file_len: r.get(2)?,
                    mtime_ms: r.get(3)?,
                },
            ))
        })? {
            let (id, meta) = row?;
            out.insert(id, meta);
        }
        Ok(out)
    }

    pub fn get_session_title_meta(&self, session_id: &str) -> Result<Option<SessionTitleMeta>> {
        let conn = self.lock();
        query_session_title_meta(&conn, session_id)
    }

    pub fn set_session_title_meta(&self, session_id: &str, meta: SessionTitleMeta) -> Result<()> {
        let conn = self.lock();
        upsert_session_title_meta(&conn, session_id, meta, now_ms())
    }

    /// Updates only the scanned cursor for `session_id`, preserving its recorded (or inferred) `TitleOrigin`.
    pub fn set_session_title_cursor(
        &self,
        session_id: &str,
        file_len: i64,
        mtime_ms: i64,
    ) -> Result<()> {
        let conn = self.lock();
        let Some(session) = query_session_by_id(&conn, session_id)? else {
            return Ok(());
        };
        let origin = if session.title_source == TitleSource::User {
            TitleOrigin::User
        } else {
            query_session_title_meta(&conn, session_id)?
                .map(|m| m.origin)
                .unwrap_or_else(|| TitleOrigin::infer(&session.title, session.title_source))
        };
        upsert_session_title_meta(
            &conn,
            session_id,
            SessionTitleMeta {
                origin,
                file_len,
                mtime_ms,
            },
            now_ms(),
        )
    }

    pub fn set_session_settled(&self, id: &str, settled: bool) -> Result<Option<SessionRecord>> {
        let conn = self.lock();
        let ts = now_ms();
        let changed = if settled {
            conn.execute(
                "UPDATE sessions
                 SET status = 'settled', settled_at = COALESCE(settled_at, ?1), updated_at = ?1
                 WHERE id = ?2",
                params![ts, id],
            )?
        } else {
            conn.execute(
                "UPDATE sessions
                 SET status = 'idle', settled_at = NULL, updated_at = ?1
                 WHERE id = ?2",
                params![ts, id],
            )?
        };
        if changed == 0 {
            return Ok(None);
        }
        query_session_by_id(&conn, id)
    }

    pub fn update_session_native(
        &self,
        id: &str,
        native_session_id: Option<&str>,
        transcript_path: Option<&str>,
    ) -> Result<Option<SessionRecord>> {
        let conn = self.lock();
        let ts = now_ms();
        let changed = conn.execute(
            "UPDATE sessions
             SET native_session_id = COALESCE(?1, native_session_id),
                 transcript_path = COALESCE(?2, transcript_path),
                 updated_at = ?3
             WHERE id = ?4",
            params![native_session_id, transcript_path, ts, id],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        query_session_by_id(&conn, id)
    }

    pub fn update_session_git(&self, id: &str, git: &GitSnapshot) -> Result<Option<SessionRecord>> {
        let conn = self.lock();
        let ts = now_ms();
        let changed = conn.execute(
            "UPDATE sessions
             SET git_branch = ?1,
                 git_dirty_files = ?2,
                 git_insertions = ?3,
                 git_deletions = ?4,
                 updated_at = ?5
             WHERE id = ?6",
            params![
                git.branch,
                git.dirty_files,
                git.insertions,
                git.deletions,
                ts,
                id
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        query_session_by_id(&conn, id)
    }

    /// Deletes a session together with its delegated descendants (deepest first, in one
    /// transaction) so `sessions.parent_session_id` never blocks deleting a parent.
    /// Returns the deleted IDs (descendants first, the session itself last); empty if not found.
    pub fn delete_session(&self, id: &str) -> Result<Vec<String>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let mut ids = query_descendant_session_ids(&tx, id)?;
        ids.push(id.to_string());
        let mut deleted = Vec::with_capacity(ids.len());
        for sid in ids {
            if tx.execute("DELETE FROM sessions WHERE id = ?1", params![sid])? > 0 {
                deleted.push(sid);
            }
        }
        if deleted.last().map(String::as_str) != Some(id) {
            return Ok(Vec::new());
        }
        tx.commit()?;
        Ok(deleted)
    }

    /// IDs of all delegated descendants of `id`, deepest first.
    pub fn list_descendant_session_ids(&self, id: &str) -> Result<Vec<String>> {
        let conn = self.lock();
        query_descendant_session_ids(&conn, id)
    }

    pub fn upsert_session_file(
        &self,
        session_id: &str,
        path: &str,
        rel_path: Option<&str>,
        source: FileSource,
        tool_name: Option<&str>,
        line: Option<i64>,
    ) -> Result<SessionFileRecord> {
        let conn = self.lock();
        let ts = now_ms();
        conn.execute(
            "INSERT INTO session_files (session_id, path, rel_path, source, tool_name, line, first_seen_at, last_seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
             ON CONFLICT(session_id, path) DO UPDATE SET
                rel_path = COALESCE(excluded.rel_path, session_files.rel_path),
                source = excluded.source,
                tool_name = COALESCE(excluded.tool_name, session_files.tool_name),
                line = COALESCE(excluded.line, session_files.line),
                last_seen_at = excluded.last_seen_at",
            params![session_id, path, rel_path, source.as_str(), tool_name, line, ts],
        )?;
        conn.query_row(
            "SELECT id, session_id, path, rel_path, source, tool_name, line, first_seen_at, last_seen_at
             FROM session_files WHERE session_id = ?1 AND path = ?2",
            params![session_id, path],
            map_session_file,
        )
        .map_err(Into::into)
    }

    pub fn list_session_files(&self, session_id: &str) -> Result<Vec<SessionFileRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, session_id, path, rel_path, source, tool_name, line, first_seen_at, last_seen_at
             FROM session_files WHERE session_id = ?1 ORDER BY last_seen_at DESC",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map(params![session_id], map_session_file)? {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_session_file(&self, session_id: &str, file_id: i64) -> Result<bool> {
        let conn = self.lock();
        let rows = conn.execute(
            "DELETE FROM session_files WHERE session_id = ?1 AND id = ?2",
            params![session_id, file_id],
        )?;
        Ok(rows > 0)
    }

    pub fn clear_session_files(&self, session_id: &str) -> Result<usize> {
        let conn = self.lock();
        let rows = conn.execute(
            "DELETE FROM session_files WHERE session_id = ?1",
            params![session_id],
        )?;
        Ok(rows)
    }

    pub fn record_session_repo(&self, session_id: &str, repo_root: &str) -> Result<()> {
        self.record_session_repo_with_git(session_id, repo_root, None, None)
    }

    /// Records a repo a session worked in, preserving any previously-captured GitHub slug/branch if the checkout
    /// later disappeared (`COALESCE`).
    pub fn record_session_repo_with_git(
        &self,
        session_id: &str,
        repo_root: &str,
        repo_slug: Option<&str>,
        branch: Option<&str>,
    ) -> Result<()> {
        let conn = self.lock();
        let ts = now_ms();
        conn.execute(
            "INSERT INTO session_repos (session_id, repo_root, repo_slug, branch, last_seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(session_id, repo_root) DO UPDATE SET
                 repo_slug = COALESCE(excluded.repo_slug, session_repos.repo_slug),
                 branch = COALESCE(excluded.branch, session_repos.branch),
                 last_seen_at = excluded.last_seen_at",
            params![session_id, repo_root, repo_slug, branch, ts],
        )?;
        Ok(())
    }

    /// Updates a `session_repos` row's cached GitHub slug and own branch without bumping `last_seen_at`.
    pub fn update_session_repo_git(
        &self,
        session_id: &str,
        repo_root: &str,
        repo_slug: Option<&str>,
        branch: Option<&str>,
    ) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "UPDATE session_repos
             SET repo_slug = COALESCE(?1, repo_slug),
                 branch = COALESCE(?2, branch)
             WHERE session_id = ?3 AND repo_root = ?4",
            params![repo_slug, branch, session_id, repo_root],
        )?;
        Ok(())
    }

    /// Stores a session's work summary, or clears it when the session changed nothing.
    pub fn set_session_work(&self, session_id: &str, work: Option<&SessionWork>) -> Result<()> {
        let conn = self.lock();
        match work {
            Some(w) => conn.execute(
                "INSERT INTO session_work (session_id, label, extra, files, insertions, deletions, probed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(session_id) DO UPDATE SET label = ?2, extra = ?3, files = ?4,
                     insertions = ?5, deletions = ?6, probed_at = ?7",
                params![session_id, w.label, w.extra, w.files, w.insertions, w.deletions, w.probed_at],
            )?,
            None => conn.execute("DELETE FROM session_work WHERE session_id = ?1", params![session_id])?,
        };
        Ok(())
    }

    /// Every stored work summary, keyed by session.
    pub fn list_session_work(&self) -> Result<HashMap<String, SessionWork>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT session_id, label, extra, files, insertions, deletions, probed_at FROM session_work",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                SessionWork {
                    label: r.get(1)?,
                    extra: r.get(2)?,
                    files: r.get(3)?,
                    insertions: r.get(4)?,
                    deletions: r.get(5)?,
                    probed_at: r.get(6)?,
                },
            ))
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let (id, work) = row?;
            out.insert(id, work);
        }
        Ok(out)
    }

    pub fn list_session_repos(&self, session_id: &str) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT repo_root FROM session_repos
             WHERE session_id = ?1
             ORDER BY last_seen_at DESC
             LIMIT 16",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map(params![session_id], |r| r.get::<_, String>(0))? {
            out.push(row?);
        }
        Ok(out)
    }

    /// Every `session_repos` row, newest first, for matching sessions against open pull requests.
    pub fn list_all_session_repos(&self) -> Result<Vec<SessionRepoRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT session_id, repo_root, repo_slug, branch, last_seen_at
             FROM session_repos
             ORDER BY last_seen_at DESC",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map([], |r| {
            Ok(SessionRepoRecord {
                session_id: r.get(0)?,
                repo_root: r.get(1)?,
                repo_slug: r.get(2)?,
                branch: r.get(3)?,
                last_seen_at: r.get(4)?,
            })
        })? {
            out.push(row?);
        }
        Ok(out)
    }

    /// Records PR URLs mentioned in a session's transcript, preserving order via `last_seen_at`.
    pub fn record_session_pr_links(&self, session_id: &str, urls: &[String]) -> Result<()> {
        if urls.is_empty() {
            return Ok(());
        }
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let base_ts = now_ms();
        for (idx, url) in urls.iter().enumerate() {
            tx.execute(
                "INSERT INTO session_pr_links (session_id, pr_url, last_seen_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(session_id, pr_url) DO UPDATE SET last_seen_at = excluded.last_seen_at",
                params![session_id, url, base_ts + idx as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_session_pr_links(&self, session_id: &str) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT pr_url FROM session_pr_links
             WHERE session_id = ?1
             ORDER BY last_seen_at ASC",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map(params![session_id], |r| r.get::<_, String>(0))? {
            out.push(row?);
        }
        Ok(out)
    }

    /// Every `(session_id, pr_url)` link recorded across sessions.
    pub fn list_all_session_pr_links(&self) -> Result<Vec<(String, String)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT session_id, pr_url FROM session_pr_links ORDER BY last_seen_at DESC",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            out.push(row?);
        }
        Ok(out)
    }

    /// Stored `(file_len, mtime_ms)` scan cursors keyed by `session_id`.
    pub fn list_transcript_scan_cursors(&self) -> Result<HashMap<String, (i64, i64)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT session_id, file_len, mtime_ms FROM session_transcript_scans",
        )?;
        let mut out = HashMap::new();
        for row in stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, (r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))
        })? {
            let (id, cursor) = row?;
            out.insert(id, cursor);
        }
        Ok(out)
    }

    pub fn set_transcript_scan_cursor(
        &self,
        session_id: &str,
        file_len: i64,
        mtime_ms: i64,
    ) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO session_transcript_scans (session_id, file_len, mtime_ms, scanned_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(session_id) DO UPDATE SET
                 file_len = excluded.file_len,
                 mtime_ms = excluded.mtime_ms,
                 scanned_at = excluded.scanned_at",
            params![session_id, file_len, mtime_ms, now_ms()],
        )?;
        Ok(())
    }

    /// Every session's compaction state and transcript cursor, keyed by `session_id`.
    pub fn list_session_compactions(&self) -> Result<HashMap<String, SessionCompaction>> {
        let conn = self.lock();
        let mut stmt =
            conn.prepare("SELECT session_id, compacted_at, file_len, mtime_ms FROM session_compactions")?;
        let mut out = HashMap::new();
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                SessionCompaction {
                    compacted_at: r.get(1)?,
                    file_len: r.get(2)?,
                    mtime_ms: r.get(3)?,
                },
            ))
        })? {
            let (id, compaction) = row?;
            out.insert(id, compaction);
        }
        Ok(out)
    }

    /// Stores what a read of the transcript found, with the cursor it was read at.
    pub fn set_session_compaction(&self, session_id: &str, compaction: SessionCompaction) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO session_compactions (session_id, compacted_at, file_len, mtime_ms, scanned_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(session_id) DO UPDATE SET
                 compacted_at = excluded.compacted_at,
                 file_len = excluded.file_len,
                 mtime_ms = excluded.mtime_ms,
                 scanned_at = excluded.scanned_at",
            params![
                session_id,
                compaction.compacted_at,
                compaction.file_len,
                compaction.mtime_ms,
                now_ms()
            ],
        )?;
        Ok(())
    }

    /// Sets or clears the state from a hook, ahead of the file. The cursor is zeroed, so the next read of the
    /// transcript checks it against what the harness wrote.
    pub fn set_session_compacted_at(&self, session_id: &str, compacted_at: Option<i64>) -> Result<()> {
        self.set_session_compaction(
            session_id,
            SessionCompaction {
                compacted_at,
                file_len: 0,
                mtime_ms: 0,
            },
        )
    }

    pub fn record_session_touched_path(&self, session_id: &str, path: &str) -> Result<()> {
        let conn = self.lock();
        let ts = now_ms();
        conn.execute(
            "INSERT INTO session_touched_paths (session_id, path, last_seen_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(session_id, path) DO UPDATE SET last_seen_at = excluded.last_seen_at",
            params![session_id, path, ts],
        )?;
        Ok(())
    }

    pub fn list_session_touched_paths(&self, session_id: &str) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT path FROM session_touched_paths
             WHERE session_id = ?1
             ORDER BY last_seen_at DESC
             LIMIT 500",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map(params![session_id], |r| r.get::<_, String>(0))? {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_child_sessions(&self, parent_session_id: &str) -> Result<Vec<SessionRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, project_id, profile_name, harness, kind, parent_session_id,
                    title, title_source, status, cwd,
                    git_branch, git_dirty_files, git_insertions, git_deletions,
                    native_session_id, transcript_path, exit_code, error_message,
                    created_at, updated_at, last_activity_at, settled_at
             FROM sessions
             WHERE parent_session_id = ?1
             ORDER BY created_at ASC",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map(params![parent_session_id], map_session)? {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn create_delegation_run(&self, record: &DelegationRunRecord) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO delegation_runs (
                session_id, prompt, state, model_override, effort_override, notify_parent,
                log_path, result_summary, last_message, replied_seq, user_stepped_in,
                started_at, finished_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, 0, '', ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                record.session_id,
                record.prompt,
                record.state.as_str(),
                record.model_override,
                record.effort_override,
                record.result_summary,
                record.last_message,
                record.replied_seq,
                i32::from(record.user_stepped_in),
                record.started_at,
                record.finished_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_delegation_run(&self, session_id: &str) -> Result<Option<DelegationRunRecord>> {
        let conn = self.lock();
        query_delegation_run(&conn, session_id)
    }

    pub fn list_delegation_runs(
        &self,
        parent_session_id: Option<&str>,
    ) -> Result<Vec<(SessionRecord, DelegationRunRecord)>> {
        let conn = self.lock();
        let mut out = Vec::new();
        let base_select = "SELECT
                s.id, s.project_id, s.profile_name, s.harness, s.kind, s.parent_session_id,
                s.title, s.title_source, s.status, s.cwd,
                s.git_branch, s.git_dirty_files, s.git_insertions, s.git_deletions,
                s.native_session_id, s.transcript_path, s.exit_code, s.error_message,
                s.created_at, s.updated_at, s.last_activity_at, s.settled_at,
                d.session_id, d.prompt, d.state, d.model_override, d.effort_override,
                d.result_summary, d.last_message, d.replied_seq, d.user_stepped_in,
                d.started_at, d.finished_at
             FROM delegation_runs d
             JOIN sessions s ON s.id = d.session_id";
        if let Some(parent) = parent_session_id {
            let sql = format!("{base_select} WHERE s.parent_session_id = ?1 ORDER BY d.started_at DESC");
            let mut stmt = conn.prepare(&sql)?;
            for row in stmt.query_map(params![parent], map_session_and_delegation)? {
                out.push(row?);
            }
        } else {
            let sql = format!("{base_select} ORDER BY d.started_at DESC");
            let mut stmt = conn.prepare(&sql)?;
            for row in stmt.query_map([], map_session_and_delegation)? {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn list_delegation_summaries(&self) -> Result<HashMap<String, DelegationSummary>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT d.session_id, d.state, d.prompt, d.result_summary, d.last_message,
                    d.replied_seq, d.user_stepped_in, d.started_at, d.finished_at,
                    (SELECT COUNT(*) FROM delegation_messages m
                     WHERE m.session_id = d.session_id AND m.delivered_at IS NULL)
             FROM delegation_runs d",
        )?;
        let mut out = HashMap::new();
        for row in stmt.query_map([], map_delegation_summary_entry)? {
            let (id, summary) = row?;
            out.insert(id, summary);
        }
        Ok(out)
    }

    pub fn get_delegation_summary(&self, session_id: &str) -> Result<Option<DelegationSummary>> {
        let conn = self.lock();
        conn.query_row(
            "SELECT d.session_id, d.state, d.prompt, d.result_summary, d.last_message,
                    d.replied_seq, d.user_stepped_in, d.started_at, d.finished_at,
                    (SELECT COUNT(*) FROM delegation_messages m
                     WHERE m.session_id = d.session_id AND m.delivered_at IS NULL)
             FROM delegation_runs d
             WHERE d.session_id = ?1",
            params![session_id],
            map_delegation_summary_entry,
        )
        .optional()
        .map(|opt| opt.map(|(_, summary)| summary))
        .map_err(Into::into)
    }

    pub fn update_delegation_run(
        &self,
        session_id: &str,
        state: DelegationState,
        result_summary: Option<&str>,
        last_message: Option<&str>,
        replied_seq: Option<i64>,
        finished_at: Option<i64>,
    ) -> Result<Option<DelegationRunRecord>> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE delegation_runs
             SET state = ?1,
                 result_summary = COALESCE(?2, result_summary),
                 last_message = COALESCE(?3, last_message),
                 replied_seq = COALESCE(?4, replied_seq),
                 finished_at = ?5
             WHERE session_id = ?6",
            params![
                state.as_str(),
                result_summary,
                last_message,
                replied_seq,
                finished_at,
                session_id,
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        query_delegation_run(&conn, session_id)
    }

    pub fn mark_delegation_user_stepped_in(&self, session_id: &str) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "UPDATE delegation_runs SET user_stepped_in = 1 WHERE session_id = ?1",
            params![session_id],
        )?;
        Ok(())
    }

    pub fn insert_delegation_message(
        &self,
        session_id: &str,
        seq: i64,
        body: &str,
        delivered_at: Option<i64>,
        delivered_via: Option<&str>,
    ) -> Result<DelegationMessageRecord> {
        let conn = self.lock();
        let ts = now_ms();
        conn.execute(
            "INSERT INTO delegation_messages (session_id, seq, body, created_at, delivered_at, delivered_via)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![session_id, seq, body, ts, delivered_at, delivered_via],
        )?;
        let id = conn.last_insert_rowid();
        Ok(DelegationMessageRecord {
            id,
            session_id: session_id.to_string(),
            seq,
            body: body.to_string(),
            created_at: ts,
            delivered_at,
            delivered_via: delivered_via.map(str::to_string),
        })
    }

    pub fn enqueue_delegation_message(
        &self,
        session_id: &str,
        body: &str,
    ) -> Result<DelegationMessageRecord> {
        let conn = self.lock();
        let ts = now_ms();
        let next_seq: i64 = conn.query_row(
            "SELECT COALESCE(MAX(seq), -1) + 1 FROM delegation_messages WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )?;
        conn.execute(
            "INSERT INTO delegation_messages (session_id, seq, body, created_at, delivered_at, delivered_via)
             VALUES (?1, ?2, ?3, ?4, NULL, NULL)",
            params![session_id, next_seq, body, ts],
        )?;
        let id = conn.last_insert_rowid();
        Ok(DelegationMessageRecord {
            id,
            session_id: session_id.to_string(),
            seq: next_seq,
            body: body.to_string(),
            created_at: ts,
            delivered_at: None,
            delivered_via: None,
        })
    }

    pub fn list_delegation_messages(&self, session_id: &str) -> Result<Vec<DelegationMessageRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, session_id, seq, body, created_at, delivered_at, delivered_via
             FROM delegation_messages
             WHERE session_id = ?1
             ORDER BY seq ASC",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map(params![session_id], map_delegation_message)? {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_undelivered_messages(&self, session_id: &str) -> Result<Vec<DelegationMessageRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, session_id, seq, body, created_at, delivered_at, delivered_via
             FROM delegation_messages
             WHERE session_id = ?1 AND delivered_at IS NULL
             ORDER BY seq ASC",
        )?;
        let mut out = Vec::new();
        for row in stmt.query_map(params![session_id], map_delegation_message)? {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn mark_messages_delivered(
        &self,
        session_id: &str,
        max_seq: i64,
        via: &str,
    ) -> Result<usize> {
        let conn = self.lock();
        let ts = now_ms();
        let count = conn.execute(
            "UPDATE delegation_messages
             SET delivered_at = ?1, delivered_via = ?2
             WHERE session_id = ?3 AND seq <= ?4 AND delivered_at IS NULL",
            params![ts, via, session_id, max_seq],
        )?;
        Ok(count)
    }

    pub fn count_undelivered_messages(&self, session_id: &str) -> Result<usize> {
        let conn = self.lock();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM delegation_messages
             WHERE session_id = ?1 AND delivered_at IS NULL",
            params![session_id],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    pub fn latest_message_seq(&self, session_id: &str) -> Result<i64> {
        let conn = self.lock();
        let seq: i64 = conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM delegation_messages WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )?;
        Ok(seq)
    }
}

fn query_project_by_id(conn: &Connection, id: &str) -> Result<Option<ProjectRecord>> {
    conn.query_row(
        &format!("SELECT {PROJECT_COLUMNS} FROM projects WHERE id = ?1"),
        params![id],
        map_project,
    )
    .optional()
    .map_err(Into::into)
}

/// Maximum parent → child nesting walked when collecting descendants (guards malformed data).
const MAX_SESSION_TREE_DEPTH: i64 = 32;

fn query_descendant_session_ids(conn: &Connection, id: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "WITH RECURSIVE tree(id, depth) AS (
             SELECT id, 1 FROM sessions WHERE parent_session_id = ?1
             UNION ALL
             SELECT s.id, t.depth + 1 FROM sessions s JOIN tree t ON s.parent_session_id = t.id
             WHERE t.depth < ?2
         )
         SELECT id FROM tree ORDER BY depth DESC",
    )?;
    let mut out = Vec::new();
    for row in stmt.query_map(params![id, MAX_SESSION_TREE_DEPTH], |row| row.get::<_, String>(0))? {
        out.push(row?);
    }
    Ok(out)
}

fn query_session_title_meta(conn: &Connection, id: &str) -> Result<Option<SessionTitleMeta>> {
    conn.query_row(
        "SELECT origin, file_len, mtime_ms FROM session_titles WHERE session_id = ?1",
        params![id],
        |r| {
            let origin_str: String = r.get(0)?;
            Ok(SessionTitleMeta {
                origin: TitleOrigin::parse(&origin_str).unwrap_or(TitleOrigin::Prompt),
                file_len: r.get(1)?,
                mtime_ms: r.get(2)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

fn upsert_session_title_meta(
    conn: &Connection,
    session_id: &str,
    meta: SessionTitleMeta,
    ts: i64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO session_titles (session_id, origin, file_len, mtime_ms, scanned_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(session_id) DO UPDATE SET
             origin = excluded.origin,
             file_len = excluded.file_len,
             mtime_ms = excluded.mtime_ms,
             scanned_at = excluded.scanned_at",
        params![session_id, meta.origin.as_str(), meta.file_len, meta.mtime_ms, ts],
    )?;
    Ok(())
}

fn query_session_by_id(conn: &Connection, id: &str) -> Result<Option<SessionRecord>> {
    conn.query_row(
        "SELECT id, project_id, profile_name, harness, kind, parent_session_id,
                title, title_source, status, cwd,
                git_branch, git_dirty_files, git_insertions, git_deletions,
                native_session_id, transcript_path, exit_code, error_message,
                created_at, updated_at, last_activity_at, settled_at
         FROM sessions WHERE id = ?1",
        params![id],
        map_session,
    )
    .optional()
    .map_err(Into::into)
}

fn map_project(row: &Row<'_>) -> rusqlite::Result<ProjectRecord> {
    Ok(ProjectRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        root_path: row.get(2)?,
        default_profile: row.get(3)?,
        archived: row.get::<_, i64>(4)? != 0,
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
        layout: row.get(7)?,
        base_branches: row
            .get::<_, Option<String>>(8)?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        actions: row
            .get::<_, Option<String>>(9)?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        launch_args: row
            .get::<_, Option<String>>(10)?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
        env: row
            .get::<_, Option<String>>(11)?
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default(),
    })
}

fn map_session(row: &Row<'_>) -> rusqlite::Result<SessionRecord> {
    let harness_str: String = row.get(3)?;
    let kind_str: String = row.get(4)?;
    let title_source_str: String = row.get(7)?;
    let status_str: String = row.get(8)?;

    Ok(SessionRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        profile_name: row.get(2)?,
        harness: HarnessKind::parse(&harness_str).unwrap_or(HarnessKind::Shell),
        kind: SessionKind::parse(&kind_str).unwrap_or(SessionKind::Interactive),
        parent_session_id: row.get(5)?,
        title: row.get(6)?,
        title_source: TitleSource::parse(&title_source_str).unwrap_or(TitleSource::Auto),
        status: SessionStatus::parse(&status_str).unwrap_or(SessionStatus::Idle),
        cwd: row.get(9)?,
        git_branch: row.get(10)?,
        git_dirty_files: row.get(11)?,
        git_insertions: row.get(12)?,
        git_deletions: row.get(13)?,
        native_session_id: row.get(14)?,
        transcript_path: row.get(15)?,
        exit_code: row.get(16)?,
        error_message: row.get(17)?,
        created_at: row.get(18)?,
        updated_at: row.get(19)?,
        last_activity_at: row.get(20)?,
        settled_at: row.get(21)?,
    })
}

fn map_session_file(row: &Row<'_>) -> rusqlite::Result<SessionFileRecord> {
    let source_str: String = row.get(4)?;
    Ok(SessionFileRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        path: row.get(2)?,
        rel_path: row.get(3)?,
        source: FileSource::parse(&source_str).unwrap_or(FileSource::Hook),
        tool_name: row.get(5)?,
        line: row.get(6)?,
        first_seen_at: row.get(7)?,
        last_seen_at: row.get(8)?,
    })
}

fn query_delegation_run(conn: &Connection, session_id: &str) -> Result<Option<DelegationRunRecord>> {
    conn.query_row(
        "SELECT session_id, prompt, state, model_override, effort_override,
                result_summary, last_message, replied_seq, user_stepped_in,
                started_at, finished_at
         FROM delegation_runs WHERE session_id = ?1",
        params![session_id],
        map_delegation_run,
    )
    .optional()
    .map_err(Into::into)
}

fn map_delegation_run_at(row: &Row<'_>, offset: usize) -> rusqlite::Result<DelegationRunRecord> {
    let state_str: String = row.get(offset + 2)?;
    Ok(DelegationRunRecord {
        session_id: row.get(offset)?,
        prompt: row.get(offset + 1)?,
        state: DelegationState::parse(&state_str).unwrap_or(DelegationState::Queued),
        model_override: row.get(offset + 3)?,
        effort_override: row.get(offset + 4)?,
        result_summary: row.get(offset + 5)?,
        last_message: row.get(offset + 6)?,
        replied_seq: row.get(offset + 7)?,
        user_stepped_in: row.get::<_, i64>(offset + 8)? != 0,
        started_at: row.get(offset + 9)?,
        finished_at: row.get(offset + 10)?,
    })
}

fn map_delegation_run(row: &Row<'_>) -> rusqlite::Result<DelegationRunRecord> {
    map_delegation_run_at(row, 0)
}

fn map_session_and_delegation(
    row: &Row<'_>,
) -> rusqlite::Result<(SessionRecord, DelegationRunRecord)> {
    let session = map_session(row)?;
    let run = map_delegation_run_at(row, 22)?;
    Ok((session, run))
}

fn map_delegation_summary_entry(
    row: &Row<'_>,
) -> rusqlite::Result<(String, DelegationSummary)> {
    let session_id: String = row.get(0)?;
    let state_str: String = row.get(1)?;
    let queued: i64 = row.get(9)?;
    Ok((
        session_id,
        DelegationSummary {
            state: DelegationState::parse(&state_str).unwrap_or(DelegationState::Queued),
            prompt: row.get(2)?,
            result_summary: row.get(3)?,
            last_message: row.get(4)?,
            replied_seq: row.get(5)?,
            user_stepped_in: row.get::<_, i64>(6)? != 0,
            started_at: row.get(7)?,
            finished_at: row.get(8)?,
            queued_messages: queued.max(0) as usize,
        },
    ))
}

fn map_delegation_message(row: &Row<'_>) -> rusqlite::Result<DelegationMessageRecord> {
    Ok(DelegationMessageRecord {
        id: row.get(0)?,
        session_id: row.get(1)?,
        seq: row.get(2)?,
        body: row.get(3)?,
        created_at: row.get(4)?,
        delivered_at: row.get(5)?,
        delivered_via: row.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ProjectAction, ProjectActionMode};

    #[test]
    fn project_settings_update_and_keep_unpatched_fields() {
        let db = Db::open_in_memory().expect("open db");
        let project = db
            .upsert_project("alpha", "alpha", "/tmp/alpha", Some("claude"))
            .expect("upsert project");
        assert_eq!(project.layout, None);
        assert!(project.base_branches.is_empty());

        let patch = ProjectPatch {
            layout: Some(Some("wrapper".into())),
            base_branches: Some(vec!["origin/develop".into(), "origin/main".into()]),
            actions: Some(vec![ProjectAction {
                id: "run-tests".into(),
                label: "Run tests".into(),
                command: "cargo test".into(),
                cwd: Some("crates".into()),
                mode: ProjectActionMode::Terminal,
            }]),
            ..ProjectPatch::default()
        };
        let updated = db.update_project("alpha", &patch).expect("update").expect("exists");
        assert_eq!(updated.layout.as_deref(), Some("wrapper"));
        assert_eq!(updated.base_branches, vec!["origin/develop", "origin/main"]);
        assert_eq!(updated.actions.len(), 1);
        assert_eq!(updated.actions[0].id, "run-tests");
        assert_eq!(updated.default_profile.as_deref(), Some("claude"));

        let cleared = ProjectPatch {
            name: Some("Alpha".into()),
            default_profile: Some(None),
            layout: Some(None),
            base_branches: Some(Vec::new()),
            actions: Some(Vec::new()),
            ..ProjectPatch::default()
        };
        let updated = db.update_project("alpha", &cleared).expect("update").expect("exists");
        assert_eq!(updated.name, "Alpha");
        assert_eq!((updated.default_profile, updated.layout), (None, None));
        assert!(updated.base_branches.is_empty());
        assert!(updated.actions.is_empty());
        assert!(db.update_project("missing", &cleared).expect("update").is_none());

        // A config sync keeps the stored settings.
        db.update_project("alpha", &patch).expect("update");
        let synced = db
            .upsert_project("alpha", "alpha", "/tmp/alpha", None)
            .expect("re-upsert");
        assert_eq!(synced.layout.as_deref(), Some("wrapper"));
        assert_eq!(synced.base_branches.len(), 2);
        assert_eq!(synced.actions.len(), 1);
    }

    #[test]
    fn crud_projects_and_sessions() {
        let db = Db::open_in_memory().expect("open db");
        let project = db
            .upsert_project("eliv", "eliv", "/tmp/eliv", Some("claude"))
            .expect("upsert project");
        assert_eq!(project.id, "eliv");

        let session = db
            .create_session(NewSession {
                id: "01TESTSESSION0000000000001",
                project_id: &project.id,
                profile_name: "claude",
                harness: HarnessKind::Claude,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "Implement slice 1",
                title_source: TitleSource::User,
                status: SessionStatus::Starting,
                cwd: &project.root_path,
                native_session_id: Some("11111111-1111-4111-8111-111111111111"),
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: None,
                last_activity_at: None,
            })
            .expect("create session");
        assert_eq!(session.status, SessionStatus::Starting);

        let settled = db
            .set_session_settled(&session.id, true)
            .expect("settle")
            .expect("exists");
        assert_eq!(settled.status, SessionStatus::Settled);
        assert!(settled.settled_at.is_some());

        let unsettled = db
            .set_session_settled(&session.id, false)
            .expect("unsettle")
            .expect("exists");
        assert_eq!(unsettled.status, SessionStatus::Idle);
        assert!(unsettled.settled_at.is_none());
        assert_eq!(unsettled.last_activity_at, session.last_activity_at);

        let untouched = db
            .update_session_status(&session.id, SessionStatus::Idle, Some(0), None, false)
            .expect("status without activity")
            .expect("exists");
        assert_eq!(untouched.last_activity_at, session.last_activity_at);

        let file = db
            .upsert_session_file(
                &session.id,
                "/tmp/eliv/README.md",
                Some("README.md"),
                FileSource::Hook,
                Some("Write"),
                Some(12),
            )
            .expect("upsert file");
        assert_eq!(file.rel_path.as_deref(), Some("README.md"));
        assert_eq!(db.list_session_files(&session.id).expect("list").len(), 1);
        assert!(
            db.delete_session_file(&session.id, file.id)
                .expect("delete single file")
        );
        assert!(db.list_session_files(&session.id).expect("list empty").is_empty());

        db.upsert_session_file(
            &session.id,
            "/tmp/eliv/a.md",
            Some("a.md"),
            FileSource::CliOpen,
            None,
            None,
        )
        .expect("upsert a");
        db.upsert_session_file(
            &session.id,
            "/tmp/eliv/b.md",
            Some("b.md"),
            FileSource::CliOpen,
            None,
            None,
        )
        .expect("upsert b");
        assert_eq!(db.clear_session_files(&session.id).expect("clear"), 2);
        assert!(db.list_session_files(&session.id).expect("list cleared").is_empty());
    }

    #[test]
    fn reconcile_marks_stale_sessions_on_boot() {
        let db = Db::open_in_memory().expect("open db");
        let project = db
            .upsert_project("p1", "p1", "/tmp/p1", None)
            .expect("project");
        db.create_session(NewSession {
            id: "s1",
            project_id: &project.id,
            profile_name: "agy",
            harness: HarnessKind::Agy,
            kind: SessionKind::Interactive,
            parent_session_id: None,
            title: "Active",
            title_source: TitleSource::Auto,
            status: SessionStatus::Working,
            cwd: "/tmp/p1",
            native_session_id: None,
            transcript_path: None,
            git: GitSnapshot::default(),
            created_at: None,
            last_activity_at: None,
        })
        .expect("s1");

        db.reconcile_on_startup().expect("reconcile");
        let after = db.get_session("s1").expect("get").expect("exists");
        assert_eq!(after.status, SessionStatus::Idle);
    }

    #[test]
    fn finds_sessions_by_native_id_and_preserves_import_timestamps() {
        let db = Db::open_in_memory().expect("open db");
        let project = db
            .upsert_project("p1", "p1", "/tmp/p1", None)
            .expect("project");

        let created = db
            .create_session(NewSession {
                id: "s-import",
                project_id: &project.id,
                profile_name: "claude",
                harness: HarnessKind::Claude,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "Imported run",
                title_source: TitleSource::Auto,
                status: SessionStatus::Idle,
                cwd: "/tmp/p1",
                native_session_id: Some("native-uuid-1"),
                transcript_path: Some("/tmp/native-uuid-1.jsonl"),
                git: GitSnapshot::default(),
                created_at: Some(1_700_000_000_000),
                last_activity_at: Some(1_700_000_500_000),
            })
            .expect("create");
        assert_eq!(created.created_at, 1_700_000_000_000);
        assert_eq!(created.last_activity_at, 1_700_000_500_000);

        let found = db
            .find_session_by_native(HarnessKind::Claude, "native-uuid-1", Some("claude"))
            .expect("find")
            .expect("exists");
        assert_eq!(found.id, "s-import");

        let by_harness = db
            .list_sessions_by_harness(HarnessKind::Claude)
            .expect("list");
        assert_eq!(by_harness.len(), 1);
        assert_eq!(by_harness[0].native_session_id.as_deref(), Some("native-uuid-1"));
    }

    #[test]
    fn delegation_runs_and_messages_lifecycle_and_reconcile() {
        let db = Db::open_in_memory().expect("open db");
        let project = db
            .upsert_project("p1", "p1", "/tmp/p1", None)
            .expect("project");
        db.create_session(NewSession {
            id: "parent-1",
            project_id: &project.id,
            profile_name: "claude",
            harness: HarnessKind::Claude,
            kind: SessionKind::Interactive,
            parent_session_id: None,
            title: "Parent",
            title_source: TitleSource::User,
            status: SessionStatus::Working,
            cwd: "/tmp/p1",
            native_session_id: None,
            transcript_path: None,
            git: GitSnapshot::default(),
            created_at: None,
            last_activity_at: None,
        })
        .expect("parent");
        db.create_session(NewSession {
            id: "child-1",
            project_id: &project.id,
            profile_name: "pi",
            harness: HarnessKind::Pi,
            kind: SessionKind::Delegated,
            parent_session_id: Some("parent-1"),
            title: "Child task",
            title_source: TitleSource::Auto,
            status: SessionStatus::Working,
            cwd: "/tmp/p1",
            native_session_id: None,
            transcript_path: None,
            git: GitSnapshot::default(),
            created_at: None,
            last_activity_at: None,
        })
        .expect("child");

        db.create_delegation_run(&DelegationRunRecord {
            session_id: "child-1".to_string(),
            prompt: "Review auth".to_string(),
            state: DelegationState::Running,
            model_override: None,
            effort_override: None,
            result_summary: None,
            last_message: None,
            replied_seq: None,
            user_stepped_in: false,
            started_at: 1000,
            finished_at: None,
        })
        .expect("create run");

        let m0 = db
            .insert_delegation_message("child-1", 0, "Review auth", Some(1000), Some("launch"))
            .expect("m0");
        assert_eq!(m0.seq, 0);
        let m1 = db
            .enqueue_delegation_message("child-1", "Also check sessions")
            .expect("m1");
        assert_eq!(m1.seq, 1);
        assert_eq!(db.count_undelivered_messages("child-1").expect("cnt"), 1);

        let summaries = db.list_delegation_summaries().expect("summaries");
        assert_eq!(summaries["child-1"].queued_messages, 1);
        assert_eq!(summaries["child-1"].state, DelegationState::Running);

        let delivered = db
            .mark_messages_delivered("child-1", 1, "pi_steer")
            .expect("deliver");
        assert_eq!(delivered, 1);
        assert_eq!(db.count_undelivered_messages("child-1").expect("cnt"), 0);

        db.mark_delegation_user_stepped_in("child-1").expect("step");
        db.reconcile_on_startup().expect("reconcile");
        let run = db.get_delegation_run("child-1").expect("get").expect("some");
        assert_eq!(run.state, DelegationState::Failed);
        assert!(run.user_stepped_in);
        assert!(run.finished_at.is_some());

        // Deleting the parent takes its delegated children (and their runs/messages) with it.
        assert_eq!(
            db.list_descendant_session_ids("parent-1").expect("descendants"),
            vec!["child-1".to_string()]
        );
        assert_eq!(
            db.delete_session("parent-1").expect("delete"),
            vec!["child-1".to_string(), "parent-1".to_string()]
        );
        assert!(db.get_session("child-1").expect("get").is_none());
        assert!(db.get_delegation_run("child-1").expect("get").is_none());
        assert!(db.delete_session("parent-1").expect("delete again").is_empty());
    }

    #[test]
    fn migrates_v1_to_v2_and_persists_project_launch_settings() {
        let dir = std::env::temp_dir().join(format!(
            "eliv-mig-v2-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        let path = dir.join("eliv.db");
        std::fs::create_dir_all(&dir).expect("mkdir");
        {
            let conn = Connection::open(&path).expect("raw open");
            conn.execute_batch(MIGRATION_V1).expect("v1");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (1, 100)",
                [],
            )
            .expect("v1 mark");
        }
        let db = Db::open(&path).expect("upgrade to v2+");
        let ver: i64 = db
            .lock()
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))
            .expect("schema version");
        assert!(ver >= 2);

        let project = db.upsert_project("p1", "Demo", "/tmp/demo", None).expect("project");
        assert!(project.launch_args.is_empty());
        assert!(project.env.is_empty());

        let mut args = crate::types::ProjectLaunchArgs::new();
        args.insert(
            HarnessKind::Claude,
            vec!["--add-dir".to_string(), "/work/shared".to_string()],
        );
        let env = std::collections::BTreeMap::from([("NOTES_DIR".to_string(), "/work/shared".to_string())]);
        let updated = db
            .update_project(
                "p1",
                &ProjectPatch {
                    launch_args: Some(args.clone()),
                    env: Some(env.clone()),
                    ..ProjectPatch::default()
                },
            )
            .expect("update")
            .expect("exists");
        assert_eq!(updated.launch_args, args);
        assert_eq!(updated.env, env);
        let serialized = serde_json::to_value(&updated).expect("serialize");
        assert!(serialized.get("launch_args").is_none());
        assert!(serialized.get("env").is_none());

        let reopened = Db::open(&path).expect("reopen v2");
        let fetched = reopened.get_project("p1").expect("get").expect("exists");
        assert_eq!(fetched.launch_args, args);
        assert_eq!(fetched.env, env);

        let cleared = reopened
            .update_project(
                "p1",
                &ProjectPatch {
                    launch_args: Some(crate::types::ProjectLaunchArgs::new()),
                    env: Some(std::collections::BTreeMap::new()),
                    ..ProjectPatch::default()
                },
            )
            .expect("clear")
            .expect("exists");
        assert!(cleared.launch_args.is_empty());
        assert!(cleared.env.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_repos_and_touched_paths_roundtrip_and_cascade() {
        let db = Db::open_in_memory().expect("open db");
        let project = db
            .upsert_project("p1", "p1", "/tmp/p1", None)
            .expect("project");
        db.create_session(NewSession {
            id: "s-multi",
            project_id: &project.id,
            profile_name: "claude",
            harness: HarnessKind::Claude,
            kind: SessionKind::Interactive,
            parent_session_id: None,
            title: "Multi-repo",
            title_source: TitleSource::User,
            status: SessionStatus::Idle,
            cwd: "/tmp/p1",
            native_session_id: None,
            transcript_path: None,
            git: GitSnapshot::default(),
            created_at: None,
            last_activity_at: None,
        })
        .expect("session");

        db.record_session_repo_with_git(
            "s-multi",
            "/tmp/p1/worktrees/auth/core",
            Some("maple/core"),
            Some("feat/auth"),
        )
        .expect("repo a");
        // Re-recording without git identity preserves previously stored slug & branch.
        db.record_session_repo("s-multi", "/tmp/p1/worktrees/auth/core")
            .expect("repo a refresh");
        db.record_session_repo("s-multi", "/tmp/p1/repos/handbook")
            .expect("repo handbook");
        db.record_session_touched_path("s-multi", "/tmp/p1/repos/handbook/specs/auth/brief.md")
            .expect("touched");
        db.record_session_pr_links(
            "s-multi",
            &["https://github.com/maple/core/pull/88".to_string()],
        )
        .expect("pr links");
        db.set_transcript_scan_cursor("s-multi", 1024, 9999)
            .expect("cursor");

        assert_eq!(db.list_session_repos("s-multi").expect("list repos").len(), 2);
        let all_repos = db.list_all_session_repos().expect("all repos");
        let repo_a = all_repos
            .iter()
            .find(|r| r.repo_root == "/tmp/p1/worktrees/auth/core")
            .expect("repo a row");
        assert_eq!(repo_a.repo_slug.as_deref(), Some("maple/core"));
        assert_eq!(repo_a.branch.as_deref(), Some("feat/auth"));
        assert_eq!(
            db.list_session_pr_links("s-multi").expect("pr links"),
            vec!["https://github.com/maple/core/pull/88".to_string()]
        );
        assert_eq!(
            db.list_transcript_scan_cursors()
                .expect("cursors")
                .get("s-multi"),
            Some(&(1024, 9999))
        );
        assert_eq!(
            db.list_session_touched_paths("s-multi").expect("list touched"),
            vec!["/tmp/p1/repos/handbook/specs/auth/brief.md".to_string()]
        );

        let scanned = SessionCompaction {
            compacted_at: Some(5000),
            file_len: 2048,
            mtime_ms: 7777,
        };
        db.set_session_compaction("s-multi", scanned).expect("compaction");
        assert_eq!(
            db.list_session_compactions().expect("compactions").get("s-multi"),
            Some(&scanned)
        );
        // A hook clears the state ahead of the file and zeroes the cursor, so the next read checks it.
        db.set_session_compacted_at("s-multi", None).expect("hook clear");
        assert_eq!(
            db.list_session_compactions().expect("compactions").get("s-multi"),
            Some(&SessionCompaction {
                compacted_at: None,
                file_len: 0,
                mtime_ms: 0,
            })
        );

        db.delete_session("s-multi").expect("delete");
        assert!(db.list_session_compactions().expect("compactions del").is_empty());
        assert!(db.list_session_repos("s-multi").expect("after del").is_empty());
        assert!(db.list_session_touched_paths("s-multi").expect("after del").is_empty());
        assert!(db.list_session_pr_links("s-multi").expect("pr links del").is_empty());
        assert!(db.list_transcript_scan_cursors().expect("cursors del").is_empty());
    }

    #[test]
    fn migrates_v2_to_v3_and_enforces_title_precedence_and_user_lock() {
        let dir = std::env::temp_dir().join(format!(
            "eliv-mig-v3-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        let path = dir.join("eliv.db");
        std::fs::create_dir_all(&dir).expect("mkdir");
        {
            let conn = Connection::open(&path).expect("raw open");
            conn.execute_batch(MIGRATION_V1).expect("v1");
            conn.execute_batch(MIGRATION_V2).expect("v2");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (2, 100)",
                [],
            )
            .expect("v2 mark");
        }
        let db = Db::open(&path).expect("upgrade to v3");
        let ver: i64 = db
            .lock()
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))
            .expect("schema version");
        assert!(ver >= 3);

        let project = db.upsert_project("p1", "Demo", "/tmp/demo", None).expect("project");
        let created = db
            .create_session(NewSession {
                id: "s-title",
                project_id: &project.id,
                profile_name: "claude",
                harness: HarnessKind::Claude,
                kind: SessionKind::Interactive,
                parent_session_id: None,
                title: "Claude session",
                title_source: TitleSource::Auto,
                status: SessionStatus::Idle,
                cwd: "/tmp/demo",
                native_session_id: Some("native-1"),
                transcript_path: None,
                git: GitSnapshot::default(),
                created_at: Some(1000),
                last_activity_at: Some(2000),
            })
            .expect("session");

        // 1. Default -> Prompt upgrades, preserves last_activity_at.
        let r1 = db
            .apply_session_title("s-title", "First prompt", TitleOrigin::Prompt, None, false)
            .expect("prompt");
        let s1 = match r1 {
            TitleApplyResult::Updated(s) => s,
            other => panic!("expected Updated, got {other:?}"),
        };
        assert_eq!(s1.title, "First prompt");
        assert_eq!(s1.title_source, TitleSource::Auto);
        assert_eq!(s1.last_activity_at, created.last_activity_at);

        // 2. Subsequent Prompt does not overwrite Prompt.
        let r2 = db
            .apply_session_title("s-title", "Second prompt", TitleOrigin::Prompt, None, false)
            .expect("second prompt");
        assert!(matches!(r2, TitleApplyResult::Unchanged(s) if s.title == "First prompt"));

        // 3. NativeAuto upgrades Prompt, and follows later NativeAuto updates.
        let r3 = db
            .apply_session_title("s-title", "Auth bug", TitleOrigin::NativeAuto, Some((100, 500)), false)
            .expect("native auto");
        assert!(matches!(r3, TitleApplyResult::Updated(s) if s.title == "Auth bug"));
        let r4 = db
            .apply_session_title("s-title", "Auth refactor", TitleOrigin::NativeAuto, Some((200, 600)), false)
            .expect("native auto update");
        assert!(matches!(r4, TitleApplyResult::Updated(s) if s.title == "Auth refactor"));

        // 4. NativeCustom upgrades NativeAuto; stale NativeAuto cannot downgrade it.
        let r5 = db
            .apply_session_title("s-title", "Renamed in Claude", TitleOrigin::NativeCustom, Some((300, 700)), false)
            .expect("native custom");
        assert!(matches!(r5, TitleApplyResult::Updated(s) if s.title == "Renamed in Claude"));
        let r6 = db
            .apply_session_title("s-title", "Auth refactor", TitleOrigin::NativeAuto, Some((350, 750)), false)
            .expect("stale native auto");
        assert!(matches!(r6, TitleApplyResult::Unchanged(s) if s.title == "Renamed in Claude"));
        assert_eq!(
            db.get_session_title_meta("s-title").expect("meta"),
            Some(SessionTitleMeta {
                origin: TitleOrigin::NativeCustom,
                file_len: 350,
                mtime_ms: 750,
            })
        );

        // 5. Agent (`eliv title`) upgrades NativeCustom; NativeCustom cannot clobber Agent.
        let r7 = db
            .apply_session_title("s-title", "Agent task title", TitleOrigin::Agent, None, false)
            .expect("agent");
        assert!(matches!(r7, TitleApplyResult::Updated(s) if s.title == "Agent task title"));
        let r8 = db
            .apply_session_title("s-title", "Renamed in Claude", TitleOrigin::NativeCustom, None, false)
            .expect("native custom after agent");
        assert!(matches!(r8, TitleApplyResult::Unchanged(s) if s.title == "Agent task title"));

        // 6. User rename locks strictly against every automatic source.
        let r9 = db
            .apply_session_title("s-title", "Pinned by user", TitleOrigin::User, None, false)
            .expect("user");
        assert!(matches!(r9, TitleApplyResult::Updated(s) if s.title == "Pinned by user" && s.title_source == TitleSource::User));
        for origin in [TitleOrigin::Prompt, TitleOrigin::NativeAuto, TitleOrigin::NativeCustom, TitleOrigin::Agent] {
            let locked = db
                .apply_session_title("s-title", "Attempted overwrite", origin, None, false)
                .expect("locked check");
            assert!(matches!(locked, TitleApplyResult::LockedByUser(s) if s.title == "Pinned by user"));
        }

        // 7. Deleting session cascades to session_titles.
        db.delete_session("s-title").expect("delete");
        assert!(db.get_session_title_meta("s-title").expect("after del").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_v3_to_v4_and_creates_workflow_tables() {
        let dir = std::env::temp_dir().join(format!(
            "eliv-mig-v4-{}",
            ulid::Ulid::new().to_string().to_lowercase()
        ));
        let path = dir.join("eliv.db");
        std::fs::create_dir_all(&dir).expect("mkdir");
        {
            let conn = Connection::open(&path).expect("raw open");
            conn.execute_batch(MIGRATION_V1).expect("v1");
            conn.execute_batch(MIGRATION_V2).expect("v2");
            conn.execute_batch(MIGRATION_V3).expect("v3");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (3, 100)",
                [],
            )
            .expect("v3 mark");
        }
        let db = Db::open(&path).expect("upgrade to v4");
        let ver: i64 = db
            .lock()
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))
            .expect("schema version");
        assert_eq!(ver, 4);

        for table in [
            "api_backends",
            "workflow_templates",
            "workflow_tools",
            "project_workflows",
            "trigger_cursors",
            "workflow_runs",
            "workflow_run_steps",
            "workflow_approvals",
        ] {
            let exists: Option<String> = db
                .lock()
                .query_row(
                    "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    params![table],
                    |r| r.get(0),
                )
                .optional()
                .expect("query sqlite_master");
            assert_eq!(exists.as_deref(), Some(table), "missing migrated table {table}");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
