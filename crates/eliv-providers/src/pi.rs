use crate::import_util::{
    ACTIVE_EXTERNALLY_WINDOW_MS, encode_claude_project_slug, file_mtime_ms, parse_timestamp_ms,
    path_matches_project, read_head_and_tail_lines, summarize_import_text,
};
use crate::util::{
    base_env, extract_plain_content, json_str, push_or_merge_assistant, resolve_binary,
    scrub_env_keys, summarize_tool_args, truncate_output,
};
use crate::{
    HarnessProvider, ImportDiscoveryQuery, LaunchPromptDelivery, NativeTitle, NativeTitleKind,
    NativeTitleProbe, NormalizedHookEvent, SessionContext, TitleCursor, TurnHookEvent,
    file_title_cursor,
};
use eliv_core::config::{ProfileConfig, expand_tilde, normalize_path};
use eliv_core::error::Result;
use eliv_core::titles::clean_native_title;
use eliv_core::transcript::{TranscriptBlock, TranscriptDocument, TranscriptItem, TranscriptRole};
use eliv_core::types::{
    HarnessKind, HookMode, ImportableSession, ProjectProviderStatus, ProviderCapabilities,
    SessionRecord, SessionStatus, SpawnSpec, now_ms,
};
use serde_json::Value;
use std::path::{Path, PathBuf};

const PI_EXTENSION_SOURCE: &str = r#"// ELIV ephemeral lifecycle hook extension for Pi.
// Loaded per-session via `pi --extension <path>`; never touches ~/.pi/ or project files.
// No-op when running outside ELIV (`ELIV_URL` / `ELIV_SESSION_ID` unset).

interface PiSessionManager {
  getSessionFile?: () => string | undefined;
  getSessionId?: () => string | undefined;
  getSessionName?: () => string | undefined;
}

interface PiThemeLike {
  name?: string;
  getBgAnsi?: (token: string) => string;
}

interface PiUiApi {
  theme?: PiThemeLike;
  getTheme?: (name: string) => PiThemeLike | undefined;
  setTheme?: (theme: PiThemeLike) => unknown;
}

interface PiContext {
  sessionFile?: string;
  sessionId?: string;
  sessionManager?: PiSessionManager;
  ui?: PiUiApi;
}

interface PiSendOptions {
  deliverAs?: 'steer' | 'followUp' | 'nextTurn';
}

interface PiHookApi {
  on(event: string, handler: (payload: unknown, ctx?: PiContext) => void | Promise<void>): void;
  sendUserMessage?: (content: string, options?: PiSendOptions) => void;
  getSessionName?: () => string | undefined;
}

interface InboxMessage {
  seq: number;
  text: string;
}

interface InboxResponse {
  messages?: InboxMessage[];
}

/**
 * Windows system ConPTY (conhost.exe) swallows OSC 10/11 color queries and replies to DA1 early, causing Pi's
 * default `system` theme to fall back to Tier 3 (no user/tool panel backgrounds, raw SGR 2 dim text).
 * When that happens, apply Pi's built-in `dark`/`light` Theme instance in-memory only (never touches settings.json).
 */
function ensurePanelTheme(ctx?: PiContext): boolean {
  const ui = ctx?.ui;
  const current = ui?.theme;
  if (!ui?.getTheme || !ui?.setTheme || current?.name !== 'system') return true;
  const bgAnsi = current.getBgAnsi?.('userMessageBg') ?? '';
  if (bgAnsi !== '' && bgAnsi !== '\x1b[49m') return true;
  const target = process.env.ELIV_THEME === 'light' ? 'light' : 'dark';
  const instance = ui.getTheme(target);
  if (!instance) return false;
  ui.setTheme(instance);
  return true;
}

async function report(event: string, payload: unknown): Promise<void> {
  const baseUrl = process.env.ELIV_URL;
  const sessionId = process.env.ELIV_SESSION_ID;
  if (!baseUrl || !sessionId) return;

  try {
    await fetch(`${baseUrl.replace(/\/+$/, '')}/api/hooks/pi`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ session_id: sessionId, event, payload: payload ?? {} }),
      signal: AbortSignal.timeout(300),
    });
  } catch {
    // Fail open if daemon is unavailable.
  }
}

function extractSessionMeta(
  payload: unknown,
  ctx?: PiContext,
  pi?: PiHookApi,
): Record<string, unknown> {
  const meta: Record<string, unknown> = { payload };
  const sessionFile = ctx?.sessionManager?.getSessionFile?.() ?? ctx?.sessionFile;
  const nativeId = ctx?.sessionManager?.getSessionId?.() ?? ctx?.sessionId;
  const sessionName = ctx?.sessionManager?.getSessionName?.() ?? pi?.getSessionName?.();
  if (sessionFile) meta.sessionFile = sessionFile;
  if (nativeId) meta.sessionId = nativeId;
  if (sessionName) meta.sessionName = sessionName;
  return meta;
}

interface PiRunOutcome {
  stopReason?: string;
  errorMessage?: string;
}

