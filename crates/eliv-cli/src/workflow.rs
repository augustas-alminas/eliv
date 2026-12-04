//! Agent-safe `eliv workflow` CLI commands (`list`, `status`, `run`).
//!
//! Strictly read-only inspection plus invoking bindings explicitly opted into
//! `agent_callable = true` via `POST /api/workflows/bindings/{id}/invoke`.
//! Never transmits `X-Eliv-Ui-Token`, never mutates workflow definitions, and never approves gates.

use crate::delegation::{
    EXIT_CANCELLED, EXIT_FAILED, EXIT_OK, EXIT_TIMEOUT, extract_api_error, http_request,
    parse_duration_str, read_text_or_stdin, resolve_eliv_url,
};
use anyhow::{Result, bail};
use eliv_core::config::ElivConfig;
use eliv_core::workflows::{
    ProjectWorkflowRecord, WorkflowApprovalRecord, WorkflowRunRecord, WorkflowRunStatus,
    WorkflowRunStepRecord,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const DEFAULT_WAIT_TIMEOUT: Duration = Duration::from_secs(300);
const POLL_INTERVAL: Duration = Duration::from_millis(750);

#[derive(Debug, Deserialize)]
struct WorkflowRunDetail {
    run: WorkflowRunRecord,
    steps: Vec<WorkflowRunStepRecord>,
    approvals: Vec<WorkflowApprovalRecord>,
}

pub fn run_workflow_list(config: &ElivConfig, project: Option<&str>, json_out: bool) -> Result<i32> {
    let base_url = resolve_eliv_url(config);
    let path = match project.map(str::trim).filter(|s| !s.is_empty()) {
        Some(pid) => format!("/api/workflows/bindings?project_id={pid}"),
        None => "/api/workflows/bindings".to_string(),
    };
    let (status, body) = http_request(&base_url, "GET", &path, None, Duration::from_secs(10))?;
    if !(200..300).contains(&status) {
        bail!("{}", extract_api_error(status, &body));
    }
    let bindings: Vec<ProjectWorkflowRecord> = serde_json::from_str(&body)?;
    if json_out {
        println!("{}", serde_json::to_string_pretty(&bindings)?);
        return Ok(EXIT_OK);
    }
    if bindings.is_empty() {
        println!("(no workflow bindings configured)");
        return Ok(EXIT_OK);
    }
    for b in bindings {
        let proj = b.project_id.as_deref().unwrap_or("global");
        let flags = format!(
            "enabled={} agent_callable={}",
            if b.enabled { "on" } else { "off" },
            if b.agent_callable { "yes" } else { "no" }
        );
        println!("  {}  {:<28} [{}]  {}", b.id, b.name, proj, flags);
    }
    Ok(EXIT_OK)
}

pub fn run_workflow_status(config: &ElivConfig, run_id: &str, json_out: bool) -> Result<i32> {
    let base_url = resolve_eliv_url(config);
    let detail = fetch_run_detail(&base_url, run_id)?;
    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "run": detail.run,
                "steps": detail.steps,
                "approvals": detail.approvals,
            }))?
        );
    } else {
        print_run_summary(&detail);
    }
    Ok(exit_code_for_status(detail.run.status))
}

pub struct RunWorkflowArgs {
    pub target: String,
    pub input: Option<String>,
    pub dry_run: bool,
    pub wait: bool,
    pub timeout: Option<String>,
    pub json: bool,
}

