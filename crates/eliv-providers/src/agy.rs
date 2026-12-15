use crate::git_exclude::{ensure_excluded, is_git_tracked, remove_excluded};
use crate::import_util::{
    ACTIVE_EXTERNALLY_WINDOW_MS, decode_file_uri, file_mtime_ms, parse_timestamp_ms,
    path_matches_project, read_tail_lines, summarize_import_text,
};
use crate::util::{
    base_env, json_str, push_or_merge_assistant, quote_exe, resolve_binary, scrub_env_keys,
    summarize_tool_args, truncate_output,
};
use crate::{
    HarnessProvider, ImportDiscoveryQuery, LaunchPromptDelivery, NativeTitle, NativeTitleKind,
    NativeTitleProbe, NormalizedHookEvent, SessionContext, SubagentHookEvent, TitleCursor,
};
use eliv_core::config::{ProfileConfig, expand_tilde, normalize_path};
use eliv_core::error::{CoreError, Result};
use eliv_core::titles::clean_native_title;
use eliv_core::transcript::{TranscriptBlock, TranscriptDocument, TranscriptItem, TranscriptRole};
use eliv_core::types::{
    HarnessKind, HookMode, ImportableSession, ProjectProviderStatus, ProviderCapabilities,
    SessionRecord, SessionStatus, SpawnSpec, now_ms,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const AGY_PROJECT_HOOKS_REL: &str = ".agents/hooks.json";

pub struct AgyProvider;

impl AgyProvider {
    pub fn project_hooks_path(project_root: &Path) -> PathBuf {
        project_root.join(".agents").join("hooks.json")
    }

    fn build_eliv_hook_entry(eliv_exe: &Path) -> Value {
        let bin = quote_exe(eliv_exe);
        json!({
            "SessionStart": [
                { "type": "command", "command": format!("{bin} hook agy SessionStart"), "timeout": 5 }
            ],
            "PreInvocation": [
                { "type": "command", "command": format!("{bin} hook agy PreInvocation"), "timeout": 5 }
            ],
            "PostToolUse": [
                {
                    "matcher": "write_file|edit_file",
                    "hooks": [
                        { "type": "command", "command": format!("{bin} hook agy PostToolUse"), "timeout": 5 }
                    ]
                }
            ],
            "Stop": [
                { "type": "command", "command": format!("{bin} hook agy Stop"), "timeout": 5 }
            ]
        })
    }

    fn is_entry_stale(eliv_entry: &Value, current_exe: Option<&Path>) -> bool {
        let Some(exe) = current_exe else {
            return false;
        };
        let expected_prefix = format!("{} hook agy ", quote_exe(exe));
        let actual_cmd = eliv_entry
            .pointer("/SessionStart/0/command")
            .and_then(Value::as_str)
            .unwrap_or("");
        !actual_cmd.starts_with(&expected_prefix)
    }
}

impl HarnessProvider for AgyProvider {
    fn plan_context(
        &self,
        request: &crate::context::Request<'_>,
    ) -> std::result::Result<crate::context::Plan, String> {
        let mut plan = crate::context::Plan::default();
        let dirs = request.access(
            &mut plan,
            false,
            "Uses --add-dir. Antigravity may read the folder’s own instructions.",
        );
        plan.add_dirs(dirs);
        plan.hook(&request.sources())?;
        plan.hook_reports(
            request,
            eliv_core::ContextReadiness::NeedsAction,
            "Requires project hooks. SessionStart runs for new conversations only.",
        );
        Ok(plan)
    }

    fn kind(&self) -> HarnessKind {
        HarnessKind::Agy
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            hook_mode: HookMode::ProjectLocal,
            supports_resume: true,
            supports_transcript: true,
            supports_delegation: false,
            supports_import: true,
            supports_usage: true,
        }
    }

    fn inspect_project_hooks(
        &self,
        project_root: &Path,
        _data_dir: &Path,
        eliv_exe: Option<&Path>,
    ) -> ProjectProviderStatus {
        let path = Self::project_hooks_path(project_root);
        let git_tracked = is_git_tracked(project_root, AGY_PROJECT_HOOKS_REL);
        let eliv_entry = path
            .is_file()
            .then(|| std::fs::read_to_string(&path).ok())
            .flatten()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|v| v.get("eliv").cloned());

        let (installed, stale) = match eliv_entry {
            Some(entry) => (true, Self::is_entry_stale(&entry, eliv_exe)),
            None => (false, false),
        };
        let ready = installed && !stale;
        let detail = if !installed {
            "Project-local .agents/hooks.json (never touches ~/.gemini/config)".to_string()
        } else if stale {
            "Hook points to an older eliv binary — click Sync to update".to_string()
        } else if git_tracked {
            "Enabled in project .agents/hooks.json (file is tracked in git)".to_string()
        } else {
            "Enabled in project .agents/hooks.json (excluded locally via .git/info/exclude)".to_string()
        };

        ProjectProviderStatus {
            harness: HarnessKind::Agy,
            mode: HookMode::ProjectLocal,
            ready,
            installed,
            stale,
            path: Some(path.to_string_lossy().into_owned()),
            git_tracked,
            detail,
        }
    }

    fn install_project_hooks(
        &self,
        project_root: &Path,
        data_dir: &Path,
        eliv_exe: &Path,
    ) -> Result<ProjectProviderStatus> {
        let path = Self::project_hooks_path(project_root);
        let mut root: Value = if path.is_file() {
            let raw = std::fs::read_to_string(&path)?;
            let parsed: Value = serde_json::from_str(&raw).map_err(|err| {
                CoreError::InvalidInput(format!(
                    "Existing {} is not valid JSON ({err}); refusing to overwrite",
                    path.display()
                ))
            })?;
            if !parsed.is_object() {
                return Err(CoreError::InvalidInput(format!(
                    "Existing {} must be a JSON object",
                    path.display()
                )));
            }
            parsed
        } else {
            json!({})
        };

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        if let Some(obj) = root.as_object_mut() {
            obj.insert("eliv".to_string(), Self::build_eliv_hook_entry(eliv_exe));
        }

        std::fs::write(&path, format!("{}\n", serde_json::to_string_pretty(&root).unwrap_or_default()))?;
        let _ = ensure_excluded(project_root, AGY_PROJECT_HOOKS_REL);

        Ok(self.inspect_project_hooks(project_root, data_dir, Some(eliv_exe)))
    }

    fn uninstall_project_hooks(
        &self,
        project_root: &Path,
        data_dir: &Path,
        eliv_exe: Option<&Path>,
    ) -> Result<ProjectProviderStatus> {
        let path = Self::project_hooks_path(project_root);
        if path.is_file()
            && let Ok(raw) = std::fs::read_to_string(&path)
            && let Ok(mut parsed) = serde_json::from_str::<Value>(&raw)
            && let Some(obj) = parsed.as_object_mut()
        {
            obj.remove("eliv");
            if obj.is_empty() {
                let _ = std::fs::remove_file(&path);
                if let Some(parent) = path.parent() {
                    // Only succeeds when `.agents/` is completely empty.
                    let _ = std::fs::remove_dir(parent);
                }
            } else {
                std::fs::write(
                    &path,
                    format!("{}\n", serde_json::to_string_pretty(&parsed).unwrap_or_default()),
                )?;
            }
        }
        let _ = remove_excluded(project_root, AGY_PROJECT_HOOKS_REL);

        Ok(self.inspect_project_hooks(project_root, data_dir, eliv_exe))
    }

    fn launch_prompt_delivery(&self) -> LaunchPromptDelivery {
        LaunchPromptDelivery::Argument
    }

    fn version_args(&self) -> Option<&'static [&'static str]> {
        Some(&["--version"])
    }

    fn build_update_spec(
        &self,
        profile: &ProfileConfig,
        cwd: &Path,
    ) -> Option<(SpawnSpec, String)> {
        Some(crate::util::build_standard_update_spec(profile, cwd, "agy"))
    }

    fn build_interactive_spec(
        &self,
        profile: &ProfileConfig,
        ctx: &SessionContext<'_>,
        prompt: Option<&str>,
    ) -> SpawnSpec {
        let program = resolve_binary(&profile.binary);
        // `--prompt-interactive=<prompt>` keeps a leading `-` in the prompt from ever reading as a flag.
        let mut args: Vec<String> = prompt
            .map(|p| vec![format!("--prompt-interactive={p}")])
            .unwrap_or_default();
        if let Some(model) = &profile.model {
            args.push("--model".to_string());
            args.push(model.clone());
        }
        if let Some(effort) = &profile.effort {
            args.push("--effort".to_string());
            args.push(effort.clone());
        }
        args.extend(profile.interactive_args.iter().cloned());
        args.extend(ctx.project_args.iter().cloned());
        args.extend(ctx.attachment_dir_args());

        SpawnSpec {
            program,
            args,
            cwd: ctx.cwd.to_path_buf(),
            env: agy_env(profile, ctx),
            env_remove: scrub_env_keys(),
            assigned_native_id: None,
        }
    }

    fn build_resume_spec(
        &self,
        profile: &ProfileConfig,
        session: &SessionRecord,
        ctx: &SessionContext<'_>,
    ) -> SpawnSpec {
        let program = resolve_binary(&profile.binary);
        let mut args = Vec::new();
        if let Some(native_id) = &session.native_session_id {
            args.push("--conversation".to_string());
            args.push(native_id.clone());
        }
        args.extend(profile.interactive_args.iter().cloned());
        args.extend(ctx.project_args.iter().cloned());
        args.extend(ctx.attachment_dir_args());

        SpawnSpec {
            program,
            args,
            cwd: ctx.cwd.to_path_buf(),
            env: agy_env(profile, ctx),
            env_remove: scrub_env_keys(),
            assigned_native_id: session.native_session_id.clone(),
        }
    }

    fn build_delegate_spec(
        &self,
        profile: &ProfileConfig,
        ctx: &SessionContext<'_>,
        prompt: &str,
        model_override: Option<&str>,
        effort_override: Option<&str>,
        depth: u32,
    ) -> SpawnSpec {
        let program = resolve_binary(&profile.binary);
        let mut args = vec!["-i".to_string(), prompt.to_string()];
        if let Some(m) = model_override.or(profile.model.as_deref()) {
            args.extend(["--model".to_string(), m.to_string()]);
        }
        if let Some(e) = effort_override.or(profile.effort.as_deref()) {
            args.extend(["--effort".to_string(), e.to_string()]);
        }
        args.extend(profile.delegate_args.iter().cloned());
        args.extend(ctx.project_args.iter().cloned());

        let mut env = agy_env(profile, ctx);
        env.insert("ELIV_DELEGATED".to_string(), "1".to_string());
        env.insert("ELIV_DELEGATION_DEPTH".to_string(), depth.to_string());

        SpawnSpec {
            program,
            args,
            cwd: ctx.cwd.to_path_buf(),
            env,
            env_remove: scrub_env_keys(),
            assigned_native_id: None,
        }
    }

    fn normalize_hook(&self, event_name: &str, payload: &Value) -> NormalizedHookEvent {
        let native_session_id = json_str(payload, &["conversationId"]).map(String::from);
        let transcript_path = json_str(payload, &["transcriptPath"]).map(String::from);
        let prompt_text = if matches!(event_name, "PreInvocation" | "SessionStart") {
            json_str(payload, &["lastUserInput"]).map(String::from)
        } else {
            None
        };
        let touched_file = if event_name == "PostToolUse" {
            let tool = payload
                .pointer("/toolCall/name")
                .and_then(Value::as_str)
                .map(String::from);
            payload
                .pointer("/toolCall/args/Path")
                .or_else(|| payload.pointer("/toolCall/args/TargetFile"))
                .or_else(|| payload.pointer("/toolCall/args/path"))
                .and_then(Value::as_str)
                .map(|p| (p.to_string(), tool))
        } else {
            None
        };
        let next_status = match event_name {
            "SessionStart" => Some((SessionStatus::Idle, None)),
            "PreInvocation" => Some((SessionStatus::Working, None)),
            "Stop" => {
                let reason = json_str(payload, &["terminationReason"]).unwrap_or("");
                let err_text = json_str(payload, &["error"]).map(String::from);
                let fully_idle = payload
                    .get("fullyIdle")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                if reason == "ERROR" || err_text.is_some() {
                    Some((SessionStatus::Error, err_text))
                } else if !fully_idle {
                    Some((SessionStatus::Working, None))
                } else {
                    Some((SessionStatus::Idle, None))
                }
            }
            _ => None,
        };
        NormalizedHookEvent {
            native_session_id,
            transcript_path,
            prompt_text,
            native_title: None,
            touched_file,
            next_status,
            record_activity: matches!(event_name, "PreInvocation" | "PostToolUse" | "Stop"),
            refresh_git: event_name == "Stop",
            turn_event: None,
            is_post_tool_checkpoint: false,
            subagent_event: (event_name == "SessionStart").then_some(SubagentHookEvent::ClearAll),
            compacted: false,
            actor: crate::HookActor::Main,
            resumes_work: false,
        }
    }

    fn resolve_transcript_path(
        &self,
        session: &SessionRecord,
        profile: Option<&ProfileConfig>,
    ) -> Option<PathBuf> {
        let native_id = session.native_session_id.as_deref()?;
        for app_dir in agy_app_data_dirs(profile) {
            if let Some(found) = resolve_agy_brain_transcript(&app_dir, native_id) {
                return Some(found);
            }
        }
        None
    }

    fn discover_importable_sessions(
        &self,
        profile: &ProfileConfig,
        query: &ImportDiscoveryQuery<'_>,
    ) -> Vec<ImportableSession> {
        let mut seen = HashSet::new();
        let mut all = Vec::new();
        for app_dir in agy_app_data_dirs(Some(profile)) {
            if !app_dir.is_dir() {
                continue;
            }
            for item in discover_agy_sessions_in(&app_dir, query) {
                if seen.insert(item.native_session_id.clone()) {
                    all.push(item);
                }
            }
        }
        all.sort_by(|a, b| {
            b.matches_project
                .cmp(&a.matches_project)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        all.truncate(query.limit);
        all
    }

    fn probe_native_title(
        &self,
        session: &SessionRecord,
        profile: Option<&ProfileConfig>,
        known_cursor: Option<TitleCursor>,
    ) -> Option<NativeTitleProbe> {
        let native_id = session.native_session_id.as_deref()?;
        let db_path = resolve_agy_summaries_db(profile)?;
        let cursor = agy_summaries_db_cursor(&db_path)?;
        if known_cursor == Some(cursor) {
            return None;
        }
        let conn = open_agy_summaries_ro(&db_path)?;
        let title = query_agy_summary_title(&conn, native_id);
        Some(NativeTitleProbe { title, cursor })
    }

    fn probe_native_titles_batch(
        &self,
        jobs: &[(&SessionRecord, Option<&ProfileConfig>, Option<TitleCursor>)],
    ) -> Vec<Option<NativeTitleProbe>> {
        struct DbTitleBatch<'a> {
            cursor: TitleCursor,
            entries: Vec<(usize, &'a str)>,
        }

        let mut results: Vec<Option<NativeTitleProbe>> = vec![None; jobs.len()];
        let mut by_db: HashMap<PathBuf, DbTitleBatch<'_>> = HashMap::new();
        for (idx, (session, profile, known_cursor)) in jobs.iter().enumerate() {
            let Some(native_id) = session.native_session_id.as_deref() else {
                continue;
            };
            let Some(db_path) = resolve_agy_summaries_db(*profile) else {
                continue;
            };
            let Some(cursor) = agy_summaries_db_cursor(&db_path) else {
                continue;
            };
            if *known_cursor == Some(cursor) {
                continue;
            }
            by_db
                .entry(db_path)
                .or_insert_with(|| DbTitleBatch {
                    cursor,
                    entries: Vec::new(),
                })
                .entries
                .push((idx, native_id));
        }

        for (db_path, batch) in by_db {
            let Some(conn) = open_agy_summaries_ro(&db_path) else {
                continue;
            };
            let Ok(mut stmt) = conn.prepare(
                "SELECT title FROM conversation_summaries WHERE conversation_id = ?1 LIMIT 1",
            ) else {
                continue;
            };
            for (idx, native_id) in batch.entries {
                let raw: Option<String> = stmt.query_row([native_id], |r| r.get(0)).ok();
                let title = raw
                    .as_deref()
                    .and_then(clean_native_title)
                    .map(|t| NativeTitle {
                        title: t,
                        kind: NativeTitleKind::Auto,
                    });
                results[idx] = Some(NativeTitleProbe {
                    title,
                    cursor: batch.cursor,
                });
            }
        }
        results
    }

    fn discover_usage_files(&self, profile: &ProfileConfig) -> Vec<crate::UsageTranscriptFile> {
        crate::usage::discover_agy_usage_files(profile)
    }

    fn parse_usage_lines(
        &self,
        lines: &[String],
        base_line: u64,
        is_subagent: bool,
        fallback_ts_ms: i64,
    ) -> Vec<eliv_core::usage::UsageEvent> {
        crate::usage::parse_agy_usage_lines(lines, base_line, is_subagent, fallback_ts_ms)
    }

    fn parse_transcript_lines(
        &self,
        session_id: &str,
        native_session_id: Option<String>,
        lines: &[String],
    ) -> TranscriptDocument {
        let mut items: Vec<TranscriptItem> = Vec::new();
        let mut model: Option<String> = None;
        let mut total_in = 0u64;
        let mut total_out = 0u64;
        let mut total_cache_read = 0u64;
        let mut pending_tool_names: Vec<String> = Vec::new();

        for (idx, line) in lines.iter().enumerate() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let step_type = v.get("type").and_then(Value::as_str).unwrap_or("");
            let source = v.get("source").and_then(Value::as_str).unwrap_or("");
            let ts = v.get("created_at").and_then(Value::as_str).map(String::from);

            // `/compact` (seen on agy 1.5.14) ends in a SYSTEM step holding the summary the next turn resumes from.
            if step_type == "CHECKPOINT" {
                pending_tool_names.clear();
                items.push(crate::util::compaction_item(
                    format!("agy-{idx}"),
                    ts,
                    TranscriptBlock::Compaction {
                        summary: v
                            .get("content")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from),
                        trigger: None,
                        tokens_before: None,
                        tokens_after: None,
                    },
                ));
                continue;
            }

            if step_type == "USER_INPUT" || source == "USER_EXPLICIT" {
                let raw = v.get("content").and_then(Value::as_str).unwrap_or("");
                let cleaned = unwrap_agy_user_request(raw);
                if !cleaned.is_empty() {
                    pending_tool_names.clear();
                    items.push(TranscriptItem {
                        id: format!("agy-{idx}"),
                        role: TranscriptRole::User,
                        timestamp: ts,
                        model: None,
                        blocks: vec![TranscriptBlock::Text { text: cleaned }],
                    });
                }
                continue;
            }

            if step_type == "PLANNER_RESPONSE" {
                if let Some(m) = v.get("model").and_then(Value::as_str) {
                    model = Some(m.to_string());
                }
                let raw_in = v.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                total_in += raw_in;
                total_cache_read += v
                    .get("cache_read_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .min(raw_in);
                total_out += v.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);

                let mut blocks = Vec::new();
                if let Some(thinking) = v.get("thinking").and_then(Value::as_str)
                    && !thinking.trim().is_empty()
                {
                    blocks.push(TranscriptBlock::Thinking {
                        text: thinking.trim().to_string(),
                    });
                }
                if let Some(calls) = v.get("tool_calls").and_then(Value::as_array) {
                    for call in calls {
                        let name = call
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("tool")
                            .to_string();
                        let args = call.get("args").cloned().unwrap_or(Value::Null);
                        let summary = summarize_tool_args(&name, &args);
                        pending_tool_names.push(name.clone());
                        blocks.push(TranscriptBlock::ToolCall {
                            id: call.get("id").and_then(Value::as_str).map(String::from),
                            name,
                            summary,
                            args,
                        });
                    }
                }
                if let Some(content) = v.get("content").and_then(Value::as_str)
                    && !content.trim().is_empty()
                {
                    blocks.push(TranscriptBlock::Text {
                        text: content.trim().to_string(),
                    });
                }

                if !blocks.is_empty() {
                    push_or_merge_assistant(&mut items, format!("agy-{idx}"), ts, model.clone(), blocks);
                }
                continue;
            }

            if step_type == "GENERIC"
                && source == "MODEL"
                && let Some(content) = v.get("content").and_then(Value::as_str)
                && !content.trim().is_empty()
            {
                let name = if pending_tool_names.is_empty() {
                    None
                } else {
                    Some(pending_tool_names.remove(0))
                };
                let (output, truncated) = truncate_output(content);
                push_or_merge_assistant(
                    &mut items,
                    format!("agy-tr-{idx}"),
                    ts,
                    model.clone(),
                    vec![TranscriptBlock::ToolResult {
                        call_id: None,
                        name,
                        output,
                        is_error: false,
                        truncated,
                    }],
                );
            }
        }

        let total_items = items.len();
        TranscriptDocument {
            session_id: session_id.to_string(),
            harness: HarnessKind::Agy,
            native_session_id,
            source_path: None,
            model,
            suggested_title: None,
            suggested_title_is_custom: false,
            total_input_tokens: total_in,
            total_output_tokens: total_out,
            total_cache_read_tokens: total_cache_read,
            total_cache_write_tokens: 0,
            total_items,
            start_index: 0,
            has_more: false,
            anchor_index: None,
            items,
        }
    }
}

