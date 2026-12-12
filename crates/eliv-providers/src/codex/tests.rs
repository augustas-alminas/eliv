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
