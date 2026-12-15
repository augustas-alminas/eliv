//! Project launch arguments and environment (`docs/providers.md` §1.2) across every provider and launch kind: they
//! follow the profile's own arguments and precede any `--` prompt separator; the project env sits over the profile's.

use crate::claude::ClaudeProvider;
use crate::{SessionContext, batch_shim_unsafe_char, provider_for};
use eliv_core::config::ProfileConfig;
use eliv_core::types::{HarnessKind, SessionKind, SessionRecord, SessionStatus, TitleSource};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const SHARED: &str = r"C:\shared\docs";

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn profile(harness: HarnessKind) -> ProfileConfig {
    let mut profile = ProfileConfig::starter_for(harness);
    profile.interactive_args = strings(&["--verbose"]);
    profile.delegate_args = strings(&["--permission-mode", "acceptEdits"]);
    profile.env = BTreeMap::from([
        ("SHARED_TOKEN".to_string(), "profile".to_string()),
        ("PROFILE_ONLY".to_string(), "kept".to_string()),
    ]);
    profile
}

/// A fresh data dir without hook files and no `eliv` binary, so no `--settings` / `--extension` appear.
fn data_dir() -> PathBuf {
    std::env::temp_dir().join(format!("eliv-proj-args-{}", uuid::Uuid::new_v4()))
}

fn ctx<'a>(dir: &'a Path, args: &'a [String], env: &'a BTreeMap<String, String>) -> SessionContext<'a> {
    SessionContext {
        session_id: "s1",
        project_id: "p1",
        profile_name: "test",
        cwd: dir,
        eliv_url: "http://127.0.0.1:7420",
        data_dir: dir,
        eliv_exe: None,
        project_args: args,
        project_env: env,
        attachment_dir: None,
    }
}

fn session(harness: HarnessKind, native: Option<&str>, transcript: Option<&str>) -> SessionRecord {
    SessionRecord {
        id: "s1".to_string(),
        project_id: "p1".to_string(),
        profile_name: "test".to_string(),
        harness,
        kind: SessionKind::Interactive,
        parent_session_id: None,
        title: "t".to_string(),
        title_source: TitleSource::Auto,
        status: SessionStatus::Idle,
        cwd: ".".to_string(),
        git_branch: None,
        git_dirty_files: None,
        git_insertions: None,
        git_deletions: None,
        native_session_id: native.map(str::to_string),
        transcript_path: transcript.map(str::to_string),
        exit_code: None,
        error_message: None,
        created_at: 0,
        updated_at: 0,
        last_activity_at: 0,
        settled_at: None,
    }
}

fn tail(args: &[String], n: usize) -> Vec<&str> {
    args[args.len() - n..].iter().map(String::as_str).collect()
}

#[test]
fn claude_puts_project_args_after_the_profile_and_before_the_prompt() {
    let claude = provider_for(HarnessKind::Claude);
    let profile = profile(HarnessKind::Claude);
    let dir = data_dir();
    let args = strings(&["--add-dir", SHARED]);
    let env = BTreeMap::new();
    let ctx = ctx(&dir, &args, &env);

    let bare = claude.build_interactive_spec(&profile, &ctx, None);
    assert_eq!(tail(&bare.args, 3), ["--verbose", "--add-dir", SHARED]);

    // `--add-dir` is variadic: the prompt must stay behind `--`.
    let prompted = claude.build_interactive_spec(&profile, &ctx, Some("- review this"));
    assert_eq!(tail(&prompted.args, 5), ["--verbose", "--add-dir", SHARED, "--", "- review this"]);

    let resumed = claude.build_resume_spec(&profile, &session(HarnessKind::Claude, Some("abc"), None), &ctx);
    assert_eq!(resumed.args, ["--resume", "abc", "--verbose", "--add-dir", SHARED]);

    let child = claude.build_delegate_spec(&profile, &ctx, "do the work", None, None, 1);
    assert_eq!(
        tail(&child.args, 6),
        ["--permission-mode", "acceptEdits", "--add-dir", SHARED, "--", "do the work"]
    );
    assert!(!child.args.iter().any(|a| a == "--verbose"), "children keep interactive args out");

    let record = session(HarnessKind::Claude, Some("abc"), None);
    let followup = claude.build_delegate_resume_spec(&profile, &record, &ctx, Some("next"), 1);
    assert_eq!(
        followup.args,
        ["--resume", "abc", "--permission-mode", "acceptEdits", "--add-dir", SHARED, "--", "next"]
    );
    let quiet = claude.build_delegate_resume_spec(&profile, &record, &ctx, None, 1);
    assert_eq!(tail(&quiet.args, 2), ["--add-dir", SHARED]);
}

