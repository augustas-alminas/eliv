//! The native thread index lets the usage worker locate child rollouts without
//! scanning unrelated conversations when external usage is disabled.
use super::history::{db, rollout_id};
use crate::{UsageTranscriptFile, import_util::file_mtime_ms};
use eliv_core::titles::clean_native_title;
use eliv_core::{HarnessKind, config::normalize_path};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Default)]
struct Children {
    by_root: HashMap<String, Vec<PathBuf>>,
    root_for: HashMap<String, String>,
    titles: HashMap<String, String>,
}

impl Children {
    fn load(dir: &Path) -> Option<Self> {
        let conn = db(dir)?;
        let mut index = Self::default();
        if let Ok(mut query) = conn.prepare(
            "SELECT e.parent_thread_id, e.child_thread_id, t.rollout_path
            FROM thread_spawn_edges e JOIN threads t ON e.child_thread_id=t.id WHERE t.archived=0",
        ) && let Ok(rows) = query.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        }) {
            let mut parents = HashMap::new();
            let mut paths = Vec::new();
            for (parent, child, path) in rows.flatten() {
                parents.insert(child.clone(), parent);
                paths.push((child, PathBuf::from(path)));
            }
            for (child, path) in paths {
                if rollout_id(&path) != Some(child.as_str()) {
                    continue;
                }
                let mut root = &child;
                let mut seen = HashSet::new();
                while let Some(parent) = parents.get(root) {
                    if !seen.insert(root) {
                        break;
                    }
                    root = parent;
                }
                if seen.contains(root) {
                    continue;
                }
                let root = root.clone();
                index.root_for.insert(child, root.clone());
                index.by_root.entry(root).or_default().push(path);
            }
        }
        index.titles = load_titles(&conn);
        Some(index)
    }
}

fn load_titles(conn: &rusqlite::Connection) -> HashMap<String, String> {
    let mut titles = HashMap::new();
    let rows = conn
        .prepare("SELECT id, name, title FROM threads WHERE archived=0")
        .ok()
        .and_then(|mut q| {
            q.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })
            .ok()
            .map(|iter| iter.flatten().collect::<Vec<_>>())
        })
        .or_else(|| {
            conn.prepare("SELECT id, title FROM threads WHERE archived=0")
                .ok()
                .and_then(|mut q| {
                    q.query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            None::<String>,
                            r.get::<_, Option<String>>(1)?,
                        ))
                    })
                    .ok()
                    .map(|iter| iter.flatten().collect::<Vec<_>>())
                })
        });
    for (id, name, title) in rows.into_iter().flatten() {
        if let Some(clean) = name
            .as_deref()
            .and_then(clean_native_title)
            .or_else(|| title.as_deref().and_then(clean_native_title))
        {
            titles.insert(id, clean);
        }
    }
    titles
}

#[derive(Default)]
pub struct ChildIndex(HashMap<PathBuf, Children>);

impl ChildIndex {
    fn get(&mut self, dir: &Path) -> &Children {
        self.0
            .entry(dir.to_owned())
            .or_insert_with(|| Children::load(dir).unwrap_or_default())
    }

    pub fn for_session(&mut self, dir: &Path, id: &str) -> Vec<UsageTranscriptFile> {
        let Some(files) = self.get(dir).by_root.get(id) else {
            return vec![];
        };
        let Ok(root) = dir.join("sessions").canonicalize() else {
            return vec![];
        };
        files
            .iter()
            .filter(|p| p.canonicalize().is_ok_and(|path| path.starts_with(&root)))
            .filter_map(|path| file(dir, path.clone(), id.to_owned(), None, true))
            .collect()
    }

    pub(super) fn external(&mut self, dir: &Path, path: PathBuf) -> Option<UsageTranscriptFile> {
        let id = rollout_id(&path)?;
        let entry = self.get(dir);
        let root = entry.root_for.get(id);
        let native = root.map_or_else(|| id.to_owned(), Clone::clone);
        let title = entry.titles.get(&native).cloned();
        let is_subagent = root.is_some();
        file(dir, path, native, title, is_subagent)
    }
}

fn file(
    dir: &Path,
    path: PathBuf,
    native: String,
    title: Option<String>,
    is_subagent: bool,
) -> Option<UsageTranscriptFile> {
    let meta = path.metadata().ok()?;
    Some(UsageTranscriptFile {
        path,
        harness: HarnessKind::Codex,
        config_dir: normalize_path(dir),
        native_session_id: Some(native),
        title,
        is_subagent,
        file_len: meta.len(),
        mtime_ms: file_mtime_ms(&meta),
    })
}