pub fn run_workflow_invoke(config: &ElivConfig, args: RunWorkflowArgs) -> Result<i32> {
    let base_url = resolve_eliv_url(config);
    let binding_id = resolve_binding_id(&base_url, &args.target)?;

    let input_val: Value = match args.input.as_deref() {
        Some(raw) => {
            let text = read_text_or_stdin(raw)?;
            let trimmed = text.trim();
            if trimmed.is_empty() {
                json!({})
            } else {
                serde_json::from_str(trimmed).unwrap_or_else(|_| json!({ "notes": trimmed }))
            }
        }
        None => json!({}),
    };

    let payload = json!({
        "input": input_val,
        "dry_run": args.dry_run,
        "wait": false,
    })
    .to_string();

    let (status, body) = http_request(
        &base_url,
        "POST",
        &format!("/api/workflows/bindings/{binding_id}/invoke"),
        Some(&payload),
        Duration::from_secs(15),
    )?;
    if !(200..300).contains(&status) {
        bail!("{}", extract_api_error(status, &body));
    }
    let run: WorkflowRunRecord = serde_json::from_str(&body)?;
    if !args.wait {
        if args.json {
            println!("{}", serde_json::to_string_pretty(&run)?);
        } else {
            println!(
                "workflow_run={} status={} ({})",
                run.id,
                run.status.as_str(),
                run.trigger_summary
            );
        }
        return Ok(EXIT_OK);
    }

    let timeout = match args.timeout.as_deref() {
        Some(raw) => parse_duration_str(raw)?,
        None => DEFAULT_WAIT_TIMEOUT,
    };
    let deadline = Instant::now() + timeout;
    loop {
        let detail = fetch_run_detail(&base_url, &run.id)?;
        let settled = detail.run.status.is_terminal()
            || detail.run.status == WorkflowRunStatus::WaitingApproval;
        if settled {
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "run": detail.run,
                        "steps": detail.steps,
                        "approvals": detail.approvals,
                    }))?
                );
            } else {
                print_run_summary(&detail);
            }
            return Ok(exit_code_for_status(detail.run.status));
        }
        if Instant::now() >= deadline {
            if args.json {
                println!("{}", serde_json::to_string_pretty(&detail.run)?);
            } else {
                eprintln!(
                    "Timed out waiting for workflow run {} (status: {})",
                    detail.run.id,
                    detail.run.status.as_str()
                );
            }
            return Ok(EXIT_TIMEOUT);
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

fn resolve_binding_id(base_url: &str, target: &str) -> Result<String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        bail!("Workflow binding ID or name is required");
    }
    let (status, body) = http_request(
        base_url,
        "GET",
        "/api/workflows/bindings",
        None,
        Duration::from_secs(10),
    )?;
    if !(200..300).contains(&status) {
        bail!("{}", extract_api_error(status, &body));
    }
    let bindings: Vec<ProjectWorkflowRecord> = serde_json::from_str(&body)?;
    if let Some(exact_id) = bindings.iter().find(|b| b.id == trimmed) {
        return Ok(exact_id.id.clone());
    }
    let matches: Vec<&ProjectWorkflowRecord> = bindings
        .iter()
        .filter(|b| b.name.eq_ignore_ascii_case(trimmed))
        .collect();
    match matches.len() {
        1 => Ok(matches[0].id.clone()),
        0 => bail!("Workflow binding '{trimmed}' not found (run `eliv workflow list` to inspect)"),
        _ => bail!("Multiple workflow bindings match '{trimmed}'; specify the binding ID directly"),
    }
}

fn fetch_run_detail(base_url: &str, run_id: &str) -> Result<WorkflowRunDetail> {
    let (status, body) = http_request(
        base_url,
        "GET",
        &format!("/api/workflows/runs/{}", run_id.trim()),
        None,
        Duration::from_secs(10),
    )?;
    if !(200..300).contains(&status) {
        bail!("{}", extract_api_error(status, &body));
    }
    Ok(serde_json::from_str(&body)?)
}

fn exit_code_for_status(status: WorkflowRunStatus) -> i32 {
    match status {
        WorkflowRunStatus::Succeeded
        | WorkflowRunStatus::Queued
        | WorkflowRunStatus::Running
        | WorkflowRunStatus::WaitingApproval => EXIT_OK,
        WorkflowRunStatus::Failed => EXIT_FAILED,
        WorkflowRunStatus::Cancelled => EXIT_CANCELLED,
    }
}

fn print_run_summary(detail: &WorkflowRunDetail) {
    println!(
        "Run: {}  [{}]  {}",
        detail.run.id,
        detail.run.status.as_str(),
        detail.run.trigger_summary
    );
    if let Some(ref sid) = detail.run.handoff_session_id {
        println!("Handoff session: {sid}");
    }
    if let Some(ref err) = detail.run.error_message {
        println!("Error: {err}");
    }
    for step in &detail.steps {
        let ports = if step.selected_ports.is_empty() {
            String::new()
        } else {
            format!(" -> [{}]", step.selected_ports.join(", "))
        };
        println!(
            "  - {:<18} ({:<16}) {}{}",
            step.node_id,
            step.node_kind,
            step.status.as_str(),
            ports
        );
    }
    if detail.run.status == WorkflowRunStatus::WaitingApproval {
        for appr in &detail.approvals {
            println!(
                "Waiting for human approval in ELIV UI: {} ({})",
                appr.title, appr.action_kind
            );
        }
    }
}