#[test]
fn agy_puts_project_args_after_the_profile_args() {
    let agy = provider_for(HarnessKind::Agy);
    let profile = profile(HarnessKind::Agy);
    let dir = data_dir();
    let args = strings(&["--add-dir", SHARED]);
    let env = BTreeMap::new();
    let ctx = ctx(&dir, &args, &env);

    let prompted = agy.build_interactive_spec(&profile, &ctx, Some("fix it"));
    assert_eq!(prompted.args, ["--prompt-interactive=fix it", "--verbose", "--add-dir", SHARED]);

    let resumed = agy.build_resume_spec(&profile, &session(HarnessKind::Agy, Some("conv-1"), None), &ctx);
    assert_eq!(resumed.args, ["--conversation", "conv-1", "--verbose", "--add-dir", SHARED]);

    let child = agy.build_delegate_spec(&profile, &ctx, "task", None, None, 1);
    assert_eq!(child.args, ["-i", "task", "--permission-mode", "acceptEdits", "--add-dir", SHARED]);

    let record = session(HarnessKind::Agy, Some("conv-1"), None);
    let child_resume = agy.build_delegate_resume_spec(&profile, &record, &ctx, None, 1);
    assert_eq!(tail(&child_resume.args, 2), ["--add-dir", SHARED]);
}

#[test]
fn pi_puts_project_args_last_on_every_launch() {
    let pi = provider_for(HarnessKind::Pi);
    let profile = profile(HarnessKind::Pi);
    let dir = data_dir();
    let agents = format!(r"{SHARED}\AGENTS.md");
    let skills = format!(r"{SHARED}\skills");
    let args = strings(&["--append-system-prompt", &agents, "--skill", &skills]);
    let env = BTreeMap::new();
    let ctx = ctx(&dir, &args, &env);
    let project_tail = ["--append-system-prompt", agents.as_str(), "--skill", skills.as_str()];

    let fresh = pi.build_interactive_spec(&profile, &ctx, Some("pulled, not an argument"));
    assert_eq!(fresh.args[0], "--session-id");
    assert_eq!(tail(&fresh.args, 5), [&["--verbose"][..], &project_tail].concat());
    assert!(!fresh.args.iter().any(|a| a.contains("pulled")));

    let record = session(HarnessKind::Pi, Some("pi-1"), Some("/sessions/pi-1.jsonl"));
    let resumed = pi.build_resume_spec(&profile, &record, &ctx);
    assert_eq!(
        resumed.args,
        [&["--session", "/sessions/pi-1.jsonl", "--verbose"][..], &project_tail].concat()
    );

    let child = pi.build_delegate_spec(&profile, &ctx, "pulled from the inbox", None, None, 1);
    assert_eq!(tail(&child.args, 6), [&["--permission-mode", "acceptEdits"][..], &project_tail].concat());

    // A delegated resume keeps both profile lists, as before, with the project's after them, once.
    let child_resume = pi.build_delegate_resume_spec(&profile, &record, &ctx, None, 1);
    assert_eq!(
        child_resume.args,
        [
            &["--session", "/sessions/pi-1.jsonl", "--verbose", "--permission-mode", "acceptEdits"][..],
            &project_tail
        ]
        .concat()
    );
}

#[test]
fn a_shell_takes_the_project_env_but_no_project_args() {
    let shell = provider_for(HarnessKind::Shell);
    let profile = profile(HarnessKind::Shell);
    let dir = data_dir();
    let args = strings(&["--add-dir", SHARED]);
    let env = BTreeMap::from([("PROJECT_VAR".to_string(), "1".to_string())]);
    let ctx = ctx(&dir, &args, &env);

    let spec = shell.build_interactive_spec(&profile, &ctx, None);
    assert_eq!(spec.args, ["--verbose"]);
    assert_eq!(spec.env.get("PROJECT_VAR").map(String::as_str), Some("1"));
    let resumed = shell.build_resume_spec(&profile, &session(HarnessKind::Shell, None, None), &ctx);
    assert_eq!(resumed.args, ["--verbose"]);
}

