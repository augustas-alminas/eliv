use super::*;
use crate::provider_for;
use eliv_core::{HarnessKind::*, ProjectContextSpec};
use std::{fs, path::PathBuf};

struct Sample(PathBuf);

impl Sample {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("context {}", uuid::Uuid::new_v4()));
        fs::create_dir_all(dir.join(".agents/skills/demo")).unwrap();
        fs::write(dir.join("AGENTS.md"), "private guide").unwrap();
        fs::write(dir.join("CLAUDE.md"), "other guide").unwrap();
        fs::write(
            dir.join(".agents/skills/demo/SKILL.md"),
            "---\nname: demo\ndescription: sample\n---\nprivate body",
        )
        .unwrap();
        Self(dir)
    }
    fn folder(&self) -> ProjectFolder {
        ProjectFolder {
            root: eliv_core::config::normalize_path(&self.0),
            instructions: Some("AGENTS.md".into()),
            skills: Some(".agents/skills".into()),
            ..Default::default()
        }
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn request(folders: &[ProjectFolder]) -> Request<'_> {
    Request {
        folders,
        args: &[],
        env: &[],
        legacy: &[],
        exe: Some(Path::new("eliv")),
    }
}

#[test]
fn discovery_is_bounded_to_the_selected_folder_and_rechecks_at_launch() {
    let sample = Sample::new();
    let mut spec = ProjectContextSpec {
        folders: vec![sample.folder()],
    };
    let prev = ProjectContextSpec::default();
    let primary = sample.0.parent().unwrap().to_str().unwrap();
    discovery::normalize(&mut spec, primary, &prev).unwrap();
    let info = discovery::inspect(&spec);
    assert_eq!(info[0].guides, ["AGENTS.md", "CLAUDE.md"]);
    assert_eq!(info[0].skills[0].count, 1);
    assert!(!serde_json::to_string(&info).unwrap().contains("private"));
    assert!(discovery::normalize(&mut spec, &sample.folder().root, &prev).is_err());
    let mut other = sample.folder();
    other.root.push_str("/.");
    spec.folders.push(other);
    assert!(discovery::normalize(&mut spec, primary, &prev).is_err());
    spec.folders.pop();
    fs::remove_file(sample.0.join("AGENTS.md")).unwrap();
    assert!(discovery::validate_launch(&spec).is_err());
    spec.folders[0].instructions = Some("../outside.md".into());
    assert!(discovery::normalize(&mut spec, primary, &prev).is_err());
}

#[test]
fn context_alone_never_grants_access_or_puts_contents_in_arguments() {
    let sample = Sample::new();
    let folders = [sample.folder()];
    let r = request(&folders);
    for kind in [Claude, Codex, Agy, Pi, Shell] {
        let plan = provider_for(kind).plan_context(&r).unwrap();
        assert!(!plan.args.iter().any(|a| a.starts_with("--add-dir")));
        assert!(!plan.env.contains_key(crate::claude::DIRECTORIES_KEY));
        assert!(!format!("{:?}{:?}", plan.args, plan.env).contains("private"));
        match kind {
            Shell => assert!(plan.args.is_empty() && plan.env.is_empty()),
            Pi => {
                assert_eq!(plan.args[0], "--append-system-prompt");
                assert_eq!(plan.args[2], "--skill");
                assert!(plan.args[3].ends_with("SKILL.md"));
            }
            _ => {
                let key = if kind == Codex {
                    crate::codex::context::ENV_KEY
                } else {
                    ENV_KEY
                };
                let output = sources::session_start(
                    &plan.env[key],
                    &serde_json::json!({"hook_event_name":"SessionStart"}),
                )
                .to_string();
                assert!(output.contains("private guide") && output.contains("demo"));
                assert!(!output.contains("private body") && !output.contains("other guide"));
            }
        }
    }
}

#[test]
fn access_deduplicates_flags_and_does_not_enable_hooks() {
    let sample = Sample::new();
    let root = sample.folder().root;
    let folders = [ProjectFolder {
        root: root.clone(),
        access: FolderAccess::Workspace,
        ..Default::default()
    }];
    let r = request(&folders);
    for kind in [Codex, Agy] {
        let plan = provider_for(kind).plan_context(&r).unwrap();
        assert_eq!(plan.args, ["--add-dir", &root]);
        assert!(plan.env.is_empty());
    }
    assert!(
        provider_for(Claude)
            .plan_context(&r)
            .unwrap()
            .env
            .contains_key(crate::claude::DIRECTORIES_KEY)
    );
    for args in [
        vec![format!("--add-dir={root}")],
        vec!["--add-dir".into(), root.clone()],
    ] {
        let r = Request { args: &args, ..r };
        for kind in [Claude, Codex, Agy] {
            let plan = provider_for(kind).plan_context(&r).unwrap();
            assert!(plan.args.is_empty() && plan.env.is_empty());
        }
    }
}

#[test]
fn legacy_context_stays_local_to_codex_and_is_not_repeated() {
    let sample = Sample::new();
    let legacy = [source(&sample.folder()).unwrap()];
    let mut r = request(&[]);
    r.legacy = &legacy;
    for kind in [Claude, Agy, Pi, Shell] {
        let plan = provider_for(kind).plan_context(&r).unwrap();
        assert!(plan.env.is_empty() && plan.args.is_empty());
    }
    let folders = [sample.folder()];
    r.folders = &folders;
    let plan = provider_for(Codex).plan_context(&r).unwrap();
    assert_eq!(
        serde_json::from_str::<Vec<ContextSource>>(&plan.env[crate::codex::context::ENV_KEY])
            .unwrap(),
        legacy
    );
}

#[test]
fn claude_native_discovery_avoids_an_extra_copy_with_raw_flags() {
    let sample = Sample::new();
    let folders = [ProjectFolder {
        instructions: Some("CLAUDE.md".into()),
        skills: Some(".claude/skills".into()),
        ..sample.folder()
    }];
    let args = vec!["--add-dir".into(), folders[0].root.clone()];
    let key = "CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD".to_string();
    let project = BTreeMap::from([(key.clone(), "1".to_string())]);
    let profile = BTreeMap::from([(key, "0".to_string())]);
    let r = Request {
        args: &args,
        env: &[&project, &profile],
        ..request(&folders)
    };
    let plan = provider_for(Claude).plan_context(&r).unwrap();
    assert!(plan.env.is_empty());
    assert_eq!(plan.reports.len(), 3);
    let r = Request {
        env: &[&profile],
        ..r
    };
    let plan = provider_for(Claude).plan_context(&r).unwrap();
    assert!(plan.env[ENV_KEY].contains("CLAUDE.md"));
    assert!(!plan.env[ENV_KEY].contains(".claude/skills"));
}
