//! System pack: `trigger.poll_command`, `action.command`, and `action.http`.

use super::WorkflowPack;
use crate::catalog::{
    DynamicPortsKind, NodeRegistry, NodeRole, SideEffectLevel, WidgetKind, node_desc, out,
    param_in, policy_in, wire_in,
};
use crate::types::{TYPE_BOOL, TYPE_FLOW, TYPE_HTTP_METHOD, TYPE_JSON, TYPE_NUMBER, TYPE_TEXT};
use serde_json::json;

pub struct SystemPack;

impl WorkflowPack for SystemPack {
    fn id(&self) -> &'static str {
        "system"
    }

    fn label(&self) -> &'static str {
        "System"
    }

    fn register_nodes(&self, nodes: &mut NodeRegistry) {
        let descriptors = vec![
            node_desc(
                "trigger.poll_command",
                self.id(),
                self.label(),
                NodeRole::Trigger,
                "Command Poller",
                "Polls a command returning JSON items and triggers once per unseen dedup key.",
                &["Supports GitLab (`glab`), Linear, CI trackers, or custom local scripts."],
                SideEffectLevel::ReadOnly,
                DynamicPortsKind::None,
                vec![
                    param_in("command", "Command", TYPE_TEXT, WidgetKind::Multiline, "Command printing a JSON array or object.", Some(json!(""))),
                    param_in("dedup_key", "Dedup key path", TYPE_TEXT, WidgetKind::Text, "Dot-path inside each JSON item used for deduplication.", Some(json!("id"))),
                    param_in("poll_interval_secs", "Poll interval (s)", TYPE_NUMBER, WidgetKind::NumberStepper, "Polling interval in seconds.", Some(json!(300))),
                    policy_in("wake_burst_cap", "Wake burst cap", TYPE_NUMBER, WidgetKind::NumberStepper, "Max queued items per poll (0 = unlimited).", Some(json!(3))),
                ],
                vec![
                    out("out", "Out", TYPE_FLOW, "Execution flow output."),
                    out("payload", "Item", TYPE_JSON, "Unseen item JSON payload."),
                ],
            ),
            node_desc(
                "action.command",
                self.id(),
                self.label(),
                NodeRole::Action,
                "Run Command",
                "Runs a local command in the project workspace with deterministic pass (0) / fail (>0) branches.",
                &["Defaults to `require_approval: true` unless marked `read_only` or enabled autonomous."],
                SideEffectLevel::Mutating,
                DynamicPortsKind::None,
                vec![
                    wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                    param_in("command", "Command", TYPE_TEXT, WidgetKind::Multiline, "Command to run in workspace.", Some(json!(""))),
                    param_in("cwd", "Working dir", TYPE_TEXT, WidgetKind::Text, "Optional subfolder relative to project root.", Some(json!(""))),
                    policy_in("read_only", "Read-only", TYPE_BOOL, WidgetKind::BoolToggle, "Marks command as read-only for dry-run / approval policy.", Some(json!(false))),
                    policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before running command.", Some(json!(true))),
                ],
                vec![
                    out("pass", "Pass (0)", TYPE_FLOW, "Activated when exit code is 0."),
                    out("fail", "Fail (>0)", TYPE_FLOW, "Activated when exit code is non-zero."),
                    out("ok", "Passed?", TYPE_BOOL, "True when exit code is 0."),
                    out("exit_code", "Exit code", TYPE_NUMBER, "Process exit code."),
                    out("stdout", "Stdout", TYPE_TEXT, "Captured standard output (bounded)."),
                ],
            ),
            node_desc(
                "action.http",
                self.id(),
                self.label(),
                NodeRole::Action,
                "HTTP Request",
                "Executes an HTTP request with `{{secret.NAME}}` header resolution and 2xx/error branching.",
                &["Non-GET requests default to `require_approval: true`."],
                SideEffectLevel::Mutating,
                DynamicPortsKind::None,
                vec![
                    wire_in("in", "In", TYPE_FLOW, "Incoming execution spine.", true, true),
                    param_in("method", "Method", TYPE_HTTP_METHOD, WidgetKind::EnumSelect, "HTTP verb.", Some(json!("GET"))),
                    param_in("url", "URL", TYPE_TEXT, WidgetKind::Text, "Target HTTP(S) URL.", Some(json!(""))),
                    param_in("headers", "Headers", TYPE_JSON, WidgetKind::KeyValue, "Optional headers (may use `{{secret.NAME}}`).", Some(json!({}))),
                    param_in("body", "Body", TYPE_JSON, WidgetKind::JsonEditor, "Optional JSON or text body.", None),
                    policy_in("require_approval", "Require approval", TYPE_BOOL, WidgetKind::BoolToggle, "Pause in Waiting strip before executing mutating HTTP calls.", Some(json!(true))),
                ],
                vec![
                    out("ok_flow", "2xx OK", TYPE_FLOW, "Activated on 2xx HTTP status."),
                    out("error", "Error", TYPE_FLOW, "Activated on non-2xx or network error."),
                    out("ok", "OK?", TYPE_BOOL, "True when status is 2xx."),
                    out("status", "Status", TYPE_NUMBER, "HTTP status code."),
                    out("body", "Response", TYPE_JSON, "Parsed JSON or text response body."),
                ],
            ),
        ];
        for d in descriptors {
            nodes.register(d);
        }
    }
}
