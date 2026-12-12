//! The official Codex TUI emits OSC 7501 itself. Its terminal title can identify
//! the active thread without installing hooks or selecting a session by recency.
mod children;
mod delegation;
mod history;
pub use children::ChildIndex;
mod patches;
pub use patches::{new_patch_paths, patch_paths};
#[cfg(test)]
mod tests;
mod transcript;
mod usage;

pub use history::{home, match_rollout, thread_prefix};
pub use usage::{UsageParser, is_usage_line};

use crate::util::{base_env, build_standard_update_spec, resolve_binary, scrub_env_keys};
use crate::{
    HarnessProvider, ImportDiscoveryQuery, LaunchPromptDelivery, NativeTitleProbe,
    NormalizedHookEvent, SessionContext, TitleCursor, UsageTranscriptFile,
};
use eliv_core::config::ProfileConfig;
use eliv_core::transcript::TranscriptDocument;
use eliv_core::types::{
    HarnessKind, HookMode, ImportableSession, ProjectProviderStatus, ProviderCapabilities,
    SessionRecord, SpawnSpec,
};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub struct CodexProvider;

/// Locate the `@openai/codex` package root and package-manager marker for both
/// nested (`@openai/codex/node_modules/@openai/codex-win32-*`) and hoisted sibling
/// (`@openai/codex-win32-*` beside `@openai/codex`) npm/pnpm/bun layouts.
pub(super) fn package_env_for(program: &Path) -> Option<(PathBuf, &'static str)> {
    let root = program.ancestors().find_map(|path| {
        if path.ends_with("node_modules/@openai/codex") && path.join("bin/codex.js").is_file() {
            return Some(path.to_path_buf());
        }
        if path.ends_with("node_modules/@openai") {
            let sibling = path.join("codex");
            if sibling.join("bin/codex.js").is_file() {
                return Some(sibling);
            }
        }
        None
    })?;
    let root_str = root.to_string_lossy();
    let manager_var = if root
        .parent()
        .and_then(Path::parent)
        .is_some_and(|nm| nm.join(".modules.yaml").is_file())
    {
        "CODEX_MANAGED_BY_PNPM"
    } else if root_str.contains(".bun/install/global") || root_str.contains(r".bun\install\global")
    {
        "CODEX_MANAGED_BY_BUN"
    } else {
        "CODEX_MANAGED_BY_NPM"
    };
    Some((root, manager_var))
}

/// When bypassing npm's Windows batch launcher, preserve the package metadata
/// the official CLI uses to choose its own update command.
fn with_package_env(mut spec: SpawnSpec) -> SpawnSpec {
    if cfg!(windows)
        && let Some((root, manager_var)) = package_env_for(&spec.program)
    {
        spec.env.insert(
            "CODEX_MANAGED_PACKAGE_ROOT".into(),
            root.to_string_lossy().into_owned(),
        );
        spec.env.insert(manager_var.into(), "1".into());
    }
    spec
}

fn spec(
    profile: &ProfileConfig,
    ctx: &SessionContext<'_>,
    resume: Option<&str>,
    prompt: Option<&str>,
    depth: Option<u32>,
) -> SpawnSpec {
    let mut args = Vec::new();
    if resume.is_some() {
        args.push("resume".into());
    }
    // Keep the PTY's working directory and ELIV_* environment local to this launch.
    args.push("--no-daemon".into());
    if let Some(model) = &profile.model {
        args.extend(["--model".into(), model.clone()]);
    }
    if let Some(effort) = &profile.effort {
        args.extend([
            "-c".into(),
            format!("model_reasoning_effort={}", Value::String(effort.clone())),
        ]);
    }
    args.extend_from_slice(if depth.is_some() {
        &profile.delegate_args
    } else {
        &profile.interactive_args
    });
    args.extend_from_slice(ctx.project_args);
    args.extend(ctx.attachment_dir_args());
    args.extend(["-c".into(), "tui.terminal_title=['session-id']".into()]);
    let mut env = base_env(profile, ctx, true);
    if let Some(depth) = depth {
        env.insert("ELIV_DELEGATED".into(), "1".into());
        env.insert("ELIV_DELEGATION_DEPTH".into(), depth.to_string());
        if let Some(exe) = ctx.eliv_exe {
            delegation::append_hooks(&mut args, exe);
        }
    }
    if resume.is_some() || prompt.is_some() {
        args.push("--".into());
        args.extend(resume.into_iter().chain(prompt).map(String::from));
    }
    with_package_env(SpawnSpec {
        program: resolve_binary(&profile.binary),
        args,
        cwd: ctx.cwd.to_path_buf(),
        env,
        env_remove: scrub_env_keys(),
        assigned_native_id: resume.map(String::from),
    })
}

