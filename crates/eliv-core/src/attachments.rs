//! Files attached to a session draft (`docs/architecture.md` "Session Drafts"). ELIV copies each one into
//! `<data_dir>/attachments/<draft-id>/` under a safe form of its own name. The session started from the draft gets
//! their absolute paths in an `<attachments>` block after its first prompt, and keeps reading the same folder until
//! it is settled (`sessions.attachments_id`).

use crate::db::Db;
use crate::error::{CoreError, Result};
use crate::types::now_ms;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The largest file a draft takes.
pub const ATTACHMENT_MAX_BYTES: u64 = 50 * 1024 * 1024;
/// The most files one draft holds.
pub const DRAFT_ATTACHMENTS_MAX_COUNT: usize = 20;
/// The most bytes one draft's files may add up to.
pub const DRAFT_ATTACHMENTS_MAX_BYTES: u64 = 200 * 1024 * 1024;
/// The tags around the list of attached files that ends a session's first prompt.
pub const ATTACHMENTS_OPEN_TAG: &str = "<attachments>";
pub const ATTACHMENTS_CLOSE_TAG: &str = "</attachments>";

/// The longest stored name, in characters, before a ` (2)` that keeps it unique.
const NAME_MAX_CHARS: usize = 120;
/// The longest extension (dot included) kept whole when a long name is shortened.
const EXTENSION_MAX_CHARS: usize = 16;
/// The name of a file that came without one.
const FALLBACK_NAME: &str = "attachment";
/// Characters Windows refuses in a file name; each becomes `_`.
const FORBIDDEN_CHARS: &str = "<>:\"/\\|?*";
/// Device names Windows reserves whatever the extension (`NUL.txt` is still `NUL`).
const RESERVED_STEMS: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

const ATTACHMENT_COLUMNS: &str = "id, name, size, mime, created_at";

/// One file attached to a draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentRecord {
    pub id: String,
    /// The file's name in the draft's folder: what the session sees.
    pub name: String,
    pub size: i64,
    pub mime: Option<String>,
    pub created_at: i64,
}

/// A file already written to its draft's folder, to be recorded.
pub struct NewAttachment<'a> {
    pub id: &'a str,
    pub draft_id: &'a str,
    pub name: &'a str,
    pub size: u64,
    pub mime: Option<&'a str>,
}

/// Where every draft's attachment folder lives.
pub fn attachments_root(data_dir: &Path) -> PathBuf {
    data_dir.join("attachments")
}

/// The folder a draft's files live in. `None` for an ID that is not a plain token, so no ID can name a path outside
/// [`attachments_root`].
pub fn attachment_dir(data_dir: &Path, attachments_id: &str) -> Option<PathBuf> {
    is_plain_id(attachments_id).then(|| attachments_root(data_dir).join(attachments_id))
}

/// ASCII letters, digits, `-` and `_` only, as draft and session IDs are.
pub fn is_plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn fallback_name(mime: Option<&str>) -> String {
    match extension_for_mime(mime) {
        Some(ext) => format!("{FALLBACK_NAME}.{ext}"),
        None => FALLBACK_NAME.to_string(),
    }
}

fn has_usable_name(name: &str) -> bool {
    name.chars().any(|c| c != '.' && c != '_')
}

/// A file name that is safe to create in a draft's folder and still reads as the original: the last path component
/// only, characters Windows refuses replaced, trailing dots and spaces trimmed, a reserved device name prefixed with
/// `_`, and a long name shortened with its extension kept. A file with no usable name is called `attachment`, with an
/// extension from its MIME type when that is known.
pub fn sanitize_attachment_name(raw: &str, mime: Option<&str>) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let replaced: String = last
        .chars()
        .map(|c| if c.is_control() || FORBIDDEN_CHARS.contains(c) { '_' } else { c })
        .collect();
    let trimmed = trim_name(&replaced);
    let named = if has_usable_name(trimmed) {
        trimmed.to_string()
    } else {
        fallback_name(mime)
    };
    let unreserved = if is_reserved(&named) { format!("_{named}") } else { named };
    let shortened = shorten(&unreserved);
    if !has_usable_name(&shortened) {
        return fallback_name(mime);
    }
    if is_reserved(&shortened) {
        shorten(&format!("_{shortened}"))
    } else {
        shortened
    }
}

