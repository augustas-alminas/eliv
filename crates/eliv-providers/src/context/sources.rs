//! Shared project guides and skill listings. Only the dedicated hook process
//! reads the selected files. Only paths travel in the launch environment.
use eliv_core::ContextSource;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub(super) const MAX_CONTEXT: usize = 24 * 1024;
pub(super) const MAX_SKILLS: usize = 64;
pub(super) const MAX_ENTRIES: usize = 256;

pub fn validate(sources: &[ContextSource]) -> Result<(), String> {
    if sources.len() > 8 {
        return Err("Choose up to 8 project context folders".into());
    }
    let mut roots = HashSet::new();
    for source in sources {
        let root = Path::new(&source.root);
        if !root.is_absolute() || !valid_text(&source.root) {
            return Err("Choose an absolute project context folder".into());
        }
        if !roots.insert(root) {
            return Err("Each project context folder can appear only once".into());
        }
        if source.guide.is_none() && source.skills.is_none() {
            return Err("Choose a guide or skills directory for each folder".into());
        }
        for part in source.guide.iter().chain(&source.skills) {
            if !valid_text(part)
                || part.contains(':')
                || Path::new(part)
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
            {
                return Err("Use relative paths inside the selected context folder".into());
            }
        }
        if let Some(guide) = &source.guide
            && !guide.to_ascii_lowercase().ends_with(".md")
        {
            return Err("The guide must be a Markdown (.md) file".into());
        }
    }
    Ok(())
}

pub(super) fn valid_text(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control)
}

// Present ordinary drive paths instead of Windows' verbatim canonical paths.
fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

pub(super) fn contained(root: &Path, part: &Path) -> Option<PathBuf> {
    let resolved = root.join(part).canonicalize().ok()?;
    resolved.starts_with(root).then_some(resolved)
}

fn read_file(path: &Path, limit: usize) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return None;
    }
    let mut text = String::new();
    File::open(path)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= limit && !text.contains('\0')).then_some(text)
}

// Display conventional frontmatter only. Never copy skill bodies into session context.
pub(super) fn skill_label(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let mut buf = Vec::new();
    File::open(path)
        .ok()?
        .take(8192)
        .read_to_end(&mut buf)
        .ok()?;
    let text = String::from_utf8_lossy(&buf);
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut name = None;
    let mut description = String::new();
    let mut folded = false;
    for line in lines {
        if line.trim_end() == "---" {
            return Some(
                format!("{} — {}", name?, description.trim())
                    .chars()
                    .take(320)
                    .collect(),
            );
        }
        if folded && line.starts_with(' ') {
            description.push(' ');
            description.push_str(line.trim());
            continue;
        }
        folded = false;
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim().trim_matches(['"', '\'']);
        match key {
            "name" if valid_text(value) => name = Some(value),
            "description" if value.starts_with(['>', '|']) => folded = true,
            "description" => description = value.into(),
            _ => {}
        }
    }
    None
}

#[derive(Default)]
struct Context {
    text: String,
    seen: HashSet<PathBuf>,
    skipped: usize,
    skills: usize,
}

impl Context {
    fn append(&mut self, part: &str) -> bool {
        if self.text.len() + part.len() > MAX_CONTEXT {
            return false;
        }
        self.text.push_str(part);
        true
    }

    fn guide(&mut self, root: &Path, file: &str) {
        let Some(path) = contained(root, Path::new(file)) else {
            self.skipped += 1;
            return;
        };
        if !self.seen.insert(path.clone()) {
            return;
        }
        let label = display_path(&root.join(file));
        if let Some(body) = read_file(&path, MAX_CONTEXT)
            && !body.trim().is_empty()
            && self.append(&format!(
                "Project guide from {}\n{}\n\n",
                label,
                body.trim()
            ))
        {
            return;
        }
        self.skipped += 1;
    }

    fn list(&mut self, root: &Path, dir: &str) {
        let Some(folder) = contained(root, Path::new(dir)) else {
            self.skipped += 1;
            return;
        };
        let Ok(entries) = fs::read_dir(&folder) else {
            self.skipped += 1;
            return;
        };
        let mut names = Vec::new();
        for (idx, entry) in entries.enumerate() {
            if idx >= MAX_ENTRIES {
                self.skipped += 1;
                break;
            }
            let Ok(entry) = entry else { continue };
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                names.push(entry.file_name());
            }
        }
        names.sort();
        let count = self.skills;
        for name in names {
            if self.skills >= MAX_SKILLS {
                self.skipped += 1;
                break;
            }
            let file = PathBuf::from(name).join("SKILL.md");
            let Some(path) = contained(&folder, &file) else {
                continue;
            };
            if !self.seen.insert(path.clone()) {
                continue;
            }
            let Some(label) = skill_label(&path) else {
                continue;
            };
            let location = root.join(dir).join(file);
            let row = format!(
                "Skill {label}\nRead {} when applicable.\n",
                display_path(&location)
            );
            if !self.append(&row) {
                self.skipped += 1;
                break;
            }
            self.skills += 1;
        }
        if self.skills == count {
            self.skipped += 1;
        }
    }
}

