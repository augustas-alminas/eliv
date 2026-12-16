use super::*;
use crate::provider_for;
use eliv_core::transcript::{TranscriptBlock, TranscriptRole};
use serde_json::json;
use std::fs;
use uuid::Uuid;

const ID: &str = "0199ed42-4238-7c3b-87a3-38ca8ccad111";

fn samples() -> Vec<String> {
    [
        json!({"type":"turn_context","payload":{"model":"gpt-5.4"}}),
        json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"injected instructions"}]}}),
        json!({"type":"event_msg","payload":{"type":"user_message","message":"Fix the tests"}}),
        json!({"type":"response_item","payload":{"type":"function_call","call_id":"c1","name":"exec_command","arguments":"{\"cmd\":\"cargo test\"}"}}),
        json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"c1","output":"Process exited with code 1\nfailure"}}),
        json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"Tests failed"}]}}),
        json!({"type":"event_msg","payload":{"type":"agent_message","message":"Tests failed"}}),
        json!({"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":100,"cached_input_tokens":70,"output_tokens":10,"reasoning_output_tokens":4},"total_token_usage":{"total_tokens":240}}}}),
        json!({"type":"compacted","payload":{"message":"Summary"}}),
        json!({"type":"event_msg","payload":{"type":"item_completed","item":{"type":"UserMessage","content":[{"type":"text","text":"Go on"}]}}}),
    ].into_iter().map(|v|v.to_string()).collect()
}

#[test]
fn rollout_turns_keep_search_positions_without_duplicates_or_instructions() {
    let mut lines = samples();
    lines.push(lines[7].clone());
    lines.push(json!({"type":"token_usage_record","payload":{"model":"gpt-5.4","usage":{"input_tokens":100,"output_tokens":10},"thread_token_usage":{"total_tokens":240}}}).to_string());
    lines.push("{bad".into());
    let doc = CodexProvider.parse_transcript_lines("eliv", None, &lines);
    assert_eq!(doc.total_items, 4);
    assert_eq!(doc.items[0].id, "codex-2");
    assert_eq!(doc.items[1].role, TranscriptRole::Assistant);
    assert_eq!(doc.items[1].blocks.len(), 3);
    assert!(
        matches!(&doc.items[1].blocks[0],TranscriptBlock::ToolCall{args,..} if args["cmd"]=="cargo test")
    );
    assert!(matches!(
        &doc.items[1].blocks[1],
        TranscriptBlock::ToolResult { is_error: true, .. }
    ));
    assert_eq!(doc.total_input_tokens, 100);
    assert_eq!(doc.total_cache_read_tokens, 70);
    assert_eq!(doc.total_output_tokens, 10);
    assert_eq!(doc.items[3].role, TranscriptRole::User);
    let tail = CodexProvider.parse_transcript_lines("eliv", None, &lines[7..9]);
    assert_eq!(tail.items[0].id, "codex-1");
    assert!(
        matches!(&tail.items[0].blocks[0],TranscriptBlock::Compaction{summary:Some(s),..} if s=="Summary")
    );
}

#[test]
fn compacted_tail_accepts_the_completion_without_duplicating_the_summary() {
    use eliv_core::{CompactionTail, compaction_tail};
    let completed = json!({"type":"event_msg","timestamp":"2026-12-12T12:01:00Z",
        "payload":{"type":"item_completed","item":{"type":"ContextCompaction"}}}).to_string();
    let mut lines = vec![samples()[8].clone(), samples()[7].clone(), completed.clone()];
    let parse = |lines: &[String]| CodexProvider.parse_transcript_lines("s", None, lines);
    let doc = parse(&lines);
    assert_eq!(doc.items.len(), 1);
    assert!(matches!(&doc.items[0].blocks[0],
        TranscriptBlock::Compaction { summary: Some(summary), .. } if summary == "Summary"));
    assert_eq!(compaction_tail(&parse(&lines[1..]).items), CompactionTail::Compacted {
        timestamp: Some("2026-12-12T12:01:00Z".into()),
    });
    let large = json!({"type":"compacted","payload":{"replacement_history":[
        {"image_url":format!("data:image/png;base64,{}", "A".repeat(300_000))}
    ]}}).to_string();
    lines[0] = large;
    assert!(matches!(compaction_tail(&parse(&lines).items), CompactionTail::Compacted { .. }));
    lines.push(samples()[9].clone());
    assert_eq!(compaction_tail(&parse(&lines).items), CompactionTail::Continued);
    assert!(parse(&[completed.replace("item_completed", "item_started")]).items.is_empty());
}