/// `name`, or `name (2)`, `name (3)`… before its extension: the first one no name in `taken` matches, ignoring case
/// as Windows does.
pub fn unique_attachment_name<S: AsRef<str>>(name: &str, taken: &[S]) -> String {
    let used: HashSet<String> = taken.iter().map(|t| t.as_ref().to_lowercase()).collect();
    if !used.contains(&name.to_lowercase()) {
        return name.to_string();
    }
    let (stem, ext) = split_extension(name);
    let mut n = 2u32;
    loop {
        let candidate = format!("{stem} ({n}){ext}");
        if !used.contains(&candidate.to_lowercase()) {
            return candidate;
        }
        n += 1;
    }
}

/// Why a draft that already holds `existing` cannot take a file of `size` bytes, or `None` when it can.
pub fn attachment_limit_problem(existing: &[AttachmentRecord], size: u64) -> Option<String> {
    const MIB: u64 = 1024 * 1024;
    if size > ATTACHMENT_MAX_BYTES {
        return Some(format!("A file can be at most {} MiB", ATTACHMENT_MAX_BYTES / MIB));
    }
    if existing.len() >= DRAFT_ATTACHMENTS_MAX_COUNT {
        return Some(format!("A draft holds at most {DRAFT_ATTACHMENTS_MAX_COUNT} files"));
    }
    let held: u64 = existing.iter().map(|a| u64::try_from(a.size).unwrap_or(0)).sum();
    (held.saturating_add(size) > DRAFT_ATTACHMENTS_MAX_BYTES).then(|| {
        format!("A draft's files add up to at most {} MiB", DRAFT_ATTACHMENTS_MAX_BYTES / MIB)
    })
}

/// A session's first prompt with its attachments: the text, then one absolute path per line between
/// [`ATTACHMENTS_OPEN_TAG`] and [`ATTACHMENTS_CLOSE_TAG`]. Without paths the text is returned as it is; without text
/// the block stands alone. `None` when there is neither.
pub fn prompt_with_attachments(text: Option<&str>, paths: &[String]) -> Option<String> {
    let text = text.map(str::trim).filter(|t| !t.is_empty());
    if paths.is_empty() {
        return text.map(str::to_string);
    }
    let block = format!("{ATTACHMENTS_OPEN_TAG}\n{}\n{ATTACHMENTS_CLOSE_TAG}", paths.join("\n"));
    Some(match text {
        Some(text) => format!("{text}\n\n{block}"),
        None => block,
    })
}

fn trim_name(name: &str) -> &str {
    name.trim().trim_end_matches(['.', ' '])
}

/// Splits `name` before its last dot: `("report", ".pdf")`. A leading dot (`.env`) belongs to the stem.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    RESERVED_STEMS.iter().any(|r| r.eq_ignore_ascii_case(stem))
}

fn shorten(name: &str) -> String {
    if name.chars().count() <= NAME_MAX_CHARS {
        return name.to_string();
    }
    let (stem, ext) = split_extension(name);
    let ext_chars = ext.chars().count();
    if ext_chars == 0 || ext_chars > EXTENSION_MAX_CHARS {
        let head: String = name.chars().take(NAME_MAX_CHARS).collect();
        return trim_name(&head).to_string();
    }
    let head: String = stem.chars().take(NAME_MAX_CHARS - ext_chars).collect();
    format!("{}{ext}", trim_name(&head))
}

fn extension_for_mime(mime: Option<&str>) -> Option<&'static str> {
    let essence = mime?.split(';').next()?.trim().to_ascii_lowercase();
    Some(match essence.as_str() {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "text/plain" => "txt",
        "text/markdown" => "md",
        "application/json" => "json",
        "application/pdf" => "pdf",
        _ => return None,
    })
}

fn map_attachment(row: &Row<'_>) -> rusqlite::Result<AttachmentRecord> {
    Ok(AttachmentRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        size: row.get(2)?,
        mime: row.get(3)?,
        created_at: row.get(4)?,
    })
}

/// A draft's attachments in the order they were added.
pub(crate) fn list_attachments_locked(conn: &Connection, draft_id: &str) -> Result<Vec<AttachmentRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ATTACHMENT_COLUMNS} FROM draft_attachments WHERE draft_id = ?1 ORDER BY created_at, id"
    ))?;
    let rows = stmt.query_map(params![draft_id], map_attachment)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(Into::into)
}

/// Every draft's attachments, by draft ID, each list in the order the files were added.
pub(crate) fn attachments_by_draft_locked(
    conn: &Connection,
) -> Result<HashMap<String, Vec<AttachmentRecord>>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT draft_id, {ATTACHMENT_COLUMNS} FROM draft_attachments ORDER BY created_at, id"
    ))?;
    let mut rows = stmt.query([])?;
    let mut by_draft: HashMap<String, Vec<AttachmentRecord>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let draft_id: String = row.get(0)?;
        let attachment = AttachmentRecord {
            id: row.get(1)?,
            name: row.get(2)?,
            size: row.get(3)?,
            mime: row.get(4)?,
            created_at: row.get(5)?,
        };
        by_draft.entry(draft_id).or_default().push(attachment);
    }
    Ok(by_draft)
}

