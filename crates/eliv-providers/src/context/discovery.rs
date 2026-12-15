//! Bounded, read-only project folder discovery. Call from a blocking worker.
use super::sources::{
    self, MAX_CONTEXT, MAX_ENTRIES, MAX_SKILLS, contained, skill_label, valid_text,
};
use eliv_core::{FolderInfo, ProjectContextSpec, ProjectFolder, SkillDirectory};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const GUIDES: &[&str] = &["AGENTS.md", "CLAUDE.md", "GEMINI.md", ".claude/CLAUDE.md"];
const SKILLS: &[&str] = &[
    ".agents/skills",
    ".claude/skills",
    ".pi/skills",
    ".codex/skills",
    "skills",
];

pub fn path_key(value: &str) -> String {
    let path = Path::new(value);
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let key = canonical.to_string_lossy();
    if cfg!(windows) {
        key.trim_start_matches(r"\\?\")
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    } else {
        key.into_owned()
    }
}

fn validate_spec(spec: &ProjectContextSpec) -> Result<(), String> {
    if spec.folders.len() > 8 {
        return Err("Choose up to 8 additional folders.".into());
    }
    for f in &spec.folders {
        if !valid_text(&f.root) || !Path::new(&f.root).is_absolute() {
            return Err("Choose an absolute folder path.".into());
        }
        if let Some(source) = super::source(f) {
            sources::validate(&[source])?;
        }
    }
    Ok(())
}

/// Validate additions at save time. An unavailable old entry must remain removable.
pub fn normalize(
    spec: &mut ProjectContextSpec,
    primary: &str,
    previous: &ProjectContextSpec,
) -> Result<(), String> {
    validate_spec(spec)?;
    let mut seen = HashSet::from([path_key(primary)]);
    for f in &mut spec.folders {
        let key = path_key(&f.root);
        if !seen.insert(key) {
            return Err("This folder is already part of the project.".into());
        }
        if previous.folders.contains(f) {
            continue;
        }
        let root = Path::new(&f.root)
            .canonicalize()
            .map_err(|_| "Choose an existing folder.")?;
        if !root.is_dir() {
            return Err("Choose a directory.".into());
        }
        let resolved = eliv_core::config::normalize_path(&root);
        if resolved != f.root && previous.folders.iter().any(|p| p.root == f.root) {
            return Err("Folder changed. Remove it and select it again.".into());
        }
        f.root = resolved;
        validate_selected(f, &root)?;
    }
    Ok(())
}

fn validate_selected(f: &ProjectFolder, root: &Path) -> Result<(), String> {
    if let Some(guide) = &f.instructions
        && !contained(root, Path::new(guide)).is_some_and(|p| {
            p.is_file() && p.metadata().is_ok_and(|m| m.len() <= MAX_CONTEXT as u64)
        })
    {
        return Err(format!(
            "Choose an existing Markdown guide (up to 24 KiB) inside {}.",
            f.root
        ));
    }
    if let Some(dir) = &f.skills
        && !contained(root, Path::new(dir)).is_some_and(|p| p.is_dir() && p != root)
    {
        return Err(format!(
            "Choose an existing skills subdirectory inside {}.",
            f.root
        ));
    }
    Ok(())
}

/// Recheck saved targets at session start. Do not follow a replacement link out of the selected root.
pub fn validate_launch(spec: &ProjectContextSpec) -> Result<(), String> {
    validate_spec(spec)?;
    for f in spec.folders.iter().filter(|f| f.active()) {
        let path = Path::new(&f.root);
        let root = path.canonicalize().map_err(|_| {
            format!(
                "Additional folder unavailable: {}. Review project settings.",
                f.root
            )
        })?;
        if !root.is_dir() || eliv_core::config::normalize_path(&root) != f.root {
            return Err(format!(
                "Additional folder changed: {}. Choose it again in project settings.",
                f.root
            ));
        }
        validate_selected(f, &root)?;
    }
    Ok(())
}

/// Inspect one directory level. No skill bodies are sent to the settings view.
pub(crate) fn skill_files(dir: &Path) -> Vec<(PathBuf, String)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names = entries
        .take(MAX_ENTRIES)
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name())
        .collect::<Vec<_>>();
    names.sort();
    names
        .into_iter()
        .filter_map(|name| {
            let path = contained(dir, &PathBuf::from(name).join("SKILL.md"))?;
            Some((path.clone(), skill_label(&path)?))
        })
        .take(MAX_SKILLS)
        .collect()
}

pub fn inspect(spec: &ProjectContextSpec) -> Vec<FolderInfo> {
    let mut selected = HashSet::new();
    spec.folders
        .iter()
        .map(|f| {
            let mut info = FolderInfo {
                root: f.root.clone(),
                ..Default::default()
            };
            let Ok(root) = Path::new(&f.root).canonicalize() else {
                info.warnings
                    .push("Folder unavailable. Check the path or remove it.".into());
                return info;
            };
            if !root.is_dir() || eliv_core::config::normalize_path(&root) != f.root {
                info.warnings
                    .push("Folder changed. Remove it and select it again.".into());
                return info;
            }
            if let Err(error) = validate_selected(f, &root) {
                info.warnings.push(error);
            }
            let mut seen = HashSet::new();
            for name in f
                .instructions
                .as_deref()
                .into_iter()
                .chain(GUIDES.iter().copied())
            {
                if let Some(path) = contained(&root, Path::new(name))
                    && path.is_file()
                    && seen.insert(path)
                {
                    info.guides.push(name.to_string());
                }
            }
            for name in f
                .skills
                .as_deref()
                .into_iter()
                .chain(SKILLS.iter().copied())
            {
                let Some(dir) = contained(&root, Path::new(name)) else {
                    continue;
                };
                if !dir.is_dir() || dir == root || !seen.insert(dir.clone()) {
                    continue;
                }
                let files = skill_files(&dir);
                if f.skills.as_deref() == Some(name) {
                    for (_, label) in &files {
                        let id = label.split(" — ").next().unwrap_or(label).to_lowercase();
                        if !selected.insert(id.clone()) {
                            info.warnings.push(format!("Repeated skill name: {id}"));
                        }
                    }
                    if files.is_empty() {
                        info.warnings.push("No usable SKILL.md files found.".into());
                    }
                }
                info.skills.push(SkillDirectory {
                    path: name.to_owned(),
                    count: files.len(),
                });
            }
            info
        })
        .collect()
}
