//! ELIV step pack: `session.handoff` and `notify.eliv`.

use super::ServerStepPack;
use crate::routes::{CreateSessionReq, spawn_interactive_session};
use crate::workflow_runner::StepRuntime;
use eliv_core::types::{HarnessKind, ProjectRecord, ServerEvent};
use eliv_workflow::{BoxFuture, StepContext, StepOutcome};
use serde_json::{Value, json};

pub(crate) struct ElivStepPack;

impl ServerStepPack for ElivStepPack {
    fn pack_id(&self) -> &'static str {
        "eliv"
    }

    fn handles(&self, node_kind: &str) -> bool {
        matches!(node_kind, "session.handoff" | "notify.eliv")
    }

    fn execute<'a>(
        &'a self,
        runtime: &'a StepRuntime,
        ctx: &'a StepContext,
    ) -> BoxFuture<'a, StepOutcome> {
        Box::pin(async move {
            match ctx.node_kind.as_str() {
                "session.handoff" => run_session_handoff(runtime, ctx).await,
                "notify.eliv" => run_notify_action(runtime, ctx),
                other => StepOutcome::Failed {
                    error: format!("Unsupported ELIV step kind '{other}'"),
                    trace: None,
                },
            }
        })
    }
}

async fn run_session_handoff(runtime: &StepRuntime, ctx: &StepContext) -> StepOutcome {
    let project = match runtime.resolve_project(ctx) {
        Ok(p) => p,
        Err(err) => return StepOutcome::Failed { error: err, trace: None },
    };
    let profile_name = match resolve_handoff_profile(runtime, ctx, &project) {
        Ok(name) => name,
        Err(err) => return StepOutcome::Failed { error: err, trace: None },
    };

    let title = ctx
        .inputs
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| Some(ctx.label.clone()));

    let brief = ctx
        .inputs
        .get("brief")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let attachments = runtime.collect_attachments(ctx);
    let prompt = format_handoff_prompt(&brief, &attachments);

    let req = CreateSessionReq {
        project_id: project.id.clone(),
        profile: profile_name.clone(),
        title,
        cwd: None,
        model: None,
        effort: None,
        prompt,
        draft_id: None,
        cols: Some(120),
        rows: Some(36),
    };

    match spawn_interactive_session(&runtime.state, req).await {
        Ok(view) => {
            let sid = view.session.id.clone();
            let _ = runtime
                .state
                .db
                .set_workflow_run_handoff_session(&ctx.run_id, &sid);
            StepOutcome::Completed {
                selected_ports: vec!["out".to_string()],
                output: json!({
                    "session_id": sid,
                    "project_id": view.session.project_id,
                    "profile": view.session.profile_name,
                    "title": view.session.title,
                }),
                trace: Some(json!({
                    "handoff_session_id": sid,
                    "profile": profile_name,
                    "attachments": attachments,
                })),
                turns_used: 0,
                input_tokens: 0,
                output_tokens: 0,
                est_cost_cents: 0,
                session_id: Some(sid),
            }
        }
        Err(err) => StepOutcome::Failed {
            error: format!("Session handoff failed: {}", err.message),
            trace: None,
        },
    }
}

fn run_notify_action(runtime: &StepRuntime, ctx: &StepContext) -> StepOutcome {
    let title = ctx
        .inputs
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(&ctx.label)
        .to_string();
    let message = ctx
        .inputs
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let tone = ctx
        .inputs
        .get("tone")
        .and_then(Value::as_str)
        .unwrap_or("info")
        .to_string();
    let _ = runtime.state.events_tx.send(ServerEvent::WorkflowNotification {
        run_id: ctx.run_id.clone(),
        title: title.clone(),
        message: message.clone(),
        tone: tone.clone(),
    });
    StepOutcome::ok(
        vec!["out".to_string()],
        json!({ "title": title, "message": message, "tone": tone }),
    )
}

fn resolve_handoff_profile(
    runtime: &StepRuntime,
    ctx: &StepContext,
    project: &ProjectRecord,
) -> Result<String, String> {
    let profiles = runtime.state.profiles_map();
    if let Some(req_prof) = ctx
        .inputs
        .get("profile")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if profiles.contains_key(req_prof) {
            return Ok(req_prof.to_string());
        }
        return Err(format!("Unknown profile '{req_prof}' for session handoff"));
    }
    if let Some(req_harness) = ctx
        .inputs
        .get("harness")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(HarnessKind::parse)
    {
        if let Some(def) = project.default_profile.as_deref()
            && profiles.get(def).is_some_and(|p| p.harness == req_harness)
        {
            return Ok(def.to_string());
        }
        if let Some((name, _)) = profiles.iter().find(|(_, p)| p.harness == req_harness) {
            return Ok(name.clone());
        }
        return Err(format!(
            "No configured profile found for harness '{}'",
            req_harness.as_str()
        ));
    }
    if let Some(def) = project.default_profile.as_deref()
        && profiles.contains_key(def)
    {
        return Ok(def.to_string());
    }
    profiles
        .iter()
        .find(|(_, p)| p.harness != HarnessKind::Shell)
        .map(|(name, _)| name.clone())
        .ok_or_else(|| "No interactive harness profile configured".to_string())
}

pub(crate) fn format_handoff_prompt(brief: &str, attachments: &[String]) -> Option<String> {
    let mut sections = Vec::new();
    if !brief.trim().is_empty() {
        sections.push(brief.trim().to_string());
    }
    if !attachments.is_empty() {
        let mut att_lines = vec!["Attached files:".to_string()];
        for path in attachments {
            att_lines.push(format!("- {path}"));
        }
        sections.push(att_lines.join("\n"));
    }
    if sections.is_empty() {
        None
    } else {
        Some(sections.join("\n\n"))
    }
}
