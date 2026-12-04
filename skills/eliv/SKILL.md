---
name: eliv
description: >-
  Use ELIV's plain CLI helpers when running inside an ELIV session (`ELIV_SESSION_ID` is set)
  to open files in the preview panel, inspect configured profiles, or delegate tasks and manage
  delegated runs across harnesses.
---

# ELIV Session Helpers

When running inside ELIV (`ELIV_SESSION_ID` is set), these plain CLI helpers are available (zero MCP overhead):

- `eliv open <path>[:line]` — open a file (HTML, Markdown, image, or source) in the user's preview panel.
- `eliv title "<title>" [--session <id>] [--force]` — set or update the current session's title (`$ELIV_SESSION_ID` by default) when starting a task or shifting focus; respects manual user renames unless `--force` is passed.
- `eliv profiles` — list configured profiles and whether delegation is enabled (`delegate=on|opt-in|off`).
- `eliv delegate --to <profile> [--wait] [--timeout <dur>] [--json] [--title "..."] [--model <m>] [--effort <e>] [--cwd <dir>] "<prompt>"` — delegate a task to another configured profile (pass `-` to read the prompt from stdin). The child runs as a real interactive session the user can watch, approve, or step into. Prints the run ID line immediately; with `--wait`, blocks and prints the child's final answer.
- `eliv runs wait <id>... [--timeout <dur>] [--json]` — block until the specified runs reply (returns immediately for already-finished runs).
- `eliv runs send (<id>... | --all) [--wait] [--timeout <dur>] "<message>"` — send a follow-up or change of direction to your delegated runs (`-` reads from stdin).
- `eliv runs list [--all]` — list your delegated runs (or all delegated runs with `--all`).
- `eliv runs cancel <id>...` — cancel active delegated runs.
- `eliv workflow list [--project <id>] [--json]` — list configured workflow bindings and whether each is `agent_callable`.
- `eliv workflow status <run_id> [--json]` — inspect a workflow run's status, step checkpoints, and any pending human approvals.
- `eliv workflow run <binding_id_or_name> [--input <json_or_text>] [--dry-run] [--wait] [--timeout <dur>] [--json]` — invoke a workflow binding that the user explicitly marked `agent_callable` (returns `403` otherwise; approvals still happen in the ELIV UI).

## Common Patterns

- **Short task:** `eliv delegate --to pi --wait "Summarize failing tests in crates/eliv-core"`
- **Long task:** run `eliv delegate --to pi --wait "..."` in a background shell so your harness wakes you when it exits; if interrupted, resume with `eliv runs wait <id>`.
- **Fan-out:** launch multiple runs with `eliv delegate --to pi "..."` (without `--wait`), then wait once with `eliv runs wait <id1> <id2>`.
- **Redirect mid-flight:** `eliv runs send --all "Skip snapshots and focus on parser edge cases."`

Exit codes for `delegate` / `runs wait` / `runs send`: `0` replied/accepted · `1` daemon/internal error · `2` usage · `3` failed · `4` cancelled · `5` `--timeout` elapsed (still running).