#[test]
fn usage_prefers_the_response_id_and_skips_the_matching_snapshot() {
    let record = json!({"type":"token_usage_record","payload":{
        "response_id":"resp_fixture","model":"gpt-5.4",
        "usage":{"input_tokens":100,"cached_input_tokens":30,"output_tokens":15,"reasoning_output_tokens":5},
        "thread_token_usage":{"total_tokens":115}
    }});
    let snapshot = json!({"type":"event_msg","payload":{"type":"token_count","info":{
        "last_token_usage":record["payload"]["usage"], "total_token_usage":{"total_tokens":115}
    }}});
    let lines = [record.to_string(), snapshot.to_string()];
    let events = CodexProvider.parse_usage_lines(&lines, 0, false, 0);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_key, "req:resp_fixture");
    assert_eq!(events[0].tokens.uncached_input, 70);
    assert_eq!(events[0].tokens.cache_read, 30);
    assert_eq!(events[0].tokens.output, 15);
}

#[test]
fn usage_survives_incremental_reads_and_repeated_rate_limit_events() {
    let lines = samples();
    let path = std::env::temp_dir().join(format!("eliv-{}.jsonl", Uuid::new_v4()));
    fs::write(&path, format!("{}\n", lines[..7].join("\n"))).unwrap();
    let mut file = fs::File::open(&path).unwrap();
    let offset = file.metadata().unwrap().len();
    let mut parser = UsageParser::resume(&mut file, offset).unwrap();
    let samples = parser.parse(&lines[7..], 7, false, 123);
    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].model, "gpt-5.4");
    assert_eq!(samples[0].tokens.uncached_input, 30);
    assert_eq!(samples[0].tokens.cache_read, 70);
    assert_eq!(samples[0].tokens.output, 10);
    assert!(parser.parse(&lines[7..], 10, false, 123).is_empty());
    fs::remove_file(path).unwrap();
}