pub fn session_start(config: &str, payload: &Value) -> Value {
    if payload["hook_event_name"] != "SessionStart" || !payload["agent_id"].is_null() {
        return json!({});
    }
    let Ok(sources) = serde_json::from_str::<Vec<ContextSource>>(config) else {
        return json!({});
    };
    if validate(&sources).is_err() {
        return json!({});
    }
    let mut context = Context::default();
    let mut skill_dirs = vec![];
    for source in sources {
        let Ok(root) = Path::new(&source.root).canonicalize() else {
            context.skipped += 1;
            continue;
        };
        // Do not follow a root replaced with a symlink between launch and a later hook.
        if Path::new(&display_path(&root)) != Path::new(&source.root)
            && Path::new(&source.root)
                .symlink_metadata()
                .is_ok_and(|m| m.is_symlink())
        {
            context.skipped += 1;
            continue;
        }
        if let Some(guide) = source.guide {
            context.guide(&root, &guide);
        }
        if let Some(skills) = source.skills {
            skill_dirs.push((root, skills));
        }
    }
    // Keep a large skill listing from crowding out another folder's instructions.
    for (root, skills) in skill_dirs {
        context.list(&root, &skills);
    }
    let mut output = json!({});
    if !context.text.is_empty() {
        output["hookSpecificOutput"] = json!({
            "hookEventName": "SessionStart", "additionalContext": context.text
        });
    }
    if context.skipped != 0 {
        output["systemMessage"] = json!(
            "ELIV skipped some project context. Check the selected paths, skill frontmatter and size limits in project settings."
        );
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (PathBuf, ContextSource) {
        let dir = std::env::temp_dir().join(format!("context test {}", uuid::Uuid::new_v4()));
        fs::create_dir_all(dir.join("library/demo")).unwrap();
        fs::write(dir.join("Guide.md"), "project rules").unwrap();
        fs::write(
            dir.join("library/demo/SKILL.md"),
            "---\r\nname: 'demo'\r\ndescription: >-\r\n  quick\r\n  check\r\n---\r\nprivate body",
        )
        .unwrap();
        let source = ContextSource {
            root: dir.to_str().unwrap().into(),
            guide: Some("Guide.md".into()),
            skills: Some("library".into()),
        };
        (dir, source)
    }

    fn render(source: &ContextSource) -> Value {
        session_start(
            &json!([source]).to_string(),
            &json!({
                "hook_event_name":"SessionStart", "source":"startup"
            }),
        )
    }

    #[test]
    fn only_selected_files_are_loaded_and_skills_are_lazy() {
        let (dir, mut src) = sample();
        let both = render(&src);
        let text = both["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert!(text.contains("project rules") && text.contains("demo — quick check"));
        assert!(text.contains("SKILL.md") && !text.contains("private body"));
        assert!(both.get("systemMessage").is_none());
        src.guide = None;
        let skills = render(&src).to_string();
        assert!(!skills.contains("project rules") && skills.contains("quick check"));
        src.skills = None;
        src.guide = Some("Guide.md".into());
        let guide = render(&src).to_string();
        assert!(guide.contains("project rules") && !guide.contains("quick check"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn multiple_sources_keep_guides_first_and_bound_the_total_on_compaction() {
        let (a, first) = sample();
        let (b, second) = sample();
        fs::write(b.join("Guide.md"), "other guide").unwrap();
        let config = json!([first, second]).to_string();
        let event = json!({"hook_event_name":"SessionStart","source":"compact"});
        let output = session_start(&config, &event);
        let text = output["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert!(text.find("other guide").unwrap() < text.find("Skill demo").unwrap());
        assert_eq!(text.matches("Skill demo").count(), 2);
        for folder in [&a, &b] {
            fs::write(folder.join("Guide.md"), "y".repeat(MAX_CONTEXT / 2 + 1)).unwrap();
        }
        let output = session_start(&config, &event);
        let text = output["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert!(text.len() <= MAX_CONTEXT);
        assert!(output["systemMessage"].is_string());
        fs::remove_dir_all(a).unwrap();
        fs::remove_dir_all(b).unwrap();
    }

    #[test]
    fn missing_or_large_guides_warn_without_blocking_skills() {
        let (dir, src) = sample();
        fs::write(dir.join("Guide.md"), "x".repeat(MAX_CONTEXT + 1)).unwrap();
        for _ in 0..2 {
            let out = render(&src);
            assert!(out["systemMessage"].is_string());
            let text = out["hookSpecificOutput"]["additionalContext"]
                .as_str()
                .unwrap();
            assert!(text.contains("demo") && text.len() < MAX_CONTEXT);
            let _ = fs::remove_file(dir.join("Guide.md"));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_unselected_sources_subagents_and_invalid_paths() {
        let (dir, mut source) = sample();
        for event in [
            json!({"hook_event_name":"Stop"}),
            json!({"hook_event_name":"SessionStart","agent_id":"child"}),
            json!(null),
        ] {
            assert_eq!(
                session_start(&json!([source]).to_string(), &event),
                json!({})
            );
        }
        assert!(validate(&vec![source.clone(); 9]).is_err());
        assert!(validate(&[source.clone(), source.clone()]).is_err());
        for path in [
            "../Guide.md",
            "library/../Guide.md",
            "foo.txt",
            "a\nb.md",
            "",
        ] {
            source.guide = Some(path.into());
            assert!(validate(&[source.clone()]).is_err());
            assert_eq!(render(&source), json!({}));
        }
        source.guide = None;
        source.skills = None;
        assert!(validate(&[source]).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_cannot_lead_outside_selected_directories() {
        let (dir, mut src) = sample();
        let (outside, _) = sample();
        std::os::unix::fs::symlink(outside.join("Guide.md"), dir.join("link.md")).unwrap();
        std::os::unix::fs::symlink(outside.join("library"), dir.join("links")).unwrap();
        src.guide = Some("link.md".into());
        src.skills = Some("links".into());
        let out = render(&src);
        assert!(out["systemMessage"].is_string());
        assert!(out.get("hookSpecificOutput").is_none());
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }
}
