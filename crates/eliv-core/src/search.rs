//! Full-text index over session transcripts, kept in `search.db` beside `eliv.db`.
//!
//! The index is derived data: it can be deleted and is rebuilt from the harnesses' transcripts, so it lives in its
//! own file and bulk indexing never contends with the main database. It holds what was said (prompts, replies,
//! compaction summaries) and what tools were asked to do (the first line of each tool input), not tool output.
//! A trigram tokenizer makes any substring of three or more characters findable, identifiers and paths included.

use crate::error::Result;
use crate::transcript::{TranscriptBlock, TranscriptItem, TranscriptRole, item_line};
use crate::types::now_ms;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

/// Bump when the schema or what gets indexed changes: an index of another version is dropped and rebuilt.
const INDEX_VERSION: i64 = 1;
/// The shortest term a trigram index can match.
pub const MIN_TERM_CHARS: usize = 3;
const MAX_TERMS: usize = 8;
/// Matches read for one query; past this the result says it was cut.
const MAX_MATCH_ROWS: usize = 20_000;
/// One prompt, reply or summary; a longer one (a pasted log) is cut.
const MAX_BODY_CHARS: usize = 64 * 1024;
/// A turn's texts are packed into rows of about this many bytes, so a long turn becomes several rows instead of one
/// that has to be cut, and "all terms in one row" means "close together".
const ROW_TARGET_BYTES: usize = 8 * 1024;
/// How much of one tool input value is indexed: its first line, up to this many characters.
const MAX_TOOL_VALUE_CHARS: usize = 300;
const EXCERPT_BEFORE_CHARS: usize = 60;
const EXCERPT_AFTER_CHARS: usize = 140;

const SCHEMA: &str = r#"
CREATE VIRTUAL TABLE transcript_fts USING fts5(
    session_id UNINDEXED,
    line UNINDEXED,
    kind UNINDEXED,
    ts UNINDEXED,
    body,
    tokenize = 'trigram'
);
CREATE TABLE transcript_cursors (
    session_id TEXT PRIMARY KEY,
    path       TEXT NOT NULL,
    bytes      INTEGER NOT NULL,
    lines      INTEGER NOT NULL,
    indexed_at INTEGER NOT NULL
);
"#;

/// What kind of text a row holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchKind {
    User,
    Assistant,
    Tool,
    Summary,
}

impl SearchKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
            Self::Summary => "summary",
        }
    }
}

/// One text to index, anchored to the transcript line its item starts at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRow {
    pub line: usize,
    pub kind: SearchKind,
    pub timestamp: Option<String>,
    pub body: String,
}

/// How far into a session's transcript the index has read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexCursor {
    pub path: String,
    pub bytes: u64,
    pub lines: u64,
}

/// A session's matches for a query: how many, and the rows of its newest few.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionMatches {
    pub session_id: String,
    pub hits: usize,
    /// `(line, rowid)` of the newest matches, newest first.
    pub newest: Vec<(i64, i64)>,
}

/// One match as the UI shows it: where it is and the text around it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    pub line: i64,
    pub kind: String,
    pub timestamp: Option<String>,
    pub before: String,
    pub hit: String,
    pub after: String,
}

/// Turns the items parsed from a slice of a transcript into index rows. `base_line` is the line the slice starts at,
/// so every row carries its line in the whole file.
pub fn index_rows(items: &[TranscriptItem], base_line: usize) -> Vec<SearchRow> {
    let mut rows = Vec::new();
    for item in items {
        let line = base_line + item_line(&item.id).unwrap_or(0);
        let mut prose: Vec<&str> = Vec::new();
        let mut tools: Vec<String> = Vec::new();
        let mut summaries: Vec<&str> = Vec::new();
        for block in &item.blocks {
            match block {
                TranscriptBlock::Text { text } => prose.push(clip_chars(text, MAX_BODY_CHARS)),
                TranscriptBlock::ToolCall { name, args, .. } => tools.push(tool_input_text(name, args)),
                TranscriptBlock::Compaction {
                    summary: Some(summary), ..
                } => summaries.push(clip_chars(summary, MAX_BODY_CHARS)),
                _ => {}
            }
        }
        let prose_kind = match item.role {
            TranscriptRole::User => SearchKind::User,
            TranscriptRole::Assistant | TranscriptRole::System => SearchKind::Assistant,
        };
        let tools: Vec<&str> = tools.iter().map(String::as_str).collect();
        for (kind, texts, separator) in [
            (prose_kind, prose, "\n\n"),
            (SearchKind::Tool, tools, "\n"),
            (SearchKind::Summary, summaries, "\n\n"),
        ] {
            for body in pack_texts(&texts, separator) {
                rows.push(SearchRow {
                    line,
                    kind,
                    timestamp: item.timestamp.clone(),
                    body,
                });
            }
        }
    }
    rows
}