#[test]
fn import_and_binding_require_matching_profile_project_and_unique_rollout() {
    let dir = std::env::temp_dir().join(format!("eliv-{}", Uuid::new_v4()));
    let day = dir.join("sessions/2026/12/12");
    fs::create_dir_all(&day).unwrap();
    let make = |id: &str| {
        let path = day.join(format!("rollout-2026-12-12T11-35-21-{id}.jsonl"));
        let meta = json!({"type":"session_meta","payload":{"id":id,"cwd":dir,"timestamp":"2026-12-12T10:35:21.000Z","git":{"branch":"main"}}});
        fs::write(&path, format!("{meta}\n{}\n", samples().join("\n"))).unwrap();
        path
    };
    let path = make(ID);
    let mut profile = ProfileConfig::starter_for(HarnessKind::Codex);
    let cwd = dir.to_string_lossy().into_owned();
    profile.env.insert("CODEX_HOME".into(), cwd.clone());
    let provider = provider_for(profile.harness);
    let mut query = ImportDiscoveryQuery {
        profile_name: "codex",
        project_root: &dir,
        include_other_dirs: false,
        limit: 10,
    };
    let entries = provider.discover_importable_sessions(&profile, &query);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].native_session_id, ID);
    assert_eq!(entries[0].git_branch.as_deref(), Some("main"));
    assert_eq!(entries[0].title, "Fix the tests");
    query.project_root = &day;
    assert!(
        provider
            .discover_importable_sessions(&profile, &query)
            .is_empty()
    );
    assert_eq!(provider.discover_usage_files(&profile)[0].path, path);
    let title = format!("{}...", &ID[..29]);
    assert!(thread_prefix("unrelated title").is_none());
    assert!(match_rollout(&dir, &title, "other").is_none());
    assert_eq!(match_rollout(&dir, &title, &cwd).unwrap().0, ID);
    make("0199ed42-4238-7c3b-87a3-38ca8ccad222");
    assert!(match_rollout(&dir, &title, &cwd).is_none());
    assert_eq!(match_rollout(&dir, ID, &cwd).unwrap().1, path);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn usage_index_groups_only_descendants_with_their_root_session() {
    let dir = std::env::temp_dir().join(format!("eliv-{}", Uuid::new_v4()));
    let day = dir.join("sessions/2026/12/12");
    fs::create_dir_all(&day).unwrap();
    let conn = rusqlite::Connection::open(dir.join("state_5.sqlite")).unwrap();
    conn.execute_batch(
        "CREATE TABLE threads(id TEXT,rollout_path TEXT,archived INTEGER);
        CREATE TABLE thread_spawn_edges(parent_thread_id TEXT,child_thread_id TEXT);",
    )
    .unwrap();
    let child = Uuid::new_v4().to_string();
    let grandchild = Uuid::new_v4().to_string();
    let unrelated = Uuid::new_v4().to_string();
    for (parent, id) in [
        (ID, &child),
        (child.as_str(), &grandchild),
        ("other", &unrelated),
    ] {
        let path = day.join(format!("rollout-2026-12-12T14-10-30-{id}.jsonl"));
        fs::write(&path, "{}\n").unwrap();
        conn.execute(
            "INSERT INTO threads VALUES(?1,?2,0)",
            [id.as_str(), path.to_str().unwrap()],
        )
        .unwrap();
        conn.execute("INSERT INTO thread_spawn_edges VALUES(?1,?2)", [parent, id])
            .unwrap();
    }
    let mut index = ChildIndex::default();
    let files = index.for_session(&dir, ID);
    assert_eq!(files.len(), 2);
    assert!(
        files
            .iter()
            .all(|f| f.is_subagent && f.native_session_id.as_deref() == Some(ID))
    );
    assert!(index.for_session(&dir, "unknown").is_empty());
    drop(conn);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn state_db_picks_highest_numeric_schema_and_populates_import_and_usage_titles() {
    let dir = std::env::temp_dir().join(format!("eliv-{}", Uuid::new_v4()));
    let day = dir.join("sessions/2026/12/12");
    fs::create_dir_all(&day).unwrap();
    // Stale state_5.sqlite should lose to state_10.sqlite (numeric order, not lexicographic).
    let old = rusqlite::Connection::open(dir.join("state_5.sqlite")).unwrap();
    old.execute_batch("CREATE TABLE threads(id TEXT,title TEXT);").unwrap();
    drop(old);

    let root_path = day.join(format!("rollout-2026-12-12T10-00-00-{ID}.jsonl"));
    // Rollout has no header content: import must still succeed via state_10.sqlite metadata without reading JSONL.
    fs::write(&root_path, "{}\n").unwrap();
    let sub_id = Uuid::new_v4().to_string();
    let sub_path = day.join(format!("rollout-2026-12-12T10-01-00-{sub_id}.jsonl"));
    fs::write(&sub_path, "{}\n").unwrap();

    let conn = rusqlite::Connection::open(dir.join("state_10.sqlite")).unwrap();
    conn.execute_batch(
        "CREATE TABLE threads(id TEXT, rollout_path TEXT, cwd TEXT, git_branch TEXT, name TEXT, title TEXT, \
         first_user_message TEXT, created_at INTEGER, created_at_ms INTEGER, archived INTEGER, source TEXT);
         CREATE TABLE thread_spawn_edges(parent_thread_id TEXT, child_thread_id TEXT);",
    )
    .unwrap();
    let cwd = dir.to_string_lossy().into_owned();
    conn.execute(
        "INSERT INTO threads VALUES(?1,?2,?3,'feat/test','Custom Name','Auto Title','First prompt',1700000000,1700000000123,0,'cli')",
        [ID, root_path.to_str().unwrap(), cwd.as_str()],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO threads VALUES(?1,?2,?3,'feat/test',NULL,'Subagent','Child prompt',1700000001,1700000001000,0,'{\"subagent\":true}')",
        [sub_id.as_str(), sub_path.to_str().unwrap(), cwd.as_str()],
    )
    .unwrap();
    conn.execute("INSERT INTO thread_spawn_edges VALUES(?1,?2)", [ID, sub_id.as_str()])
        .unwrap();
    drop(conn);

    assert_eq!(
        history::state_db_path(&dir).as_deref(),
        Some(dir.join("state_10.sqlite").as_path())
    );

    let mut profile = ProfileConfig::starter_for(HarnessKind::Codex);
    profile.env.insert("CODEX_HOME".into(), cwd);
    let provider = provider_for(HarnessKind::Codex);
    let query = ImportDiscoveryQuery {
        profile_name: "codex",
        project_root: &dir,
        include_other_dirs: false,
        limit: 10,
    };
    let entries = provider.discover_importable_sessions(&profile, &query);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].native_session_id, ID);
    assert_eq!(entries[0].title, "Custom Name");
    assert_eq!(entries[0].git_branch.as_deref(), Some("feat/test"));
    assert_eq!(entries[0].created_at, Some(1_700_000_000_123));

    let usage_files = provider.discover_usage_files(&profile);
    assert_eq!(usage_files.len(), 2);
    assert!(
        usage_files
            .iter()
            .all(|f| f.native_session_id.as_deref() == Some(ID) && f.title.as_deref() == Some("Custom Name"))
    );

    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn package_env_detects_nested_hoisted_and_pnpm_codex_layouts() {
    let base = std::env::temp_dir().join(format!("eliv-pkg-{}", Uuid::new_v4()));
    let codex_root = base.join("node_modules/@openai/codex");
    fs::create_dir_all(codex_root.join("bin")).unwrap();
    fs::write(codex_root.join("bin/codex.js"), "").unwrap();

    let nested = codex_root.join("node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe");
    let hoisted = base.join("node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe");
    assert_eq!(package_env_for(&nested), Some((codex_root.clone(), "CODEX_MANAGED_BY_NPM")));
    assert_eq!(package_env_for(&hoisted), Some((codex_root.clone(), "CODEX_MANAGED_BY_NPM")));

    fs::write(base.join("node_modules/.modules.yaml"), "storeDir: ...\n").unwrap();
    assert_eq!(package_env_for(&hoisted), Some((codex_root, "CODEX_MANAGED_BY_PNPM")));

    fs::remove_dir_all(base).unwrap();
}

