use crate::util::{base_env, resolve_binary, scrub_env_keys};
use crate::{HarnessProvider, NormalizedHookEvent, SessionContext};
use eliv_core::config::ProfileConfig;
use eliv_core::transcript::TranscriptDocument;
use eliv_core::types::{
    HarnessKind, HookMode, ProjectProviderStatus, ProviderCapabilities, SessionRecord, SpawnSpec,
};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub struct ShellProvider;

impl HarnessProvider for ShellProvider {
    fn kind(&self) -> HarnessKind {
        HarnessKind::Shell
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            hook_mode: HookMode::None,
            supports_resume: false,
            supports_transcript: false,
            supports_delegation: false,
            supports_import: false,
            supports_usage: false,
        }
    }

    fn inspect_project_hooks(
        &self,
        _project_root: &Path,
        _data_dir: &Path,
        _eliv_exe: Option<&Path>,
    ) -> ProjectProviderStatus {
        ProjectProviderStatus {
            harness: HarnessKind::Shell,
            mode: HookMode::None,
            ready: true,
            installed: true,
            stale: false,
            path: None,
            git_tracked: false,
            detail: "Plain terminal shell — no lifecycle hooks required".to_string(),
        }
    }

    /// A shell takes no prompt (`LaunchPromptDelivery::Unsupported`); the daemon refuses one before it gets here. It
    /// takes no project arguments either (a shell profile's arguments depend on its binary), only the project env.
    fn build_interactive_spec(
        &self,
        profile: &ProfileConfig,
        ctx: &SessionContext<'_>,
        _prompt: Option<&str>,
    ) -> SpawnSpec {
        SpawnSpec {
            program: resolve_binary(&profile.binary),
            args: profile.interactive_args.clone(),
            cwd: ctx.cwd.to_path_buf(),
            env: base_env(profile, ctx, true),
            env_remove: scrub_env_keys(),
            assigned_native_id: None,
        }
    }

    fn build_resume_spec(
        &self,
        profile: &ProfileConfig,
        _session: &SessionRecord,
        ctx: &SessionContext<'_>,
    ) -> SpawnSpec {
        self.build_interactive_spec(profile, ctx, None)
    }

    fn build_delegate_spec(
        &self,
        profile: &ProfileConfig,
        ctx: &SessionContext<'_>,
        prompt: &str,
        _model_override: Option<&str>,
        _effort_override: Option<&str>,
        _depth: u32,
    ) -> SpawnSpec {
        let mut args = profile.delegate_args.clone();
        args.push(prompt.to_string());
        SpawnSpec {
            program: resolve_binary(&profile.binary),
            args,
            cwd: ctx.cwd.to_path_buf(),
            env: base_env(profile, ctx, false),
            env_remove: scrub_env_keys(),
            assigned_native_id: None,
        }
    }

    fn normalize_hook(&self, _event_name: &str, _payload: &Value) -> NormalizedHookEvent {
        NormalizedHookEvent::default()
    }

    fn resolve_transcript_path(
        &self,
        _session: &SessionRecord,
        _profile: Option<&ProfileConfig>,
    ) -> Option<PathBuf> {
        None
    }

    fn parse_transcript_lines(
        &self,
        session_id: &str,
        native_session_id: Option<String>,
        _lines: &[String],
    ) -> TranscriptDocument {
        TranscriptDocument::empty(session_id.to_string(), HarnessKind::Shell, native_session_id)
    }
}