fn agy_env(profile: &ProfileConfig, ctx: &SessionContext<'_>) -> BTreeMap<String, String> {
    let mut env = base_env(profile, ctx, true);
    // Enable OSC 7501 terminal status reporting (`working`, `blocked`, `done`, `error`, `idle`) so
    // ELIV surfaces permission/question/trust prompts in `Waiting` without relying on a startup
    // terminal probe (Windows ConPTY answers DA1 before downstream terminals can reply).
    let has_osc7501 = env.keys().any(|k| {
        if cfg!(windows) {
            k.eq_ignore_ascii_case("AGY_CLI_OSC7501")
        } else {
            k == "AGY_CLI_OSC7501"
        }
    });
    if !has_osc7501 {
        env.insert("AGY_CLI_OSC7501".to_string(), "on".to_string());
    }
    env
}

pub(crate) fn agy_app_data_dirs(profile: Option<&ProfileConfig>) -> Vec<PathBuf> {
    let mut dirs_out = Vec::new();
    if let Some(explicit) = profile
        .and_then(|p| p.env.get("ANTIGRAVITY_APP_DATA_DIR"))
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        dirs_out.push(PathBuf::from(expand_tilde(explicit)));
    }
    if let Some(home) = dirs::home_dir() {
        for app_dir in ["antigravity-cli", "antigravity", "antigravity-ide"] {
            let p = home.join(".gemini").join(app_dir);
            if !dirs_out.iter().any(|existing| existing == &p) {
                dirs_out.push(p);
            }
        }
    }
    dirs_out
}