/** Stop reason of the last assistant message in a low-level run (`agent_end` payload `messages`). */
function summarizeRun(payload: unknown): PiRunOutcome {
  const messages = (payload as { messages?: unknown } | null)?.messages;
  if (!Array.isArray(messages)) return {};
  for (let i = messages.length - 1; i >= 0; i--) {
    const msg = messages[i] as { role?: unknown; stopReason?: unknown; errorMessage?: unknown } | null;
    if (msg?.role !== 'assistant') continue;
    return {
      stopReason: typeof msg.stopReason === 'string' ? msg.stopReason : undefined,
      errorMessage: typeof msg.errorMessage === 'string' ? msg.errorMessage : undefined,
    };
  }
  return {};
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export default function elivExtension(pi: PiHookApi): void {
  const delegated = process.env.ELIV_DELEGATED === '1';
  // Busy spans the whole settled run (agent_start .. agent_settled), including automatic
  // retries and compaction retries, so parent messages arriving between attempts are steered.
  let busy = false;
  let polling = false;
  let stopped = false;
  let lastRun: PiRunOutcome = {};
  let pendingPrompt: string | undefined;

  async function runInboxLoop(): Promise<void> {
    if (polling || !delegated || typeof pi.sendUserMessage !== 'function') return;
    const baseUrl = process.env.ELIV_URL;
    const sessionId = process.env.ELIV_SESSION_ID;
    if (!baseUrl || !sessionId) return;
    polling = true;

    const url = `${baseUrl.replace(/\/+$/, '')}/api/sessions/${encodeURIComponent(sessionId)}/inbox?wait=25`;
    await sleep(120);

    while (!stopped) {
      try {
        const res = await fetch(url, { signal: AbortSignal.timeout(30_000) });
        if (res.status === 404 || res.status === 410) {
          stopped = true;
          break;
        }
        if (res.status === 200) {
          const data = (await res.json()) as InboxResponse;
          const messages = Array.isArray(data.messages) ? data.messages : [];
          for (const msg of messages) {
            if (!msg || typeof msg.text !== 'string' || msg.text.length === 0) continue;
            if (busy) {
              pi.sendUserMessage(msg.text, { deliverAs: 'steer' });
            } else {
              pi.sendUserMessage(msg.text);
            }
          }
        }
      } catch {
        await sleep(1000);
      }
    }
    polling = false;
  }

  // A session started from a draft: the daemon holds its first prompt until this asks for it, once.
  let launchPromptAsked = false;
  async function pullLaunchPrompt(): Promise<void> {
    if (launchPromptAsked || process.env.ELIV_LAUNCH_PROMPT !== '1') return;
    if (typeof pi.sendUserMessage !== 'function') return;
    const baseUrl = process.env.ELIV_URL;
    const sessionId = process.env.ELIV_SESSION_ID;
    if (!baseUrl || !sessionId) return;
    launchPromptAsked = true;
    await sleep(120);
    const url = `${baseUrl.replace(/\/+$/, '')}/api/sessions/${encodeURIComponent(sessionId)}/launch-prompt`;
    for (let attempt = 0; attempt < 3; attempt++) {
      try {
        const res = await fetch(url, { method: 'POST', signal: AbortSignal.timeout(5000) });
        if (res.status === 404) return;
        if (res.status !== 200) throw new Error(`HTTP ${res.status}`);
        const data = (await res.json()) as { text?: unknown };
        if (typeof data.text === 'string' && data.text.length > 0) {
          if (busy) {
            pi.sendUserMessage(data.text, { deliverAs: 'followUp' });
          } else {
            pi.sendUserMessage(data.text);
          }
        }
        return;
      } catch {
        if (attempt < 2) await sleep(500);
      }
    }
  }

  pi.on('session_start', async (payload, ctx) => {
    await report('session_start', extractSessionMeta(payload, ctx, pi));
    if (process.platform === 'win32') {
      if (!ensurePanelTheme(ctx)) setTimeout(() => ensurePanelTheme(ctx), 160);
    } else {
      setTimeout(() => ensurePanelTheme(ctx), 160);
    }
    if (delegated) {
      void runInboxLoop();
    } else {
      void pullLaunchPrompt();
    }
  });
  // Capture raw user prompt before skill/template expansion without delaying or intercepting input.
  pi.on('input', (payload) => {
    const text = (payload as { text?: unknown } | null)?.text;
    if (typeof text === 'string' && text.trim().length > 0) {
      pendingPrompt = text;
    }
  });
  pi.on('session_info_changed', async (payload, ctx) => {
    await report('session_info_changed', extractSessionMeta(payload, ctx, pi));
  });
  pi.on('agent_start', async (payload, ctx) => {
    busy = true;
    lastRun = {};
    const prompt = pendingPrompt;
    pendingPrompt = undefined;
    const meta = extractSessionMeta(payload, ctx, pi);
    if (prompt) meta.prompt = prompt;
    await report('agent_start', meta);
  });
  pi.on('tool_result', (payload) => {
    void report('tool_result', payload);
  });
  // agent_end is not final: Pi may still auto-retry, compact-and-retry, or continue with queued
  // messages. Remember how this low-level run ended and report it once the run settles.
  pi.on('agent_end', (payload) => {
    lastRun = summarizeRun(payload);
  });
  pi.on('agent_settled', async (payload, ctx) => {
    busy = false;
    const aborted = (payload as { aborted?: unknown } | null)?.aborted === true;
    const outcome = lastRun;
    lastRun = {};
    await report('agent_settled', { ...extractSessionMeta({ aborted }, ctx, pi), aborted, ...outcome });
  });
  pi.on('session_shutdown', () => {
    stopped = true;
  });
}
"#;

pub struct PiProvider;

impl PiProvider {
    pub fn extension_file_path(data_dir: &Path) -> PathBuf {
        data_dir.join("hooks").join("pi-eliv.ts")
    }

    /// Reopens a session; a delegated child adds its profile's `delegate_args` after `interactive_args`. The project's
    /// arguments come last either way.
    fn resume_spec(
        &self,
        profile: &ProfileConfig,
        session: &SessionRecord,
        ctx: &SessionContext<'_>,
        delegate_args: &[String],
    ) -> SpawnSpec {
        let program = resolve_binary(&profile.binary);
        let mut args = Vec::new();
        let assigned_native_id = if let Some(path) = &session.transcript_path {
            args.push("--session".to_string());
            args.push(path.clone());
            session.native_session_id.clone()
        } else if let Some(native_id) = &session.native_session_id {
            args.push("--session-id".to_string());
            args.push(native_id.clone());
            Some(native_id.clone())
        } else {
            let uuid = uuid::Uuid::new_v4().to_string();
            args.push("--session-id".to_string());
            args.push(uuid.clone());
            Some(uuid)
        };

        if let Some(exe) = ctx.eliv_exe
            && let Ok(Some(ext)) = self.prepare_ephemeral(ctx.data_dir, exe)
        {
            args.push("--extension".to_string());
            args.push(ext.to_string_lossy().into_owned());
        }
        args.extend(profile.interactive_args.iter().cloned());
        args.extend(delegate_args.iter().cloned());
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
}

impl HarnessProvider for PiProvider {
    fn plan_context(
        &self,
        request: &crate::context::Request<'_>,
    ) -> std::result::Result<crate::context::Plan, String> {
        let mut plan = crate::context::Plan::default();
        use crate::context::discovery::skill_files;
        for f in request.folders {
            if f.access == eliv_core::FolderAccess::Workspace {
                plan.report(
                    f,
                    eliv_core::ContextFeature::Access,
                    eliv_core::ContextReadiness::Unavailable,
                    eliv_core::ContextDelivery::None,
                    "Pi uses its existing filesystem permissions.",
                );
            }
            let root = std::path::Path::new(&f.root);
            if let Some(guide) = &f.instructions {
                let file = eliv_core::config::normalize_path(&root.join(guide));
                if !request.has_path("--append-system-prompt", &file, false) {
                    plan.args.extend(["--append-system-prompt".into(), file]);
                }
                plan.report(
                    f,
                    eliv_core::ContextFeature::Instructions,
                    eliv_core::ContextReadiness::Ready,
                    eliv_core::ContextDelivery::Native,
                    "Appends the selected guide to the system prompt.",
                );
            }
            if let Some(dir) = &f.skills {
                let path = root
                    .join(dir)
                    .canonicalize()
                    .map_err(|_| "Skills folder unavailable")?;
                let files = skill_files(&path);
                if files.is_empty() {
                    plan.report(
                        f,
                        eliv_core::ContextFeature::Skills,
                        eliv_core::ContextReadiness::Unavailable,
                        eliv_core::ContextDelivery::Native,
                        "No usable skills found.",
                    );
                    continue;
                }
                if !request.has_path("--skill", &path.to_string_lossy(), false) {
                    for (file, _) in files {
                        let value = eliv_core::config::normalize_path(&file);
                        if !request.has_path("--skill", &value, false) {
                            plan.args.extend(["--skill".into(), value]);
                        }
                    }
                }
                plan.report(
                    f,
                    eliv_core::ContextFeature::Skills,
                    eliv_core::ContextReadiness::Ready,
                    eliv_core::ContextDelivery::Native,
                    "Loads individual skills with --skill.",
                );
            }
        }
        Ok(plan)
    }

    fn kind(&self) -> HarnessKind {
        HarnessKind::Pi
    }

    fn version_args(&self) -> Option<&'static [&'static str]> {
        Some(&["--version"])
    }

    fn build_update_spec(
        &self,
        profile: &ProfileConfig,
        cwd: &Path,
    ) -> Option<(SpawnSpec, String)> {
        Some(crate::util::build_standard_update_spec(profile, cwd, "pi"))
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

    fn prepare_ephemeral(&self, data_dir: &Path, _eliv_exe: &Path) -> Result<Option<PathBuf>> {
        let dir = data_dir.join("hooks");
        std::fs::create_dir_all(&dir)?;
        let path = Self::extension_file_path(data_dir);
        std::fs::write(&path, PI_EXTENSION_SOURCE)?;
        Ok(Some(path))
    }

    fn inspect_project_hooks(
        &self,
        _project_root: &Path,
        data_dir: &Path,
        _eliv_exe: Option<&Path>,
    ) -> ProjectProviderStatus {
        let path = Self::extension_file_path(data_dir);
        ProjectProviderStatus {
            harness: HarnessKind::Pi,
            mode: HookMode::EphemeralCli,
            ready: true,
            installed: path.is_file(),
            stale: false,
            path: Some(path.to_string_lossy().into_owned()),
            git_tracked: false,
            detail: "Injected per session via --extension (additive, zero repo or global edits)".to_string(),
        }
    }

    /// Pi is usually a `pi.cmd` shim on Windows, so its first prompt never rides the command line: `pi-eliv.ts`
    /// asks the daemon for it at `session_start` when `ELIV_LAUNCH_PROMPT=1`.
    fn launch_prompt_delivery(&self) -> LaunchPromptDelivery {
        LaunchPromptDelivery::Pull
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
        if let Some(exe) = ctx.eliv_exe
            && let Ok(Some(ext)) = self.prepare_ephemeral(ctx.data_dir, exe)
        {
            args.push("--extension".to_string());
            args.push(ext.to_string_lossy().into_owned());
        } else {
            let fallback = Self::extension_file_path(ctx.data_dir);
            if fallback.is_file() {
                args.push("--extension".to_string());
                args.push(fallback.to_string_lossy().into_owned());
            }
        }
        if let Some(model) = &profile.model {
            args.push("--model".to_string());
            args.push(model.clone());
        }
        args.extend(profile.interactive_args.iter().cloned());
        args.extend(ctx.project_args.iter().cloned());

        let mut env = base_env(profile, ctx, true);
        if prompt.is_some() {
            env.insert("ELIV_LAUNCH_PROMPT".to_string(), "1".to_string());
        }

        SpawnSpec {
            program,
            args,
            cwd: ctx.cwd.to_path_buf(),
            env,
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
        self.resume_spec(profile, session, ctx, &[])
    }

    fn initial_prompt_via_inbox(&self) -> bool {
        true
    }

    fn build_delegate_spec(
        &self,
        profile: &ProfileConfig,
        ctx: &SessionContext<'_>,
        _prompt: &str,
        model_override: Option<&str>,
        _effort_override: Option<&str>,
        depth: u32,
    ) -> SpawnSpec {
        let program = resolve_binary(&profile.binary);
        let uuid = uuid::Uuid::new_v4().to_string();
        let mut args = vec!["--session-id".to_string(), uuid.clone()];
        if let Some(exe) = ctx.eliv_exe
            && let Ok(Some(ext)) = self.prepare_ephemeral(ctx.data_dir, exe)
        {
            args.push("--extension".to_string());
            args.push(ext.to_string_lossy().into_owned());
        } else {
            let fallback = Self::extension_file_path(ctx.data_dir);
            if fallback.is_file() {
                args.push("--extension".to_string());
                args.push(fallback.to_string_lossy().into_owned());
            }
        }
        if let Some(m) = model_override.or(profile.model.as_deref()) {
            args.extend(["--model".to_string(), m.to_string()]);
        }
        args.extend(profile.delegate_args.iter().cloned());
        args.extend(ctx.project_args.iter().cloned());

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
        _followup_prompt: Option<&str>,
        depth: u32,
    ) -> SpawnSpec {
        let mut spec = self.resume_spec(profile, session, ctx, &profile.delegate_args);
        spec.env.insert("ELIV_DELEGATED".to_string(), "1".to_string());
        spec.env
            .insert("ELIV_DELEGATION_DEPTH".to_string(), depth.to_string());
        spec
    }

    fn normalize_hook(&self, event_name: &str, payload: &Value) -> NormalizedHookEvent {
        let native_session_id = json_str(payload, &["sessionId", "session_id"])
            .or_else(|| payload.pointer("/payload/sessionId").and_then(Value::as_str))
            .map(String::from);
        let transcript_path = json_str(payload, &["sessionFile", "transcript_path"])
            .or_else(|| payload.pointer("/ctx/sessionFile").and_then(Value::as_str))
            .or_else(|| payload.pointer("/payload/sessionFile").and_then(Value::as_str))
            .map(String::from);
        let prompt_text = if event_name == "agent_start" {
            json_str(payload, &["prompt", "message", "text"])
                .or_else(|| payload.pointer("/payload/prompt").and_then(Value::as_str))
                .or_else(|| payload.pointer("/payload/message").and_then(Value::as_str))
                .or_else(|| payload.pointer("/payload/text").and_then(Value::as_str))
                .map(String::from)
        } else {
            None
        };
        let native_title = if matches!(
            event_name,
            "session_start" | "session_info_changed" | "agent_start" | "agent_settled"
        ) {
            json_str(payload, &["sessionName", "session_name", "name"])
                .or_else(|| payload.pointer("/payload/name").and_then(Value::as_str))
                .and_then(clean_native_title)
                .map(|title| NativeTitle {
                    title,
                    kind: NativeTitleKind::Custom,
                })
        } else {
            None
        };
        let touched_file = if event_name == "tool_result" {
            let tool = json_str(payload, &["toolName", "tool"]).map(String::from);
            payload
                .pointer("/input/path")
                .or_else(|| payload.pointer("/args/path"))
                .or_else(|| payload.get("path"))
                .and_then(Value::as_str)
                .map(|p| (p.to_string(), tool))
        } else {
            None
        };
        let settle = (event_name == "agent_settled").then(|| pi_settle_outcome(payload));
        let next_status = match (event_name, &settle) {
            ("session_start", _) => Some((SessionStatus::Idle, None)),
            ("agent_start", _) => Some((SessionStatus::Working, None)),
            (_, Some(PiSettleOutcome::Failed(err))) => Some((SessionStatus::Error, Some(err.clone()))),
            (_, Some(_)) => Some((SessionStatus::Idle, None)),
            _ => None,
        };
        let turn_event = match (event_name, settle) {
            ("agent_start", _) => Some(TurnHookEvent::TurnStart),
            // An aborted run (Esc) is not an answer: the turn stays open until the user continues,
            // cancels, or settles — same as an interrupted Claude turn, which fires no `Stop`.
            (_, Some(PiSettleOutcome::Aborted)) => None,
            (_, Some(outcome)) => Some(TurnHookEvent::TurnEnd {
                last_assistant_message: None,
                stop_hook_active: false,
                error: match outcome {
                    PiSettleOutcome::Failed(err) => Some(err),
                    _ => None,
                },
            }),
            _ => None,
        };
        NormalizedHookEvent {
            native_session_id,
            transcript_path,
            prompt_text,
            native_title,
            touched_file,
            next_status,
            record_activity: matches!(event_name, "agent_start" | "tool_result" | "agent_settled"),
            refresh_git: event_name == "agent_settled",
            turn_event,
            is_post_tool_checkpoint: false,
            subagent_event: (event_name == "session_start")
                .then_some(crate::SubagentHookEvent::ClearAll),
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
        let sessions_dir = pi_sessions_dir(profile)?;
        if !sessions_dir.is_dir() {
            return None;
        }
        let suffix = format!("{native_id}.jsonl");
        let dirs = std::fs::read_dir(&sessions_dir).ok()?;
        for dir in dirs.flatten() {
            if let Ok(files) = std::fs::read_dir(dir.path()) {
                for file in files.flatten() {
                    if file.file_name().to_string_lossy().ends_with(&suffix) {
                        return Some(file.path());
                    }
                }
            }
        }
        None
    }

    fn discover_importable_sessions(
        &self,
        profile: &ProfileConfig,
        query: &ImportDiscoveryQuery<'_>,
    ) -> Vec<ImportableSession> {
        let Some(sessions_dir) = pi_sessions_dir(Some(profile)) else {
            return Vec::new();
        };
        discover_pi_sessions_in(&sessions_dir, query)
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
        let (head_lines, tail_lines) = read_head_and_tail_lines(&path, 64 * 1024, 128 * 1024).ok()?;
        let mut custom_name: Option<String> = None;
        for line in head_lines.iter().chain(tail_lines.iter()) {
            if !line.contains("\"session_info\"") {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if v.get("type").and_then(Value::as_str) == Some("session_info")
                && let Some(raw) = json_str(&v, &["name", "title"])
                && let Some(clean) = clean_native_title(raw)
            {
                custom_name = Some(clean);
            }
        }
        let title = custom_name.map(|name| NativeTitle {
            title: name,
            kind: NativeTitleKind::Custom,
        });
        Some(NativeTitleProbe { title, cursor })
    }

    fn discover_usage_files(&self, profile: &ProfileConfig) -> Vec<crate::UsageTranscriptFile> {
        crate::usage::discover_pi_usage_files(profile)
    }

    fn parse_usage_lines(
        &self,
        lines: &[String],
        base_line: u64,
        _is_subagent: bool,
        fallback_ts_ms: i64,
    ) -> Vec<eliv_core::usage::UsageEvent> {
        crate::usage::parse_pi_usage_lines(lines, base_line, fallback_ts_ms)
    }

    fn parse_transcript_lines(
        &self,
        session_id: &str,
        native_session_id: Option<String>,
        lines: &[String],
    ) -> TranscriptDocument {
        let mut items: Vec<TranscriptItem> = Vec::new();
        let mut model: Option<String> = None;
        let mut suggested_title: Option<String> = None;
        let mut total_in = 0u64;
        let mut total_out = 0u64;
        let mut total_cache_read = 0u64;
        let mut total_cache_write = 0u64;

        for (idx, line) in lines.iter().enumerate() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let entry_type = v.get("type").and_then(Value::as_str).unwrap_or("");
            let ts = v.get("timestamp").and_then(Value::as_str).map(String::from);

            if entry_type == "session_info" {
                if let Some(raw) = json_str(&v, &["name", "title"])
                    && let Some(clean) = clean_native_title(raw)
                {
                    suggested_title = Some(clean);
                }
                continue;
            }
            if entry_type == "model_change" {
                if let Some(m) = v.get("modelId").and_then(Value::as_str) {
                    model = Some(m.to_string());
                }
                continue;
            }
            if entry_type == "compaction" {
                items.push(crate::util::compaction_item(
                    format!("pi-{idx}"),
                    ts,
                    TranscriptBlock::Compaction {
                        summary: v
                            .get("summary")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from),
                        trigger: None,
                        tokens_before: v.get("tokensBefore").and_then(Value::as_u64),
                        tokens_after: None,
                    },
                ));
                continue;
            }
            if entry_type != "message" {
                continue;
            }
            let Some(msg) = v.get("message") else {
                continue;
            };
            let role = msg.get("role").and_then(Value::as_str).unwrap_or("");

            match role {
                "user" => {
                    let text = extract_plain_content(msg.get("content"));
                    if !text.is_empty() {
                        items.push(TranscriptItem {
                            id: format!("pi-{idx}"),
                            role: TranscriptRole::User,
                            timestamp: ts,
                            model: None,
                            blocks: vec![TranscriptBlock::Text { text }],
                        });
                    }
                }
                "assistant" => {
                    if let Some(m) = msg.get("model").and_then(Value::as_str) {
                        model = Some(m.to_string());
                    }
                    if let Some(usage) = msg.get("usage") {
                        let t = crate::usage::extract_pi_tokens(usage);
                        total_in += t.total_prompt();
                        total_cache_read += t.cache_read;
                        total_cache_write += t.cache_write_total();
                        total_out += t.output;
                    }
                    let blocks = parse_pi_assistant_blocks(msg.get("content"));
                    if !blocks.is_empty() {
                        push_or_merge_assistant(&mut items, format!("pi-{idx}"), ts, model.clone(), blocks);
                    }
                }
                "toolResult" => {
                    let name = msg.get("toolName").and_then(Value::as_str).map(String::from);
                    let call_id = msg.get("toolCallId").and_then(Value::as_str).map(String::from);
                    let is_error = msg.get("isError").and_then(Value::as_bool).unwrap_or(false);
                    let raw = extract_plain_content(msg.get("content"));
                    let (output, truncated) = truncate_output(&raw);
                    push_or_merge_assistant(
                        &mut items,
                        format!("pi-tr-{idx}"),
                        ts,
                        model.clone(),
                        vec![TranscriptBlock::ToolResult {
                            call_id,
                            name,
                            output,
                            is_error,
                            truncated,
                        }],
                    );
                }
                _ => {}
            }
        }

        let suggested_title_is_custom = suggested_title.is_some();
        let total_items = items.len();
        TranscriptDocument {
            session_id: session_id.to_string(),
            harness: HarnessKind::Pi,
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

const MAX_PI_ERROR_CHARS: usize = 2000;

/// How a fully settled Pi run ended. `pi-eliv.ts` reports `agent_settled` enriched with the stop
/// reason of the final low-level run (from the preceding `agent_end`), because `agent_settled`
/// itself only carries `aborted`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PiSettleOutcome {
    Completed,
    Aborted,
    Failed(String),
}

fn pi_settle_outcome(payload: &Value) -> PiSettleOutcome {
    let aborted = payload
        .get("aborted")
        .or_else(|| payload.pointer("/payload/aborted"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if aborted {
        return PiSettleOutcome::Aborted;
    }
    if payload.get("stopReason").and_then(Value::as_str) != Some("error") {
        return PiSettleOutcome::Completed;
    }
    let message = json_str(payload, &["errorMessage"])
        .map(|raw| {
            let trimmed = raw.trim();
            if trimmed.chars().count() > MAX_PI_ERROR_CHARS {
                let cut: String = trimmed.chars().take(MAX_PI_ERROR_CHARS).collect();
                format!("{cut}…")
            } else {
                trimmed.to_string()
            }
        })
        .unwrap_or_else(|| "Pi run ended with an error".to_string());
    PiSettleOutcome::Failed(message)
}

pub(crate) fn pi_sessions_dir(profile: Option<&ProfileConfig>) -> Option<PathBuf> {
    if let Some(explicit) = profile.and_then(|p| p.env.get("PI_CODING_AGENT_DIR")) {
        return Some(PathBuf::from(expand_tilde(explicit)).join("sessions"));
    }
    Some(dirs::home_dir()?.join(".pi").join("agent").join("sessions"))
}

fn discover_pi_sessions_in(
    sessions_dir: &Path,
    query: &ImportDiscoveryQuery<'_>,
) -> Vec<ImportableSession> {
    if !sessions_dir.is_dir() {
        return Vec::new();
    }

    let target_slug = encode_claude_project_slug(query.project_root).to_ascii_lowercase();
    let mut files: Vec<(PathBuf, i64, bool)> = Vec::new();
    let Ok(dir_entries) = std::fs::read_dir(sessions_dir) else {
        return Vec::new();
    };
    for proj_dir in dir_entries.flatten() {
        let p = proj_dir.path();
        if !p.is_dir() {
            continue;
        }
        let bucket_slug = proj_dir
            .file_name()
            .to_string_lossy()
            .trim_matches('-')
            .to_ascii_lowercase();
        let slug_likely = !target_slug.is_empty()
            && (bucket_slug == target_slug
                || bucket_slug.starts_with(&format!("{target_slug}-")));
        let Ok(entries) = std::fs::read_dir(&p) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.len() < 20 {
                continue;
            }
            files.push((path, file_mtime_ms(&meta), slug_likely));
        }
    }

    files.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.1.cmp(&a.1)));

    let now = now_ms();
    let max_inspect = if query.include_other_dirs {
        (query.limit.max(50) * 4).clamp(200, 1000)
    } else {
        query.limit.max(2000)
    };
    let mut results = Vec::new();

    for (path, mtime_ms, _) in files.into_iter().take(max_inspect) {
        // Read just the tiny session header line first so non-matching folders skip 48 KiB I/O.
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        let mut first_line = String::new();
        let mut reader = std::io::BufReader::new(file);
        if std::io::BufRead::read_line(&mut reader, &mut first_line).is_err() {
            continue;
        }
        let Ok(header) = serde_json::from_str::<Value>(first_line.trim()) else {
            continue;
        };
        if header.get("type").and_then(Value::as_str) != Some("session") {
            continue;
        }
        let Some(native_id) = json_str(&header, &["id"]).map(String::from) else {
            continue;
        };
        let cwd = json_str(&header, &["cwd"]).map(String::from);
        let created_at = json_str(&header, &["timestamp"]).and_then(parse_timestamp_ms);

        let matches_project = cwd
            .as_deref()
            .is_some_and(|c| path_matches_project(c, query.project_root));
        if !query.include_other_dirs && !matches_project {
            continue;
        }

        let Ok((head_lines, tail_lines)) = read_head_and_tail_lines(&path, 32 * 1024, 16 * 1024)
        else {
            continue;
        };

        let mut custom_name: Option<String> = None;
        let mut first_user_prompt: Option<String> = None;
        let mut last_user_prompt: Option<String> = None;
        let mut has_message = false;

        for line in head_lines.iter().skip(1).chain(tail_lines.iter()) {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            match v.get("type").and_then(Value::as_str).unwrap_or("") {
                "session_info" => {
                    if let Some(name) = json_str(&v, &["name", "title"])
                        && let Some(clean) = summarize_import_text(name, 80)
                    {
                        custom_name = Some(clean);
                    }
                }
                "message" => {
                    has_message = true;
                    if let Some(msg) = v.get("message")
                        && msg.get("role").and_then(Value::as_str) == Some("user")
                    {
                        let raw = extract_plain_content(msg.get("content"));
                        if let Some(clean) = summarize_import_text(&raw, 140) {
                            if first_user_prompt.is_none() {
                                first_user_prompt = Some(clean.clone());
                            }
                            last_user_prompt = Some(clean);
                        }
                    }
                }
                _ => {}
            }
        }

        if !has_message {
            continue;
        }

        let title = custom_name
            .or_else(|| first_user_prompt.as_deref().and_then(|p| summarize_import_text(p, 72)))
            .unwrap_or_else(|| "Pi session".to_string());
        let preview = last_user_prompt
            .or(first_user_prompt)
            .filter(|p| !p.eq_ignore_ascii_case(&title));
        let updated_at = if mtime_ms > 0 {
            mtime_ms
        } else {
            created_at.unwrap_or(0)
        };

        results.push(ImportableSession {
            native_session_id: native_id,
            harness: HarnessKind::Pi,
            profile_name: query.profile_name.to_string(),
            title,
            preview,
            cwd,
            git_branch: None,
            transcript_path: Some(normalize_path(&path)),
            message_count: None,
            created_at,
            updated_at,
            active_externally: updated_at > 0
                && now.saturating_sub(updated_at) < ACTIVE_EXTERNALLY_WINDOW_MS,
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

fn parse_pi_assistant_blocks(content: Option<&Value>) -> Vec<TranscriptBlock> {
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
            "toolCall" | "tool_use" => {
                let name = part
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("tool")
                    .to_string();
                let args = part
                    .get("arguments")
                    .or_else(|| part.get("input"))
                    .cloned()
                    .unwrap_or(Value::Null);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn pi_uses_ephemeral_extension_and_session_id() {
        let dir = std::env::temp_dir().join(format!("eliv-pi-ext-{}", uuid::Uuid::new_v4()));
        let exe = Path::new(r"C:\bin\eliv.exe");
        let profile = ProfileConfig {
            harness: HarnessKind::Pi,
            label: Some("Pi".to_string()),
            binary: "pi".to_string(),
            badge: None,
            env: BTreeMap::new(),
            interactive_args: vec![],
            delegate_args: vec![],
            allow_delegation: Some(true),
            model: None,
            models: Vec::new(),
            effort: None,
            cache_warning: None,
        };
        let ctx = SessionContext {
            session_id: "s1",
            project_id: "p1",
            profile_name: "pi",
            cwd: &dir,
            eliv_url: "http://127.0.0.1:7420",
            data_dir: &dir,
            eliv_exe: Some(exe),
            project_args: &[],
            project_env: &std::collections::BTreeMap::new(),
            attachment_dir: None,
        };
        let spec = PiProvider.build_interactive_spec(&profile, &ctx, None);
        assert!(spec.assigned_native_id.is_some());
        assert_eq!(spec.args[0], "--session-id");
        assert_eq!(spec.args[2], "--extension");
        assert!(Path::new(&spec.args[3]).is_file());
        assert!(!spec.env.contains_key("ELIV_LAUNCH_PROMPT"));

        // A first prompt never becomes an argument (Pi is a `.cmd` shim on Windows): the extension pulls it.
        let prompted = PiProvider.build_interactive_spec(&profile, &ctx, Some("fix \"this\" & that"));
        assert_eq!(PiProvider.launch_prompt_delivery(), LaunchPromptDelivery::Pull);
        assert_eq!(prompted.args.len(), spec.args.len());
        assert!(!prompted.args.iter().any(|a| a.contains("fix")));
        assert_eq!(prompted.env.get("ELIV_LAUNCH_PROMPT").map(String::as_str), Some("1"));
        assert!(!prompted.env.contains_key("ELIV_DELEGATED"));

        let del = PiProvider.build_delegate_spec(&profile, &ctx, "ignored-via-inbox", Some("local-llm"), None, 1);
        assert!(PiProvider.initial_prompt_via_inbox());
        assert!(!del.args.iter().any(|a| a == "-p"));
        assert!(!del.args.iter().any(|a| a == "ignored-via-inbox"));
        assert!(del.args.windows(2).any(|w| w == ["--model", "local-llm"]));
        assert_eq!(del.env.get("ELIV_DELEGATED").map(String::as_str), Some("1"));
        assert_eq!(del.env.get("ELIV_DELEGATION_DEPTH").map(String::as_str), Some("1"));

        let ext_src = std::fs::read_to_string(PiProvider::extension_file_path(&dir)).expect("ext");
        assert!(ext_src.contains("/inbox?wait=25"));
        assert!(ext_src.contains("/launch-prompt"));
        assert!(ext_src.contains("ELIV_LAUNCH_PROMPT"));
        assert!(ext_src.contains("sendUserMessage"));
        assert!(ext_src.contains("pi.on('input'"));
        assert!(ext_src.contains("pi.on('session_info_changed'"));
        assert!(ext_src.contains("getSessionName"));
        assert!(ext_src.contains("pi.on('agent_settled'"));
        assert!(!ext_src.contains("report('agent_end'"));

        assert_eq!(
            PiProvider.normalize_hook("agent_start", &serde_json::json!({})).turn_event,
            Some(TurnHookEvent::TurnStart)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pi_turn_completes_only_when_run_settles() {
        // agent_end fires between automatic retries: never a status flip or turn end.
        let end = PiProvider.normalize_hook("agent_end", &serde_json::json!({}));
        assert_eq!(end.turn_event, None);
        assert_eq!(end.next_status, None);

        let done = PiProvider.normalize_hook(
            "agent_settled",
            &serde_json::json!({"aborted": false, "stopReason": "stop", "sessionFile": "/s.jsonl"}),
        );
        assert_eq!(done.next_status, Some((SessionStatus::Idle, None)));
        assert_eq!(
            done.turn_event,
            Some(TurnHookEvent::TurnEnd {
                last_assistant_message: None,
                stop_hook_active: false,
                error: None,
            })
        );
        assert!(done.record_activity);
        assert!(done.refresh_git);
        assert_eq!(done.transcript_path.as_deref(), Some("/s.jsonl"));
    }

    #[test]
    fn pi_settled_error_fails_turn_and_abort_keeps_it_open() {
        let failed = PiProvider.normalize_hook(
            "agent_settled",
            &serde_json::json!({
                "aborted": false,
                "stopReason": "error",
                "errorMessage": "  connect ECONNREFUSED 127.0.0.1:8080  "
            }),
        );
        let err = "connect ECONNREFUSED 127.0.0.1:8080".to_string();
        assert_eq!(failed.next_status, Some((SessionStatus::Error, Some(err.clone()))));
        assert_eq!(
            failed.turn_event,
            Some(TurnHookEvent::TurnEnd {
                last_assistant_message: None,
                stop_hook_active: false,
                error: Some(err),
            })
        );

        let no_message = PiProvider.normalize_hook(
            "agent_settled",
            &serde_json::json!({"stopReason": "error"}),
        );
        assert!(matches!(
            no_message.turn_event,
            Some(TurnHookEvent::TurnEnd { error: Some(ref e), .. }) if e == "Pi run ended with an error"
        ));

        let aborted = PiProvider.normalize_hook(
            "agent_settled",
            &serde_json::json!({"aborted": true, "stopReason": "aborted"}),
        );
        assert_eq!(aborted.next_status, Some((SessionStatus::Idle, None)));
        assert_eq!(aborted.turn_event, None);
    }

    #[test]
    fn parses_pi_jsonl() {
        let lines = vec![
            r#"{"type":"message","timestamp":"2026-05-10T11:00:00Z","message":{"role":"user","content":"Hello pi"}}"#.to_string(),
            r#"{"type":"message","timestamp":"2026-05-10T11:00:01Z","message":{"role":"assistant","model":"gpt-5","usage":{"input":10,"output":5},"content":[{"type":"toolCall","id":"c1","name":"read","arguments":{"path":"README.md"}}]}}"#.to_string(),
            r##"{"type":"message","timestamp":"2026-05-10T11:00:02Z","message":{"role":"toolResult","toolCallId":"c1","toolName":"read","content":[{"type":"text","text":"# Title"}]}}"##.to_string(),
            r#"{"type":"message","timestamp":"2026-05-10T11:00:03Z","message":{"role":"assistant","content":[{"type":"text","text":"Done."}]}}"#.to_string(),
        ];

        let doc = PiProvider.parse_transcript_lines("s3", None, &lines);
        assert_eq!(doc.items.len(), 2);
        assert_eq!(doc.items[1].blocks.len(), 3);
    }

    #[test]
    fn discovers_pi_sessions_and_skips_empty_ones() {
        let dir = std::env::temp_dir().join(format!("eliv-pi-imp-{}", uuid::Uuid::new_v4()));
        let sessions_dir = dir.join("sessions");
        let proj_root = dir.join("repo");
        let sub_dir = proj_root.join("web");
        std::fs::create_dir_all(&sub_dir).unwrap();
        let bucket = sessions_dir.join("--repo--");
        std::fs::create_dir_all(&bucket).unwrap();

        let sub_str = normalize_path(&sub_dir);
        std::fs::write(
            bucket.join("2026-05-10T09-00-00-100Z_pi-sess-1.jsonl"),
            format!(
                "{}\n{}\n{}\n",
                serde_json::json!({"type": "session", "version": 3, "id": "pi-sess-1", "timestamp": "2026-05-10T09:00:00.100Z", "cwd": sub_str}),
                serde_json::json!({"type": "message", "message": {"role": "user", "content": "Refactor terminal buffer"}}),
                serde_json::json!({"type": "message", "message": {"role": "assistant", "content": "Working on it."}})
            ),
        )
        .unwrap();
        // Empty header-only session (no messages — must be skipped)
        std::fs::write(
            bucket.join("2026-05-10T09-10-00-000Z_pi-empty.jsonl"),
            format!(
                "{}\n",
                serde_json::json!({"type": "session", "version": 3, "id": "pi-empty", "timestamp": "2026-05-10T09:10:00.000Z", "cwd": sub_str})
            ),
        )
        .unwrap();

        let found = discover_pi_sessions_in(
            &sessions_dir,
            &ImportDiscoveryQuery {
                profile_name: "pi",
                project_root: &proj_root,
                include_other_dirs: false,
                limit: 10,
            },
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].native_session_id, "pi-sess-1");
        assert_eq!(found[0].title, "Refactor terminal buffer");
        assert!(found[0].matches_project);
        assert!(found[0].transcript_path.is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pi_session_info_changed_hook_and_transcript_probe_extract_custom_name() {
        let renamed = PiProvider.normalize_hook(
            "session_info_changed",
            &serde_json::json!({"sessionName": "Refactor auth flow", "sessionId": "pi-1"}),
        );
        assert_eq!(renamed.next_status, None);
        assert!(!renamed.record_activity);
        assert!(!renamed.refresh_git);
        assert_eq!(
            renamed.native_title,
            Some(NativeTitle {
                title: "Refactor auth flow".to_string(),
                kind: NativeTitleKind::Custom,
            })
        );

        let dir = std::env::temp_dir().join(format!("eliv-pi-title-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("pi-1.jsonl");
        std::fs::write(
            &file,
            format!(
                "{}\n{}\n{}\n",
                serde_json::json!({"type": "session", "id": "pi-1"}),
                serde_json::json!({"type": "session_info", "name": "Old name"}),
                serde_json::json!({"type": "session_info", "name": "Latest Pi name"})
            ),
        )
        .unwrap();

        let session = SessionRecord {
            id: "s1".to_string(),
            project_id: "p1".to_string(),
            profile_name: "pi".to_string(),
            harness: HarnessKind::Pi,
            kind: eliv_core::types::SessionKind::Interactive,
            parent_session_id: None,
            title: "Pi session".to_string(),
            title_source: eliv_core::types::TitleSource::Auto,
            status: SessionStatus::Idle,
            cwd: normalize_path(&dir),
            git_branch: None,
            git_dirty_files: None,
            git_insertions: None,
            git_deletions: None,
            native_session_id: Some("pi-1".to_string()),
            transcript_path: Some(normalize_path(&file)),
            exit_code: None,
            error_message: None,
            created_at: 0,
            updated_at: 0,
            last_activity_at: 0,
            settled_at: None,
        };

        let probe = PiProvider
            .probe_native_title(&session, None, None)
            .expect("probe");
        assert_eq!(
            probe.title,
            Some(NativeTitle {
                title: "Latest Pi name".to_string(),
                kind: NativeTitleKind::Custom,
            })
        );
        assert!(PiProvider.probe_native_title(&session, None, Some(probe.cursor)).is_none());

        let lines: Vec<String> = std::fs::read_to_string(&file)
            .unwrap()
            .lines()
            .map(String::from)
            .collect();
        let doc = PiProvider.parse_transcript_lines("s1", None, &lines);
        assert_eq!(doc.suggested_title.as_deref(), Some("Latest Pi name"));
        assert!(doc.suggested_title_is_custom);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
