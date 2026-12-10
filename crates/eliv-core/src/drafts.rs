//! Session drafts: a new session being composed. A draft holds the prompt as written so far and where it will start;
//! it has no terminal and no harness session until it is sent (`docs/architecture.md` "Session Drafts").

use crate::attachments::{AttachmentRecord, attachments_by_draft_locked, list_attachments_locked};
use crate::db::Db;
use crate::error::{CoreError, Result};
use crate::types::{double_option, now_ms};
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

/// The most a draft's prompt may hold while it is being written. What a harness can be started with is smaller
/// (`LAUNCH_PROMPT_MAX_CHARS`).
pub const DRAFT_BODY_MAX_BYTES: usize = 256 * 1024;
/// The most the composer's own document may hold.
pub const DRAFT_EDITOR_STATE_MAX_BYTES: usize = 1024 * 1024;
/// The longest prompt a session is started with. Windows caps a whole command line at 32,767 UTF-16 units, and the
/// prompt shares it with the harness's other arguments.
pub const LAUNCH_PROMPT_MAX_CHARS: usize = 24_000;

const DRAFT_COLUMNS: &str =
    "id, project_id, profile_name, model, effort, cwd, body, editor_state, created_at, updated_at";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftRecord {
    pub id: String,
    pub project_id: String,
    pub profile_name: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// A subfolder or worktree to start in, as typed; `None` starts at the project root.
    pub cwd: Option<String>,
    /// The prompt as Markdown: what the harness receives.
    pub body: String,
    /// The composer's own document, so the editor reopens as it was left. The daemon never reads it.
    pub editor_state: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    /// Files attached so far, in the order they were added (`crate::attachments`).
    #[serde(default)]
    pub attachments: Vec<AttachmentRecord>,
}

pub struct NewDraft<'a> {
    pub id: &'a str,
    pub project_id: &'a str,
    pub profile_name: &'a str,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub cwd: Option<&'a str>,
    pub body: &'a str,
    pub editor_state: Option<&'a str>,
}

/// A change to a draft; an absent key is left as it is, `null` clears a nullable one.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct DraftPatch {
    pub project_id: Option<String>,
    #[serde(alias = "profile")]
    pub profile_name: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub model: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub effort: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub cwd: Option<Option<String>>,
    pub body: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub editor_state: Option<Option<String>>,
}

/// A trimmed value, or `None` when nothing is left of it.
pub fn clean_optional(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|v| !v.is_empty()).map(str::to_string)
}

/// Refuses a prompt or an editor document too large to store.
pub fn check_draft_sizes(body: Option<&str>, editor_state: Option<&str>) -> Result<()> {
    if body.is_some_and(|b| b.len() > DRAFT_BODY_MAX_BYTES) {
        return Err(CoreError::InvalidInput(format!(
            "A draft holds at most {} KiB of text",
            DRAFT_BODY_MAX_BYTES / 1024
        )));
    }
    if editor_state.is_some_and(|s| s.len() > DRAFT_EDITOR_STATE_MAX_BYTES) {
        return Err(CoreError::InvalidInput("The draft's editor document is too large".to_string()));
    }
    Ok(())
}

/// Why a prompt cannot start a session, or `None` when it can. Counts UTF-16 units, as the Windows limit does.
pub fn launch_prompt_problem(prompt: &str) -> Option<String> {
    if prompt.contains('\0') {
        return Some("The prompt holds a NUL character, which no command line can carry".to_string());
    }
    let units = prompt.encode_utf16().count();
    (units > LAUNCH_PROMPT_MAX_CHARS).then(|| {
        format!(
            "The prompt is {units} characters; a session starts with at most {LAUNCH_PROMPT_MAX_CHARS}. Shorten it, or \
             put the long part in a file and name the file."
        )
    })
}

fn map_draft(row: &Row<'_>) -> rusqlite::Result<DraftRecord> {
    Ok(DraftRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        profile_name: row.get(2)?,
        model: row.get(3)?,
        effort: row.get(4)?,
        cwd: row.get(5)?,
        body: row.get(6)?,
        editor_state: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        attachments: Vec::new(),
    })
}

fn get_draft_locked(conn: &rusqlite::Connection, id: &str) -> Result<Option<DraftRecord>> {
    let found = conn
        .query_row(
            &format!("SELECT {DRAFT_COLUMNS} FROM session_drafts WHERE id = ?1"),
            params![id],
            map_draft,
        )
        .optional()?;
    let Some(mut draft) = found else {
        return Ok(None);
    };
    draft.attachments = list_attachments_locked(conn, id)?;
    Ok(Some(draft))
}