fn touch_draft(conn: &Connection, draft_id: &str) -> Result<()> {
    conn.execute(
        "UPDATE session_drafts SET updated_at = ?1 WHERE id = ?2",
        params![now_ms(), draft_id],
    )?;
    Ok(())
}

impl Db {
    /// Records a file already written to its draft's folder. Refuses it when the draft is gone, or when it would take
    /// the draft past a limit ([`attachment_limit_problem`]); the caller then deletes the file.
    pub fn add_draft_attachment(&self, input: NewAttachment<'_>) -> Result<AttachmentRecord> {
        let conn = self.lock();
        let draft_found = conn
            .query_row("SELECT 1 FROM session_drafts WHERE id = ?1", params![input.draft_id], |_| Ok(()))
            .optional()?
            .is_some();
        if !draft_found {
            return Err(CoreError::NotFound(format!("draft {}", input.draft_id)));
        }
        let existing = list_attachments_locked(&conn, input.draft_id)?;
        if let Some(problem) = attachment_limit_problem(&existing, input.size) {
            return Err(CoreError::InvalidInput(problem));
        }
        let size = i64::try_from(input.size)
            .map_err(|_| CoreError::InvalidInput("The file is too large".to_string()))?;
        let created_at = now_ms();
        conn.execute(
            "INSERT INTO draft_attachments (id, draft_id, name, size, mime, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![input.id, input.draft_id, input.name, size, input.mime, created_at],
        )?;
        touch_draft(&conn, input.draft_id)?;
        Ok(AttachmentRecord {
            id: input.id.to_string(),
            name: input.name.to_string(),
            size,
            mime: input.mime.map(str::to_string),
            created_at,
        })
    }

    pub fn list_draft_attachments(&self, draft_id: &str) -> Result<Vec<AttachmentRecord>> {
        let conn = self.lock();
        list_attachments_locked(&conn, draft_id)
    }

    /// Removes one attachment's row and returns it, so the caller can delete its file; `None` when it is not there.
    pub fn delete_draft_attachment(
        &self,
        draft_id: &str,
        attachment_id: &str,
    ) -> Result<Option<AttachmentRecord>> {
        let conn = self.lock();
        let removed = conn
            .query_row(
                &format!(
                    "DELETE FROM draft_attachments WHERE draft_id = ?1 AND id = ?2
                     RETURNING {ATTACHMENT_COLUMNS}"
                ),
                params![draft_id, attachment_id],
                map_attachment,
            )
            .optional()?;
        if removed.is_some() {
            touch_draft(&conn, draft_id)?;
        }
        Ok(removed)
    }