#[test]
fn project_env_layers_over_the_profile_and_under_eliv_variables() {
    let dir = data_dir();
    let env = BTreeMap::from([
        ("SHARED_TOKEN".to_string(), "project".to_string()),
        ("NOTES".to_string(), "~/shared-notes".to_string()),
        // The API refuses ELIV_* keys; even if one got through, ELIV's own value wins.
        ("ELIV_SESSION_ID".to_string(), "spoofed".to_string()),
    ]);
    let ctx = ctx(&dir, &[], &env);
    for harness in [HarnessKind::Claude, HarnessKind::Codex, HarnessKind::Agy, HarnessKind::Pi, HarnessKind::Shell] {
        let spec = provider_for(harness).build_interactive_spec(&profile(harness), &ctx, None);
        assert_eq!(spec.env["SHARED_TOKEN"], "project", "{harness:?}");
        assert_eq!(spec.env["PROFILE_ONLY"], "kept", "{harness:?}");
        assert_eq!(spec.env["ELIV_SESSION_ID"], "s1", "{harness:?}");
        assert!(!spec.env["NOTES"].starts_with('~'), "values get `~` expanded like profile env");
    }

    let child = provider_for(HarnessKind::Pi).build_delegate_spec(&profile(HarnessKind::Pi), &ctx, "x", None, None, 2);
    assert_eq!(child.env["SHARED_TOKEN"], "project");
    assert_eq!(child.env["ELIV_DELEGATED"], "1");
    assert_eq!(child.env["ELIV_DELEGATION_DEPTH"], "2");
}

#[test]
fn shim_unsafe_characters_are_the_ones_cmd_reads_as_syntax() {
    for safe in ["--add-dir", SHARED, "/work/shared-docs", r"C:\shared docs\notes", "--model=opus", "a,b;c=d"] {
        assert_eq!(batch_shim_unsafe_char(safe), None, "{safe}");
    }
    for (arg, bad) in [
        (r"C:\R&D\docs", '&'),
        ("%USERPROFILE%", '%'),
        ("hi!", '!'),
        ("a^b", '^'),
        ("a|b", '|'),
        ("a<b", '<'),
        ("a>b", '>'),
        (r"C:\docs (old)", '('),
        ("say \"hi\"", '"'),
        ("line\nbreak", '\n'),
    ] {
        assert_eq!(batch_shim_unsafe_char(arg), Some(bad), "{arg}");
    }
}

