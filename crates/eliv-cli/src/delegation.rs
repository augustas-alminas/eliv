use anyhow::{Result, bail};
use eliv_core::config::ElivConfig;
use eliv_core::types::{DelegationRunView, DelegationState};
use eliv_delegate::truncate_reply;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILED: i32 = 3;
pub const EXIT_CANCELLED: i32 = 4;
pub const EXIT_TIMEOUT: i32 = 5;

const REWAKE_TOTAL_BUDGET_SECS: u64 = 105;
const REWAKE_POLL_SECS: u64 = 25;
const WAIT_POLL_SECS: u64 = 25;

pub struct DelegateCmdArgs {
    pub to: String,
    pub wait: bool,
    pub timeout: Option<String>,
    pub json: bool,
    pub title: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub cwd: Option<String>,
    pub parent: Option<String>,
    pub prompt: String,
}

pub fn resolve_eliv_url(config: &ElivConfig) -> String {
    std::env::var("ELIV_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("http://{}:{}", config.server.host, config.server.port))
}

pub fn read_text_or_stdin(raw: &str) -> Result<String> {
    if raw == "-" {
        let mut buf = String::new();
        std::io::stdin().read_to_string(&mut buf)?;
        Ok(buf)
    } else {
        Ok(raw.to_string())
    }
}

/// Parses human durations such as `30s`, `5m`, `2m30s`, `1h`, or bare integer seconds (`60`).
pub fn parse_duration_str(raw: &str) -> Result<Duration> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("Duration cannot be empty");
    }
    if let Ok(secs) = trimmed.parse::<u64>() {
        return Ok(Duration::from_secs(secs));
    }

    let mut total_secs: u64 = 0;
    let mut num = String::new();
    let mut matched_unit = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            num.push(ch);
        } else {
            let val: u64 = num
                .parse()
                .map_err(|_| anyhow::anyhow!("Invalid duration: {raw}"))?;
            num.clear();
            let mult = match ch {
                's' | 'S' => 1,
                'm' | 'M' => 60,
                'h' | 'H' => 3600,
                _ => bail!("Unknown duration unit '{ch}' in '{raw}' (use s, m, h)"),
            };
            total_secs = total_secs.saturating_add(val.saturating_mul(mult));
            matched_unit = true;
        }
    }
    if !num.is_empty() || !matched_unit {
        bail!("Invalid duration: {raw} (examples: 30s, 5m, 2m30s)");
    }
    Ok(Duration::from_secs(total_secs))
}

/// Synchronous, Tokio-free `eliv hook <harness> [event]` bridge.
/// Returns exit code (0 normally; 2 for Claude `wait-inbox` when a message wakes the session).
pub fn run_hook_sync(harness: &str, event: Option<&str>) -> i32 {
    if harness == "claude" && event == Some("wait-inbox") {
        return run_claude_wait_inbox();
    }

    // Session context stays local to the interactive process. Never forward these
    // paths or hook data through the delegated message channel.
    if harness == "codex" && event == Some("SessionStart") {
        let input =
            serde_json::from_reader(std::io::stdin().take(1024 * 1024)).unwrap_or(Value::Null);
        let config = std::env::var(eliv_providers::codex::context::ENV_KEY).unwrap_or_default();
        let output = eliv_providers::codex::context::session_start(&config, &input);
        println!("{output}");
        return 0;
    }

    let mut stdin_buf = String::new();
    let _ = std::io::stdin().read_to_string(&mut stdin_buf);
    let payload: Value = serde_json::from_str(stdin_buf.trim()).unwrap_or_else(|_| json!({}));
    let mut output =
        post_hook_and_read_output(harness, event, &payload).unwrap_or_else(|| json!({}));
    if event == Some("SessionStart")
        && matches!(harness, "claude" | "agy")
        && let Ok(config) = std::env::var(eliv_providers::context::ENV_KEY)
    {
        inject_context(harness, &payload, &config, &mut output);
    }
    println!("{output}");
    0
}