    /// Names the draft folder a session reads its attachments from (`None` clears it).
    pub fn set_session_attachments_id(&self, session_id: &str, attachments_id: Option<&str>) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "UPDATE sessions SET attachments_id = ?1 WHERE id = ?2",
            params![attachments_id, session_id],
        )?;
        Ok(())
    }

    /// The draft folder a session reads its attachments from, if it was started with any.
    pub fn session_attachments_id(&self, session_id: &str) -> Result<Option<String>> {
        let conn = self.lock();
        let found: Option<Option<String>> = conn
            .query_row(
                "SELECT attachments_id FROM sessions WHERE id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.flatten())
    }

    /// Whether a draft, or a session that is not settled, still reads the folder `attachments_id`.
    pub fn attachments_in_use(&self, attachments_id: &str) -> Result<bool> {
        let conn = self.lock();
        let used: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM session_drafts WHERE id = ?1)
                 OR EXISTS (SELECT 1 FROM sessions WHERE attachments_id = ?1 AND status != 'settled')",
            params![attachments_id],
            |row| row.get(0),
        )?;
        Ok(used)
    }

    /// Every folder name a draft or a session that is not settled still reads, for the start-up sweep.
    pub fn attachments_ids_in_use(&self) -> Result<HashSet<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id FROM session_drafts
             UNION
             SELECT attachments_id FROM sessions WHERE attachments_id IS NOT NULL AND status != 'settled'",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<HashSet<_>>>().map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewDraft;
    use crate::db::NewSession;
    use crate::git::GitSnapshot;
    use crate::types::{HarnessKind, SessionKind, SessionStatus, TitleSource};

    fn db_with_draft(draft_id: &str) -> Db {
        let db = Db::open_in_memory().expect("db");
        db.upsert_project("proj", "Project", "/tmp/proj", None).expect("project");
        db.create_draft(NewDraft {
            id: draft_id,
            project_id: "proj",
            profile_name: "claude",
            model: None,
            effort: None,
            cwd: None,
            body: "look at these",
            editor_state: None,
        })
        .expect("draft");
        db
    }

    fn attach(db: &Db, id: &str, name: &str, size: u64) -> Result<AttachmentRecord> {
        db.add_draft_attachment(NewAttachment { id, draft_id: "d1", name, size, mime: Some("image/png") })
    }

    fn start_session(db: &Db, id: &str) {
        db.create_session(NewSession {
            id,
            project_id: "proj",
            profile_name: "claude",
            harness: HarnessKind::Claude,
            kind: SessionKind::Interactive,
            parent_session_id: None,
            title: "Claude session",
            title_source: TitleSource::Auto,
            status: SessionStatus::Idle,
            cwd: "/tmp/proj",
            native_session_id: None,
            transcript_path: None,
            git: GitSnapshot::default(),
            created_at: None,
            last_activity_at: None,
        })
        .expect("session");
    }

    #[test]
    fn a_name_keeps_its_meaning_and_loses_what_windows_refuses() {
        let clean = |raw: &str| sanitize_attachment_name(raw, None);
        assert_eq!(clean("screen shot.png"), "screen shot.png");
        assert_eq!(clean(r"C:\Users\me\Downloads\error.log"), "error.log");
        assert_eq!(clean("../../etc/passwd"), "passwd");
        assert_eq!(clean("what?.txt"), "what_.txt");
        assert_eq!(clean("a\u{7}b.md"), "a_b.md");
        assert_eq!(clean("  notes.txt. . "), "notes.txt");
        assert_eq!(clean(".env"), ".env");
        assert_eq!(clean("NUL.txt"), "_NUL.txt");
        assert_eq!(clean("com1"), "_com1");
        assert_eq!(clean("console.log"), "console.log");
        assert_eq!(clean(""), "attachment");
        assert_eq!(clean("..."), "attachment");
        assert_eq!(sanitize_attachment_name("", Some("image/png")), "attachment.png");
        assert_eq!(sanitize_attachment_name("C:\\", Some("image/jpeg; q=1")), "attachment.jpg");
    }

    #[test]
    fn a_long_name_is_shortened_with_its_extension_kept() {
        let long = format!("{}.png", "x".repeat(300));
        let short = sanitize_attachment_name(&long, None);
        assert_eq!(short.chars().count(), NAME_MAX_CHARS);
        assert!(short.ends_with("x.png"));

        let odd_extension = format!("a.{}", "y".repeat(300));
        assert_eq!(sanitize_attachment_name(&odd_extension, None).chars().count(), NAME_MAX_CHARS);

        let dots_then_long_ext = format!("{}.{}", ".".repeat(120), "y".repeat(17));
        assert_eq!(sanitize_attachment_name(&dots_then_long_ext, Some("image/png")), "attachment.png");
        let dots_and_spaces = format!("..{}x", " ".repeat(118));
        assert_eq!(sanitize_attachment_name(&dots_and_spaces, None), "attachment");
        let hidden_reserved = format!("CON{}x", " ".repeat(117));
        assert_eq!(sanitize_attachment_name(&hidden_reserved, None), "_CON");
    }

    #[test]
    fn a_taken_name_gets_a_number_before_its_extension_ignoring_case() {
        let taken = ["image.png", "IMAGE (2).PNG", "notes"];
        assert_eq!(unique_attachment_name("other.png", &taken), "other.png");
        assert_eq!(unique_attachment_name("Image.png", &taken), "Image (3).png");
        assert_eq!(unique_attachment_name("notes", &taken), "notes (2)");
        assert_eq!(unique_attachment_name(".env", &[".env"]), ".env (2)");
    }

    #[test]
    fn the_prompt_ends_with_one_path_per_line_between_tags() {
        let paths = vec![r"C:\a\shot.png".to_string(), r"C:\a\error.log".to_string()];
        assert_eq!(
            prompt_with_attachments(Some("  Fix it\n"), &paths).as_deref(),
            Some("Fix it\n\n<attachments>\nC:\\a\\shot.png\nC:\\a\\error.log\n</attachments>")
        );
        assert_eq!(
            prompt_with_attachments(Some(" "), &paths[..1]).as_deref(),
            Some("<attachments>\nC:\\a\\shot.png\n</attachments>")
        );
        assert_eq!(prompt_with_attachments(Some("Fix it"), &[]).as_deref(), Some("Fix it"));
        assert_eq!(prompt_with_attachments(None, &[]), None);
    }

    #[test]
    fn limits_cover_one_file_the_count_and_the_total() {
        let record = |size: i64| AttachmentRecord {
            id: "a".into(),
            name: "a".into(),
            size,
            mime: None,
            created_at: 0,
        };
        assert!(attachment_limit_problem(&[], ATTACHMENT_MAX_BYTES).is_none());
        assert!(attachment_limit_problem(&[], ATTACHMENT_MAX_BYTES + 1).is_some());
        let full = vec![record(1); DRAFT_ATTACHMENTS_MAX_COUNT];
        assert!(attachment_limit_problem(&full, 1).is_some());
        let heavy = vec![record(i64::try_from(ATTACHMENT_MAX_BYTES).expect("fits")); 4];
        assert!(attachment_limit_problem(&heavy, 0).is_none());
        assert!(attachment_limit_problem(&heavy, 1).is_some());
    }

    #[test]
    fn only_a_plain_id_names_a_folder() {
        let data = Path::new("/data");
        assert_eq!(attachment_dir(data, "01J9ZQ"), Some(PathBuf::from("/data/attachments/01J9ZQ")));
        assert_eq!(attachment_dir(data, "../x"), None);
        assert_eq!(attachment_dir(data, ""), None);
        assert_eq!(attachment_dir(data, r"a\b"), None);
    }

    #[test]
    fn attachments_are_listed_in_order_with_their_draft_and_go_with_it() {
        let db = db_with_draft("d1");
        attach(&db, "a1", "shot.png", 10).expect("first");
        attach(&db, "a2", "error.log", 20).expect("second");

        let draft = db.get_draft("d1").expect("get").expect("found");
        let names: Vec<&str> = draft.attachments.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["shot.png", "error.log"]);
        assert_eq!(db.list_drafts().expect("list")[0].attachments.len(), 2);

        let removed = db.delete_draft_attachment("d1", "a1").expect("delete").expect("found");
        assert_eq!(removed.name, "shot.png");
        assert!(db.delete_draft_attachment("d1", "a1").expect("delete again").is_none());
        assert_eq!(db.list_draft_attachments("d1").expect("list").len(), 1);

        assert!(db.delete_draft("d1").expect("delete draft"));
        assert!(db.list_draft_attachments("d1").expect("list").is_empty());
    }

    #[test]
    fn a_full_draft_a_missing_draft_and_a_clashing_name_are_refused() {
        let db = db_with_draft("d1");
        for i in 0..DRAFT_ATTACHMENTS_MAX_COUNT {
            attach(&db, &format!("a{i}"), &format!("f{i}.png"), 1).expect("attach");
        }
        assert!(matches!(attach(&db, "over", "over.png", 1), Err(CoreError::InvalidInput(_))));

        let db = db_with_draft("d1");
        attach(&db, "a1", "shot.png", 1).expect("attach");
        assert!(attach(&db, "a2", "SHOT.png", 1).is_err());
        let missing = NewAttachment { id: "a3", draft_id: "gone", name: "x", size: 1, mime: None };
        assert!(matches!(db.add_draft_attachment(missing), Err(CoreError::NotFound(_))));
    }

    #[test]
    fn a_folder_stays_in_use_while_a_draft_or_an_unsettled_session_reads_it() {
        let db = db_with_draft("d1");
        assert!(db.attachments_in_use("d1").expect("in use"));

        start_session(&db, "d1");
        db.set_session_attachments_id("d1", Some("d1")).expect("set");
        assert_eq!(db.session_attachments_id("d1").expect("get").as_deref(), Some("d1"));
        db.delete_draft("d1").expect("sent");
        assert!(db.attachments_in_use("d1").expect("session reads it"));
        assert_eq!(db.attachments_ids_in_use().expect("ids"), HashSet::from(["d1".to_string()]));

        start_session(&db, "s2");
        db.set_session_attachments_id("s2", Some("d1")).expect("set");
        db.set_session_settled("d1", true).expect("settle");
        assert!(db.attachments_in_use("d1").expect("second session still reads it"));
        db.set_session_settled("s2", true).expect("settle");
        assert!(!db.attachments_in_use("d1").expect("nobody reads it"));
        assert!(db.attachments_ids_in_use().expect("ids").is_empty());
        assert_eq!(db.session_attachments_id("missing").expect("get"), None);
    }
}
