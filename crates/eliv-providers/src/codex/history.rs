use super::transcript::user_text;
use crate::import_util::{
    ACTIVE_EXTERNALLY_WINDOW_MS, file_mtime_ms, normalize_dir_for_compare, parse_timestamp_ms,
    path_matches_project, read_head_and_tail_lines, summarize_import_text,
};
use crate::{
    ImportDiscoveryQuery, NativeTitle, NativeTitleKind, NativeTitleProbe, TitleCursor,
    UsageTranscriptFile, file_title_cursor,
};
use eliv_core::config::{ProfileConfig, expand_tilde, normalize_path};
use eliv_core::titles::{clean_native_title, extract_prompt_title};
use eliv_core::types::{HarnessKind, ImportableSession, SessionRecord, now_ms};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub fn home(profile: Option<&ProfileConfig>) -> Option<PathBuf> {
    profile
        .and_then(|p| {
            p.env.iter().find(|(k, _)| {
                *k == "CODEX_HOME" || (cfg!(windows) && k.eq_ignore_ascii_case("CODEX_HOME"))
            })
        })
        .map(|(_, v)| expand_tilde(v.trim()))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("CODEX_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| dirs::home_dir().map(|p| p.join(".codex")))
}

/// The TUI currently limits each title part to 32 characters, including the ellipsis.
pub fn thread_prefix(title: &str) -> Option<&str> {
    let title = title.trim();
    let prefix = title.strip_suffix("...").unwrap_or(title);
    (matches!(prefix.len(), 29 | 36)
        && prefix.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        }))
    .then_some(prefix)
}

pub(super) fn db(dir: &Path) -> Option<Connection> {
    let conn = Connection::open_with_flags(
        dir.join("state_5.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    conn.busy_timeout(std::time::Duration::from_millis(50))
        .ok()?;
    Some(conn)
}

fn native_title(conn: &Connection, id: &str) -> Option<NativeTitle> {
    let (name, title): (Option<String>, String) = conn
        .query_row("SELECT name, title FROM threads WHERE id=?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .or_else(|_| {
            conn.query_row("SELECT title FROM threads WHERE id=?1", [id], |r| {
                Ok((None, r.get(0)?))
            })
        })
        .ok()?;
    if let Some(title) = name.as_deref().and_then(clean_native_title) {
        Some(NativeTitle {
            title,
            kind: NativeTitleKind::Custom,
        })
    } else {
        Some(NativeTitle {
            title: clean_native_title(&title)?,
            kind: NativeTitleKind::Auto,
        })
    }
}

pub(super) fn rollout_id(path: &Path) -> Option<&str> {
    let stem = path
        .file_name()?
        .to_str()?
        .strip_prefix("rollout-")?
        .strip_suffix(".jsonl")?;
    let id = stem.get(stem.len().checked_sub(36)?..)?;
    uuid::Uuid::parse_str(id).ok()?;
    Some(id)
}

// Only Codex's fixed sessions/YYYY/MM/DD layout. Do not follow directory links.
fn rollouts(dir: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![dir.join("sessions")];
    for width in [4, 2, 2, 0] {
        dirs = dirs
            .into_iter()
            .flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten())
            .filter_map(|entry| {
                let ty = entry.file_type().ok()?;
                if width == 0 {
                    return (ty.is_file() && rollout_id(&entry.path()).is_some())
                        .then(|| entry.path());
                }
                let name = entry.file_name();
                let name = name.to_str()?;
                (ty.is_dir() && name.len() == width && name.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| entry.path())
            })
            .collect();
    }
    dirs
}

fn candidates(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    if let Some(conn) = db(dir)
        && let Ok(mut query) =
            conn.prepare("SELECT rollout_path FROM threads WHERE id GLOB ?1 AND archived=0 LIMIT 2")
        && let Ok(rows) = query.query_map([format!("{prefix}*")], |r| r.get::<_, String>(0))
    {
        let paths: Vec<_> = rows
            .flatten()
            .map(PathBuf::from)
            .filter(|p| {
                rollout_id(p).is_some_and(|id| id.starts_with(prefix))
                    && p.is_file()
                    && fs::canonicalize(dir.join("sessions")).is_ok_and(|root| {
                        fs::canonicalize(p).is_ok_and(|file| file.starts_with(root))
                    })
            })
            .collect();
        if !paths.is_empty() {
            return paths;
        }
    }
    rollouts(dir)
        .into_iter()
        .filter(|p| rollout_id(p).is_some_and(|id| id.starts_with(prefix)))
        .take(2)
        .collect()
}

pub(super) fn lookup(dir: &Path, id: &str) -> Option<PathBuf> {
    uuid::Uuid::parse_str(id).ok()?;
    candidates(dir, id).into_iter().next()
}

struct Header {
    id: String,
    cwd: String,
    parent: Option<String>,
    branch: Option<String>,
    created: Option<i64>,
    prompt: Option<String>,
}