// The daemon sees the original event only. Render local context after lifecycle reporting.
fn inject_context(harness: &str, payload: &Value, config: &str, output: &mut Value) {
    if !payload["agent_id"].is_null()
        || !payload["agentId"].is_null()
        || (!payload["rootConversationId"].is_null()
            && payload["rootConversationId"] != payload["conversationId"])
    {
        return;
    }
    let extra = eliv_providers::context::sources::session_start(
        config,
        &json!({"hook_event_name":"SessionStart"}),
    );
    let Some(text) = extra
        .pointer("/hookSpecificOutput/additionalContext")
        .and_then(Value::as_str)
    else {
        if harness == "claude" && !extra["systemMessage"].is_null() {
            output["systemMessage"] = extra["systemMessage"].clone();
        }
        return;
    };
    if harness == "agy" {
        let steps = &mut output["injectSteps"];
        if steps.is_null() {
            *steps = json!([]);
        }
        if let Some(steps) = steps.as_array_mut() {
            steps.push(json!({"systemMessage":{"systemMessage":text}}));
        }
    } else {
        let hook = &mut output["hookSpecificOutput"];
        hook["hookEventName"] = json!("SessionStart");
        let before = hook["additionalContext"].as_str().unwrap_or_default();
        hook["additionalContext"] = json!(format!("{before}{text}"));
        if !extra["systemMessage"].is_null() {
            output["systemMessage"] = extra["systemMessage"].clone();
        }
    }
}

fn post_hook_and_read_output(harness: &str, event: Option<&str>, payload: &Value) -> Option<Value> {
    let eliv_url = std::env::var("ELIV_URL").ok()?;
    let session_id = std::env::var("ELIV_SESSION_ID").ok()?;
    if eliv_url.trim().is_empty() || session_id.trim().is_empty() {
        return None;
    }

    let body = json!({
        "session_id": session_id,
        "event": event,
        "payload": payload,
    })
    .to_string();

    let (status, resp_body) = http_request(
        &eliv_url,
        "POST",
        &format!("/api/hooks/{harness}"),
        Some(&body),
        Duration::from_millis(300),
    )
    .ok()?;
    if !(200..300).contains(&status) {
        return None;
    }
    let trimmed = resp_body.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Validate JSON before echoing to the harness so malformed output never breaks a hook.
    let parsed: Value = serde_json::from_str(trimmed).ok()?;
    if parsed.is_object() {
        Some(parsed)
    } else {
        None
    }
}

/// Background Claude `Stop` (`asyncRewake: true`) listener.
/// Long-polls `/api/sessions/:id/inbox` up to 105s (under Claude's 120s hook timeout).
/// On message delivery, prints text to stderr and returns exit code 2 to wake Claude.
fn run_claude_wait_inbox() -> i32 {
    let Ok(eliv_url) = std::env::var("ELIV_URL") else {
        println!("{{}}");
        return 0;
    };
    let Ok(session_id) = std::env::var("ELIV_SESSION_ID") else {
        println!("{{}}");
        return 0;
    };
    if eliv_url.trim().is_empty() || session_id.trim().is_empty() {
        println!("{{}}");
        return 0;
    }

    let deadline = Instant::now() + Duration::from_secs(REWAKE_TOTAL_BUDGET_SECS);
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now()).as_secs();
        if remaining == 0 {
            break;
        }
        let poll_secs = remaining.min(REWAKE_POLL_SECS);
        let path = format!(
            "/api/sessions/{session_id}/inbox?wait={poll_secs}&via=claude_rewake"
        );
        let read_timeout = Duration::from_secs(poll_secs + 5);
        match http_request(&eliv_url, "GET", &path, None, read_timeout) {
            Ok((200, body)) => {
                if let Ok(parsed) = serde_json::from_str::<Value>(&body)
                    && let Some(arr) = parsed.get("messages").and_then(Value::as_array)
                    && !arr.is_empty()
                {
                    let combined: Vec<&str> = arr
                        .iter()
                        .filter_map(|m| m.get("text").and_then(Value::as_str))
                        .filter(|t| !t.trim().is_empty())
                        .collect();
                    if !combined.is_empty() {
                        eprintln!("{}", combined.join("\n\n"));
                        return 2;
                    }
                }
            }
            Ok((404 | 410, _)) => break,
            Ok(_) | Err(_) => {
                // Fail open quietly if daemon is restarting or unavailable.
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }

    println!("{{}}");
    0
}

