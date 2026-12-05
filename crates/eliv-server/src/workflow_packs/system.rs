//! System step pack: `action.command` and `action.http`.

use super::ServerStepPack;
use crate::workflow_runner::StepRuntime;
use eliv_core::workflows::SecretScrubber;
use eliv_workflow::{BoxFuture, StepContext, StepOutcome};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const HTTP_ACTION_MAX_BODY_BYTES: usize = 64 * 1024;
const CMD_ACTION_MAX_OUTPUT_BYTES: usize = 64 * 1024;
const DEFAULT_CMD_TIMEOUT_SECS: u64 = 300;

pub(crate) struct SystemStepPack;

impl ServerStepPack for SystemStepPack {
    fn pack_id(&self) -> &'static str {
        "system"
    }

    fn handles(&self, node_kind: &str) -> bool {
        matches!(node_kind, "action.command" | "action.http")
    }

    fn execute<'a>(
        &'a self,
        runtime: &'a StepRuntime,
        ctx: &'a StepContext,
    ) -> BoxFuture<'a, StepOutcome> {
        Box::pin(async move {
            match ctx.node_kind.as_str() {
                "action.command" => run_command_action(runtime, ctx).await,
                "action.http" => run_http_action(runtime, ctx).await,
                other => StepOutcome::Failed {
                    error: format!("Unsupported system step kind '{other}'"),
                    trace: None,
                },
            }
        })
    }
}

async fn run_command_action(runtime: &StepRuntime, ctx: &StepContext) -> StepOutcome {
    let raw_cmd = ctx
        .inputs
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if raw_cmd.is_empty() {
        return StepOutcome::Failed {
            error: "action.command requires a non-empty command".to_string(),
            trace: None,
        };
    }

    let project = runtime.resolve_project(ctx).ok();
    let cwd_sub = ctx
        .inputs
        .get("cwd")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let work_dir = match (&project, cwd_sub) {
        (Some(p), Some(sub)) => {
            let sub_path = PathBuf::from(&sub);
            if sub_path.is_absolute() {
                sub_path
            } else {
                Path::new(&p.root_path).join(sub_path)
            }
        }
        (Some(p), None) => PathBuf::from(&p.root_path),
        (None, Some(sub)) => PathBuf::from(sub),
        (None, None) => std::env::current_dir().unwrap_or_else(|_| runtime.state.data_dir.clone()),
    };
    if !work_dir.is_dir() {
        return StepOutcome::Failed {
            error: format!("Working directory does not exist: {}", work_dir.display()),
            trace: None,
        };
    }
    let project_env: BTreeMap<String, String> = project
        .as_ref()
        .map(|p| runtime.state.project_launch_of(p).env)
        .unwrap_or_default();

    let timeout_secs = if ctx.limits.step_timeout_secs == 0 {
        DEFAULT_CMD_TIMEOUT_SECS
    } else {
        ctx.limits.step_timeout_secs
    };
    let secrets = runtime.state.secrets.clone();

    let result = tokio::task::spawn_blocking(move || {
        let mut scrubber = SecretScrubber::new();
        let rendered_cmd = secrets
            .render_string_with_secrets(&raw_cmd, &mut scrubber)
            .map_err(|e| e.to_string())?;
        run_shell_command_bounded(
            &rendered_cmd,
            &work_dir,
            &project_env,
            Duration::from_secs(timeout_secs),
            &scrubber,
        )
    })
    .await;

    match result {
        Ok(Ok((exit_code, stdout, stderr))) => {
            let ok = exit_code == 0;
            let port = if ok { "pass" } else { "fail" };
            let combined = if stderr.is_empty() {
                stdout.clone()
            } else if stdout.is_empty() {
                stderr.clone()
            } else {
                format!("{stdout}\n{stderr}")
            };
            StepOutcome::ok(
                vec![port.to_string()],
                json!({
                    "ok": ok,
                    "exit_code": exit_code,
                    "stdout": combined,
                    "stderr": stderr,
                }),
            )
        }
        Ok(Err(err)) => StepOutcome::Failed { error: err, trace: None },
        Err(e) => StepOutcome::Failed {
            error: format!("Command action task failed: {e}"),
            trace: None,
        },
    }
}