/// Joins texts into bodies of about [`ROW_TARGET_BYTES`], never splitting one text.
fn pack_texts(texts: &[&str], separator: &str) -> Vec<String> {
    let mut bodies = Vec::new();
    let mut current = String::new();
    for text in texts.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        if !current.is_empty() && current.len() + text.len() > ROW_TARGET_BYTES {
            bodies.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push_str(separator);
        }
        current.push_str(text);
    }
    if !current.is_empty() {
        bodies.push(current);
    }
    bodies
}

/// A tool call as text: its name and the first line of each string it was given (a command, a path, a pattern).
/// A file's content is a tool input too, and its first line is all that is kept of it.
fn tool_input_text(name: &str, args: &serde_json::Value) -> String {
    let mut out = name.to_string();
    let mut push = |value: &str| {
        let first = value.trim().lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            out.push(' ');
            out.push_str(clip_chars(first, MAX_TOOL_VALUE_CHARS));
        }
    };
    match args {
        serde_json::Value::String(s) => push(s),
        serde_json::Value::Object(map) => {
            for value in map.values() {
                if let Some(s) = value.as_str() {
                    push(s);
                }
            }
        }
        _ => {}
    }
    out
}

fn clip_chars(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

/// Splits what the user typed into terms that must all be present. Double quotes keep a phrase together; terms
/// shorter than a trigram are dropped, since the index cannot match them.
pub fn parse_query(query: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let flush = |current: &mut String, terms: &mut Vec<String>| {
        let term = current.trim().to_string();
        current.clear();
        if term.chars().count() >= MIN_TERM_CHARS
            && terms.len() < MAX_TERMS
            && !terms.iter().any(|t| t.eq_ignore_ascii_case(&term))
        {
            terms.push(term);
        }
    };
    for c in query.chars() {
        if c == '"' {
            quoted = !quoted;
            if !quoted {
                flush(&mut current, &mut terms);
            }
        } else if c.is_whitespace() && !quoted {
            flush(&mut current, &mut terms);
        } else {
            current.push(c);
        }
    }
    flush(&mut current, &mut terms);
    terms
}

fn match_expression(terms: &[String]) -> String {
    terms
        .iter()
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ")
}

pub struct SearchIndex {
    conn: Connection,
}

impl SearchIndex {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version != INDEX_VERSION {
            conn.execute_batch(
                "DROP TABLE IF EXISTS transcript_fts; DROP TABLE IF EXISTS transcript_cursors;",
            )?;
            conn.execute_batch(SCHEMA)?;
            conn.pragma_update(None, "user_version", INDEX_VERSION)?;
        }
        Ok(Self { conn })
    }

    /// How far every indexed session has been read.
    pub fn cursors(&self) -> Result<HashMap<String, IndexCursor>> {
        let mut stmt = self
            .conn
            .prepare("SELECT session_id, path, bytes, lines FROM transcript_cursors")?;
        let mut out = HashMap::new();
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                IndexCursor {
                    path: r.get(1)?,
                    bytes: r.get::<_, i64>(2)?.max(0) as u64,
                    lines: r.get::<_, i64>(3)?.max(0) as u64,
                },
            ))
        })? {
            let (id, cursor) = row?;
            out.insert(id, cursor);
        }
        Ok(out)
    }

    pub fn cursor(&self, session_id: &str) -> Result<Option<IndexCursor>> {
        self.conn
            .query_row(
                "SELECT path, bytes, lines FROM transcript_cursors WHERE session_id = ?1",
                params![session_id],
                |r| {
                    Ok(IndexCursor {
                        path: r.get(0)?,
                        bytes: r.get::<_, i64>(1)?.max(0) as u64,
                        lines: r.get::<_, i64>(2)?.max(0) as u64,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    /// Adds rows read from a session's transcript and moves its cursor, in one transaction, so a stopped daemon
    /// resumes exactly where the index ends.
    pub fn append(&mut self, session_id: &str, rows: &[SearchRow], cursor: &IndexCursor) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut insert = tx.prepare_cached(
                "INSERT INTO transcript_fts (session_id, line, kind, ts, body) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for row in rows {
                insert.execute(params![
                    session_id,
                    row.line as i64,
                    row.kind.as_str(),
                    row.timestamp,
                    row.body
                ])?;
            }
        }
        tx.execute(
            "INSERT INTO transcript_cursors (session_id, path, bytes, lines, indexed_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(session_id) DO UPDATE SET
                 path = excluded.path, bytes = excluded.bytes, lines = excluded.lines,
                 indexed_at = excluded.indexed_at",
            params![session_id, cursor.path, cursor.bytes as i64, cursor.lines as i64, now_ms()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Drops everything indexed for a session (it was deleted, or its transcript was replaced).
    pub fn forget(&mut self, session_id: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM transcript_fts WHERE session_id = ?1", params![session_id])?;
        tx.execute(
            "DELETE FROM transcript_cursors WHERE session_id = ?1",
            params![session_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn indexed_sessions(&self) -> Result<usize> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM transcript_cursors", [], |r| r.get(0))?;
        Ok(n.max(0) as usize)
    }

    /// Every session with a row matching all `terms`, with its match count and its newest `per_session` matches.
    /// The second value is `true` when the query matched more rows than are read.
    pub fn find(&self, terms: &[String], per_session: usize) -> Result<(Vec<SessionMatches>, bool)> {
        if terms.is_empty() {
            return Ok((Vec::new(), false));
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT rowid, session_id, line FROM transcript_fts WHERE transcript_fts MATCH ?1 LIMIT ?2",
        )?;
        let mut by_session: HashMap<String, SessionMatches> = HashMap::new();
        let mut read = 0usize;
        let mut rows = stmt.query(params![match_expression(terms), (MAX_MATCH_ROWS + 1) as i64])?;
        while let Some(row) = rows.next()? {
            read += 1;
            if read > MAX_MATCH_ROWS {
                break;
            }
            let rowid: i64 = row.get(0)?;
            let session_id: String = row.get(1)?;
            let line: i64 = row.get(2)?;
            let entry = by_session
                .entry(session_id.clone())
                .or_insert_with(|| SessionMatches {
                    session_id,
                    hits: 0,
                    newest: Vec::new(),
                });
            entry.hits += 1;
            entry.newest.push((line, rowid));
            if entry.newest.len() > per_session * 4 {
                keep_newest(&mut entry.newest, per_session);
            }
        }
        let mut out: Vec<SessionMatches> = by_session.into_values().collect();
        for session in &mut out {
            keep_newest(&mut session.newest, per_session);
        }
        Ok((out, read > MAX_MATCH_ROWS))
    }

    /// Reads the given rows and cuts the text around the first term found in each.
    pub fn hits(&self, terms: &[String], rowids: &[i64]) -> Result<Vec<SearchHit>> {
        if rowids.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = vec!["?"; rowids.len()].join(",");
        let mut stmt = self.conn.prepare(&format!(
            "SELECT rowid, line, kind, ts, body FROM transcript_fts WHERE rowid IN ({placeholders})"
        ))?;
        let mut by_rowid: HashMap<i64, SearchHit> = HashMap::new();
        for row in stmt.query_map(params_from_iter(rowids.iter()), |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
            ))
        })? {
            let (rowid, line, kind, timestamp, body) = row?;
            let (before, hit, after) = excerpt(&body, terms);
            by_rowid.insert(
                rowid,
                SearchHit {
                    line,
                    kind,
                    timestamp,
                    before,
                    hit,
                    after,
                },
            );
        }
        Ok(rowids.iter().filter_map(|id| by_rowid.remove(id)).collect())
    }
}

fn keep_newest(rows: &mut Vec<(i64, i64)>, keep: usize) {
    rows.sort_unstable_by(|a, b| b.cmp(a));
    rows.truncate(keep);
}

/// Finds `needle` in `haystack` ignoring case, returning the byte range in `haystack`.
fn find_ignoring_case(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    let needle: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return None;
    }
    let chars: Vec<(usize, char)> = haystack.char_indices().collect();
    'start: for start in 0..chars.len() {
        let mut matched = 0usize;
        let mut idx = start;
        while matched < needle.len() {
            let Some(&(_, c)) = chars.get(idx) else {
                continue 'start;
            };
            for lower in c.to_lowercase() {
                if needle.get(matched) != Some(&lower) {
                    continue 'start;
                }
                matched += 1;
            }
            idx += 1;
        }
        let end = chars.get(idx).map_or(haystack.len(), |&(byte, _)| byte);
        return Some((chars[start].0, end));
    }
    None
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text around the first of `terms` found in `body`, as `(before, hit, after)`. Line breaks become spaces and
/// a cut end is marked with an ellipsis.
fn excerpt(body: &str, terms: &[String]) -> (String, String, String) {
    let Some((start, end)) = terms.iter().find_map(|t| find_ignoring_case(body, t)) else {
        let head = clip_chars(body, EXCERPT_BEFORE_CHARS + EXCERPT_AFTER_CHARS);
        let cut = if head.len() < body.len() { "…" } else { "" };
        return (String::new(), String::new(), format!("{}{cut}", one_line(head)));
    };
    let before_full = &body[..start];
    let before_start = before_full
        .char_indices()
        .rev()
        .nth(EXCERPT_BEFORE_CHARS - 1)
        .map_or(0, |(idx, _)| idx);
    let after_full = &body[end..];
    let after = clip_chars(after_full, EXCERPT_AFTER_CHARS);
    let lead = &before_full[before_start..];
    // Whitespace next to the hit is kept as one space, so the three parts join back into readable text.
    let pad_left = if lead.ends_with(char::is_whitespace) { " " } else { "" };
    let pad_right = if after.starts_with(char::is_whitespace) { " " } else { "" };
    (
        format!("{}{}{pad_left}", if before_start > 0 { "…" } else { "" }, one_line(lead)),
        one_line(&body[start..end]),
        format!(
            "{pad_right}{}{}",
            one_line(after),
            if after.len() < after_full.len() { "…" } else { "" }
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(id: &str, role: TranscriptRole, blocks: Vec<TranscriptBlock>) -> TranscriptItem {
        TranscriptItem {
            id: id.to_string(),
            role,
            timestamp: Some("2026-05-10T10:00:00Z".to_string()),
            model: None,
            blocks,
        }
    }

    fn text(s: &str) -> TranscriptBlock {
        TranscriptBlock::Text { text: s.to_string() }
    }

    fn cursor(bytes: u64, lines: u64) -> IndexCursor {
        IndexCursor {
            path: "/t.jsonl".to_string(),
            bytes,
            lines,
        }
    }

    fn row(line: usize, kind: SearchKind, body: &str) -> SearchRow {
        SearchRow {
            line,
            kind,
            timestamp: None,
            body: body.to_string(),
        }
    }

    #[test]
    fn rows_hold_prose_tool_inputs_and_summaries_but_not_tool_output() {
        let items = vec![
            item("cl-2", TranscriptRole::User, vec![text("Why does batch upload stop at 50 items?")]),
            item(
                "cl-3",
                TranscriptRole::Assistant,
                vec![
                    TranscriptBlock::Thinking {
                        text: "private reasoning".to_string(),
                    },
                    TranscriptBlock::ToolCall {
                        id: None,
                        name: "Bash".to_string(),
                        summary: None,
                        args: json!({ "command": "rg UploadBatchCap\nsecond line", "timeout": 5 }),
                    },
                    TranscriptBlock::ToolResult {
                        call_id: None,
                        name: None,
                        output: "tool output stays out".to_string(),
                        is_error: false,
                        truncated: false,
                    },
                    text("The worker splits chunks at 50."),
                ],
            ),
            item(
                "cl-9",
                TranscriptRole::System,
                vec![TranscriptBlock::Compaction {
                    summary: Some("Earlier: inspected the queue.".to_string()),
                    trigger: None,
                    tokens_before: None,
                    tokens_after: None,
                }],
            ),
        ];
        // The slice began at line 100 of the file, so every row is placed in the whole transcript.
        let rows = index_rows(&items, 100);
        let seen: Vec<(usize, SearchKind, &str)> =
            rows.iter().map(|r| (r.line, r.kind, r.body.as_str())).collect();
        assert_eq!(
            seen,
            vec![
                (102, SearchKind::User, "Why does batch upload stop at 50 items?"),
                (103, SearchKind::Assistant, "The worker splits chunks at 50."),
                (103, SearchKind::Tool, "Bash rg UploadBatchCap"),
                (109, SearchKind::Summary, "Earlier: inspected the queue."),
            ]
        );
    }

    #[test]
    fn a_long_turn_becomes_several_rows_and_none_of_it_is_dropped() {
        // One merged assistant item with 400 tool calls: far more text than one row holds.
        let calls: Vec<TranscriptBlock> = (0..400)
            .map(|i| TranscriptBlock::ToolCall {
                id: None,
                name: "Bash".to_string(),
                summary: None,
                args: json!({ "command": format!("cargo test --package crate-number-{i} -- --nocapture") }),
            })
            .collect();
        let rows = index_rows(&[item("cl-7", TranscriptRole::Assistant, calls)], 0);
        assert!(rows.len() > 2);
        assert!(rows.iter().all(|r| r.line == 7 && r.kind == SearchKind::Tool));
        assert!(rows.iter().all(|r| r.body.len() <= ROW_TARGET_BYTES + 100));
        let all = rows.iter().map(|r| r.body.as_str()).collect::<Vec<_>>().join("\n");
        assert!(all.contains("crate-number-0 ") && all.contains("crate-number-399 "));
    }

    #[test]
    fn queries_split_into_terms_keep_quoted_phrases_and_drop_what_a_trigram_cannot_match() {
        assert_eq!(parse_query("  useUploader  is  \"chunk cap\" "), vec!["useUploader", "chunk cap"]);
        assert_eq!(parse_query("ab"), Vec::<String>::new());
        assert_eq!(parse_query("limit LIMIT"), vec!["limit"]);
        assert_eq!(match_expression(&["say \"hi\"".to_string()]), "\"say \"\"hi\"\"\"");
    }

    #[test]
    fn finds_substrings_in_any_case_and_groups_matches_by_session() {
        let mut index = SearchIndex::open_in_memory().expect("open");
        index
            .append(
                "s1",
                &[
                    row(4, SearchKind::User, "Fix the feat-framebuffer-flush worktree"),
                    row(9, SearchKind::Assistant, "The SocketFrameBuffer class now flushes."),
                    row(12, SearchKind::Tool, "Bash git status"),
                ],
                &cursor(500, 13),
            )
            .expect("append s1");
        index
            .append(
                "s2",
                &[row(1, SearchKind::User, "unrelated prompt about framebuffer caching")],
                &cursor(90, 2),
            )
            .expect("append s2");

        let terms = parse_query("framebuf");
        let (mut found, truncated) = index.find(&terms, 3).expect("find");
        found.sort_by(|a, b| a.session_id.cmp(&b.session_id));
        assert!(!truncated);
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].session_id.as_str(), found[0].hits), ("s1", 2));
        // Newest (highest line) first.
        assert_eq!(found[0].newest.iter().map(|(line, _)| *line).collect::<Vec<_>>(), vec![9, 4]);

        let rowids: Vec<i64> = found[0].newest.iter().map(|(_, rowid)| *rowid).collect();
        let hits = index.hits(&terms, &rowids).expect("hits");
        assert_eq!(hits[0].line, 9);
        assert_eq!(hits[0].kind, "assistant");
        assert_eq!(
            (hits[0].before.as_str(), hits[0].hit.as_str(), hits[0].after.as_str()),
            ("The Socket", "FrameBuf", "fer class now flushes.")
        );

        // Every term must be present in the same row.
        let (both, _) = index.find(&parse_query("framebuffer worktree"), 3).expect("find both");
        assert_eq!(both.len(), 1);
        assert_eq!(both[0].session_id, "s1");
        assert!(index.find(&parse_query("nowhere"), 3).expect("none").0.is_empty());
    }

    #[test]
    fn cursors_resume_and_forgetting_a_session_removes_its_rows() {
        let mut index = SearchIndex::open_in_memory().expect("open");
        index
            .append("s1", &[row(0, SearchKind::User, "first prompt here")], &cursor(100, 1))
            .expect("append");
        index
            .append("s1", &[row(1, SearchKind::Assistant, "second reply here")], &cursor(250, 2))
            .expect("append more");
        assert_eq!(index.cursor("s1").expect("cursor"), Some(cursor(250, 2)));
        assert_eq!(index.cursors().expect("cursors").len(), 1);
        assert_eq!(index.indexed_sessions().expect("count"), 1);
        assert_eq!(index.find(&parse_query("here"), 3).expect("find").0[0].hits, 2);

        index.forget("s1").expect("forget");
        assert_eq!(index.cursor("s1").expect("cursor"), None);
        assert!(index.find(&parse_query("here"), 3).expect("find").0.is_empty());
    }

    #[test]
    fn excerpts_cut_long_text_around_the_match_on_one_line() {
        let body = format!("{}\nneedle in\nthe {}", "a ".repeat(100), "z ".repeat(200));
        let (before, hit, after) = excerpt(&body, &["NEEDLE".to_string()]);
        assert!(before.starts_with('…') && before.ends_with(' '));
        assert_eq!(hit, "needle");
        assert!(after.starts_with(" in the z") && after.ends_with('…'));
        assert!(!before.contains('\n') && !after.contains('\n'));
    }
}