pub fn run_delegate_cmd(config: &ElivConfig, args: DelegateCmdArgs) -> Result<i32> {
    let prompt = read_text_or_stdin(&args.prompt)?;
    let prompt = prompt.trim();
    if prompt.is_empty() {
        bail!("Delegation prompt cannot be empty");
    }

    let base_url = resolve_eliv_url(config);
    let parent_session_id = args
        .parent
        .or_else(|| std::env::var("ELIV_SESSION_ID").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let parent_depth = std::env::var("ELIV_DELEGATION_DEPTH")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok());
    let cwd = match args.cwd {
        Some(c) => Some(c),
        None if parent_session_id.is_none() => std::env::current_dir()
            .ok()
            .map(|p| p.to_string_lossy().into_owned()),
        None => None,
    };

    let payload = json!({
        "profile": args.to,
        "prompt": prompt,
        "parent_session_id": parent_session_id,
        "cwd": cwd,
        "title": args.title,
        "model": args.model,
        "effort": args.effort,
        "parent_depth": parent_depth,
    })
    .to_string();

    let (status, resp_body) = http_request(
        &base_url,
        "POST",
        "/api/delegations",
        Some(&payload),
        Duration::from_secs(10),
    )?;
    if !(200..300).contains(&status) {
        bail!("{}", extract_api_error(status, &resp_body));
    }
    let run: DelegationRunView = serde_json::from_str(&resp_body)?;

    if !args.json {
        let verb = if run.state == DelegationState::Queued {
            "queued"
        } else {
            "started"
        };
        println!(
            "run {} {} on {} — if interrupted, resume with: eliv runs wait {}",
            run.run_id, verb, run.profile_name, run.run_id
        );
        let _ = std::io::stdout().flush();
    }

    if !args.wait {
        if args.json {
            println!("{}", serde_json::to_string_pretty(&run)?);
        }
        return Ok(EXIT_OK);
    }

    let timeout = args.timeout.as_deref().map(parse_duration_str).transpose()?;
    wait_for_runs(config, &base_url, &[run.run_id], timeout, args.json)
}

pub fn run_wait_cmd(
    config: &ElivConfig,
    ids: &[String],
    timeout_raw: Option<&str>,
    as_json: bool,
) -> Result<i32> {
    if ids.is_empty() {
        bail!("Specify at least one run ID");
    }
    let base_url = resolve_eliv_url(config);
    let timeout = timeout_raw.map(parse_duration_str).transpose()?;
    wait_for_runs(config, &base_url, ids, timeout, as_json)
}

pub fn run_send_cmd(
    config: &ElivConfig,
    ids: &[String],
    all: bool,
    wait: bool,
    timeout_raw: Option<&str>,
    as_json: bool,
    raw_message: &str,
) -> Result<i32> {
    let message = read_text_or_stdin(raw_message)?;
    let message = message.trim();
    if message.is_empty() {
        bail!("Message cannot be empty");
    }

    let base_url = resolve_eliv_url(config);
    let target_ids = if all {
        let parent = std::env::var("ELIV_SESSION_ID")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let query = match parent {
            Some(p) => format!("/api/delegations?parent={p}"),
            None => "/api/delegations".to_string(),
        };
        let (status, body) = http_request(&base_url, "GET", &query, None, Duration::from_secs(10))?;
        if !(200..300).contains(&status) {
            bail!("{}", extract_api_error(status, &body));
        }
        let runs: Vec<DelegationRunView> = serde_json::from_str(&body)?;
        let active: Vec<String> = runs
            .into_iter()
            .filter(|r| {
                r.state != DelegationState::Cancelled
                    && r.session_status != eliv_core::SessionStatus::Settled
            })
            .map(|r| r.run_id)
            .collect();
        if active.is_empty() {
            bail!("No active or idle child runs found to message");
        }
        active
    } else if ids.is_empty() {
        bail!("Pass one or more run IDs or --all");
    } else {
        ids.to_vec()
    };

    let body_json = json!({ "body": message }).to_string();
    let mut results: Vec<Value> = Vec::new();
    for id in &target_ids {
        let path = format!("/api/delegations/{id}/messages");
        let (status, resp_body) =
            http_request(&base_url, "POST", &path, Some(&body_json), Duration::from_secs(15))?;
        if !(200..300).contains(&status) {
            bail!("run {id}: {}", extract_api_error(status, &resp_body));
        }
        let parsed: Value = serde_json::from_str(&resp_body).unwrap_or_else(|_| json!({}));
        let delivery = parsed
            .get("delivery")
            .and_then(Value::as_str)
            .unwrap_or("queued");
        if !as_json {
            println!("queued for {id} ({delivery})");
            let _ = std::io::stdout().flush();
        }
        results.push(parsed);
    }

    if !wait {
        if as_json {
            println!("{}", serde_json::to_string_pretty(&results)?);
        }
        return Ok(EXIT_OK);
    }

    let timeout = timeout_raw.map(parse_duration_str).transpose()?;
    wait_for_runs(config, &base_url, &target_ids, timeout, as_json)
}