impl Db {
    pub fn create_draft(&self, input: NewDraft<'_>) -> Result<DraftRecord> {
        check_draft_sizes(Some(input.body), input.editor_state)?;
        let ts = now_ms();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO session_drafts
                (id, project_id, profile_name, model, effort, cwd, body, editor_state, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                input.id,
                input.project_id,
                input.profile_name,
                input.model,
                input.effort,
                input.cwd,
                input.body,
                input.editor_state,
                ts,
            ],
        )?;
        get_draft_locked(&conn, input.id)?
            .ok_or_else(|| CoreError::NotFound(format!("draft {}", input.id)))
    }

    pub fn get_draft(&self, id: &str) -> Result<Option<DraftRecord>> {
        let conn = self.lock();
        get_draft_locked(&conn, id)
    }

    /// Every draft of a project that is not archived, the most recently edited first.
    pub fn list_drafts(&self) -> Result<Vec<DraftRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {DRAFT_COLUMNS} FROM session_drafts
             WHERE project_id IN (SELECT id FROM projects WHERE archived = 0)
             ORDER BY updated_at DESC, id DESC"
        ))?;
        let rows = stmt.query_map([], map_draft)?;
        let mut drafts = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut attachments = attachments_by_draft_locked(&conn)?;
        for draft in &mut drafts {
            draft.attachments = attachments.remove(&draft.id).unwrap_or_default();
        }
        Ok(drafts)
    }

    /// Applies a change under one lock; `None` when the draft does not exist.
    pub fn update_draft(&self, id: &str, patch: &DraftPatch) -> Result<Option<DraftRecord>> {
        let conn = self.lock();
        let Some(current) = get_draft_locked(&conn, id)? else {
            return Ok(None);
        };
        let body = patch.body.clone().unwrap_or(current.body);
        let editor_state = patch.editor_state.clone().unwrap_or(current.editor_state);
        check_draft_sizes(Some(&body), editor_state.as_deref())?;
        let pick = |change: &Option<Option<String>>, kept: Option<String>| match change {
            Some(next) => clean_optional(next.as_deref()),
            None => kept,
        };
        conn.execute(
            "UPDATE session_drafts
             SET project_id = ?1, profile_name = ?2, model = ?3, effort = ?4, cwd = ?5, body = ?6,
                 editor_state = ?7, updated_at = ?8
             WHERE id = ?9",
            params![
                patch.project_id.clone().unwrap_or(current.project_id),
                patch.profile_name.clone().unwrap_or(current.profile_name),
                pick(&patch.model, current.model),
                pick(&patch.effort, current.effort),
                pick(&patch.cwd, current.cwd),
                body,
                editor_state,
                now_ms(),
                id,
            ],
        )?;
        get_draft_locked(&conn, id)
    }

    pub fn delete_draft(&self, id: &str) -> Result<bool> {
        let conn = self.lock();
        Ok(conn.execute("DELETE FROM session_drafts WHERE id = ?1", params![id])? > 0)
    }

    /// Removes a project's drafts and returns their IDs.
    pub fn delete_project_drafts(&self, project_id: &str) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("DELETE FROM session_drafts WHERE project_id = ?1 RETURNING id")?;
        let rows = stmt.query_map(params![project_id], |row| row.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db_with_project() -> Db {
        let db = Db::open_in_memory().expect("db");
        db.upsert_project("proj", "Project", "/tmp/proj", None).expect("project");
        db
    }

    fn new_draft<'a>(id: &'a str, body: &'a str) -> NewDraft<'a> {
        NewDraft {
            id,
            project_id: "proj",
            profile_name: "claude",
            model: Some("opus"),
            effort: None,
            cwd: None,
            body,
            editor_state: Some("{\"type\":\"doc\"}"),
        }
    }

    #[test]
    fn a_draft_is_stored_listed_newest_first_and_deleted() {
        let db = db_with_project();
        let first = db.create_draft(new_draft("d1", "first")).expect("create");
        assert_eq!(first.body, "first");
        assert_eq!(first.model.as_deref(), Some("opus"));
        assert_eq!(first.editor_state.as_deref(), Some("{\"type\":\"doc\"}"));
        db.create_draft(new_draft("d2", "second")).expect("create");

        let ids: Vec<String> = db.list_drafts().expect("list").into_iter().map(|d| d.id).collect();
        assert_eq!(ids, ["d2", "d1"]);

        assert!(db.delete_draft("d1").expect("delete"));
        assert!(!db.delete_draft("d1").expect("delete again"));
        assert!(db.get_draft("d1").expect("get").is_none());
    }

    #[test]
    fn a_patch_changes_only_what_it_names_and_null_clears() {
        let db = db_with_project();
        db.create_draft(new_draft("d1", "first")).expect("create");

        let patch: DraftPatch = serde_json::from_str(r#"{"body":"edited","model":null,"cwd":"  sub  "}"#).expect("patch");
        let updated = db.update_draft("d1", &patch).expect("update").expect("found");
        assert_eq!(updated.body, "edited");
        assert_eq!(updated.model, None);
        assert_eq!(updated.cwd.as_deref(), Some("sub"));
        assert_eq!(updated.profile_name, "claude");
        assert_eq!(updated.editor_state.as_deref(), Some("{\"type\":\"doc\"}"));

        let patch: DraftPatch = serde_json::from_str(r#"{"profile":"pi","cwd":" "}"#).expect("patch");
        let updated = db.update_draft("d1", &patch).expect("update").expect("found");
        assert_eq!(updated.profile_name, "pi");
        assert_eq!(updated.cwd, None);

        assert!(db.update_draft("missing", &DraftPatch::default()).expect("update").is_none());
    }

    #[test]
    fn an_archived_project_hides_its_drafts_and_removing_them_names_them() {
        let db = db_with_project();
        db.create_draft(new_draft("d1", "first")).expect("create");
        db.archive_project("proj").expect("archive");
        assert!(db.list_drafts().expect("list").is_empty());
        assert_eq!(db.delete_project_drafts("proj").expect("delete"), ["d1"]);
    }

    #[test]
    fn oversized_text_is_refused_and_a_launch_prompt_has_its_own_limit() {
        let db = db_with_project();
        let big = "x".repeat(DRAFT_BODY_MAX_BYTES + 1);
        assert!(db.create_draft(new_draft("d1", &big)).is_err());

        assert_eq!(launch_prompt_problem("fix the tests"), None);
        assert!(launch_prompt_problem(&"x".repeat(LAUNCH_PROMPT_MAX_CHARS)).is_none());
        assert!(launch_prompt_problem(&"x".repeat(LAUNCH_PROMPT_MAX_CHARS + 1)).is_some());
        assert!(launch_prompt_problem("a\0b").is_some());
    }
}
