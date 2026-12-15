use crate::import_util::{
    ACTIVE_EXTERNALLY_WINDOW_MS, encode_claude_project_slug, file_mtime_ms, parse_timestamp_ms,
    path_matches_project, read_head_and_tail_lines, read_tail_lines, summarize_import_text,
};
use crate::util::{
    base_env, extract_plain_content, json_str, push_or_merge_assistant, quote_exe, resolve_binary,
    scrub_env_keys, summarize_tool_args, truncate_output,
};
use crate::{
    HarnessProvider, HookActor, ImportDiscoveryQuery, LaunchPromptDelivery, NativeTitle,
    NativeTitleKind, NativeTitleProbe, NormalizedHookEvent, SessionContext, SubagentHookEvent,
    TitleCursor, TurnHookEvent, file_title_cursor,
};
use eliv_core::config::{ProfileConfig, expand_tilde, normalize_path};
use eliv_core::error::Result;
use eliv_core::titles::clean_native_title;
use eliv_core::transcript::{TranscriptBlock, TranscriptDocument, TranscriptItem, TranscriptRole};
use eliv_core::types::{
    HarnessKind, HookMode, ImportableSession, ProjectProviderStatus, ProviderCapabilities,
    SessionRecord, SessionStatus, SpawnSpec, now_ms,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(crate) const DIRECTORIES_KEY: &str = "ELIV_CLAUDE_DIRECTORIES";
pub struct ClaudeProvider;

impl ClaudeProvider {
    pub fn hooks_file_path(data_dir: &Path) -> PathBuf {
        data_dir.join("hooks").join("claude-hooks.json")
    }

    pub fn delegated_hooks_file_path(data_dir: &Path) -> PathBuf {
        data_dir.join("hooks").join("claude-delegated-hooks.json")
    }

    /// Where the settings of sessions with attachments live (`attachment_settings_path`).
    pub fn attachment_settings_dir(data_dir: &Path) -> PathBuf {
        data_dir.join("hooks").join("attachments")
    }

    /// The settings file of a session that reads the attachment folder `attachments_id`
    /// (`prepare_session_settings`); the daemon deletes it with the folder.
    pub fn attachment_settings_path(data_dir: &Path, attachments_id: &str) -> PathBuf {
        Self::attachment_settings_dir(data_dir).join(format!("{attachments_id}.json"))
    }

    /// Combine attachments and shared access with ELIV's hooks in a single settings file (fresh when the binary
    /// is known, else the shared file's).
    /// Interactive Claude reads a folder listed there without asking, where `--add-dir` stops at a trust dialog for
    /// every folder it has not seen; and a second `--settings` would replace ELIV's hooks instead of adding to them.
    fn prepare_session_settings(ctx: &SessionContext<'_>) -> Result<Option<PathBuf>> {
        let data_dir = ctx.data_dir;
        let eliv_exe = ctx.eliv_exe;
        let mut folders: Vec<String> = ctx
            .project_env
            .get(DIRECTORIES_KEY)
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        let mut id = ctx.session_id;
        if let Some(folder) = ctx.attachment_dir {
            let Some(name) = folder.file_name().and_then(|s| s.to_str()) else {
                return Ok(None);
            };
            id = name;
            folders.push(folder.to_string_lossy().into_owned());
        }
        if folders.is_empty() || !eliv_core::attachments::is_plain_id(id) {
            return Ok(None);
        }
        let mut payload = match eliv_exe {
            Some(exe) => Self::build_hooks_payload(&quote_exe(exe), false),
            None => std::fs::read_to_string(Self::hooks_file_path(data_dir))
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({})),
        };
        if let Some(settings) = payload.as_object_mut() {
            settings.insert(
                "permissions".to_string(),
                json!({ "additionalDirectories": folders }),
            );
        }
        let path = Self::attachment_settings_path(data_dir, id);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&payload).unwrap_or_default(),
        )?;
        Ok(Some(path))
    }

    /// The `--settings` file a launch or resume passes: the attachment settings when the session reads a folder, else
    /// ELIV's shared hooks, written fresh when the `eliv` binary is known, else (where `fallback` allows) an earlier copy.
    fn settings_for(&self, ctx: &SessionContext<'_>, fallback: bool) -> Option<PathBuf> {
        if let Ok(Some(path)) = Self::prepare_session_settings(ctx) {
            return Some(path);
        }
        if let Some(exe) = ctx.eliv_exe
            && let Ok(Some(settings)) = self.prepare_ephemeral(ctx.data_dir, exe)
        {
            return Some(settings);
        }
        let shared = Self::hooks_file_path(ctx.data_dir);
        (fallback && shared.is_file()).then_some(shared)
    }

    fn build_hooks_payload(bin: &str, delegated: bool) -> Value {
        let mut stop_hooks = vec![json!({
            "type": "command",
            "command": format!("{bin} hook claude Stop"),
        })];
        if delegated {
            // Delegated Claude children register an asyncRewake Stop listener so idle follow-ups
            // wake the session natively.
            stop_hooks.push(json!({
                "type": "command",
                "command": format!("{bin} hook claude wait-inbox"),
                "asyncRewake": true,
                "timeout": 120,
            }));
        }

        // All-tool PreToolUse/PostToolUse/PostToolUseFailure + ElicitationResult hooks keep
        // activity accurate, return Waiting → Working as soon as an answered ask/elicitation
        // or permission prompt resumes execution, and (for delegated children) deliver queued
        // mid-turn parent messages at PostToolUse checkpoints.
        json!({
            "hooks": {
                "SessionStart": [{
                    "hooks": [{ "type": "command", "command": format!("{bin} hook claude SessionStart") }]
                }],
                "UserPromptSubmit": [{
                    "hooks": [{ "type": "command", "command": format!("{bin} hook claude UserPromptSubmit") }]
                }],
                "Notification": [{
                    "hooks": [{ "type": "command", "command": format!("{bin} hook claude Notification") }]
                }],
                "PreToolUse": [{
                    "hooks": [{ "type": "command", "command": format!("{bin} hook claude PreToolUse") }]
                }],
                "PostToolUse": [{
                    "hooks": [{ "type": "command", "command": format!("{bin} hook claude PostToolUse") }]
                }],
                "PostToolUseFailure": [{
                    "hooks": [{ "type": "command", "command": format!("{bin} hook claude PostToolUseFailure") }]
                }],
                "ElicitationResult": [{
                    "hooks": [{ "type": "command", "command": format!("{bin} hook claude ElicitationResult") }]
                }],
                "SubagentStart": [{
                    "hooks": [{ "type": "command", "command": format!("{bin} hook claude SubagentStart") }]
                }],
                "SubagentStop": [{
                    "hooks": [{ "type": "command", "command": format!("{bin} hook claude SubagentStop") }]
                }],
                "Stop": [{
                    "hooks": stop_hooks
                }]
            }
        })
    }

    pub fn prepare_delegated_hooks(&self, data_dir: &Path, eliv_exe: &Path) -> Result<PathBuf> {
        let dir = data_dir.join("hooks");
        std::fs::create_dir_all(&dir)?;
        let path = Self::delegated_hooks_file_path(data_dir);
        let bin = quote_exe(eliv_exe);
        let payload = Self::build_hooks_payload(&bin, true);
        std::fs::write(&path, serde_json::to_string_pretty(&payload).unwrap_or_default())?;
        Ok(path)
    }
}