impl HarnessProvider for CodexProvider {
    fn kind(&self) -> HarnessKind {
        HarnessKind::Codex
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

    fn inspect_project_hooks(&self, _: &Path, _: &Path, _: Option<&Path>) -> ProjectProviderStatus {
        ProjectProviderStatus {
            harness: self.kind(),
            mode: HookMode::EphemeralCli,
            ready: true,
            installed: false,
            stale: false,
            path: None,
            git_tracked: false,
            detail:
                "Native terminal status. Delegated children use per-launch hooks reviewed in Codex."
                    .into(),
        }
    }

    fn launch_prompt_delivery(&self) -> LaunchPromptDelivery {
        LaunchPromptDelivery::Argument
    }

    fn build_interactive_spec(
        &self,
        profile: &ProfileConfig,
        ctx: &SessionContext<'_>,
        prompt: Option<&str>,
    ) -> SpawnSpec {
        spec(profile, ctx, None, prompt, None)
    }

    fn build_resume_spec(
        &self,
        profile: &ProfileConfig,
        session: &SessionRecord,
        ctx: &SessionContext<'_>,
    ) -> SpawnSpec {
        spec(
            profile,
            ctx,
            session.native_session_id.as_deref(),
            None,
            None,
        )
    }

    fn build_delegate_spec(
        &self,
        profile: &ProfileConfig,
        ctx: &SessionContext<'_>,
        prompt: &str,
        model: Option<&str>,
        effort: Option<&str>,
        depth: u32,
    ) -> SpawnSpec {
        let mut child = profile.clone();
        if let Some(model) = model {
            child.model = Some(model.to_owned());
        }
        if let Some(effort) = effort {
            child.effort = Some(effort.to_owned());
        }
        spec(&child, ctx, None, Some(prompt), Some(depth))
    }

    fn build_delegate_resume_spec(
        &self,
        profile: &ProfileConfig,
        session: &SessionRecord,
        ctx: &SessionContext<'_>,
        followup: Option<&str>,
        depth: u32,
    ) -> SpawnSpec {
        spec(
            profile,
            ctx,
            session.native_session_id.as_deref(),
            followup,
            Some(depth),
        )
    }

    fn normalize_hook(&self, event: &str, payload: &Value) -> NormalizedHookEvent {
        delegation::normalize(event, payload)
    }

    fn resolve_transcript_path(
        &self,
        session: &SessionRecord,
        profile: Option<&ProfileConfig>,
    ) -> Option<PathBuf> {
        let id = session.native_session_id.as_deref()?;
        history::lookup(&home(profile)?, id)
    }

    fn parse_transcript_lines(
        &self,
        session_id: &str,
        native_session_id: Option<String>,
        lines: &[String],
    ) -> TranscriptDocument {
        transcript::parse(session_id, native_session_id, lines)
    }

    fn discover_importable_sessions(
        &self,
        profile: &ProfileConfig,
        query: &ImportDiscoveryQuery<'_>,
    ) -> Vec<ImportableSession> {
        history::discover(profile, query)
    }

    fn probe_native_title(
        &self,
        session: &SessionRecord,
        profile: Option<&ProfileConfig>,
        known: Option<TitleCursor>,
    ) -> Option<NativeTitleProbe> {
        history::probe(session, profile, known)
    }

    fn discover_usage_files(&self, profile: &ProfileConfig) -> Vec<UsageTranscriptFile> {
        history::usage_files(profile)
    }

    fn parse_usage_lines(
        &self,
        lines: &[String],
        base_line: u64,
        is_subagent: bool,
        fallback_ts_ms: i64,
    ) -> Vec<eliv_core::usage::UsageEvent> {
        UsageParser::default().parse(lines, base_line, is_subagent, fallback_ts_ms)
    }

    fn version_args(&self) -> Option<&'static [&'static str]> {
        Some(&["--version"])
    }

    fn build_update_spec(
        &self,
        profile: &ProfileConfig,
        cwd: &Path,
    ) -> Option<(SpawnSpec, String)> {
        let (spec, display) = build_standard_update_spec(profile, cwd, "codex");
        Some((with_package_env(spec), display))
    }
}