pub fn run_list_cmd(config: &ElivConfig, all: bool, as_json: bool) -> Result<i32> {
    let base_url = resolve_eliv_url(config);
    let parent = if all {
        None
    } else {
        std::env::var("ELIV_SESSION_ID")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let path = match parent {
        Some(pid) => format!("/api/delegations?parent={pid}"),
        None => "/api/delegations".to_string(),
    };
    let (status, resp_body) = http_request(&base_url, "GET", &path, None, Duration::from_secs(10))?;
    if !(200..300).contains(&status) {
        bail!("{}", extract_api_error(status, &resp_body));
    }
    let runs: Vec<DelegationRunView> = serde_json::from_str(&resp_body)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&runs)?);
        return Ok(EXIT_OK);
    }
    if runs.is_empty() {
        println!("No delegated runs.");
        return Ok(EXIT_OK);
    }
    for r in runs {
        let queued = if r.queued_messages > 0 {
            format!(" ({} queued)", r.queued_messages)
        } else {
            String::new()
        };
        println!(
            "{}  {:<10} {:<10} {:<9} {}{}",
            r.run_id,
            r.state.as_str(),
            r.profile_name,
            r.session_status.as_str(),
            r.title,
            queued
        );
    }
    Ok(EXIT_OK)
}

pub fn run_cancel_cmd(config: &ElivConfig, ids: &[String], as_json: bool) -> Result<i32> {
    if ids.is_empty() {
        bail!("Specify at least one run ID to cancel");
    }
    let base_url = resolve_eliv_url(config);
    let mut cancelled = Vec::new();
    for id in ids {
        let path = format!("/api/delegations/{id}/cancel");
        let (status, resp_body) =
            http_request(&base_url, "POST", &path, Some("{}"), Duration::from_secs(10))?;
        if !(200..300).contains(&status) {
            bail!("run {id}: {}", extract_api_error(status, &resp_body));
        }
        let view: DelegationRunView = serde_json::from_str(&resp_body)?;
        if !as_json {
            println!("cancelled {} ({})", view.run_id, view.profile_name);
        }
        cancelled.push(view);
    }
    if as_json {
        println!("{}", serde_json::to_string_pretty(&cancelled)?);
    }
    Ok(EXIT_OK)
}