impl HarnessProvider for ClaudeProvider {
    fn plan_context(
        &self,
        request: &crate::context::Request<'_>,
    ) -> std::result::Result<crate::context::Plan, String> {
        let mut plan = crate::context::Plan::default();
        let dirs = request.access(
            &mut plan,
            true,
            "Adds this directory to the session’s permissions.",
        );
        if !dirs.is_empty() {
            plan.env.insert(
                DIRECTORIES_KEY.into(),
                serde_json::to_string(&dirs).map_err(|e| e.to_string())?,
            );
        }
        // Hand-written --add-dir also activates native discovery. Do not
        // send the same guide or skills a second time through SessionStart.
        let load_guides = request
            .env_value("CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let mut selected = request.folders.to_vec();
        for f in &mut selected {
            if !request.has_path("--add-dir", &f.root, true) {
                continue;
            }
            if load_guides
                && matches!(
                    f.instructions.as_deref(),
                    Some("CLAUDE.md" | ".claude/CLAUDE.md")
                )
            {
                f.instructions = None;
                plan.report(
                    f,
                    eliv_core::ContextFeature::Instructions,
                    eliv_core::ContextReadiness::Ready,
                    eliv_core::ContextDelivery::Native,
                    "Claude discovers this guide through the existing --add-dir settings.",
                );
            }
            if f.skills.as_deref() == Some(".claude/skills") {
                f.skills = None;
                plan.report(
                    f,
                    eliv_core::ContextFeature::Skills,
                    eliv_core::ContextReadiness::Ready,
                    eliv_core::ContextDelivery::Native,
                    "Claude discovers these skills through the existing --add-dir flag.",
                );
            }
        }
        let remaining = crate::context::Request {
            folders: &selected,
            ..*request
        };
        plan.hook(&remaining.sources())?;
        plan.hook_reports(
            &remaining,
            eliv_core::ContextReadiness::Ready,
            "Uses ELIV’s session settings when hooks are enabled.",
        );
        Ok(plan)
    }

    fn kind(&self) -> HarnessKind {
        HarnessKind::Claude
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            hook_mode: HookMode::EphemeralCli,
            supports_resume: true,
            supports_transcript: true,
            supports_delegation: true,
            supports_import: true,
            supports_usage: true,
        }
    }

    fn prepare_ephemeral(&self, data_dir: &Path, eliv_exe: &Path) -> Result<Option<PathBuf>> {
        let dir = data_dir.join("hooks");
        std::fs::create_dir_all(&dir)?;
        let path = Self::hooks_file_path(data_dir);
        let bin = quote_exe(eliv_exe);
        let payload = Self::build_hooks_payload(&bin, false);
        std::fs::write(&path, serde_json::to_string_pretty(&payload).unwrap_or_default())?;
        let _ = self.prepare_delegated_hooks(data_dir, eliv_exe)?;
        Ok(Some(path))
    }

    fn inspect_project_hooks(
        &self,
        _project_root: &Path,
        data_dir: &Path,
        _eliv_exe: Option<&Path>,
    ) -> ProjectProviderStatus {
        let path = Self::hooks_file_path(data_dir);
        ProjectProviderStatus {
            harness: HarnessKind::Claude,
            mode: HookMode::EphemeralCli,
            ready: true,
            installed: path.is_file(),
            stale: false,
            path: Some(path.to_string_lossy().into_owned()),
            git_tracked: false,
            detail: "Injected per session via --settings (additive, zero repo or global edits)".to_string(),
        }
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
        Some(crate::util::build_standard_update_spec(profile, cwd, "claude"))
    }

