//! Optional Codex project guides and skill listings. Only the dedicated hook process
//! reads the selected files. Only paths travel in the launch environment.
use eliv_core::CodexContextSource;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub const ENV_KEY: &str = "ELIV_CODEX_CONTEXT";
const MAX_CONTEXT: usize = 24 * 1024;
const MAX_SKILLS: usize = 64;
const MAX_ENTRIES: usize = 256;

pub fn validate(sources: &[CodexContextSource]) -> Result<(), String> {
    if sources.len() > 8 {
        return Err("Choose up to 8 Codex context folders".into());
    }
    let mut roots = HashSet::new();
    for source in sources {
        let root = Path::new(&source.root);
        if !root.is_absolute() || !valid_text(&source.root) {
            return Err("Choose an absolute Codex context folder".into());
        }
        if !roots.insert(root) {
            return Err("Each Codex context folder can appear only once".into());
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
            return Err("The Codex guide must be a Markdown (.md) file".into());
        }
    }
    Ok(())
}

fn valid_text(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control)
}

fn conflicts(args: &[&str]) -> bool {
    let mut it = args.iter().copied();
    while let Some(arg) = it.next() {
        if arg == "--" {
            break;
        }
        if arg == "--disable=hooks" || (arg == "--disable" && it.next() == Some("hooks")) {
            return true;
        }
        let pair = match arg {
            "-c" | "--config" => it.next(),
            _ => arg
                .strip_prefix("--config=")
                .or_else(|| arg.strip_prefix("-c")),
        };
        if let Some((key, value)) = pair.and_then(|s| s.trim_start_matches('=').split_once('=')) {
            let key = key.trim().replace(['"', '\''], "");
            if matches!(key.as_str(), "hooks" | "hooks.SessionStart")
                || (key == "features.hooks" && value.trim() == "false")
            {
                return true;
            }
        }
    }
    false
}

pub fn configure(
    sources: &[CodexContextSource],
    profile_args: &[String],
    args: &mut Vec<String>,
    env: &mut BTreeMap<String, String>,
    exe: &Path,
) -> Result<(), String> {
    if sources.is_empty() {
        return Ok(());
    }
    validate(sources)?;
    let user_args: Vec<_> = profile_args
        .iter()
        .chain(args.iter())
        .map(String::as_str)
        .collect();
    if user_args.contains(&"--") {
        return Err(
            "Remove the -- separator from Codex launch flags to allow the context hook".into(),
        );
    }
    if conflicts(&user_args) {
        return Err("Codex extra context conflicts with a SessionStart override or disabled hooks. Remove the conflicting launch flag or clear extra context.".into());
    }
    let command = Value::String(format!(
        "{} hook codex SessionStart",
        super::delegation::hook_program(exe)
    ));
    // Bound the serialized context ourselves. Keep hook trust and feature settings native.
    let hook = format!(
        r#"hooks.SessionStart=[{{matcher="^(startup|resume|clear|compact|fork)$",hooks=[{{type="command",command={command},timeout=5,additionalContextLimit=0}}]}}]"#
    );
    args.extend(["-c".into(), hook]);
    env.insert(
        ENV_KEY.into(),
        serde_json::to_string(sources).map_err(|e| e.to_string())?,
    );
    Ok(())
}

// Present ordinary drive paths instead of Windows' verbatim canonical paths.
fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}");
    }
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

fn contained(root: &Path, part: &Path) -> Option<PathBuf> {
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
fn skill_label(path: &Path) -> Option<String> {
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
    let Ok(sources) = serde_json::from_str::<Vec<CodexContextSource>>(config) else {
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
            "ELIV skipped some Codex context. Check the selected paths, skill frontmatter and size limits in project settings."
        );
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (PathBuf, CodexContextSource) {
        let dir = std::env::temp_dir().join(format!("context test {}", uuid::Uuid::new_v4()));
        fs::create_dir_all(dir.join("library/demo")).unwrap();
        fs::write(dir.join("Guide.md"), "project rules").unwrap();
        fs::write(
            dir.join("library/demo/SKILL.md"),
            "---\r\nname: 'demo'\r\ndescription: >-\r\n  quick\r\n  check\r\n---\r\nprivate body",
        )
        .unwrap();
        let source = CodexContextSource {
            root: dir.to_str().unwrap().into(),
            guide: Some("Guide.md".into()),
            skills: Some("library".into()),
        };
        (dir, source)
    }

    fn render(source: &CodexContextSource) -> Value {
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

    #[test]
    fn respects_user_hook_flags() {
        for args in [
            vec!["-c", "hooks.SessionStart=[]"],
            vec!["--config=hooks.SessionStart=[]"],
            vec!["--disable", "hooks"],
            vec!["-cfeatures.hooks=false"],
            vec!["--config", "hooks={}"],
        ] {
            assert!(conflicts(&args));
        }
        assert!(!conflicts(&[
            "-c",
            "hooks.Stop=[]",
            "--",
            "--disable=hooks"
        ]));
    }
}