/// Returns the Antigravity app data directories owned by `profile` for usage scanning.
/// When `ANTIGRAVITY_APP_DATA_DIR` is explicitly set, only that folder is scanned so isolated
/// profiles do not pull in transcripts from the default `~/.gemini/*` directories.
pub(crate) fn agy_usage_app_data_dirs(profile: Option<&ProfileConfig>) -> Vec<PathBuf> {
    if let Some(explicit) = profile
        .and_then(|p| p.env.get("ANTIGRAVITY_APP_DATA_DIR"))
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return vec![PathBuf::from(expand_tilde(explicit))];
    }
    agy_app_data_dirs(None)
}

fn resolve_agy_summaries_db(profile: Option<&ProfileConfig>) -> Option<PathBuf> {
    for app_dir in agy_app_data_dirs(profile) {
        let candidate = app_dir.join("conversation_summaries.db");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn sqlite_sidecar_path(db_path: &Path, suffix: &str) -> PathBuf {
    let mut os = db_path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Encodes `db_path` as a SQLite `file:` URI with `mode=ro&immutable=1` so opening a cleanly
/// closed WAL database does not create `-wal` or `-shm` sidecar files in the harness directory.
fn sqlite_immutable_ro_uri(db_path: &Path) -> Option<String> {
    let raw = db_path.to_str()?;
    let (prefix, path_part) = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        ("file://", rest)
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        ("file:///", rest)
    } else if let Some(rest) = raw.strip_prefix(r"\\") {
        ("file://", rest)
    } else if raw.starts_with('/') {
        ("file://", raw)
    } else if raw.len() >= 2 && raw.as_bytes()[0].is_ascii_alphabetic() && raw.as_bytes()[1] == b':' {
        ("file:///", raw)
    } else {
        ("file:", raw)
    };

    let mut uri = String::with_capacity(prefix.len() + path_part.len() + 24);
    uri.push_str(prefix);
    for ch in path_part.chars() {
        match ch {
            '\\' => uri.push('/'),
            '%' => uri.push_str("%25"),
            '?' => uri.push_str("%3F"),
            '#' => uri.push_str("%23"),
            _ => uri.push(ch),
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    Some(uri)
}

/// Combines `conversation_summaries.db` and its `-wal` journal metadata so SQLite WAL appends
/// invalidate the sweep cursor without opening the database on every unchanged check.
fn agy_summaries_db_cursor(db_path: &Path) -> Option<TitleCursor> {
    let meta = std::fs::metadata(db_path).ok()?;
    let mut file_len = i64::try_from(meta.len()).ok()?;
    let mut mtime_ms = file_mtime_ms(&meta);
    if let Ok(wal_meta) = std::fs::metadata(sqlite_sidecar_path(db_path, "-wal")) {
        file_len = file_len.saturating_add(i64::try_from(wal_meta.len()).unwrap_or(0));
        mtime_ms = mtime_ms.max(file_mtime_ms(&wal_meta));
    }
    Some(TitleCursor { file_len, mtime_ms })
}

pub(crate) fn open_agy_summaries_ro(db_path: &Path) -> Option<Connection> {
    let has_sidecars = sqlite_sidecar_path(db_path, "-wal").exists()
        || sqlite_sidecar_path(db_path, "-shm").exists();
    let conn = if !has_sidecars
        && let Some(uri) = sqlite_immutable_ro_uri(db_path)
    {
        Connection::open_with_flags(
            uri,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_URI,
        )
        .ok()?
    } else {
        Connection::open_with_flags(
            db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .ok()?
    };
    let _ = conn.busy_timeout(std::time::Duration::from_millis(500));
    Some(conn)
}

fn query_agy_summary_title(conn: &Connection, native_id: &str) -> Option<NativeTitle> {
    let raw: String = conn
        .query_row(
            "SELECT title FROM conversation_summaries WHERE conversation_id = ?1 LIMIT 1",
            [native_id],
            |row| row.get(0),
        )
        .ok()?;
    clean_native_title(&raw).map(|title| NativeTitle {
        title,
        kind: NativeTitleKind::Auto,
    })
}

pub(crate) fn resolve_agy_brain_transcript(app_dir: &Path, native_id: &str) -> Option<PathBuf> {
    let logs = app_dir
        .join("brain")
        .join(native_id)
        .join(".system_generated")
        .join("logs");
    for name in ["transcript.jsonl", "transcript_full.jsonl"] {
        let candidate = logs.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn parse_agy_workspace_uris(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(trimmed) {
        return arr
            .into_iter()
            .filter_map(|v| v.as_str().and_then(decode_file_uri))
            .collect();
    }
    decode_file_uri(trimmed).into_iter().collect()
}

fn discover_agy_sessions_in(
    app_dir: &Path,
    query: &ImportDiscoveryQuery<'_>,
) -> Vec<ImportableSession> {
    if let Some(from_db) = discover_agy_from_summaries_db(app_dir, query) {
        return from_db;
    }
    discover_agy_from_history(app_dir, query)
}

fn discover_agy_from_summaries_db(
    app_dir: &Path,
    query: &ImportDiscoveryQuery<'_>,
) -> Option<Vec<ImportableSession>> {
    let db_path = app_dir.join("conversation_summaries.db");
    if !db_path.is_file() {
        return None;
    }
    let conn = open_agy_summaries_ro(&db_path)?;

    let fetch_limit = if query.include_other_dirs {
        query.limit.max(100) as i64
    } else {
        (query.limit.max(200) * 6).min(5000) as i64
    };

    let mut stmt = conn
        .prepare(
            "SELECT conversation_id, title, preview, step_count, last_modified_time,
                    last_user_input_time, workspace_uris, status
             FROM conversation_summaries
             WHERE COALESCE(parent_conversation_id, '') = ''
               AND COALESCE(nesting_depth, 0) = 0
               AND step_count > 0
             ORDER BY last_modified_time DESC
             LIMIT ?1",
        )
        .ok()?;

    let now = now_ms();
    let rows = stmt
        .query_map([fetch_limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1).unwrap_or_default(),
                row.get::<_, String>(2).unwrap_or_default(),
                row.get::<_, i64>(3).unwrap_or(0),
                row.get::<_, String>(4).unwrap_or_default(),
                row.get::<_, String>(5).unwrap_or_default(),
                row.get::<_, String>(6).unwrap_or_default(),
                row.get::<_, String>(7).unwrap_or_default(),
            ))
        })
        .ok()?;

    let mut out = Vec::new();
    for row in rows.flatten() {
        let (conv_id, raw_title, raw_preview, step_count, mod_str, user_str, ws_raw, status) = row;
        if conv_id.trim().is_empty() {
            continue;
        }
        let workspaces = parse_agy_workspace_uris(&ws_raw);
        let matched_ws = workspaces
            .iter()
            .find(|w| path_matches_project(w, query.project_root))
            .cloned();
        let matches_project = matched_ws.is_some();
        if !query.include_other_dirs && !matches_project {
            continue;
        }
        let cwd = matched_ws.or_else(|| workspaces.into_iter().next());
        let transcript_path =
            resolve_agy_brain_transcript(app_dir, &conv_id).map(|p| normalize_path(&p));
        let updated_at = parse_timestamp_ms(&mod_str)
            .or_else(|| parse_timestamp_ms(&user_str))
            .unwrap_or(0);
        let clean_title = summarize_import_text(&raw_title, 80);
        let clean_preview = summarize_import_text(&raw_preview, 140);
        let title = clean_title
            .or_else(|| clean_preview.as_deref().and_then(|p| summarize_import_text(p, 72)))
            .unwrap_or_else(|| "Antigravity session".to_string());
        let preview = clean_preview.filter(|p| !p.eq_ignore_ascii_case(&title));
        let active_externally = status == "CASCADE_RUN_STATUS_RUNNING"
            || (updated_at > 0 && now.saturating_sub(updated_at) < ACTIVE_EXTERNALLY_WINDOW_MS);

        out.push(ImportableSession {
            native_session_id: conv_id,
            harness: HarnessKind::Agy,
            profile_name: query.profile_name.to_string(),
            title,
            preview,
            cwd,
            git_branch: None,
            transcript_path,
            message_count: (step_count > 0).then_some(step_count as u64),
            created_at: None,
            updated_at,
            active_externally,
            matches_project,
            already_imported_session_id: None,
            already_imported_settled: false,
        });

        if out.len() >= query.limit {
            break;
        }
    }

    out.sort_by(|a, b| {
        b.matches_project
            .cmp(&a.matches_project)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    Some(out)
}

fn discover_agy_from_history(
    app_dir: &Path,
    query: &ImportDiscoveryQuery<'_>,
) -> Vec<ImportableSession> {
    let history_path = app_dir.join("history.jsonl");
    let Ok(lines) = read_tail_lines(&history_path, 16 * 1024 * 1024) else {
        return Vec::new();
    };

    #[derive(Default)]
    struct AgyHistoryAgg {
        workspace: Option<String>,
        first_display: Option<String>,
        last_display: Option<String>,
        first_ts: Option<i64>,
        last_ts: i64,
        count: u64,
    }

    let mut by_id: HashMap<String, AgyHistoryAgg> = HashMap::new();
    for line in lines {
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(conv_id) = json_str(&v, &["conversationId", "conversation_id"]) else {
            continue;
        };
        let entry = by_id.entry(conv_id.to_string()).or_default();
        entry.count += 1;
        if let Some(ws) = json_str(&v, &["workspace"]) {
            entry.workspace = decode_file_uri(ws).or_else(|| Some(ws.to_string()));
        }
        if let Some(display) = json_str(&v, &["display"])
            && let Some(clean) = summarize_import_text(display, 140)
        {
            if entry.first_display.is_none() {
                entry.first_display = Some(clean.clone());
            }
            entry.last_display = Some(clean);
        }
        if let Some(ts) = v.get("timestamp").and_then(Value::as_i64) {
            entry.first_ts = Some(entry.first_ts.map_or(ts, |prev| prev.min(ts)));
            entry.last_ts = entry.last_ts.max(ts);
        }
    }

    let now = now_ms();
    let mut out = Vec::new();
    for (conv_id, agg) in by_id {
        let matches_project = agg
            .workspace
            .as_deref()
            .is_some_and(|w| path_matches_project(w, query.project_root));
        if !query.include_other_dirs && !matches_project {
            continue;
        }
        let transcript_path =
            resolve_agy_brain_transcript(app_dir, &conv_id).map(|p| normalize_path(&p));
        let title = agg
            .first_display
            .as_deref()
            .and_then(|d| summarize_import_text(d, 72))
            .unwrap_or_else(|| "Antigravity session".to_string());
        let preview = agg
            .last_display
            .filter(|p| !p.eq_ignore_ascii_case(&title));
        out.push(ImportableSession {
            native_session_id: conv_id,
            harness: HarnessKind::Agy,
            profile_name: query.profile_name.to_string(),
            title,
            preview,
            cwd: agg.workspace,
            git_branch: None,
            transcript_path,
            message_count: Some(agg.count),
            created_at: agg.first_ts,
            updated_at: agg.last_ts,
            active_externally: agg.last_ts > 0
                && now.saturating_sub(agg.last_ts) < ACTIVE_EXTERNALLY_WINDOW_MS,
            matches_project,
            already_imported_session_id: None,
            already_imported_settled: false,
        });
    }

    out.sort_by(|a, b| {
        b.matches_project
            .cmp(&a.matches_project)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    out.truncate(query.limit);
    out
}

fn unwrap_agy_user_request(raw: &str) -> String {
    if let Some(start) = raw.find("<USER_REQUEST>")
        && let Some(end) = raw[start..].find("</USER_REQUEST>")
    {
        let inner = &raw[start + "<USER_REQUEST>".len()..start + end];
        return inner.trim().to_string();
    }
    raw.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interactive_session_takes_its_first_prompt_through_dash_i() {
        let dir = std::env::temp_dir();
        let profile = ProfileConfig {
            harness: HarnessKind::Agy,
            label: None,
            binary: "agy".to_string(),
            badge: None,
            env: std::collections::BTreeMap::new(),
            interactive_args: vec!["--flag".to_string()],
            delegate_args: vec![],
            allow_delegation: None,
            model: Some("gemini".to_string()),
            models: Vec::new(),
            effort: None,
            cache_warning: None,
        };
        let ctx = SessionContext {
            session_id: "s1",
            project_id: "p1",
            profile_name: "agy",
            cwd: &dir,
            eliv_url: "http://127.0.0.1:7420",
            data_dir: &dir,
            eliv_exe: None,
            project_args: &[],
            project_env: &std::collections::BTreeMap::new(),
            attachment_dir: None,
        };
        assert_eq!(AgyProvider.launch_prompt_delivery(), LaunchPromptDelivery::Argument);
        let bare = AgyProvider.build_interactive_spec(&profile, &ctx, None);
        assert_eq!(bare.args, ["--model", "gemini", "--flag"]);
        let prompted = AgyProvider.build_interactive_spec(&profile, &ctx, Some("fix\nthe tests"));
        assert_eq!(
            prompted.args,
            ["--prompt-interactive=fix\nthe tests", "--model", "gemini", "--flag"]
        );
        let leading_dash = AgyProvider.build_interactive_spec(&profile, &ctx, Some("- bullet item"));
        assert_eq!(leading_dash.args[0], "--prompt-interactive=- bullet item");
        assert!(!prompted.env.contains_key("ELIV_DELEGATED"));
    }

    #[test]
    fn project_hooks_preserve_user_hooks_on_install_and_uninstall() {
        let dir = std::env::temp_dir().join(format!("eliv-agy-proj-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join(".agents")).unwrap();
        let hooks_file = dir.join(".agents").join("hooks.json");
        std::fs::write(&hooks_file, r#"{"user-lint":{"Stop":[{"command":"echo ok"}]}}"#).unwrap();

        let exe_v1 = Path::new(r"C:\bin\eliv-v1.exe");
        let exe_v2 = Path::new(r"C:\bin\eliv-v2.exe");

        let status = AgyProvider.install_project_hooks(&dir, &dir, exe_v1).unwrap();
        assert!(status.ready);
        assert!(status.installed);
        assert!(!status.stale);

        // Moving the binary marks it stale without losing user hooks.
        let stale_status = AgyProvider.inspect_project_hooks(&dir, &dir, Some(exe_v2));
        assert!(stale_status.installed);
        assert!(stale_status.stale);
        assert!(!stale_status.ready);

        // Uninstall removes only "eliv" and keeps "user-lint".
        let after = AgyProvider.uninstall_project_hooks(&dir, &dir, Some(exe_v2)).unwrap();
        assert!(!after.installed);
        let remaining: Value = serde_json::from_str(&std::fs::read_to_string(&hooks_file).unwrap()).unwrap();
        assert!(remaining.get("user-lint").is_some());
        assert!(remaining.get("eliv").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn uninstall_deletes_empty_hooks_file() {
        let dir = std::env::temp_dir().join(format!("eliv-agy-empty-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = Path::new(r"C:\bin\eliv.exe");

        AgyProvider.install_project_hooks(&dir, &dir, exe).unwrap();
        assert!(dir.join(".agents").join("hooks.json").is_file());

        AgyProvider.uninstall_project_hooks(&dir, &dir, Some(exe)).unwrap();
        assert!(!dir.join(".agents").join("hooks.json").exists());
        assert!(!dir.join(".agents").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discovers_agy_sessions_from_summaries_db_and_filters_subagents() {
        let dir = std::env::temp_dir().join(format!("eliv-agy-imp-{}", uuid::Uuid::new_v4()));
        let app_dir = dir.join("antigravity-cli");
        let proj_root = dir.join("eliv");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::create_dir_all(&proj_root).unwrap();

        let brain_logs = app_dir
            .join("brain")
            .join("conv-main")
            .join(".system_generated")
            .join("logs");
        std::fs::create_dir_all(&brain_logs).unwrap();
        std::fs::write(brain_logs.join("transcript.jsonl"), "{}\n").unwrap();

        let proj_uri = format!(
            "[\"file:///{}\"]",
            normalize_path(&proj_root).replace('\\', "/")
        );
        let conn = Connection::open(app_dir.join("conversation_summaries.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (
                conversation_id text PRIMARY KEY,
                title text NOT NULL DEFAULT '',
                preview text NOT NULL DEFAULT '',
                step_count integer NOT NULL DEFAULT 0,
                last_modified_time datetime NOT NULL,
                workspace_uris text NOT NULL,
                status text NOT NULL DEFAULT '',
                parent_conversation_id text NOT NULL DEFAULT '',
                nesting_depth integer NOT NULL DEFAULT 0,
                last_user_input_time datetime NOT NULL
            );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO conversation_summaries VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            rusqlite::params![
                "conv-main",
                "Build import dialog",
                "Add per-provider session discovery",
                42,
                "2026-05-10 09:30:00.1250000+00:00",
                proj_uri,
                "CASCADE_RUN_STATUS_RUNNING",
                "",
                0,
                "2026-05-10 09:20:00+00:00",
            ],
        )
        .unwrap();
        // Internal subagent row (must be filtered out)
        conn.execute(
            "INSERT INTO conversation_summaries VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            rusqlite::params![
                "conv-sub",
                "Subagent",
                "Internal helper",
                5,
                "2026-05-10 09:31:00+00:00",
                proj_uri,
                "CASCADE_RUN_STATUS_IDLE",
                "conv-main",
                1,
                "2026-05-10 09:30:00+00:00",
            ],
        )
        .unwrap();
        // Other workspace row
        conn.execute(
            "INSERT INTO conversation_summaries VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            rusqlite::params![
                "conv-other",
                "Other repo task",
                "Different project",
                10,
                "2026-05-10 09:25:00+00:00",
                "[\"file:///C:/other/repo\"]",
                "CASCADE_RUN_STATUS_IDLE",
                "",
                0,
                "2026-05-10 09:20:00+00:00",
            ],
        )
        .unwrap();
        drop(conn);

        let scoped = discover_agy_sessions_in(
            &app_dir,
            &ImportDiscoveryQuery {
                profile_name: "agy",
                project_root: &proj_root,
                include_other_dirs: false,
                limit: 20,
            },
        );
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped[0].native_session_id, "conv-main");
        assert_eq!(scoped[0].title, "Build import dialog");
        assert_eq!(scoped[0].message_count, Some(42));
        assert!(scoped[0].active_externally);
        assert!(scoped[0].transcript_path.is_some());

        let all = discover_agy_sessions_in(
            &app_dir,
            &ImportDiscoveryQuery {
                profile_name: "agy",
                project_root: &proj_root,
                include_other_dirs: true,
                limit: 20,
            },
        );
        assert_eq!(all.len(), 2);
        assert!(all[0].matches_project);
        assert!(!all[1].matches_project);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agy_falls_back_to_history_jsonl_when_db_absent() {
        let dir = std::env::temp_dir().join(format!("eliv-agy-hist-{}", uuid::Uuid::new_v4()));
        let app_dir = dir.join("antigravity-cli");
        let proj_root = dir.join("repo");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::create_dir_all(&proj_root).unwrap();

        std::fs::write(
            app_dir.join("history.jsonl"),
            format!(
                "{}\n",
                json!({
                    "conversationId": "conv-hist-1",
                    "workspace": normalize_path(&proj_root),
                    "display": "Inspect fallback history",
                    "timestamp": 1_700_000_000_000_i64
                })
            ),
        )
        .unwrap();

        let found = discover_agy_sessions_in(
            &app_dir,
            &ImportDiscoveryQuery {
                profile_name: "agy",
                project_root: &proj_root,
                include_other_dirs: false,
                limit: 10,
            },
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].native_session_id, "conv-hist-1");
        assert_eq!(found[0].title, "Inspect fallback history");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agy_probes_single_and_batched_titles_from_summaries_db_with_cursor_cache() {
        let dir = std::env::temp_dir().join(format!("eliv-agy-title-{}", uuid::Uuid::new_v4()));
        let app_dir = dir.join("antigravity-cli");
        std::fs::create_dir_all(&app_dir).unwrap();
        let db_path = app_dir.join("conversation_summaries.db");

        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (
                conversation_id text PRIMARY KEY,
                title text NOT NULL DEFAULT ''
            );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO conversation_summaries VALUES ('conv-1', 'AI Session Naming Design')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO conversation_summaries VALUES ('conv-2', 'Fix Terminal Resize')",
            [],
        )
        .unwrap();
        drop(conn);

        let mut env = std::collections::BTreeMap::new();
        env.insert(
            "ANTIGRAVITY_APP_DATA_DIR".to_string(),
            normalize_path(&app_dir),
        );
        let profile = ProfileConfig {
            harness: HarnessKind::Agy,
            label: Some("Antigravity".to_string()),
            binary: "agy".to_string(),
            badge: None,
            env,
            interactive_args: vec![],
            delegate_args: vec![],
            allow_delegation: Some(false),
            model: None,
            models: vec![],
            effort: None,
            cache_warning: None,
        };
        let make_session = |id: &str, native_id: &str| SessionRecord {
            id: id.to_string(),
            project_id: "p1".to_string(),
            profile_name: "agy".to_string(),
            harness: HarnessKind::Agy,
            kind: eliv_core::types::SessionKind::Interactive,
            parent_session_id: None,
            title: "Antigravity session".to_string(),
            title_source: eliv_core::types::TitleSource::Auto,
            status: SessionStatus::Idle,
            cwd: normalize_path(&dir),
            git_branch: None,
            git_dirty_files: None,
            git_insertions: None,
            git_deletions: None,
            native_session_id: Some(native_id.to_string()),
            transcript_path: None,
            exit_code: None,
            error_message: None,
            created_at: 0,
            updated_at: 0,
            last_activity_at: 0,
            settled_at: None,
        };
        let s1 = make_session("s1", "conv-1");
        let s2 = make_session("s2", "conv-2");

        let batch = AgyProvider.probe_native_titles_batch(&[
            (&s1, Some(&profile), None),
            (&s2, Some(&profile), None),
        ]);
        let p1 = batch[0].as_ref().expect("probe s1");
        let p2 = batch[1].as_ref().expect("probe s2");
        assert_eq!(
            p1.title,
            Some(NativeTitle {
                title: "AI Session Naming Design".to_string(),
                kind: NativeTitleKind::Auto,
            })
        );
        assert_eq!(
            p2.title,
            Some(NativeTitle {
                title: "Fix Terminal Resize".to_string(),
                kind: NativeTitleKind::Auto,
            })
        );

        // Matching cursor skips reopening SQLite.
        assert!(
            AgyProvider
                .probe_native_title(&s1, Some(&profile), Some(p1.cursor))
                .is_none()
        );

        // Updating the title in WAL mode changes the cursor and returns the updated title.
        let conn = Connection::open(&db_path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.execute(
            "UPDATE conversation_summaries SET title = 'Updated Naming Design' WHERE conversation_id = 'conv-1'",
            [],
        )
        .unwrap();
        let updated = AgyProvider
            .probe_native_title(&s1, Some(&profile), Some(p1.cursor))
            .expect("updated probe");
        assert_eq!(
            updated.title,
            Some(NativeTitle {
                title: "Updated Naming Design".to_string(),
                kind: NativeTitleKind::Auto,
            })
        );
        drop(conn);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agy_ro_open_does_not_create_wal_or_shm_sidecars_when_db_is_at_rest() {
        let dir = std::env::temp_dir().join(format!("eliv-agy-wal-ro-{}", uuid::Uuid::new_v4()));
        // Include space and `#` in path to verify SQLite URI encoding on Windows and Unix.
        let app_dir = dir.join("app #1");
        let proj_dir = dir.join("proj");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::create_dir_all(&proj_dir).unwrap();
        let db_path = app_dir.join("conversation_summaries.db");

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            conn.execute_batch(
                "CREATE TABLE conversation_summaries (
                    conversation_id text PRIMARY KEY,
                    title text NOT NULL DEFAULT '',
                    preview text NOT NULL DEFAULT '',
                    step_count integer NOT NULL DEFAULT 0,
                    last_modified_time text NOT NULL DEFAULT '',
                    last_user_input_time text NOT NULL DEFAULT '',
                    workspace_uris text NOT NULL DEFAULT '[]',
                    status text NOT NULL DEFAULT '',
                    parent_conversation_id text NOT NULL DEFAULT '',
                    nesting_depth integer NOT NULL DEFAULT 0
                );",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO conversation_summaries (conversation_id, title, step_count, last_modified_time, workspace_uris)
                 VALUES ('conv-rest', 'Clean WAL Title', 3, '2026-12-01T12:00:00Z', '[]')",
                [],
            )
            .unwrap();
        }

        let wal = sqlite_sidecar_path(&db_path, "-wal");
        let shm = sqlite_sidecar_path(&db_path, "-shm");
        assert!(!wal.exists(), "cleanly closed WAL DB should have no -wal at rest");
        assert!(!shm.exists(), "cleanly closed WAL DB should have no -shm at rest");

        let mut env = BTreeMap::new();
        env.insert(
            "ANTIGRAVITY_APP_DATA_DIR".to_string(),
            normalize_path(&app_dir),
        );
        let profile = ProfileConfig {
            env,
            ..ProfileConfig::starter_for(HarnessKind::Agy)
        };
        let session = SessionRecord {
            id: "s-rest".to_string(),
            project_id: "p1".to_string(),
            profile_name: "agy".to_string(),
            harness: HarnessKind::Agy,
            kind: eliv_core::types::SessionKind::Interactive,
            parent_session_id: None,
            title: "Antigravity session".to_string(),
            title_source: eliv_core::types::TitleSource::Auto,
            status: SessionStatus::Idle,
            cwd: normalize_path(&proj_dir),
            git_branch: None,
            git_dirty_files: None,
            git_insertions: None,
            git_deletions: None,
            native_session_id: Some("conv-rest".to_string()),
            transcript_path: None,
            exit_code: None,
            error_message: None,
            created_at: 0,
            updated_at: 0,
            last_activity_at: 0,
            settled_at: None,
        };

        // Title probe and import discovery must read cleanly without creating -wal / -shm.
        let probed = AgyProvider
            .probe_native_title(&session, Some(&profile), None)
            .expect("probed title");
        assert_eq!(
            probed.title.as_ref().map(|t| t.title.as_str()),
            Some("Clean WAL Title")
        );
        let imported = discover_agy_sessions_in(
            &app_dir,
            &ImportDiscoveryQuery {
                profile_name: "agy",
                project_root: &proj_dir,
                include_other_dirs: true,
                limit: 10,
            },
        );
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].title, "Clean WAL Title");
        assert!(!wal.exists(), "read-only probe must not create -wal sidecar");
        assert!(!shm.exists(), "read-only probe must not create -shm sidecar");

        // While a live writer holds WAL open, fallback normal RO open still sees uncheckpointed writes.
        let writer = Connection::open(&db_path).unwrap();
        writer
            .execute(
                "UPDATE conversation_summaries SET title = 'Live WAL Update' WHERE conversation_id = 'conv-rest'",
                [],
            )
            .unwrap();
        let live_probe = AgyProvider
            .probe_native_title(&session, Some(&profile), Some(probed.cursor))
            .expect("live WAL probe");
        assert_eq!(
            live_probe.title.as_ref().map(|t| t.title.as_str()),
            Some("Live WAL Update")
        );
        drop(writer);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agy_enables_osc7501_by_default_and_honors_overrides() {
        let provider = AgyProvider;
        let cwd = std::env::temp_dir();
        let data_dir = std::env::temp_dir();
        let empty_env = BTreeMap::new();
        let ctx = SessionContext {
            session_id: "s1",
            project_id: "p1",
            profile_name: "agy",
            cwd: &cwd,
            eliv_url: "http://127.0.0.1:4242",
            data_dir: &data_dir,
            eliv_exe: None,
            project_args: &[],
            project_env: &empty_env,
            attachment_dir: None,
        };
        let profile = ProfileConfig::starter_for(HarnessKind::Agy);

        let interactive = provider.build_interactive_spec(&profile, &ctx, None);
        assert_eq!(
            interactive.env.get("AGY_CLI_OSC7501").map(String::as_str),
            Some("on")
        );

        let session = SessionRecord {
            id: "s1".to_string(),
            project_id: "p1".to_string(),
            profile_name: "agy".to_string(),
            harness: HarnessKind::Agy,
            kind: eliv_core::types::SessionKind::Interactive,
            parent_session_id: None,
            title: "Agy session".to_string(),
            title_source: eliv_core::types::TitleSource::Auto,
            status: SessionStatus::Idle,
            cwd: cwd.to_string_lossy().into_owned(),
            native_session_id: Some("conv-1".to_string()),
            transcript_path: None,
            git_branch: None,
            git_dirty_files: None,
            git_insertions: None,
            git_deletions: None,
            exit_code: None,
            error_message: None,
            created_at: 0,
            updated_at: 0,
            last_activity_at: 0,
            settled_at: None,
        };
        let resume = provider.build_resume_spec(&profile, &session, &ctx);
        assert_eq!(
            resume.env.get("AGY_CLI_OSC7501").map(String::as_str),
            Some("on")
        );

        let delegate = provider.build_delegate_spec(&profile, &ctx, "hi", None, None, 1);
        assert_eq!(
            delegate.env.get("AGY_CLI_OSC7501").map(String::as_str),
            Some("on")
        );

        // Profile env override is preserved.
        let mut custom_profile = profile.clone();
        custom_profile
            .env
            .insert("AGY_CLI_OSC7501".to_string(), "off".to_string());
        let over_profile = provider.build_interactive_spec(&custom_profile, &ctx, None);
        assert_eq!(
            over_profile.env.get("AGY_CLI_OSC7501").map(String::as_str),
            Some("off")
        );

        // Project env override is preserved.
        let mut proj_env = BTreeMap::new();
        proj_env.insert("AGY_CLI_OSC7501".to_string(), "off".to_string());
        let proj_ctx = SessionContext {
            project_env: &proj_env,
            attachment_dir: None,
            ..ctx
        };
        let over_project = provider.build_interactive_spec(&profile, &proj_ctx, None);
        assert_eq!(
            over_project.env.get("AGY_CLI_OSC7501").map(String::as_str),
            Some("off")
        );
    }
}