fn header(path: &Path) -> Option<Header> {
    let (lines, _) = read_head_and_tail_lines(path, 256 * 1024, 0).ok()?;
    let meta: Value = serde_json::from_str(lines.first()?).ok()?;
    let p = &meta["payload"];
    let id = p["id"].as_str()?;
    if meta["type"] != "session_meta" || rollout_id(path)? != id {
        return None;
    }
    let prompt = lines
        .iter()
        .skip(1)
        .filter(|l| l.contains("user_message") || l.contains("UserMessage"))
        .find_map(|l| user_text(&serde_json::from_str(l).ok()?));
    Some(Header {
        id: id.to_owned(),
        cwd: p["cwd"].as_str()?.to_owned(),
        branch: p
            .pointer("/git/branch")
            .and_then(Value::as_str)
            .map(String::from),
        parent: p
            .pointer("/source/subagent/thread_spawn/parent_thread_id")
            .and_then(Value::as_str)
            .map(String::from),
        created: p["timestamp"].as_str().and_then(parse_timestamp_ms),
        prompt,
    })
}

/// A title is untrusted terminal output. Only bind one matching main thread
/// with the same recorded cwd. Never guess from mtime, even at cold start.
pub fn match_rollout(
    dir: &Path,
    prefix: &str,
    cwd: &str,
) -> Option<(String, PathBuf, Option<String>)> {
    let paths = candidates(dir, thread_prefix(prefix)?);
    let [path] = paths.as_slice() else {
        return None;
    };
    let h = header(path)?;
    (h.parent.is_none() && normalize_dir_for_compare(&h.cwd) == normalize_dir_for_compare(cwd))
        .then(|| (h.id, path.to_owned(), h.prompt))
}

pub(super) fn discover(
    profile: &ProfileConfig,
    q: &ImportDiscoveryQuery<'_>,
) -> Vec<ImportableSession> {
    let Some(dir) = home(Some(profile)) else {
        return vec![];
    };
    let conn = db(&dir);
    let mut files: Vec<_> = rollouts(&dir)
        .into_iter()
        .filter_map(|path| Some((file_mtime_ms(&path.metadata().ok()?), path)))
        .collect();
    files.sort_unstable_by_key(|(ts, _)| std::cmp::Reverse(*ts));
    files
        .into_iter()
        .filter_map(|(updated_at, path)| {
            let h = header(&path)?;
            let matches_project = path_matches_project(&h.cwd, q.project_root);
            if h.parent.is_some() || (!matches_project && !q.include_other_dirs) {
                return None;
            }
            let title = conn
                .as_ref()
                .and_then(|c| native_title(c, &h.id))
                .map(|n| n.title)
                .or_else(|| h.prompt.as_deref().and_then(extract_prompt_title))
                .unwrap_or_else(|| "Codex".into());
            Some(ImportableSession {
                native_session_id: h.id,
                harness: HarnessKind::Codex,
                profile_name: q.profile_name.into(),
                title,
                preview: h
                    .prompt
                    .as_deref()
                    .and_then(|s| summarize_import_text(s, 180)),
                cwd: Some(h.cwd),
                git_branch: h.branch,
                transcript_path: Some(normalize_path(&path)),
                message_count: None,
                created_at: h.created,
                updated_at,
                active_externally: now_ms().saturating_sub(updated_at)
                    < ACTIVE_EXTERNALLY_WINDOW_MS,
                matches_project,
                already_imported_session_id: None,
                already_imported_settled: false,
            })
        })
        .take(q.limit)
        .collect()
}

pub(super) fn probe(
    session: &SessionRecord,
    profile: Option<&ProfileConfig>,
    known: Option<TitleCursor>,
) -> Option<NativeTitleProbe> {
    let dir = home(profile)?;
    let id = session.native_session_id.as_deref()?;
    let cursor = file_title_cursor(&dir.join("state_5.sqlite-wal"))
        .or_else(|| file_title_cursor(&dir.join("state_5.sqlite")))
        .or_else(|| file_title_cursor(Path::new(session.transcript_path.as_deref()?)))?;
    if Some(cursor) == known {
        return None;
    }
    let title = db(&dir).and_then(|c| native_title(&c, id)).or_else(|| {
        let h = header(Path::new(session.transcript_path.as_deref()?))?;
        Some(NativeTitle {
            title: extract_prompt_title(&h.prompt?)?,
            kind: NativeTitleKind::Auto,
        })
    });
    Some(NativeTitleProbe { title, cursor })
}

pub(super) fn usage_files(profile: &ProfileConfig) -> Vec<UsageTranscriptFile> {
    let Some(dir) = home(Some(profile)) else {
        return vec![];
    };
    let mut children = super::ChildIndex::default();
    rollouts(&dir)
        .into_iter()
        .filter_map(|path| children.external(&dir, path))
        .collect()
}