async fn run_http_action(runtime: &StepRuntime, ctx: &StepContext) -> StepOutcome {
    let method_str = ctx
        .inputs
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("GET")
        .to_ascii_uppercase();
    let Ok(method) = reqwest::Method::from_bytes(method_str.as_bytes()) else {
        return StepOutcome::Failed {
            error: format!("Invalid HTTP method '{method_str}'"),
            trace: None,
        };
    };
    let raw_url = ctx
        .inputs
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if raw_url.is_empty() {
        return StepOutcome::Failed {
            error: "action.http requires a non-empty url".to_string(),
            trace: None,
        };
    }

    let headers_map: Vec<(String, String)> = ctx
        .inputs
        .get("headers")
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();

    let secrets = runtime.state.secrets.clone();
    let resolved = tokio::task::spawn_blocking(move || {
        let mut scrubber = SecretScrubber::new();
        let url = secrets
            .render_string_with_secrets(&raw_url, &mut scrubber)
            .map_err(|e| e.to_string())?;
        let mut hdrs = Vec::with_capacity(headers_map.len());
        for (k, v) in headers_map {
            let rv = secrets
                .render_string_with_secrets(&v, &mut scrubber)
                .map_err(|e| e.to_string())?;
            hdrs.push((k, rv));
        }
        Ok::<_, String>((url, hdrs, scrubber))
    })
    .await;

    let (url, hdrs, scrubber) = match resolved {
        Ok(Ok(tuple)) => tuple,
        Ok(Err(e)) => return StepOutcome::Failed { error: e, trace: None },
        Err(e) => {
            return StepOutcome::Failed {
                error: format!("Secret resolution failed: {e}"),
                trace: None,
            };
        }
    };

    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return StepOutcome::Failed {
            error: "action.http URL must start with http:// or https://".to_string(),
            trace: None,
        };
    }

    let http = match runtime.coordinator.http_client() {
        Ok(c) => c,
        Err(e) => return StepOutcome::Failed { error: e, trace: None },
    };
    let mut req = http.request(method.clone(), &url);
    for (k, v) in hdrs {
        req = req.header(k, v);
    }
    if method != reqwest::Method::GET
        && method != reqwest::Method::HEAD
        && let Some(body) = ctx.inputs.get("body")
        && !body.is_null()
    {
        if let Some(s) = body.as_str() {
            req = req.body(s.to_string());
        } else {
            req = req.json(body);
        }
    }

    match req.send().await {
        Ok(resp) => {
            let status = resp.status();
            let bytes = resp.bytes().await.unwrap_or_default();
            let slice = &bytes[..bytes.len().min(HTTP_ACTION_MAX_BODY_BYTES)];
            let raw_body = scrubber.scrub_str(&String::from_utf8_lossy(slice));
            let parsed_body =
                serde_json::from_str::<Value>(&raw_body).unwrap_or(Value::String(raw_body));
            let ok = status.is_success();
            let port = if ok { "ok_flow" } else { "error" };
            StepOutcome::ok(
                vec![port.to_string()],
                json!({
                    "ok": ok,
                    "status": status.as_u16(),
                    "body": parsed_body
                }),
            )
        }
        Err(err) => StepOutcome::ok(
            vec!["error".to_string()],
            json!({
                "ok": false,
                "status": 0,
                "body": scrubber.scrub_str(&err.to_string())
            }),
        ),
    }
}

fn run_shell_command_bounded(
    command: &str,
    work_dir: &Path,
    extra_env: &BTreeMap<String, String>,
    timeout: Duration,
    scrubber: &SecretScrubber,
) -> Result<(i32, String, String), String> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = Command::new("cmd.exe");
        c.args(["/C", command]).creation_flags(CREATE_NO_WINDOW);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", command]);
        c
    };

    cmd.current_dir(work_dir)
        .env_remove("ELIV_UI_TOKEN")
        .env_remove("ELIV_SHUTDOWN_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in extra_env {
        cmd.env(k, v);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn command: {e}"))?;
    let stdout_handle = child.stdout.take().map(|r| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = r
                .take(CMD_ACTION_MAX_OUTPUT_BYTES as u64)
                .read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = child.stderr.take().map(|r| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = r
                .take(CMD_ACTION_MAX_OUTPUT_BYTES as u64)
                .read_to_end(&mut buf);
            buf
        })
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("Command timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => return Err(format!("Command wait failed: {e}")),
        }
    };

    let out_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let err_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stdout = scrubber.scrub_str(&String::from_utf8_lossy(&out_bytes));
    let stderr = scrubber.scrub_str(&String::from_utf8_lossy(&err_bytes));
    Ok((status.code().unwrap_or(-1), stdout, stderr))
}