    fn build_interactive_spec(
        &self,
        profile: &ProfileConfig,
        ctx: &SessionContext<'_>,
        prompt: Option<&str>,
    ) -> SpawnSpec {
        let program = resolve_binary(&profile.binary);
        let uuid = uuid::Uuid::new_v4().to_string();
        let mut args = vec!["--session-id".to_string(), uuid.clone()];
        if let Some(settings) = self.settings_for(ctx, true) {
            args.push("--settings".to_string());
            args.push(settings.to_string_lossy().into_owned());
        }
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
        // The positional prompt opens the interactive session with it; `--` keeps a leading dash from reading as a flag
        // and ends a variadic option such as `--add-dir <directories...>` before it.
        if let Some(prompt) = prompt {
            args.push("--".to_string());
            args.push(prompt.to_string());
        }

        SpawnSpec {
            program,
            args,
            cwd: ctx.cwd.to_path_buf(),
            env: base_env(profile, ctx, true),
            env_remove: scrub_env_keys(),
            assigned_native_id: Some(uuid),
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
        let assigned_native_id = if let Some(native_id) = &session.native_session_id {
            args.push("--resume".to_string());
            args.push(native_id.clone());
            Some(native_id.clone())
        } else {
            let uuid = uuid::Uuid::new_v4().to_string();
            args.push("--session-id".to_string());
            args.push(uuid.clone());
            Some(uuid)
        };

        if let Some(settings) = self.settings_for(ctx, false) {
            args.push("--settings".to_string());
            args.push(settings.to_string_lossy().into_owned());
        }
        args.extend(profile.interactive_args.iter().cloned());
        args.extend(ctx.project_args.iter().cloned());

        SpawnSpec {
            program,
            args,
            cwd: ctx.cwd.to_path_buf(),
            env: base_env(profile, ctx, true),
            env_remove: scrub_env_keys(),
            assigned_native_id,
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
        let uuid = uuid::Uuid::new_v4().to_string();
        let mut args = vec!["--session-id".to_string(), uuid.clone()];
        if let Some(exe) = ctx.eliv_exe
            && let Ok(settings) = self.prepare_delegated_hooks(ctx.data_dir, exe)
        {
            args.push("--settings".to_string());
            args.push(settings.to_string_lossy().into_owned());
        } else {
            let fallback = Self::delegated_hooks_file_path(ctx.data_dir);
            if fallback.is_file() {
                args.push("--settings".to_string());
                args.push(fallback.to_string_lossy().into_owned());
            }
        }
        if let Some(m) = model_override.or(profile.model.as_deref()) {
            args.extend(["--model".to_string(), m.to_string()]);
        }
        if let Some(e) = effort_override.or(profile.effort.as_deref()) {
            args.extend(["--effort".to_string(), e.to_string()]);
        }
        args.extend(profile.delegate_args.iter().cloned());
        args.extend(ctx.project_args.iter().cloned());
        args.push("--".to_string());
        args.push(prompt.to_string());

        let mut env = base_env(profile, ctx, true);
        env.insert("ELIV_DELEGATED".to_string(), "1".to_string());
        env.insert("ELIV_DELEGATION_DEPTH".to_string(), depth.to_string());

        SpawnSpec {
            program,
            args,
            cwd: ctx.cwd.to_path_buf(),
            env,
            env_remove: scrub_env_keys(),
            assigned_native_id: Some(uuid),
        }
    }

    fn build_delegate_resume_spec(
        &self,
        profile: &ProfileConfig,
        session: &SessionRecord,
        ctx: &SessionContext<'_>,
        followup_prompt: Option<&str>,
        depth: u32,
    ) -> SpawnSpec {
        let program = resolve_binary(&profile.binary);
        let mut args = Vec::new();
        let assigned_native_id = if let Some(native_id) = &session.native_session_id {
            args.push("--resume".to_string());
            args.push(native_id.clone());
            Some(native_id.clone())
        } else {
            let uuid = uuid::Uuid::new_v4().to_string();
            args.push("--session-id".to_string());
            args.push(uuid.clone());
            Some(uuid)
        };

        if let Some(exe) = ctx.eliv_exe
            && let Ok(settings) = self.prepare_delegated_hooks(ctx.data_dir, exe)
        {
            args.push("--settings".to_string());
            args.push(settings.to_string_lossy().into_owned());
        } else {
            let fallback = Self::delegated_hooks_file_path(ctx.data_dir);
            if fallback.is_file() {
                args.push("--settings".to_string());
                args.push(fallback.to_string_lossy().into_owned());
            }
        }
        args.extend(profile.delegate_args.iter().cloned());
        args.extend(ctx.project_args.iter().cloned());
        if let Some(prompt) = followup_prompt {
            args.push("--".to_string());
            args.push(prompt.to_string());
        }

        let mut env = base_env(profile, ctx, true);
        env.insert("ELIV_DELEGATED".to_string(), "1".to_string());
        env.insert("ELIV_DELEGATION_DEPTH".to_string(), depth.to_string());

        SpawnSpec {
            program,
            args,
            cwd: ctx.cwd.to_path_buf(),
            env,
            env_remove: scrub_env_keys(),
            assigned_native_id,
        }
    }

    fn normalize_hook(&self, event_name: &str, payload: &Value) -> NormalizedHookEvent {
        let native_session_id = json_str(payload, &["session_id"]).map(String::from);
        let transcript_path = json_str(payload, &["transcript_path"]).map(String::from);
        let prompt_text = if event_name == "UserPromptSubmit" {
            json_str(payload, &["prompt", "user_prompt"]).map(String::from)
        } else {
            None
        };
        let touched_file = if event_name == "PostToolUse" {
            let tool = json_str(payload, &["tool_name"]).map(String::from);
            payload
                .pointer("/tool_input/file_path")
                .or_else(|| payload.pointer("/tool_input/path"))
                .and_then(Value::as_str)
                .map(|p| (p.to_string(), tool))
        } else {
            None
        };
        let notification_type = json_str(payload, &["notification_type"]);
        let is_attention_notification = event_name == "Notification"
            && matches!(
                notification_type,
                Some(
                    "permission_prompt"
                        | "worker_permission_prompt"
                        | "elicitation_dialog"
                        | "elicitation_url_dialog"
                        | "agent_needs_input"
                )
            );
        let resumes_work = matches!(
            event_name,
            "PreToolUse" | "PostToolUse" | "PostToolUseFailure" | "ElicitationResult"
        );
        let agent_id = json_str(payload, &["agent_id"]).map(String::from);
        let actor = if is_attention_notification || resumes_work {
            match agent_id {
                Some(id) => HookActor::Subagent(id),
                None if is_attention_notification
                    && notification_type == Some("worker_permission_prompt") =>
                {
                    HookActor::AnySubagent
                }
                None => HookActor::Main,
            }
        } else {
            HookActor::Main
        };
        let next_status = match event_name {
            "SessionStart" | "Stop" => Some((SessionStatus::Idle, None)),
            "UserPromptSubmit" | "SubagentStart" => Some((SessionStatus::Working, None)),
            "Notification" if is_attention_notification => Some((SessionStatus::Waiting, None)),
            _ => None,
        };
        let subagent_event = match event_name {
            "SessionStart" => Some(SubagentHookEvent::ClearAll),
            "SubagentStart" => Some(SubagentHookEvent::Started(
                json_str(payload, &["agent_id"])
                    .unwrap_or("subagent")
                    .to_string(),
            )),
            "SubagentStop" => Some(SubagentHookEvent::Stopped(
                json_str(payload, &["agent_id"])
                    .unwrap_or("subagent")
                    .to_string(),
            )),
            _ => None,
        };
        let turn_event = match event_name {
            "UserPromptSubmit" => Some(TurnHookEvent::TurnStart),
            "Stop" => Some(TurnHookEvent::TurnEnd {
                last_assistant_message: json_str(payload, &["last_assistant_message"])
                    .map(String::from),
                stop_hook_active: payload
                    .get("stop_hook_active")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                error: None,
            }),
            _ => None,
        };
        NormalizedHookEvent {
            native_session_id,
            transcript_path,
            prompt_text,
            native_title: None,
            touched_file,
            next_status,
            record_activity: matches!(
                event_name,
                "UserPromptSubmit"
                    | "PreToolUse"
                    | "PostToolUse"
                    | "PostToolUseFailure"
                    | "ElicitationResult"
                    | "SubagentStart"
                    | "SubagentStop"
                    | "Stop"
            ) || is_attention_notification,
            refresh_git: matches!(event_name, "Stop" | "SubagentStop"),
            turn_event,
            is_post_tool_checkpoint: event_name == "PostToolUse",
            subagent_event,
            // Claude starts the compacted conversation with a `SessionStart` whose `source` is `compact`.
            compacted: event_name == "SessionStart" && json_str(payload, &["source"]) == Some("compact"),
            actor,
            resumes_work,
        }
    }

    fn resolve_transcript_path(
        &self,
        session: &SessionRecord,
        profile: Option<&ProfileConfig>,
    ) -> Option<PathBuf> {
        let native_id = session.native_session_id.as_deref()?;
        let cfg_dir = claude_config_dir(profile)?;
        let projects_dir = cfg_dir.join("projects");
        if !projects_dir.is_dir() {
            return None;
        }
        let target_file = format!("{native_id}.jsonl");
        let entries = std::fs::read_dir(&projects_dir).ok()?;
        for entry in entries.flatten() {
            let candidate = entry.path().join(&target_file);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    fn discover_importable_sessions(
        &self,
        profile: &ProfileConfig,
        query: &ImportDiscoveryQuery<'_>,
    ) -> Vec<ImportableSession> {
        let Some(cfg_dir) = claude_config_dir(Some(profile)) else {
            return Vec::new();
        };
        discover_claude_sessions_in(&cfg_dir, query)
    }

    fn probe_native_title(
        &self,
        session: &SessionRecord,
        profile: Option<&ProfileConfig>,
        known_cursor: Option<TitleCursor>,
    ) -> Option<NativeTitleProbe> {
        let path = crate::resolve_transcript_path(session, profile)?;
        let cursor = file_title_cursor(&path)?;
        if known_cursor == Some(cursor) {
            return None;
        }
        let (head_lines, tail_lines) = read_head_and_tail_lines(&path, 64 * 1024, 256 * 1024).ok()?;
        let mut custom_title: Option<String> = None;
        let mut ai_title: Option<String> = None;
        for line in head_lines.iter().chain(tail_lines.iter()) {
            if !line.contains("\"ai-title\"") && !line.contains("\"custom-title\"") {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            match v.get("type").and_then(Value::as_str).unwrap_or("") {
                "custom-title" => {
                    if let Some(raw) = json_str(&v, &["customTitle", "title"])
                        && let Some(clean) = clean_native_title(raw)
                    {
                        custom_title = Some(clean);
                    }
                }
                "ai-title" => {
                    if let Some(raw) = json_str(&v, &["aiTitle", "title"])
                        && let Some(clean) = clean_native_title(raw)
                    {
                        ai_title = Some(clean);
                    }
                }
                _ => {}
            }
        }
        let title = if let Some(custom) = custom_title {
            Some(NativeTitle {
                title: custom,
                kind: NativeTitleKind::Custom,
            })
        } else {
            ai_title.map(|ai| NativeTitle {
                title: ai,
                kind: NativeTitleKind::Auto,
            })
        };
        Some(NativeTitleProbe { title, cursor })
    }

    fn discover_usage_files(&self, profile: &ProfileConfig) -> Vec<crate::UsageTranscriptFile> {
        crate::usage::discover_claude_usage_files(profile)
    }

    fn parse_usage_lines(
        &self,
        lines: &[String],
        base_line: u64,
        is_subagent: bool,
        fallback_ts_ms: i64,
    ) -> Vec<eliv_core::usage::UsageEvent> {
        crate::usage::parse_claude_usage_lines(lines, base_line, is_subagent, fallback_ts_ms)
    }

    fn parse_transcript_lines(
        &self,
        session_id: &str,
        native_session_id: Option<String>,
        lines: &[String],
    ) -> TranscriptDocument {
        let mut items: Vec<TranscriptItem> = Vec::new();
        let mut model: Option<String> = None;
        let mut ai_title: Option<String> = None;
        let mut custom_title: Option<String> = None;
        let mut total_in = 0u64;
        let mut total_out = 0u64;
        let mut total_cache_read = 0u64;
        let mut total_cache_write = 0u64;
        let mut seen_usage_msg_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut skip_compact_output = false;

        for (idx, line) in lines.iter().enumerate() {
            if !is_relevant_claude_line(line) {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let entry_type = v.get("type").and_then(Value::as_str).unwrap_or("");
            if entry_type == "custom-title" {
                if let Some(title) = json_str(&v, &["customTitle", "title"])
                    && let Some(clean) = clean_native_title(title)
                {
                    custom_title = Some(clean);
                }
                continue;
            }
            if entry_type == "ai-title" {
                if let Some(title) = json_str(&v, &["aiTitle", "title"])
                    && let Some(clean) = clean_native_title(title)
                {
                    ai_title = Some(clean);
                }
                continue;
            }
            let ts = v.get("timestamp").and_then(Value::as_str).map(String::from);

            if entry_type == "summary" {
                if let Some(summary) = v.get("summary").and_then(Value::as_str) {
                    items.push(TranscriptItem {
                        id: format!("cl-{idx}"),
                        role: TranscriptRole::System,
                        timestamp: ts,
                        model: None,
                        blocks: vec![TranscriptBlock::Notice {
                            text: summary.to_string(),
                        }],
                    });
                }
                continue;
            }

            if entry_type == "system" {
                if v.get("subtype").and_then(Value::as_str) == Some("compact_boundary") {
                    let meta = v.get("compactMetadata");
                    let meta_u64 = |key: &str| meta.and_then(|m| m.get(key)).and_then(Value::as_u64);
                    items.push(crate::util::compaction_item(
                        format!("cl-{idx}"),
                        ts,
                        TranscriptBlock::Compaction {
                            summary: None,
                            trigger: meta
                                .and_then(|m| m.get("trigger"))
                                .and_then(Value::as_str)
                                .map(String::from),
                            tokens_before: meta_u64("preTokens"),
                            tokens_after: meta_u64("postTokens"),
                        },
                    ));
                }
                continue;
            }

            if !matches!(entry_type, "user" | "assistant") {
                continue;
            }
            if v.get("isMeta").and_then(Value::as_bool).unwrap_or(false)
                || v.get("isSidechain").and_then(Value::as_bool).unwrap_or(false)
            {
                continue;
            }

            let Some(msg) = v.get("message") else {
                continue;
            };
            let role = msg.get("role").and_then(Value::as_str).unwrap_or(entry_type);

            // The summary Claude resumes from is logged as a user entry right after the boundary.
            if v.get("isCompactSummary").and_then(Value::as_bool).unwrap_or(false) {
                let text = extract_plain_content(msg.get("content"));
                attach_compaction_summary(&mut items, format!("cl-{idx}"), ts, text);
                continue;
            }
            // Harness commands (`/model`, `/compact`) and their output are logged as user entries too.
            if role == "user"
                && let Some(text) = msg.get("content").and_then(Value::as_str)
                && let Some(echo) = parse_command_echo(text)
            {
                let after_compact_command = std::mem::take(&mut skip_compact_output);
                match echo {
                    // The compaction item already says it; `/compact` is logged after its own boundary.
                    CommandEcho::Command { name, .. } if name == "/compact" => skip_compact_output = true,
                    CommandEcho::Command { name, args } => items.push(TranscriptItem {
                        id: format!("cl-{idx}"),
                        role: TranscriptRole::User,
                        timestamp: ts,
                        model: None,
                        blocks: vec![TranscriptBlock::Command { name, args }],
                    }),
                    CommandEcho::Output(output) if !after_compact_command && !output.is_empty() => {
                        items.push(TranscriptItem {
                            id: format!("cl-{idx}"),
                            role: TranscriptRole::System,
                            timestamp: ts,
                            model: None,
                            blocks: vec![TranscriptBlock::Notice { text: output }],
                        });
                    }
                    CommandEcho::Output(_) => {}
                }
                continue;
            }
            skip_compact_output = false;

            if role == "assistant" {
                if let Some(m) = msg.get("model").and_then(Value::as_str) {
                    model = Some(m.to_string());
                }
                if let Some(usage) = msg.get("usage") {
                    let count_it = match msg.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                        Some(mid) => seen_usage_msg_ids.insert(mid.to_string()),
                        None => true,
                    };
                    if count_it {
                        let t = crate::usage::extract_claude_tokens(usage);
                        total_in += t.total_prompt();
                        total_cache_read += t.cache_read;
                        total_cache_write += t.cache_write_total();
                        total_out += t.output;
                    }
                }
                let blocks = parse_anthropic_blocks(msg.get("content"));
                if !blocks.is_empty() {
                    push_or_merge_assistant(&mut items, format!("cl-{idx}"), ts, model.clone(), blocks);
                }
            } else if role == "user" {
                let (user_texts, tool_results) = split_claude_user_content(msg.get("content"));
                if !tool_results.is_empty() {
                    push_or_merge_assistant(
                        &mut items,
                        format!("cl-tr-{idx}"),
                        ts.clone(),
                        model.clone(),
                        tool_results,
                    );
                }
                if !user_texts.is_empty() {
                    items.push(TranscriptItem {
                        id: format!("cl-{idx}"),
                        role: TranscriptRole::User,
                        timestamp: ts,
                        model: None,
                        blocks: user_texts,
                    });
                }
            }
        }

        let suggested_title_is_custom = custom_title.is_some();
        let suggested_title = custom_title.or(ai_title);
        let total_items = items.len();
        TranscriptDocument {
            session_id: session_id.to_string(),
            harness: HarnessKind::Claude,
            native_session_id,
            source_path: None,
            model,
            suggested_title,
            suggested_title_is_custom,
            total_input_tokens: total_in,
            total_output_tokens: total_out,
            total_cache_read_tokens: total_cache_read,
            total_cache_write_tokens: total_cache_write,
            total_items,
            start_index: 0,
            has_more: false,
            anchor_index: None,
            items,
        }
    }
}

pub(crate) fn claude_config_dir(profile: Option<&ProfileConfig>) -> Option<PathBuf> {
    if let Some(explicit) = profile.and_then(|p| p.env.get("CLAUDE_CONFIG_DIR")) {
        return Some(PathBuf::from(expand_tilde(explicit)));
    }
    Some(dirs::home_dir()?.join(".claude"))
}

#[derive(Default)]
struct ClaudeHistoryMeta {
    first_display: Option<String>,
    last_display: Option<String>,
    last_ts_ms: Option<i64>,
    project_cwd: Option<String>,
}

fn load_claude_history(cfg_dir: &Path) -> HashMap<String, ClaudeHistoryMeta> {
    let mut map: HashMap<String, ClaudeHistoryMeta> = HashMap::new();
    let history_path = cfg_dir.join("history.jsonl");
    let Ok(lines) = read_tail_lines(&history_path, 16 * 1024 * 1024) else {
        return map;
    };
    for line in lines {
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(sid) = json_str(&v, &["sessionId", "session_id"]) else {
            continue;
        };
        let entry = map.entry(sid.to_string()).or_default();
        if let Some(display) = json_str(&v, &["display"])
            && let Some(clean) = summarize_import_text(display, 140)
        {
            if entry.first_display.is_none() {
                entry.first_display = Some(clean.clone());
            }
            entry.last_display = Some(clean);
        }
        if let Some(proj) = json_str(&v, &["project"]) {
            entry.project_cwd = Some(proj.to_string());
        }
        if let Some(ts) = v.get("timestamp").and_then(Value::as_i64) {
            entry.last_ts_ms = Some(entry.last_ts_ms.map_or(ts, |prev| prev.max(ts)));
        }
    }
    map
}

fn discover_claude_sessions_in(
    cfg_dir: &Path,
    query: &ImportDiscoveryQuery<'_>,
) -> Vec<ImportableSession> {
    let projects_dir = cfg_dir.join("projects");
    if !projects_dir.is_dir() {
        return Vec::new();
    }

    let history = load_claude_history(cfg_dir);
    let target_slug = encode_claude_project_slug(query.project_root).to_ascii_lowercase();

    struct Candidate {
        native_id: String,
        path: PathBuf,
        mtime_ms: i64,
        priority_match: bool,
        exact_slug: bool,
    }

    let mut candidates = Vec::new();
    let Ok(dir_entries) = std::fs::read_dir(&projects_dir) else {
        return Vec::new();
    };
    for proj_entry in dir_entries.flatten() {
        let proj_path = proj_entry.path();
        if !proj_path.is_dir() {
            continue;
        }
        let dir_slug = proj_entry.file_name().to_string_lossy().to_ascii_lowercase();
        let exact_slug = !target_slug.is_empty() && dir_slug == target_slug;
        let slug_likely = exact_slug
            || (!target_slug.is_empty() && dir_slug.starts_with(&format!("{target_slug}-")));

        let Ok(files) = std::fs::read_dir(&proj_path) else {
            continue;
        };
        for file_entry in files.flatten() {
            let file_path = file_entry.path();
            if !file_path.is_file() {
                continue;
            }
            if file_path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let Some(stem) = file_path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if stem.is_empty() || stem.starts_with("agent-") {
                continue;
            }
            let Ok(meta) = file_entry.metadata() else {
                continue;
            };
            if meta.len() < 20 {
                continue;
            }
            let mtime_ms = file_mtime_ms(&meta);
            let hist_cwd = history.get(stem).and_then(|h| h.project_cwd.as_deref());
            let hist_match =
                hist_cwd.is_some_and(|cwd| path_matches_project(cwd, query.project_root));
            if !query.include_other_dirs {
                // Skip sessions known to belong to another project before opening multi-MiB JSONL files.
                if let Some(cwd) = hist_cwd
                    && !path_matches_project(cwd, query.project_root)
                {
                    continue;
                }
                if !hist_match && !slug_likely {
                    continue;
                }
            }
            candidates.push(Candidate {
                native_id: stem.to_string(),
                path: file_path,
                mtime_ms,
                priority_match: hist_match || slug_likely,
                exact_slug,
            });
        }
    }

    candidates.sort_by(|a, b| {
        b.priority_match
            .cmp(&a.priority_match)
            .then_with(|| b.mtime_ms.cmp(&a.mtime_ms))
    });

    let now = now_ms();
    let max_inspect = if query.include_other_dirs {
        (query.limit.max(50) * 4).clamp(200, 1000)
    } else {
        query.limit.max(2000)
    };
    let mut results = Vec::new();

    for cand in candidates.into_iter().take(max_inspect) {
        let hist = history.get(&cand.native_id);
        let Ok((head_lines, tail_lines)) = read_head_and_tail_lines(&cand.path, 64 * 1024, 64 * 1024)
        else {
            continue;
        };

        let mut cwd: Option<String> = None;
        let mut git_branch: Option<String> = None;
        let mut created_at: Option<i64> = None;
        let mut custom_title: Option<String> = None;
        let mut ai_title: Option<String> = None;
        let mut first_user_prompt: Option<String> = None;
        let mut has_turn = hist.is_some();

        for line in head_lines.iter().chain(tail_lines.iter()) {
            let needs_meta = cwd.is_none() || git_branch.is_none() || created_at.is_none();
            let interesting = line.contains("\"type\":\"user\"")
                || line.contains("\"type\": \"user\"")
                || line.contains("\"type\":\"assistant\"")
                || line.contains("\"type\": \"assistant\"")
                || line.contains("\"ai-title\"")
                || line.contains("\"custom-title\"")
                || (needs_meta && (line.contains("\"cwd\"") || line.contains("\"gitBranch\"")));
            if !interesting {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if cwd.is_none()
                && let Some(c) = json_str(&v, &["cwd"])
            {
                cwd = Some(c.to_string());
            }
            if let Some(b) = json_str(&v, &["gitBranch"]) {
                git_branch = Some(b.to_string());
            }
            if created_at.is_none()
                && let Some(ts) = json_str(&v, &["timestamp"]).and_then(parse_timestamp_ms)
            {
                created_at = Some(ts);
            }
            let entry_type = v.get("type").and_then(Value::as_str).unwrap_or("");
            match entry_type {
                "custom-title" => {
                    if let Some(t) = json_str(&v, &["customTitle", "title"])
                        && let Some(clean) = summarize_import_text(t, 80)
                    {
                        custom_title = Some(clean);
                    }
                }
                "ai-title" => {
                    if let Some(t) = json_str(&v, &["aiTitle", "title"])
                        && let Some(clean) = summarize_import_text(t, 80)
                    {
                        ai_title = Some(clean);
                    }
                }
                "user" => {
                    let is_meta = v.get("isMeta").and_then(Value::as_bool).unwrap_or(false)
                        || v.get("isSidechain").and_then(Value::as_bool).unwrap_or(false);
                    if !is_meta {
                        has_turn = true;
                        if first_user_prompt.is_none()
                            && let Some(msg) = v.get("message")
                        {
                            let raw = extract_plain_content(msg.get("content"));
                            if let Some(clean) = summarize_import_text(&raw, 140) {
                                first_user_prompt = Some(clean);
                            }
                        }
                    }
                }
                "assistant" => {
                    let is_meta = v.get("isMeta").and_then(Value::as_bool).unwrap_or(false)
                        || v.get("isSidechain").and_then(Value::as_bool).unwrap_or(false);
                    if !is_meta {
                        has_turn = true;
                    }
                }
                _ => {}
            }
        }

        if !has_turn {
            continue;
        }

        let resolved_cwd = cwd
            .or_else(|| hist.and_then(|h| h.project_cwd.clone()))
            .or_else(|| cand.exact_slug.then(|| normalize_path(query.project_root)));
        let matches_project = resolved_cwd
            .as_deref()
            .is_some_and(|c| path_matches_project(c, query.project_root));
        if !query.include_other_dirs && !matches_project {
            continue;
        }

        let prompt_fallback = first_user_prompt
            .as_deref()
            .or_else(|| hist.and_then(|h| h.first_display.as_deref()));
        let title = custom_title
            .or(ai_title)
            .or_else(|| prompt_fallback.and_then(|p| summarize_import_text(p, 72)))
            .unwrap_or_else(|| "Claude session".to_string());

        let preview_raw = hist
            .and_then(|h| h.last_display.as_deref())
            .or(prompt_fallback);
        let preview = preview_raw
            .filter(|p| !p.eq_ignore_ascii_case(&title))
            .map(String::from);

        let updated_at = hist
            .and_then(|h| h.last_ts_ms)
            .map_or(cand.mtime_ms, |hts| cand.mtime_ms.max(hts));

        results.push(ImportableSession {
            native_session_id: cand.native_id,
            harness: HarnessKind::Claude,
            profile_name: query.profile_name.to_string(),
            title,
            preview,
            cwd: resolved_cwd,
            git_branch,
            transcript_path: Some(normalize_path(&cand.path)),
            message_count: None,
            created_at,
            updated_at,
            active_externally: now.saturating_sub(updated_at) < ACTIVE_EXTERNALLY_WINDOW_MS,
            matches_project,
            already_imported_session_id: None,
            already_imported_settled: false,
        });

        if results.len() >= query.limit {
            break;
        }
    }

    results.sort_by(|a, b| {
        b.matches_project
            .cmp(&a.matches_project)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    results
}

fn is_relevant_claude_line(line: &str) -> bool {
    line.contains("\"type\":\"user\"")
        || line.contains("\"type\": \"user\"")
        || line.contains("\"type\":\"assistant\"")
        || line.contains("\"type\": \"assistant\"")
        || line.contains("\"type\":\"summary\"")
        || line.contains("\"type\": \"summary\"")
        || line.contains("\"type\":\"ai-title\"")
        || line.contains("\"type\": \"ai-title\"")
        || line.contains("\"type\":\"custom-title\"")
        || line.contains("\"type\": \"custom-title\"")
        || line.contains("compact_boundary")
}

/// A harness command Claude logged as a user entry: the command itself, or what it printed.
enum CommandEcho {
    Command { name: String, args: Option<String> },
    Output(String),
}

fn tag_body<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&format!("</{tag}>"))? + start;
    Some(text[start..end].trim())
}

fn parse_command_echo(text: &str) -> Option<CommandEcho> {
    let text = text.trim_start();
    if text.starts_with("<command-name>") || text.starts_with("<command-message>") {
        let name = tag_body(text, "command-name")?.to_string();
        if name.is_empty() {
            return None;
        }
        let args = tag_body(text, "command-args")
            .filter(|a| !a.is_empty())
            .map(String::from);
        return Some(CommandEcho::Command { name, args });
    }
    for tag in ["local-command-stdout", "local-command-stderr"] {
        if text.starts_with(&format!("<{tag}>")) {
            let body = tag_body(text, tag).unwrap_or_default();
            return Some(CommandEcho::Output(crate::util::strip_ansi(body).trim().to_string()));
        }
    }
    None
}

/// Puts the summary on the compaction item the boundary just made, or makes one when a tail read starts after it.
fn attach_compaction_summary(
    items: &mut Vec<TranscriptItem>,
    id: String,
    timestamp: Option<String>,
    text: String,
) {
    let summary = Some(text).filter(|t| !t.is_empty());
    if let Some(last) = items.last_mut()
        && let [TranscriptBlock::Compaction { summary: slot @ None, .. }] = last.blocks.as_mut_slice()
    {
        *slot = summary;
        return;
    }
    items.push(crate::util::compaction_item(
        id,
        timestamp,
        TranscriptBlock::Compaction {
            summary,
            trigger: None,
            tokens_before: None,
            tokens_after: None,
        },
    ));
}

fn strip_system_reminders(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("<system-reminder>") {
        out.push_str(&rest[..start]);
        let after = &rest[start + "<system-reminder>".len()..];
        if let Some(end) = after.find("</system-reminder>") {
            rest = &after[end + "</system-reminder>".len()..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

fn parse_anthropic_blocks(content: Option<&Value>) -> Vec<TranscriptBlock> {
    let Some(content) = content else {
        return Vec::new();
    };
    if let Some(s) = content.as_str() {
        return if s.trim().is_empty() {
            Vec::new()
        } else {
            vec![TranscriptBlock::Text {
                text: s.trim().to_string(),
            }]
        };
    }
    let Some(arr) = content.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for part in arr {
        match part.get("type").and_then(Value::as_str).unwrap_or("") {
            "text" => {
                if let Some(t) = part.get("text").and_then(Value::as_str)
                    && !t.trim().is_empty()
                {
                    out.push(TranscriptBlock::Text {
                        text: t.trim().to_string(),
                    });
                }
            }
            "thinking" => {
                if let Some(t) = part.get("thinking").and_then(Value::as_str)
                    && !t.trim().is_empty()
                {
                    out.push(TranscriptBlock::Thinking {
                        text: t.trim().to_string(),
                    });
                }
            }
            "tool_use" => {
                let name = part
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("tool")
                    .to_string();
                let args = part.get("input").cloned().unwrap_or(Value::Null);
                let summary = summarize_tool_args(&name, &args);
                out.push(TranscriptBlock::ToolCall {
                    id: part.get("id").and_then(Value::as_str).map(String::from),
                    name,
                    summary,
                    args,
                });
            }
            _ => {}
        }
    }
    out
}

fn split_claude_user_content(content: Option<&Value>) -> (Vec<TranscriptBlock>, Vec<TranscriptBlock>) {
    let Some(content) = content else {
        return (Vec::new(), Vec::new());
    };
    if let Some(s) = content.as_str() {
        let clean = strip_system_reminders(s);
        return if clean.is_empty() {
            (Vec::new(), Vec::new())
        } else {
            (vec![TranscriptBlock::Text { text: clean }], Vec::new())
        };
    }
    let Some(arr) = content.as_array() else {
        return (Vec::new(), Vec::new());
    };
    let mut texts = Vec::new();
    let mut results = Vec::new();
    for part in arr {
        match part.get("type").and_then(Value::as_str).unwrap_or("") {
            "text" => {
                if let Some(t) = part.get("text").and_then(Value::as_str) {
                    let clean = strip_system_reminders(t);
                    if !clean.is_empty() {
                        texts.push(TranscriptBlock::Text { text: clean });
                    }
                }
            }
            "tool_result" => {
                let raw = extract_plain_content(part.get("content"));
                let (output, truncated) = truncate_output(&raw);
                results.push(TranscriptBlock::ToolResult {
                    call_id: part.get("tool_use_id").and_then(Value::as_str).map(String::from),
                    name: None,
                    output,
                    is_error: part.get("is_error").and_then(Value::as_bool).unwrap_or(false),
                    truncated,
                });
            }
            _ => {}
        }
    }
    (texts, results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn claude_skips_api_blobs_and_supports_windowing() {
        let lines = vec![
            r#"{"type":"user","timestamp":"2026-05-10T11:00:00Z","message":{"role":"user","content":"hi there"}}"#.to_string(),
            r#"{"type":"api-request-blob","message":{"role":"user","content":[{"type":"text","text":"<system-reminder>secret</system-reminder>"},{"type":"text","text":"hi there"}]}}"#.to_string(),
            r#"{"type":"user","isMeta":true,"message":{"role":"user","content":"meta stuff"}}"#.to_string(),
            r#"{"type":"ai-title","aiTitle":"Quick greeting"}"#.to_string(),
            r#"{"type":"assistant","timestamp":"2026-05-10T11:00:02Z","message":{"role":"assistant","model":"claude-opus-5-5","content":[{"type":"text","text":"Hello!"}]}}"#.to_string(),
        ];

        let doc = ClaudeProvider.parse_transcript_lines("s4", None, &lines);
        assert_eq!(doc.items.len(), 2);
        assert_eq!(doc.suggested_title.as_deref(), Some("Quick greeting"));
        let page = doc.window(1, None);
        assert_eq!(page.items.len(), 1);
        assert!(page.has_more);
    }

    #[test]
    fn claude_compaction_becomes_one_item_and_harness_commands_are_not_prompts() {
        let lines = vec![
            r#"{"type":"system","subtype":"compact_boundary","timestamp":"2026-05-10T10:00:00Z","compactMetadata":{"trigger":"manual","preTokens":120000,"postTokens":12000}}"#.to_string(),
            r#"{"type":"user","isCompactSummary":true,"message":{"role":"user","content":"The summary."}}"#.to_string(),
            r#"{"type":"user","isMeta":true,"message":{"role":"user","content":"<local-command-caveat>Caveat</local-command-caveat>"}}"#.to_string(),
            r#"{"type":"user","message":{"role":"user","content":"<command-name>/compact</command-name>\n<command-message>compact</command-message>\n<command-args></command-args>"}}"#.to_string(),
            r#"{"type":"user","message":{"role":"user","content":"<local-command-stdout>\u001b[2mCompacted (ctrl+o to see full summary)\u001b[22m</local-command-stdout>"}}"#.to_string(),
            r#"{"type":"user","message":{"role":"user","content":"<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args>opus</command-args>"}}"#.to_string(),
            r#"{"type":"user","message":{"role":"user","content":"<local-command-stdout>Set model to \u001b[1mopus\u001b[22m</local-command-stdout>"}}"#.to_string(),
        ];
        let doc = ClaudeProvider.parse_transcript_lines("s1", None, &lines);
        assert_eq!(doc.items.len(), 3);

        // The boundary and its summary are one item; `/compact` and its output add nothing to it.
        assert_eq!(doc.items[0].role, TranscriptRole::System);
        match &doc.items[0].blocks[0] {
            TranscriptBlock::Compaction { summary, trigger, tokens_before, tokens_after } => {
                assert_eq!(summary.as_deref(), Some("The summary."));
                assert_eq!(trigger.as_deref(), Some("manual"));
                assert_eq!((*tokens_before, *tokens_after), (Some(120_000), Some(12_000)));
            }
            other => panic!("expected a compaction, got {other:?}"),
        }
        match &doc.items[1].blocks[0] {
            TranscriptBlock::Command { name, args } => {
                assert_eq!(name, "/model");
                assert_eq!(args.as_deref(), Some("opus"));
            }
            other => panic!("expected a command, got {other:?}"),
        }
        match &doc.items[2].blocks[0] {
            TranscriptBlock::Notice { text } => assert_eq!(text, "Set model to opus"),
            other => panic!("expected a notice, got {other:?}"),
        }
        assert!(matches!(
            eliv_core::compaction_tail(&doc.items),
            eliv_core::CompactionTail::Compacted { .. }
        ));
    }

    #[test]
    fn claude_session_start_after_a_compaction_reports_it() {
        let compacted = ClaudeProvider.normalize_hook("SessionStart", &json!({ "source": "compact" }));
        assert!(compacted.compacted);
        assert!(!ClaudeProvider.normalize_hook("SessionStart", &json!({ "source": "resume" })).compacted);
        assert!(!ClaudeProvider.normalize_hook("Stop", &json!({ "source": "compact" })).compacted);
    }

    #[test]
    fn claude_interactive_assigns_uuid_and_env() {
        let mut env = BTreeMap::new();
        env.insert("CLAUDE_CONFIG_DIR".to_string(), "~/.claude-alt".to_string());
        let profile = ProfileConfig {
            harness: HarnessKind::Claude,
            label: Some("Claude Alt".to_string()),
            binary: "claude".to_string(),
            badge: None,
            env,
            interactive_args: vec![],
            delegate_args: vec!["--permission-mode".to_string(), "acceptEdits".to_string()],
            allow_delegation: Some(true),
            model: None,
            models: Vec::new(),
            effort: None,
            cache_warning: None,
        };
        let dir = std::env::temp_dir().join(format!("eliv-cl-del-{}", uuid::Uuid::new_v4()));
        let exe = Path::new(r"C:\bin\eliv.exe");
        let ctx = SessionContext {
            session_id: "sess_1",
            project_id: "proj_1",
            profile_name: "claude-alt",
            cwd: Path::new("."),
            eliv_url: "http://127.0.0.1:7420",
            data_dir: &dir,
            eliv_exe: Some(exe),
            project_args: &[],
            project_env: &std::collections::BTreeMap::new(),
            attachment_dir: None,
        };
        let spec = ClaudeProvider.build_interactive_spec(&profile, &ctx, None);
        assert!(spec.assigned_native_id.is_some());
        assert_eq!(spec.args[0], "--session-id");
        assert!(!spec.args.iter().any(|a| a == "--"));

        // A first prompt is the last argument, behind `--`, exactly as written.
        let prompt = "-fix `src/**/*.ts`\n\"quoted\" & more";
        let with_prompt = ClaudeProvider.build_interactive_spec(&profile, &ctx, Some(prompt));
        assert_eq!(ClaudeProvider.launch_prompt_delivery(), LaunchPromptDelivery::Argument);
        assert_eq!(with_prompt.args[with_prompt.args.len() - 2..], ["--".to_string(), prompt.to_string()]);
        assert!(!with_prompt.env.contains_key("ELIV_DELEGATED"));
        assert!(spec.env.get("CLAUDE_CONFIG_DIR").is_some_and(|v| v.ends_with(".claude-alt")));

        let del_spec = ClaudeProvider.build_delegate_spec(
            &profile,
            &ctx,
            "-leading dash prompt",
            Some("claude-sonnet"),
            Some("medium"),
            1,
        );
        assert!(!del_spec.args.iter().any(|a| a == "-p"));
        assert!(del_spec.args.iter().any(|a| a.ends_with("claude-delegated-hooks.json")));
        let dash_pos = del_spec.args.iter().position(|a| a == "--").expect("-- separator");
        assert_eq!(del_spec.args[dash_pos + 1], "-leading dash prompt");
        assert_eq!(del_spec.env.get("ELIV_DELEGATED").map(String::as_str), Some("1"));
        assert_eq!(del_spec.env.get("ELIV_DELEGATION_DEPTH").map(String::as_str), Some("1"));

        let hooks_raw = std::fs::read_to_string(ClaudeProvider::delegated_hooks_file_path(&dir))
            .expect("delegated hooks written");
        assert!(hooks_raw.contains("asyncRewake"));
        assert!(hooks_raw.contains("hook claude wait-inbox"));

        let stop = ClaudeProvider.normalize_hook(
            "Stop",
            &json!({"last_assistant_message": "Final reply", "stop_hook_active": true}),
        );
        assert_eq!(
            stop.turn_event,
            Some(TurnHookEvent::TurnEnd {
                last_assistant_message: Some("Final reply".to_string()),
                stop_hook_active: true,
                error: None,
            })
        );
        assert!(ClaudeProvider.normalize_hook("PostToolUse", &json!({})).is_post_tool_checkpoint);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claude_notification_maps_only_attention_prompts_to_waiting() {
        let idle = ClaudeProvider.normalize_hook(
            "Notification",
            &json!({
                "notification_type": "idle_prompt",
                "message": "Claude is waiting for your input"
            }),
        );
        assert_eq!(idle.next_status, None);
        assert!(!idle.record_activity);

        for ignored_type in ["auth_success", "agent_completed", "push_notification"] {
            let ev = ClaudeProvider.normalize_hook(
                "Notification",
                &json!({ "notification_type": ignored_type }),
            );
            assert_eq!(ev.next_status, None, "{ignored_type} should not mark waiting");
            assert!(!ev.record_activity, "{ignored_type} should not count as activity");
        }

        let missing = ClaudeProvider.normalize_hook("Notification", &json!({}));
        assert_eq!(missing.next_status, None);
        assert!(!missing.record_activity);

        for attention_type in [
            "permission_prompt",
            "worker_permission_prompt",
            "elicitation_dialog",
            "elicitation_url_dialog",
            "agent_needs_input",
        ] {
            let ev = ClaudeProvider.normalize_hook(
                "Notification",
                &json!({ "notification_type": attention_type }),
            );
            assert_eq!(
                ev.next_status,
                Some((SessionStatus::Waiting, None)),
                "{attention_type} should mark waiting"
            );
            assert!(ev.record_activity, "{attention_type} should count as activity");
            assert!(!ev.resumes_work);
        }

        // Subagent attribution on Notification payloads.
        assert_eq!(
            ClaudeProvider
                .normalize_hook(
                    "Notification",
                    &json!({ "notification_type": "permission_prompt", "agent_id": "sub-1" })
                )
                .actor,
            HookActor::Subagent("sub-1".to_string())
        );
        assert_eq!(
            ClaudeProvider
                .normalize_hook(
                    "Notification",
                    &json!({ "notification_type": "worker_permission_prompt" })
                )
                .actor,
            HookActor::AnySubagent
        );
        assert_eq!(
            ClaudeProvider
                .normalize_hook(
                    "Notification",
                    &json!({ "notification_type": "elicitation_dialog" })
                )
                .actor,
            HookActor::Main
        );
    }

    #[test]
    fn claude_resume_hooks_carry_actor_and_prepare_ephemeral_registers_all_tools() {
        for event in ["PreToolUse", "PostToolUse", "PostToolUseFailure", "ElicitationResult"] {
            let main_ev = ClaudeProvider.normalize_hook(
                event,
                &json!({
                    "tool_name": "Write",
                    "tool_input": { "file_path": "/tmp/a.md" }
                }),
            );
            assert!(main_ev.resumes_work, "{event} should set resumes_work");
            assert!(main_ev.record_activity, "{event} should record activity");
            assert_eq!(main_ev.next_status, None, "{event} must not force Working from Idle");
            assert_eq!(main_ev.actor, HookActor::Main);
            assert_eq!(main_ev.is_post_tool_checkpoint, event == "PostToolUse");
            assert_eq!(main_ev.touched_file.is_some(), event == "PostToolUse");

            let sub_ev = ClaudeProvider.normalize_hook(
                event,
                &json!({ "agent_id": "agent-42", "tool_name": "Bash" }),
            );
            assert!(sub_ev.resumes_work);
            assert_eq!(sub_ev.actor, HookActor::Subagent("agent-42".to_string()));
        }

        let dir = std::env::temp_dir().join(format!("eliv-cl-hooks-{}", uuid::Uuid::new_v4()));
        let exe = Path::new(r"C:\bin\eliv.exe");
        let hooks_path = ClaudeProvider
            .prepare_ephemeral(&dir, exe)
            .expect("prepare_ephemeral")
            .expect("hooks path");
        let raw = std::fs::read_to_string(&hooks_path).expect("read hooks");
        let parsed: Value = serde_json::from_str(&raw).expect("valid hooks json");
        let hooks = parsed.get("hooks").and_then(Value::as_object).expect("hooks object");
        for key in [
            "SessionStart",
            "UserPromptSubmit",
            "Notification",
            "PreToolUse",
            "PostToolUse",
            "PostToolUseFailure",
            "ElicitationResult",
            "SubagentStart",
            "SubagentStop",
            "Stop",
        ] {
            assert!(hooks.contains_key(key), "missing {key} in interactive claude-hooks.json");
        }
        // Interactive PostToolUse must not be restricted to Write|Edit|MultiEdit so AskUserQuestion
        // and non-file tools clear Waiting immediately.
        assert!(
            hooks["PostToolUse"][0].get("matcher").is_none(),
            "PostToolUse should match all tools"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discovers_claude_sessions_with_history_titles_and_filters_subagents() {
        let dir = std::env::temp_dir().join(format!("eliv-claude-imp-{}", uuid::Uuid::new_v4()));
        let proj_root = dir.join("repo");
        std::fs::create_dir_all(&proj_root).unwrap();
        let cfg_dir = dir.join("claude-cfg");
        let slug = encode_claude_project_slug(&proj_root);
        let proj_store = cfg_dir.join("projects").join(&slug);
        let subagents_dir = proj_store.join("11111111-1111-4111-8111-111111111111").join("subagents");
        let other_store = cfg_dir.join("projects").join("other-project");
        std::fs::create_dir_all(&subagents_dir).unwrap();
        std::fs::create_dir_all(&other_store).unwrap();

        let proj_str = normalize_path(&proj_root);
        std::fs::write(
            cfg_dir.join("history.jsonl"),
            format!(
                "{}\n",
                json!({
                    "sessionId": "11111111-1111-4111-8111-111111111111",
                    "project": proj_str,
                    "display": "Implement import dialog",
                    "timestamp": 1_700_000_500_000_i64
                })
            ),
        )
        .unwrap();

        // Real session in matching project
        std::fs::write(
            proj_store.join("11111111-1111-4111-8111-111111111111.jsonl"),
            format!(
                "{}\n{}\n{}\n",
                json!({"type": "user", "cwd": proj_str, "gitBranch": "feat/import", "timestamp": "2026-05-10T10:00:00Z", "message": {"role": "user", "content": "Implement import dialog"}}),
                json!({"type": "ai-title", "aiTitle": "Session import picker"}),
                json!({"type": "assistant", "message": {"role": "assistant", "content": "Done."}})
            ),
        )
        .unwrap();
        // Subagent file (nested) and empty metadata-only stub (must be skipped)
        std::fs::write(
            subagents_dir.join("agent-child.jsonl"),
            r#"{"type":"user","message":{"role":"user","content":"subagent task"}}"#,
        )
        .unwrap();
        std::fs::write(
            proj_store.join("22222222-2222-4222-8222-222222222222.jsonl"),
            r#"{"type":"file-history-snapshot","snapshot":{}}"#,
        )
        .unwrap();
        // Unrelated project session
        std::fs::write(
            other_store.join("33333333-3333-4333-8333-333333333333.jsonl"),
            format!(
                "{}\n",
                json!({"type": "user", "cwd": r"C:\other\repo", "timestamp": "2026-05-10T11:00:00Z", "message": {"role": "user", "content": "Other repo work"}})
            ),
        )
        .unwrap();

        let scoped = discover_claude_sessions_in(
            &cfg_dir,
            &ImportDiscoveryQuery {
                profile_name: "claude-alt",
                project_root: &proj_root,
                include_other_dirs: false,
                limit: 20,
            },
        );
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped[0].native_session_id, "11111111-1111-4111-8111-111111111111");
        assert_eq!(scoped[0].title, "Session import picker");
        assert_eq!(scoped[0].git_branch.as_deref(), Some("feat/import"));
        assert!(scoped[0].matches_project);

        let all = discover_claude_sessions_in(
            &cfg_dir,
            &ImportDiscoveryQuery {
                profile_name: "claude-alt",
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
    fn claude_probe_native_title_prefers_custom_over_ai_and_skips_unchanged_cursor() {
        let dir = std::env::temp_dir().join(format!("eliv-claude-title-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sess-1.jsonl");
        std::fs::write(
            &file,
            format!(
                "{}\n{}\n",
                json!({"type": "user", "message": {"role": "user", "content": "hi"}}),
                json!({"type": "ai-title", "aiTitle": "Initial AI summary"})
            ),
        )
        .unwrap();

        let session = SessionRecord {
            id: "s1".to_string(),
            project_id: "p1".to_string(),
            profile_name: "claude".to_string(),
            harness: HarnessKind::Claude,
            kind: eliv_core::types::SessionKind::Interactive,
            parent_session_id: None,
            title: "Claude session".to_string(),
            title_source: eliv_core::types::TitleSource::Auto,
            status: SessionStatus::Idle,
            cwd: normalize_path(&dir),
            git_branch: None,
            git_dirty_files: None,
            git_insertions: None,
            git_deletions: None,
            native_session_id: Some("sess-1".to_string()),
            transcript_path: Some(normalize_path(&file)),
            exit_code: None,
            error_message: None,
            created_at: 0,
            updated_at: 0,
            last_activity_at: 0,
            settled_at: None,
        };

        let first = ClaudeProvider
            .probe_native_title(&session, None, None)
            .expect("first probe");
        assert_eq!(
            first.title,
            Some(NativeTitle {
                title: "Initial AI summary".to_string(),
                kind: NativeTitleKind::Auto,
            })
        );
        // Unchanged cursor short-circuits without re-reading.
        assert!(ClaudeProvider.probe_native_title(&session, None, Some(first.cursor)).is_none());

        // Appending /rename custom-title overrides ai-title, and a second /rename wins as latest.
        std::fs::write(
            &file,
            format!(
                "{}\n{}\n{}\n{}\n",
                json!({"type": "user", "message": {"role": "user", "content": "hi"}}),
                json!({"type": "ai-title", "aiTitle": "Initial AI summary"}),
                json!({"type": "custom-title", "customTitle": "First rename"}),
                json!({"type": "custom-title", "customTitle": "Second rename"})
            ),
        )
        .unwrap();
        let second = ClaudeProvider
            .probe_native_title(&session, None, Some(first.cursor))
            .expect("second probe");
        assert_eq!(
            second.title,
            Some(NativeTitle {
                title: "Second rename".to_string(),
                kind: NativeTitleKind::Custom,
            })
        );

        let lines: Vec<String> = std::fs::read_to_string(&file)
            .unwrap()
            .lines()
            .map(String::from)
            .collect();
        let doc = ClaudeProvider.parse_transcript_lines("s1", None, &lines);
        assert_eq!(doc.suggested_title.as_deref(), Some("Second rename"));
        assert!(doc.suggested_title_is_custom);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