#[test]
fn cached_models_reads_visible_entries_and_deduplicates_across_homes() {
    let dir1 = std::env::temp_dir().join(format!("eliv-codex-models-1-{}", Uuid::new_v4()));
    let dir2 = std::env::temp_dir().join(format!("eliv-codex-models-2-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir1).unwrap();
    fs::create_dir_all(&dir2).unwrap();

    fs::write(
        dir1.join("models_cache.json"),
        json!({
            "models": [
                { "slug": "gpt-test-alpha", "display_name": "GPT Test Alpha", "visibility": "list" },
                { "slug": "gpt-test-hidden", "display_name": "Hidden", "visibility": "hide" },
                { "slug": "gpt-test-plain", "display_name": "gpt-test-plain", "visibility": "list" },
                { "slug": "gpt-test-alpha", "display_name": "Duplicate", "visibility": "list" }
            ]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        dir2.join("models_cache.json"),
        json!({
            "models": [
                { "slug": "gpt-test-alpha", "display_name": "Already Seen", "visibility": "list" },
                { "slug": "gpt-test-beta", "visibility": "list" }
            ]
        })
        .to_string(),
    )
    .unwrap();

    let found = discover_models_for_homes(&[dir1.clone(), dir2.clone(), dir1.clone()]);
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].value, "gpt-test-alpha");
    assert_eq!(found[0].label, "GPT Test Alpha");
    assert_eq!(found[0].detail.as_deref(), Some("gpt-test-alpha"));
    assert_eq!(found[1].value, "gpt-test-plain");
    assert_eq!(found[1].label, "gpt-test-plain");
    assert_eq!(found[1].detail, None);
    assert_eq!(found[2].value, "gpt-test-beta");
    assert_eq!(found[2].label, "gpt-test-beta");
    assert_eq!(found[2].detail, None);

    fs::remove_dir_all(dir1).unwrap();
    fs::remove_dir_all(dir2).unwrap();
}

#[test]
fn needs_writable_sandbox_only_triggers_for_add_dir_without_explicit_sandbox() {
    assert!(!needs_writable_sandbox(&[]));
    assert!(!needs_writable_sandbox(&["--profile", "work"]));
    assert!(needs_writable_sandbox(&["--add-dir", "../shared"]));
    assert!(needs_writable_sandbox(&["--add-dir=../shared"]));
    assert!(!needs_writable_sandbox(&["-s", "workspace-write", "--add-dir", "../shared"]));
    assert!(!needs_writable_sandbox(&["--sandbox=read-only", "--add-dir", "../shared"]));
    assert!(!needs_writable_sandbox(&["--dangerously-bypass-approvals-and-sandbox", "--add-dir", "../shared"]));
    assert!(!needs_writable_sandbox(&["--approve-for-me", "--add-dir", "../shared"]));
    assert!(!needs_writable_sandbox(&["-c", "sandbox_mode=\"danger-full-access\"", "--add-dir", "../shared"]));
    assert!(!needs_writable_sandbox(&["-csandbox_mode=\"danger-full-access\"", "--add-dir", "../shared"]));
    assert!(!needs_writable_sandbox(&["--", "--add-dir", "literal-prompt"]));
}

fn parse_writable_roots_arg(args: &[String]) -> Option<Vec<String>> {
    let val = args
        .windows(2)
        .find_map(|w| (w[0] == "-c" && w[1].starts_with("sandbox_workspace_write.writable_roots=")).then_some(&w[1]))?;
    let rhs = val.strip_prefix("sandbox_workspace_write.writable_roots=")?;
    let doc: toml::Value = toml::from_str(&format!("v = {rhs}")).ok()?;
    Some(
        doc.get("v")?
            .as_array()?
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect(),
    )
}

#[test]
fn resume_rewrites_add_dir_to_writable_roots_and_merges_existing_config() {
    use eliv_core::types::{SessionKind, SessionStatus, TitleSource};
    use std::collections::BTreeMap;

    let dir = std::env::temp_dir().join(format!("eliv-codex-resume-{}", Uuid::new_v4()));
    let codex_home = dir.join("codex-home");
    fs::create_dir_all(&codex_home).unwrap();
    fs::write(
        codex_home.join("config.toml"),
        r#"[sandbox_workspace_write]
writable_roots = ['C:\existing\root', 'C:\shared\docs']

[profiles.work.sandbox_workspace_write]
writable_roots = ['C:\profile\root']
"#,
    )
    .unwrap();
    fs::write(
        codex_home.join("layered.config.toml"),
        "[sandbox_workspace_write]\nwritable_roots = ['C:\\v2\\layer']\n",
    )
    .unwrap();

    let mut profile = ProfileConfig::starter_for(HarnessKind::Codex);
    profile.env.insert("CODEX_HOME".into(), codex_home.to_string_lossy().into_owned());
    let project_env = BTreeMap::new();
    let shared_docs = r"C:\shared\docs";
    let quoted_path = r#"C:\My "Team"\notes & docs"#;
    let project_args = vec![
        "--add-dir".into(),
        shared_docs.into(),
        format!("--add-dir={quoted_path}"),
        "-c".into(),
        r#"hooks.SessionStart=[{hooks=[{type="command",command="eliv hook codex SessionStart"}]}]"#.into(),
    ];
    let ctx = SessionContext {
        session_id: "s1",
        project_id: "p1",
        profile_name: "codex",
        cwd: &dir,
        eliv_url: "http://127.0.0.1:7420",
        data_dir: &dir,
        eliv_exe: None,
        project_args: &project_args,
        project_env: &project_env,
        attachment_dir: None,
    };
    let record = SessionRecord {
        id: "s1".into(),
        project_id: "p1".into(),
        profile_name: "codex".into(),
        harness: HarnessKind::Codex,
        kind: SessionKind::Interactive,
        parent_session_id: None,
        title: "t".into(),
        title_source: TitleSource::Auto,
        status: SessionStatus::Idle,
        cwd: dir.to_string_lossy().into_owned(),
        git_branch: None,
        git_dirty_files: None,
        git_insertions: None,
        git_deletions: None,
        native_session_id: Some(ID.into()),
        transcript_path: None,
        exit_code: None,
        error_message: None,
        created_at: 0,
        updated_at: 0,
        last_activity_at: 0,
        settled_at: None,
    };

    // Fresh interactive launch keeps --add-dir intact.
    let fresh = CodexProvider.build_interactive_spec(&profile, &ctx, None);
    assert!(fresh.args.iter().any(|a| a == "--add-dir"));
    assert!(parse_writable_roots_arg(&fresh.args).is_none());

    // Interactive resume drops --add-dir, keeps -s workspace-write + SessionStart hook, and merges config.toml roots.
    let resumed = CodexProvider.build_resume_spec(&profile, &record, &ctx);
    assert_eq!(resumed.args[0], "resume");
    assert!(!resumed.args.iter().any(|a| a == "--add-dir" || a.starts_with("--add-dir=")));
    assert!(resumed.args.windows(2).any(|w| w == ["-s", "workspace-write"]));
    assert!(resumed.args.iter().any(|a| a.starts_with("hooks.SessionStart=")));
    assert_eq!(
        parse_writable_roots_arg(&resumed.args).unwrap(),
        vec![r"C:\existing\root", shared_docs, quoted_path]
    );
    assert_eq!(&resumed.args[resumed.args.len() - 2..], ["--", ID]);

    // Named config profile reads [profiles.<name>.sandbox_workspace_write].
    profile.interactive_args = vec!["--profile".into(), "work".into()];
    let with_prof = CodexProvider.build_resume_spec(&profile, &record, &ctx);
    assert_eq!(
        parse_writable_roots_arg(&with_prof.args).unwrap(),
        vec![r"C:\profile\root", shared_docs, quoted_path]
    );

    // Codex v2 layered <name>.config.toml overrides base config.toml.
    profile.interactive_args = vec!["-p".into(), "layered".into()];
    let with_layer = CodexProvider.build_resume_spec(&profile, &record, &ctx);
    assert_eq!(
        parse_writable_roots_arg(&with_layer.args).unwrap(),
        vec![r"C:\v2\layer", shared_docs, quoted_path]
    );

    // Explicit -c sandbox_workspace_write.writable_roots override merges with --add-dir and replaces config.toml.
    profile.interactive_args = vec![
        "-c".into(),
        r#"sandbox_workspace_write.writable_roots=["C:\\cli\\override"]"#.into(),
    ];
    let with_cli = CodexProvider.build_resume_spec(&profile, &record, &ctx);
    assert_eq!(
        with_cli
            .args
            .iter()
            .filter(|a| a.starts_with("sandbox_workspace_write.writable_roots="))
            .count(),
        1
    );
    assert_eq!(
        parse_writable_roots_arg(&with_cli.args).unwrap(),
        vec![r"C:\cli\override", shared_docs, quoted_path]
    );

    // Delegated resume also rewrites --add-dir.
    profile.delegate_args = vec!["--add-dir".into(), r"C:\delegate\dir".into()];
    let del_ctx = SessionContext {
        project_args: &[],
        ..ctx
    };
    let del_resumed = CodexProvider.build_delegate_resume_spec(&profile, &record, &del_ctx, Some("next"), 1);
    assert!(!del_resumed.args.iter().any(|a| a == "--add-dir"));
    assert_eq!(
        parse_writable_roots_arg(&del_resumed.args).unwrap(),
        vec![r"C:\existing\root", r"C:\shared\docs", r"C:\delegate\dir"]
    );

    // Without --add-dir, resume leaves args untouched and does not inject writable_roots.
    profile.interactive_args.clear();
    let plain = CodexProvider.build_resume_spec(&profile, &record, &del_ctx);
    assert!(parse_writable_roots_arg(&plain.args).is_none());

    // --add-dir after -- is untouched.
    let literal_args = vec!["--".into(), "--add-dir".into(), shared_docs.into()];
    let literal_ctx = SessionContext {
        project_args: &literal_args,
        ..ctx
    };
    let literal = CodexProvider.build_resume_spec(&profile, &record, &literal_ctx);
    assert!(parse_writable_roots_arg(&literal.args).is_none());
    assert!(literal.args.windows(3).any(|w| w == ["--", "--add-dir", shared_docs]));

    fs::remove_dir_all(dir).unwrap();
}