fn wait_for_runs(
    config: &ElivConfig,
    base_url: &str,
    ids: &[String],
    timeout: Option<Duration>,
    as_json: bool,
) -> Result<i32> {
    let deadline = timeout.map(|d| Instant::now() + d);
    let mut states: Vec<Option<DelegationRunView>> = vec![None; ids.len()];
    let mut timed_out = false;

    loop {
        let mut all_done = true;
        for (idx, id) in ids.iter().enumerate() {
            if states[idx].as_ref().is_some_and(is_run_done) {
                continue;
            }
            all_done = false;
            let wait_secs = match deadline {
                Some(dl) => {
                    let rem = dl.saturating_duration_since(Instant::now()).as_secs();
                    if rem == 0 {
                        timed_out = true;
                        break;
                    }
                    rem.min(if ids.len() == 1 { WAIT_POLL_SECS } else { 5 })
                }
                None => {
                    if ids.len() == 1 {
                        WAIT_POLL_SECS
                    } else {
                        5
                    }
                }
            };

            let path = format!("/api/delegations/{id}?wait={wait_secs}");
            match http_request(
                base_url,
                "GET",
                &path,
                None,
                Duration::from_secs(wait_secs + 8),
            ) {
                Ok((200, body)) => {
                    if let Ok(view) = serde_json::from_str::<DelegationRunView>(&body) {
                        states[idx] = Some(view);
                    }
                }
                Ok((404, body)) => bail!("run {id}: {}", extract_api_error(404, &body)),
                Ok((code, body)) => {
                    // Retry transient 5xx if we haven't timed out; otherwise surface error.
                    if code < 500 {
                        bail!("run {id}: {}", extract_api_error(code, &body));
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
                Err(_) => {
                    // Daemon hiccup or restart: retry until the deadline elapses.
                    if deadline.is_some_and(|dl| Instant::now() >= dl) {
                        timed_out = true;
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        }

        if all_done || states.iter().all(|s| s.as_ref().is_some_and(is_run_done)) {
            break;
        }
        if timed_out || deadline.is_some_and(|dl| Instant::now() >= dl) {
            timed_out = true;
            break;
        }
    }

    let final_runs: Vec<DelegationRunView> = states.into_iter().flatten().collect();
    if as_json {
        println!("{}", serde_json::to_string_pretty(&final_runs)?);
    } else {
        let cap = config.delegation.reply_cap_bytes.max(512);
        for (idx, run) in final_runs.iter().enumerate() {
            if idx > 0 {
                println!();
            }
            print_run_block(run, cap);
        }
        if timed_out {
            let pending: Vec<&str> = ids
                .iter()
                .filter(|id| {
                    !final_runs
                        .iter()
                        .any(|r| &r.run_id == *id && is_run_done(r))
                })
                .map(String::as_str)
                .collect();
            if !pending.is_empty() {
                println!(
                    "\nTimed out while still running — resume with: eliv runs wait {}",
                    pending.join(" ")
                );
            }
        }
    }

    Ok(compute_wait_exit_code(&final_runs, timed_out))
}

fn is_run_done(run: &DelegationRunView) -> bool {
    match run.state {
        DelegationState::Queued | DelegationState::Running => false,
        DelegationState::Failed | DelegationState::Cancelled => true,
        DelegationState::Replied => {
            run.queued_messages == 0 && run.replied_seq.is_some_and(|r| r >= run.latest_seq)
        }
    }
}

fn compute_wait_exit_code(runs: &[DelegationRunView], timed_out: bool) -> i32 {
    if runs.iter().any(|r| r.state == DelegationState::Failed) {
        EXIT_FAILED
    } else if runs.iter().any(|r| r.state == DelegationState::Cancelled) {
        EXIT_CANCELLED
    } else if timed_out || runs.iter().any(|r| !is_run_done(r)) {
        EXIT_TIMEOUT
    } else {
        EXIT_OK
    }
}

fn print_run_block(run: &DelegationRunView, cap_bytes: usize) {
    let mut note_parts = Vec::new();
    if run.user_stepped_in {
        note_parts.push("user stepped in".to_string());
    }
    if run.state == DelegationState::Failed
        && let Some(code) = run.exit_code
    {
        note_parts.push(format!("exit {code}"));
    }
    let suffix = if note_parts.is_empty() {
        String::new()
    } else {
        format!(" [{}]", note_parts.join(", "))
    };
    println!(
        "── run {} ({}) {}{}",
        run.run_id,
        run.profile_name,
        run.state.as_str(),
        suffix
    );

    let body_text = match run.state {
        DelegationState::Replied => run
            .result_summary
            .as_deref()
            .or(run.last_message.as_deref()),
        DelegationState::Failed | DelegationState::Cancelled => run
            .last_message
            .as_deref()
            .or(run.result_summary.as_deref()),
        DelegationState::Queued | DelegationState::Running => run.last_message.as_deref(),
    };

    let printed_body = match body_text {
        Some(text) if !text.trim().is_empty() => {
            let (out, _) = truncate_reply(text, cap_bytes, &run.run_id, run.transcript_path.as_deref());
            println!("{out}");
            true
        }
        _ => false,
    };
    // A failed run's reason (e.g. a provider error) must stay visible even when a partial
    // message was printed above it.
    let ended_badly = matches!(run.state, DelegationState::Failed | DelegationState::Cancelled);
    match run.error_message.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
        Some(err) if ended_badly => println!("(error: {err})"),
        Some(err) if !printed_body => println!("({err})"),
        _ if !printed_body => println!("(no message recorded)"),
        _ => {}
    }
}

fn extract_api_error(status: u16, body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| format!("Server returned HTTP {status}"))
}

pub fn http_request(
    base_url: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
    read_timeout: Duration,
) -> Result<(u16, String)> {
    let host_port = base_url
        .trim()
        .strip_prefix("http://")
        .or_else(|| base_url.trim().strip_prefix("https://"))
        .unwrap_or(base_url.trim())
        .trim_end_matches('/');

    let addr: SocketAddr = host_port
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid ELIV_URL address: {base_url}"))?;

    let connect_timeout = Duration::from_secs(3);
    let mut stream = TcpStream::connect_timeout(&addr, connect_timeout)
        .map_err(|err| anyhow::anyhow!("Could not reach eliv daemon at {base_url}: {err}"))?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_read_timeout(Some(read_timeout));

    let req = if let Some(payload) = body {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        )
    } else {
        format!("{method} {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n\r\n")
    };
    stream.write_all(req.as_bytes())?;
    stream.flush()?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    let raw_str = String::from_utf8_lossy(&raw);
    let (head, resp_body) = raw_str.split_once("\r\n\r\n").unwrap_or((raw_str.as_ref(), ""));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(500);
    let is_chunked = head.lines().any(|line| {
        let low = line.to_ascii_lowercase();
        low.starts_with("transfer-encoding:") && low.contains("chunked")
    });
    let decoded = if is_chunked {
        decode_chunked_body(resp_body)
    } else {
        resp_body.to_string()
    };
    Ok((status, decoded))
}

fn decode_chunked_body(mut input: &str) -> String {
    let mut out = String::new();
    while let Some((size_line, rest)) = input.split_once("\r\n") {
        let hex = size_line.split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(hex, 16) else {
            break;
        };
        if len == 0 {
            break;
        }
        let take = len.min(rest.len());
        out.push_str(&rest[..take]);
        input = rest.get(take..).unwrap_or("");
        if let Some(stripped) = input.strip_prefix("\r\n") {
            input = stripped;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_context_keeps_lifecycle_output_and_skips_child_agents() {
        let root = std::env::temp_dir().join(format!("hook-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("AGENTS.md"), "local rules").unwrap();
        let config = json!([{"root":root,"guide":"AGENTS.md","skills":null}]).to_string();
        for (kind, pointer) in [
            ("claude", "/hookSpecificOutput/additionalContext"),
            ("agy", "/injectSteps/0/systemMessage/systemMessage"),
        ] {
            let mut output = json!({"keep":true});
            inject_context(kind, &json!({"agent_id":"child"}), &config, &mut output);
            inject_context(
                kind,
                &json!({"conversationId":"a","rootConversationId":"b"}),
                &config,
                &mut output,
            );
            assert_eq!(output, json!({"keep":true}));
            inject_context(kind, &json!({}), &config, &mut output);
            assert_eq!(output["keep"], true);
            assert!(
                output
                    .pointer(pointer)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .contains("local rules")
            );
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn parses_human_and_numeric_durations() {
        assert_eq!(parse_duration_str("45").unwrap(), Duration::from_secs(45));
        assert_eq!(parse_duration_str("30s").unwrap(), Duration::from_secs(30));
        assert_eq!(parse_duration_str("5m").unwrap(), Duration::from_secs(300));
        assert_eq!(parse_duration_str("2m30s").unwrap(), Duration::from_secs(150));
        assert_eq!(parse_duration_str("1h5m").unwrap(), Duration::from_secs(3900));
        assert!(parse_duration_str("abc").is_err());
    }

    #[test]
    fn decodes_http_chunked_body() {
        let body = "5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        assert_eq!(decode_chunked_body(body), "hello world");
    }
}