#[test]
fn claude_merges_shared_access_with_attachments_in_one_session_file() {
    let dir = data_dir();
    let shared = dir.join("docs").to_string_lossy().into_owned();
    let dirs = serde_json::to_string(&[&shared]).unwrap();
    let env = BTreeMap::from([(crate::claude::DIRECTORIES_KEY.to_owned(), dirs)]);
    let mut ctx = ctx(&dir, &[], &env);
    let provider = provider_for(HarnessKind::Claude);
    let profile = profile(HarnessKind::Claude);
    let exe = dir.join("eliv");
    ctx.eliv_exe = Some(&exe);
    let read = |id: &str| {
        let path = ClaudeProvider::attachment_settings_path(&dir, id);
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(path).unwrap()).unwrap()
    };
    let spec = provider.build_interactive_spec(&profile, &ctx, None);
    assert_eq!(spec.args.iter().filter(|a| *a == "--settings").count(), 1);
    assert_eq!(
        read("s1")["permissions"]["additionalDirectories"],
        serde_json::json!([shared])
    );
    let attachment = dir.join("attachments/d1");
    ctx.attachment_dir = Some(&attachment);
    let resumed = provider.build_resume_spec(
        &profile,
        &session(HarnessKind::Claude, Some("id"), None),
        &ctx,
    );
    assert_eq!(
        resumed.args.iter().filter(|a| *a == "--settings").count(),
        1
    );
    let settings = read("d1");
    assert!(settings["hooks"]["SessionStart"].is_array());
    assert_eq!(
        settings["permissions"]["additionalDirectories"],
        serde_json::json!([shared, attachment])
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_attachment_folder_goes_in_claude_settings_and_after_agy_project_args() {
    let dir = data_dir();
    let attachments = dir.join("attachments").join("d1");
    let args = strings(&["--add-dir", SHARED]);
    let env = BTreeMap::new();
    let mut ctx = ctx(&dir, &args, &env);
    ctx.attachment_dir = Some(&attachments);
    let folder = attachments.to_str().expect("utf-8");

    // Claude: no `--add-dir` (interactive Claude asks to trust every new one); the one `--settings` lists the folder.
    let claude = provider_for(HarnessKind::Claude);
    let claude_profile = profile(HarnessKind::Claude);
    let settings = ClaudeProvider::attachment_settings_path(&dir, "d1");
    let settings_arg = settings.to_str().expect("utf-8");
    let prompted = claude.build_interactive_spec(&claude_profile, &ctx, Some("look"));
    assert_eq!(prompted.args[2..4], ["--settings", settings_arg]);
    assert_eq!(prompted.args.iter().filter(|a| *a == "--settings").count(), 1);
    assert_eq!(tail(&prompted.args, 4), ["--add-dir", SHARED, "--", "look"]);
    assert!(!prompted.args.iter().any(|a| a == folder));
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings).expect("settings file")).expect("json");
    assert_eq!(written["permissions"]["additionalDirectories"], serde_json::json!([folder]));
    let resumed = claude.build_resume_spec(&claude_profile, &session(HarnessKind::Claude, Some("abc"), None), &ctx);
    assert!(resumed.args.windows(2).any(|w| w[0] == "--settings" && w[1] == settings_arg));
    assert!(!resumed.args.iter().any(|a| a == folder));
    let child = claude.build_delegate_spec(&claude_profile, &ctx, "task", None, None, 1);
    assert!(!child.args.iter().any(|a| a == folder || a == settings_arg), "a delegated child has no draft");

    let agy = provider_for(HarnessKind::Agy);
    let agy_profile = profile(HarnessKind::Agy);
    let prompted = agy.build_interactive_spec(&agy_profile, &ctx, Some("look"));
    assert_eq!(tail(&prompted.args, 4), ["--add-dir", SHARED, "--add-dir", folder]);
    let resumed = agy.build_resume_spec(&agy_profile, &session(HarnessKind::Agy, Some("conv-1"), None), &ctx);
    assert_eq!(tail(&resumed.args, 2), ["--add-dir", folder]);

    let pi = provider_for(HarnessKind::Pi);
    let spec = pi.build_interactive_spec(&profile(HarnessKind::Pi), &ctx, Some("look"));
    assert!(!spec.args.iter().any(|a| a == folder), "pi reads absolute paths without a flag");

    let bad = dir.join("attachments").join("bad.name");
    ctx.attachment_dir = Some(&bad);
    let skipped = claude.build_interactive_spec(&claude_profile, &ctx, Some("look"));
    assert!(!skipped.args.iter().any(|a| a.contains("bad.name")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn codex_starts_and_resumes_with_native_arguments_only() {
    let kind = HarnessKind::Codex;
    let provider = provider_for(kind);
    let mut profile = ProfileConfig::starter_for(kind);
    profile.model = Some("gpt-5.4".into());
    profile.effort = Some("high".into());
    profile.interactive_args = strings(&["--profile", "work"]);
    let dir = data_dir();
    let args = strings(&["--sandbox", "read-only"]);
    let env = BTreeMap::new();
    let mut launch = ctx(&dir, &args, &env);
    launch.attachment_dir = Some(&dir);
    let text = "--help\n\"quoted\" & more";
    let first = provider.build_interactive_spec(&profile, &launch, Some(text));
    assert_eq!(tail(&first.args, 2), ["--", text]);
    assert!(first.args.windows(4).any(|a| a == ["--profile", "work", "--sandbox", "read-only"]));
    assert!(
        !first.args.iter().any(|a| a == "--add-dir"),
        "codex reads attachment paths from the prompt without --add-dir"
    );
    assert!(first.args.contains(&"model_reasoning_effort=\"high\"".to_string()));
    assert!(first.env_remove.iter().any(|k| k == "CODEX_THREAD_ID"));
    assert!(!first.env_remove.iter().any(|k| k == "CODEX_HOME"));
    assert!(provider.capabilities().supports_delegation);
    let resume = provider.build_resume_spec(&profile, &session(kind, Some("thread"), None), &launch);
    assert_eq!(resume.args[0], "resume");
    assert_eq!(tail(&resume.args, 2), ["--", "thread"]);
    assert_eq!(resume.assigned_native_id.as_deref(), Some("thread"));
    for spec in [&first, &resume] {
        assert!(spec.args.windows(2).any(|a| a == ["-c", "tui.mouse_scroll_speed=3"]));
    }
    let custom = strings(&["--config=tui.mouse_scroll_speed=1.5"]);
    let custom_ctx = ctx(&dir, &custom, &env);
    let explicit = provider.build_interactive_spec(&profile, &custom_ctx, None);
    assert!(explicit.args.contains(&custom[0]));
    assert!(!explicit.args.contains(&"tui.mouse_scroll_speed=3".to_string()));
    assert_eq!(provider.build_update_spec(&profile, &dir).unwrap().1, "codex update");
    assert_eq!(provider.parse_version("codex-cli 0.177.3", "").as_deref(), Some("0.177.3"));

    // User-configured --add-dir automatically pairs with -s workspace-write when no sandbox is specified.
    let add_dir_args = strings(&["--add-dir", SHARED]);
    let add_dir_ctx = ctx(&dir, &add_dir_args, &env);
    let with_add_dir = provider.build_interactive_spec(&profile, &add_dir_ctx, None);
    assert!(
        with_add_dir.args.windows(6).any(|a| a == ["-s", "workspace-write", "--profile", "work", "--add-dir", SHARED]),
        "got {:?}",
        with_add_dir.args
    );
    // An explicit sandbox flag (even read-only or danger-full-access) is respected verbatim.
    let explicit_args = strings(&["--sandbox", "danger-full-access", "--add-dir", SHARED]);
    let explicit_ctx = ctx(&dir, &explicit_args, &env);
    let with_explicit = provider.build_interactive_spec(&profile, &explicit_ctx, None);
    assert!(!with_explicit.args.iter().any(|a| a == "workspace-write"));
}

#[test]
fn codex_child_uses_scoped_hooks_and_native_resume_for_followups() {
    let kind = HarnessKind::Codex;
    let mut profile = profile(kind);
    profile.allow_delegation = Some(true);
    profile.delegate_args = strings(&["--sandbox", "read-only"]);
    let dir = data_dir();
    let exe = dir.join("ELIV Tools").join("eliv.exe");
    let env = BTreeMap::new();
    let args = strings(&["--profile", "project"]);
    let mut launch = ctx(&dir, &args, &env);
    launch.eliv_exe = Some(&exe);
    let provider = provider_for(kind);
    let prompt = "--literal & \"quoted\"\nnext";
    let child = provider.build_delegate_spec(&profile, &launch, prompt, Some("gpt-5.4"), Some("high"), 2);
    assert_eq!(tail(&child.args, 2), ["--", prompt]);
    assert_eq!(child.env["ELIV_DELEGATION_DEPTH"], "2");
    assert_eq!(child.env["ELIV_DELEGATED"], "1");
    assert!(child.args.windows(4).any(|a| a == ["--sandbox", "read-only", "--profile", "project"]));
    assert!(!child.args.contains(&"--verbose".to_owned()));
    assert!(child.args.iter().any(|s| s == "gpt-5.4"));
    assert!(child.args.iter().any(|s| s == "model_reasoning_effort=\"high\""));
    let resume = provider.build_delegate_resume_spec(&profile, &session(kind, Some("thread"), None), &launch, Some(prompt), 2);
    assert_eq!(resume.args[0], "resume");
    assert_eq!(tail(&resume.args, 3), ["--", "thread", prompt]);
    for spec in [child, resume] {
        for event in ["PostToolUse", "Stop", "UserPromptSubmit", "Interrupt"] {
            let hook = spec.args.iter().find(|s| s.starts_with(&format!("hooks.{event}="))).unwrap();
            assert!(hook.contains("ELIV Tools") && hook.contains(&format!("hook codex {event}")));
            assert!(!hook.contains(prompt));
        }
        assert!(!spec.args.iter().any(|s| s.contains("bypass-hook-trust")));
    }
    let interactive = provider.build_interactive_spec(&profile, &launch, Some(prompt));
    assert!(!interactive.args.iter().any(|s| s.starts_with("hooks.")));
}
