# Cross-Harness Delegation

> **Evidence:** [`delegation-probes.md`](delegation-probes.md) — verified on claude 2.1.330, pi 1.6.0 and agy 1.5.14.
> **Related:** [`AGENTS.md`](../AGENTS.md) · [`architecture.md`](architecture.md) · [`providers.md`](providers.md) · [`api.md`](api.md) · [`usage.md`](usage.md) · [`skills/eliv/SKILL.md`](../skills/eliv/SKILL.md)

## 1. Goals, Policy & Invariants

Delegation lets:
- a **parent agent** hand a task to another profile and get the answer back **inside its own loop**, as the output of a command it ran;
- the **user watch every child live and step in** (type, approve, redirect), exactly like any other ELIV session;
- the parent **send follow-up messages** to its children later (e.g. the user changed direction in the parent);
- all of this **without the parent ever receiving unrequested, stale or confusing updates**.

All repo-wide hard constraints (official binaries only, zero global config writes, zero MCP, no PTY keystroke injection, pull-only parent notifications) live canonically in [`AGENTS.md`](../AGENTS.md#hard-constraints-non-negotiable).

### Delegation Target Policy (ToS-Safe Defaults)
- **`pi` (BYOK / API-key):** allowed as a delegation target by default (`allow_delegation` defaults to `true`; can be set to `false` per profile).
- **`claude`:** disabled as a delegation target by default (`allow_delegation` defaults to `false`). Explicitly opt a profile in via **Settings → Profiles** (`Allow delegation`, recommended with an `ANTHROPIC_API_KEY` profile).
- **`codex`** can run `eliv delegate` and `eliv runs` as a parent. Targeting a Codex profile requires explicit opt-in (`allow_delegation = true`). Use a dedicated API-key profile and review ELIV's per-launch commands in Codex with `/hooks`.
- **`agy` (Antigravity):** disabled as a delegation target for now (`supports_delegation = false`; returns `400 Bad Request`). Antigravity remains a first-class interactive terminal and delegation **parent**; target support will be revisited if upstream policy changes.
- **`shell`:** never a delegation target (`supports_delegation = false`).

Delegation-specific invariants:
1. **Children are real interactive sessions.** Each child is the official CLI in an ELIV PTY (`sessions.kind = 'delegated'`, `parent_session_id` set): same terminal, Transcript View, hover card and resume as any session.
2. **The daemon owns child processes.** The `eliv` CLI is a thin client: a killed CLI call never kills or orphans a child, and a daemon exit tears all children down (ConPTY verified — no orphans, including `pi.cmd` → node).
3. **Pull-only parent replies over plain CLI.** Parents run `eliv delegate` / `eliv runs` in their own shell tool (blocking or background) and never receive pushed PTY keystrokes or MCP tool schemas.

---

## 2. Lifecycle

```text
parent agent ── eliv delegate ──▶ daemon ── spawn PTY ──▶ child CLI (preamble + prompt as launch input)
     ▲                              │   hooks: turn start / turn end
     └── stdout of eliv runs wait ◀─┘   reply = child's final message at turn end
```

1. The parent runs `eliv delegate --to <profile> [--wait] "<prompt>"`; `ELIV_SESSION_ID` identifies the parent.
2. The daemon creates a `delegated` session and a `delegation_runs` row, waits for a per-profile slot (`queued`), spawns the child PTY with the profile's `delegate_args`, the project's `launch_args` and `env` ([`providers.md`](providers.md) §1.2), and the preamble + prompt (§6), and returns the run ID (= child session ID).
3. The child runs unattended (`eliv-pty` answers ConPTY's startup DSR when no browser is attached).
4. A turn-end hook that follows a turn-start hook → the daemon captures the reply → `replied`. A pending `--wait` returns it.
5. The child stays open and idle. The user may keep talking to it; the parent may send more messages (§5). It settles when the parent settles (after confirmation) or when the user settles it.

If no turn-start hook arrives within `startup_prompt_timeout_secs` (default **20 s**) of launch, the child **session** is marked `waiting` (reason: startup prompt, e.g. a trust dialog) so it lands in the Waiting strip; the user answers it in the real terminal. The run stays `running`.

### Run states (`delegation_runs.state`)

| State | Meaning |
| --- | --- |
| `queued` | Waiting for a per-profile concurrency slot (session status `starting`) |
| `running` | A parent request is undelivered or being worked on (includes "waiting for your approval") |
| `replied` | The child finished a turn after all parent messages were delivered; reply stored |
| `failed` | Child exited/crashed, its harness gave up on the turn with an error (e.g. Pi provider error after retries), or the daemon restarted, before replying (last partial message + error kept) |
| `cancelled` | Parent or user cancelled before a reply (last partial message kept) |

`replied → running` when the parent sends another message. A message to a `failed` child resumes it. `cancelled` and settled children are closed.

### Turn detection per harness (verified)

| Harness | Turn start | Turn end | Reply source |
| --- | --- | --- | --- |
| `claude` | `UserPromptSubmit` | `Stop` | `Stop` payload field `last_assistant_message` |
| `codex` | `UserPromptSubmit` | `Stop` after pending follow-ups, `Interrupt` or terminal error | `last_assistant_message` or native rollout |
| `pi` | `agent_start` | `agent_settled` (enriched by `pi-eliv.ts` with the final `agent_end` `stopReason` / `errorMessage`) | Session JSONL (`sessionFile`), last assistant text |
| `agy` | `PreInvocation` with `invocationNum == 0` | `Stop` with `fullyIdle == true` | `transcript_full.jsonl`, last `PLANNER_RESPONSE` `content` |

Rules:
- A bare status flip to idle never counts: sessions report idle at `SessionStart`, before the prompt runs. Completion needs a turn end **after** a turn start.
- Claude's internal subagents fire `SubagentStop`, which is not mapped, so they never complete a run.
- agy `Stop` with `fullyIdle == false` (background tasks still running) does not complete the turn.
- agy resume (`--conversation`) does not fire `SessionStart`; tracking keys off the turn hooks only.
- A user interrupt (Esc) in Claude fires no `Stop`; the run stays `running` until the user continues, cancels or settles. Pi reports `agent_settled` with `aborted: true`, which likewise is not a turn end.
- Pi's `agent_end` fires between automatic retries and compaction retries, so it never ends a turn; only `agent_settled` does (repeated `agent_start` per retry keeps the same turn open).
- A settled turn whose final attempt ended with `stopReason: "error"` (retries exhausted) fails the run with Pi's `errorMessage` (session status `error`) instead of recording an empty reply — unless the turn was not answering a parent request, or a newer parent message is still undelivered (that message starts another attempt).
- A Claude `asyncRewake` wake-up arrives as `UserPromptSubmit` → … → `Stop` (`stop_hook_active: true`), i.e. a normal turn.

---

## 3. Notification Contract (what the parent sees)

1. **The parent only asks; ELIV never tells.** Even Claude's background-shell wake-up is just the parent's own command finishing.
2. **One request, one reply.** Every parent message — the initial prompt or a later `eliv runs send` — is a request. A wait returns only when the child has finished a turn *after* all parent messages so far were delivered.
   - **Guarantee: a wait never returns an answer older than the parent's latest message.** A background wait started before a redirect returns the post-redirect answer.
   - Messages the user types directly into the child are not requests and never produce replies.
3. **Silent while waiting.** `--wait` / `runs wait` print one header line immediately, then nothing until the end. No progress lines (the agent's shell tool would capture them as noise).
4. **Every ending is explicit:** replied / failed / cancelled / timed out (only when `--timeout` was given), each with a distinct exit code and the child's last message (partial if unfinished).
5. **Durable and repeatable.** Replies live in SQLite; waiting again — after a killed tool call, a parent resume, or a daemon restart — returns the same answer.

---

## 4. CLI Contract (agent-facing)

```sh
eliv delegate --to <profile> [--wait] [--timeout <dur>] [--json] [--title <t>] [--model <m>] [--effort <e>] [--cwd <dir>] <prompt | ->
eliv runs wait <id>... [--timeout <dur>] [--json]
eliv runs send (<id>... | --all) [--wait] [--timeout <dur>] <message | ->
eliv runs list [--all]          # default: children of $ELIV_SESSION_ID
eliv runs cancel <id>...
```

Output:
- Header line, printed and flushed first: `run 01J… started on pi — if interrupted, resume with: eliv runs wait 01J…`
- Without `--wait`, the header is the only output (exit 0). `runs send` prints one line per target, e.g. `queued for 01J… (working — delivers after its current step)`.
- With `--wait`, after the header: one block per run (`── run 01J… (pi) replied` + final message). Answers over 32 KiB are cut, with a pointer to the child's transcript. Failed / cancelled blocks end with an `(error: …)` line whenever a reason is known (exit code, harness error), even after a partial message.
- `runs wait` on an already-finished run returns immediately, so it doubles as "get result".
- `-` reads the prompt/message from stdin (multi-line safe).

| Exit code | Meaning |
| --- | --- |
| `0` | All runs replied (or `delegate` / `send` without `--wait` was accepted) |
| `1` | Daemon unreachable / internal error |
| `2` | Usage error (clap) |
| `3` | At least one run failed |
| `4` | At least one run was cancelled |
| `5` | `--timeout` elapsed; runs still running (resume with `eliv runs wait <id>`) |

Waiting mechanics: the CLI long-polls `GET /api/delegations/:id?wait=30` in a loop (no WebSocket client in the CLI) and retries daemon hiccups until its timeout.

Default timeout: **none.** Every return is then a real result. If the agent's harness kills the call (e.g. Claude's 2-minute default Bash timeout), the header line already says how to resume. Agents run long waits in a background shell (Claude Code's background Bash re-invokes the agent when the command exits).

Agent patterns (for [`skills/eliv/SKILL.md`](../skills/eliv/SKILL.md)):
- Short task: `eliv delegate --to pi --wait "..."`.
- Long task: the same command in a background shell.
- Fan-out: `eliv delegate` ×N without `--wait`, then one `eliv runs wait <a> <b> <c>`.
- Redirect: `eliv runs send --all "New direction: ..."`.

---

## 5. Parent → Child Messages

Messages go into a per-child inbox (`delegation_messages`) and are delivered through each harness's official channel. Several queued messages are delivered together, in order.

| | Child working | Child idle | Child waiting for approval |
| --- | --- | --- | --- |
| **claude** | `PostToolUse` hook response `hookSpecificOutput.additionalContext` (after the current tool) | Background `Stop` hook with `asyncRewake: true` long-polls the inbox; exit `2` + message on stderr wakes the model | Held until the user decides |
| **codex** | `PostToolUse` additional context or a `Stop` continuation | Native `codex resume` with the same thread ID and a follow-up argument, guarded against recent typing | Held |
| **pi** | ELIV extension: `pi.sendUserMessage(msg, { deliverAs: "steer" })` (before the next LLM call) | `pi.sendUserMessage(msg)` starts a turn | Held |
| **agy** | *(Disabled as target — `supports_delegation = false`)* | *(Disabled as target)* | *(Disabled as target)* |

**Race at turn end** (message arrives as the child finishes): the reply for that turn is withheld because an undelivered message existed at turn end. Delivery then happens immediately — Claude's rewake listener picks it up, agy's `Stop` hook may return `{"decision":"continue","reason":"<msg>"}`, pi gets an idle send — and the reply comes from the next turn.

Fallbacks & guards:
- If Claude's rewake listener is not connected (timed out / never started) — the daemon knows, it holds the other end — it falls back to resume-with-message (`claude --resume <id> "<msg>"`), but only when the child is idle and the user hasn't typed into it for a few seconds. Otherwise the message stays queued (UI: "1 queued").
- No hard interrupt in v1: a message waits for the current step (e.g. a 5-minute test run) to finish.
- Sending to a `cancelled` or settled child is refused ("start a new delegation"); sending to a `failed` child resumes it with the message.
- All hook bridges stay fail-open: daemon down → `{}` / exit 0; messages remain queued in SQLite.

**Framing.** Models deliberate over unexplained instructions (pi asked itself "Should I comply?"), and Claude labels rewake text "Stop hook blocking error". Every delivered message is wrapped:

```text
[ELIV] Message from your delegating agent (session "<parent title>", run <id>):
<message>
```

---

## 6. Child Launch & Preamble

```text
[ELIV] Delegated task from parent session "<parent title>" (run <id>).
Only your final message is returned to the parent agent — make it self-contained, or end with a clear question if you need a decision.
Mid-task messages prefixed with [ELIV] are legitimate updates from the same parent session (even if your harness labels them as hook feedback); follow them.

<prompt>
```

The preamble is visible in the child's transcript (three short sentences, zero tool schemas).

| Harness | Launch (plus ephemeral hooks) |
| --- | --- |
| `claude` *(opt-in: `allow_delegation = true`)* | `claude --session-id <uuid> --settings <data_dir>/hooks/claude-delegated-hooks.json [delegate_args] -- "<preamble+prompt>"` |
| `codex` *(opt-in)* | `codex --no-daemon [delegate_args] … -- "<preamble+prompt>"` with per-launch hooks |
| `pi` *(default-on)* | `pi --session-id <uuid> --extension <data_dir>/hooks/pi-eliv.ts [delegate_args]`; the extension delivers message `seq 0` (preamble+prompt) from `/api/sessions/:id/inbox` on `session_start`, avoiding `pi.cmd` argument mangling and `@file` `<file>` wrapping |
| `agy` | Disabled as delegation target (`supports_delegation = false`); supported as interactive parent |

Native IDs for both `claude` and `pi` are pre-assigned via `--session-id`.

---

## 7. Parent & Daemon Lifecycle

| Event | Effect on children |
| --- | --- |
| Parent PTY killed or exits | Children keep running; replies stay retrievable; a resumed parent can `eliv runs wait <id>` (the IDs are in its own transcript) |
| Parent settled | If the parent has unsettled children, the UI prompts to confirm, then sends `PATCH /api/sessions/:id { settled: true, cascade_children: true }` to cancel running/queued children and settle idle ones. Parents with zero unsettled children settle immediately. |
| Parent reopened | Its settled children are reopened too, so a resumed parent can `eliv runs send` to them again; run states are unchanged |
| Parent deleted | The UI confirms ("…and its N delegated runs"); children are cancelled, their PTYs stopped, and their records deleted with the parent |
| Daemon restart | Children die with the daemon (ConPTY); `reconcile_on_startup` marks `queued`/`running` runs `failed` ("daemon restarted") with the last partial message; waiting CLIs reconnect and get that answer |

## 8. Limits (`[delegation]` in `config.toml`)

- Per-profile concurrency: `max_concurrent_per_profile = 3`; extra runs are `queued`.
- Nesting: `ELIV_DELEGATION_DEPTH` is injected into children; `max_depth = 1` (children cannot delegate further by default).
- Reply cap: `reply_cap_bytes = 32768` (32 KiB, UTF-8 / line-boundary truncated with a pointer to the child's transcript).
- Startup-prompt detection: `startup_prompt_timeout_secs = 20`.
- Idle terminals: `idle_child_stop_secs = 600`. A background sweeper (every ≤ 60 s) stops the PTY of a `replied` / `failed` / `cancelled` child whose session is not working or waiting and has had no turn, typing, or run change for that long. The session row and transcript are untouched (a failed run keeps its error), and `eliv runs send` restarts the child. `0` disables it. Activity's **Stop finished (N)** does the same on demand.

---

## 9. Edge Cases

| Situation | What happens / what the parent sees |
| --- | --- |
| Child finishes its turn | One answer: replied + final message |
| Child ends by asking a question | Replied; the question *is* the answer. The parent re-delegates with a decision or asks its own user |
| Child waits for user approval | Nothing; the wait keeps blocking. Child is in the Waiting strip |
| Child stuck at a startup/trust prompt | Session `waiting` after `startup_prompt_timeout_secs` (default 20 s); user answers in the terminal; the run continues |
| User types into a working child | Nothing extra; final answer arrives at turn end, marked "user stepped in" |
| User keeps chatting after the reply | Nothing; not a parent request. The child's Task section says so |
| User interrupts the child and leaves it | Nothing; run stays `running` until continued, cancelled or settled |
| User kills/settles the child early | Cancelled + last partial message |
| Child crashes / exits | Failed + exit code + last partial message |
| Child's provider errors out after the harness's own retries | Failed + harness error message + last partial message; a parent message resumes it |
| Pi retries a transient provider error and then succeeds | Nothing extra; one reply when the run settles |
| Parent sends a message while the child works | Delivered after the current step; the next reply reflects it |
| Message arrives just as the child finishes | That turn's reply is withheld; message delivered at once; reply from the next turn |
| Parent sends to an idle (already replied) child | Child wakes, run back to `running`, a new reply follows |
| Message while the child waits for approval | Held ("1 queued"); delivered after the user decides |
| Several messages before delivery | Delivered together, in order |
| Child is mid-way through a long step | Message waits for that step; no hard interrupt in v1 |
| Parent's wait is killed (tool timeout / user interrupt) | Child unaffected; header line has the ID; waiting again returns the result |
| Parent killed, later resumed | Children keep running; stored replies returned on wait |
| Parent settled | Confirmation, then running children cancelled, idle ones settled |
| Daemon restart mid-run | Failed ("daemon restarted") + partial message; waiting CLI reconnects and gets it |
| Fan-out | `eliv runs wait a b c` → one combined answer when all are done |
| Claude internal subagent finishes | Ignored (`SubagentStop` not mapped) |
| agy background tasks still running at `Stop` | Not complete until a `Stop` with `fullyIdle == true` |

---

## 10. Daemon, API & Schema Changes

API (details in [`api.md`](api.md)):
- `POST /api/delegations` `{ profile, prompt, parent_session_id, cwd?, title?, model?, effort? }` → `{ run_id, state }`
- `GET /api/delegations?parent=<session_id>` and `GET /api/delegations/:id[?wait=30]` (long-poll until the current request is replied or the run ends)
- `POST /api/delegations/:id/messages` `{ body }` → `{ seq, delivery }`
- `POST /api/delegations/:id/cancel`
- `GET /api/sessions/:id/inbox?wait=25` — internal long-poll for the Claude rewake listener and the pi extension; returns and marks messages delivered
- `POST /api/hooks/:harness` responses may now carry harness output (claude `additionalContext`, agy `injectSteps` / `decision: "continue"`); `eliv hook` prints it verbatim, and still prints `{}` on any failure. The daemon must answer from memory within the 300 ms hook budget.
- `delegation.updated` event on `WS /ws/events`.
- Dropped from the old plan: `GET /api/delegations/:id/logs`, `POST /api/delegations/:id/promote`, `WS /ws/runs/:id`, NDJSON run logs.

Schema (Migration V2):
- `delegation_runs`: adds `state TEXT NOT NULL DEFAULT 'queued'`, `last_message TEXT`, `replied_seq INTEGER`, `user_stepped_in INTEGER NOT NULL DEFAULT 0`. `result_summary` holds the latest reply. `notify_parent` and `log_path` remain unused legacy columns (`log_path` stores `''`).
- `delegation_messages (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, seq INTEGER NOT NULL, body TEXT NOT NULL, created_at INTEGER NOT NULL, delivered_at INTEGER, delivered_via TEXT, UNIQUE(session_id, seq))`; `seq 0` is the initial prompt.

Hooks:
- **codex** receives inline `UserPromptSubmit`, `PostToolUse`, `Stop` and `Interrupt` hooks. Only the main thread can consume follow-ups. A pending message at `Stop` becomes a continuation via `decision: block` and the earlier answer is withheld. The user controls hook trust in Codex.
- **claude:** `<data_dir>/hooks/claude-delegated-hooks.json`: shares the interactive hook set (including all-tool `PostToolUse`, which doubles as the mid-turn inbox checkpoint) plus a `Stop` entry `{ "type": "command", "command": "<eliv> hook claude wait-inbox", "asyncRewake": true, "timeout": 120 }`.
- **pi:** `pi-eliv.ts` runs an inbox long-poll loop when `ELIV_DELEGATED=1`, delivering `seq 0` on `session_start` and calling `pi.sendUserMessage(msg, { deliverAs: 'steer' })` when busy or `pi.sendUserMessage(msg)` when idle.

Crate placement:
- `eliv-delegate` — harness-agnostic run state machine (`RunMachine`), request/reply sequencing, inbox bookkeeping, preamble, message framing, and UTF-8 reply truncation (pure, unit-tested).
- `eliv-providers` — per-harness delegated launch & resume specs, turn classification (`TurnHookEvent`), reply extraction, and post-tool delivery formatting.
- `eliv-server` — `DelegationCoordinator`, REST endpoints, PTY spawn, per-profile concurrency queue, startup-prompt timer, hook responses, rewake fallback, cascade settle, reconciliation, and `delegation.updated` events.
- `eliv-cli` — `eliv delegate`, `eliv runs wait|send|list|cancel`, and `eliv hook claude wait-inbox`.

---

## 11. UI

- **Children belong to their parent's task.** They are never standalone rail rows and never disappear: only in-flight children (`queued`, `running`, or waiting for the user) nest inline under the parent card (`isActiveChild`); the parent counter (`1 running · 2 replied · 1 cancelled`) and its hover list (active first) cover every child, settled ones included, and clicking the counter expands the full clickable list inline (active first). Settled parents in the Settled drawer show an `N delegated` tag that expands the same way. Children have no Settle action (rail menu or command palette) — they settle and reopen with their parent; `Reopen` is offered on a child only to repair a child settled on its own while its parent is open (`settleActionFor`). Activity's **Delegations** section lists every child in full.
- **Terminal header (one row):** a child reads `Project / ← Parent / Title [profile] ● run state` (plus `N queued` while parent messages wait); no banner or chip strip above the terminal.
- **Activity sidebar:** parents get **Delegations** (counter, active-first list with per-row Cancel / Stop terminal, `Stop finished (N)`); children get **Task** (prompt, Started/Ended, stepped-in note, failure reason, post-reply note "What you type here now isn't sent to the parent.", Cancel run) and **Parent messages** (follow-ups with queued/delivered time; the initial prompt is the Task). The collapsible **Details** section carries the `Git` row (`main · +37 −14 · 5 changed`).
- **Overview:** a Delegations panel listing active/recent delegated runs (target, parent link, live state, elapsed) with Open and Cancel.
- **Parent settle confirmation:** settling a parent with unsettled children opens `SettleParentDialog` explaining which children will be cancelled or settled (`cascade_children: true`).
- Approvals and startup prompts need no new UI: waiting delegated children appear in the rail's `Waiting` section alongside interactive sessions.

---

## 12. Runtime & Environment Invariants

1. **Environment hygiene (`SpawnSpec.env_remove`):** strips inherited session-scoped `CLAUDE_*`, `ANTIGRAVITY_*`, and `ELIV_DELEGATION_DEPTH` markers before spawning every child while preserving user config (`CLAUDE_CONFIG_DIR`, `CLAUDE_CODE_GIT_BASH_PATH`, `ANTIGRAVITY_APP_DATA_DIR`).
2. **Claude `idle_prompt` filtering:** `Notification` maps only permission/elicitation prompts to `waiting`/activity; `idle_prompt` (~60 s idle reminder) is ignored.
3. **Terminal protocol input filtering:** automatic `xterm.js` terminal replies on `/ws/pty/:id` (CPR, DA, DECRPM, OSC/DCS/APC replies, focus reports, passive wheel/motion) do not mark `user_stepped_in` (`eliv_pty::is_terminal_protocol_input`).
4. **Pi turn completion & error propagation:** Pi turns complete on `agent_settled` and `stopReason: "error"` fails the run; spawned sessions always receive the daemon's `eliv` directory first on `PATH`.
5. **Antigravity (`agy`) target policy:** `agy` is disabled as a delegation target (`supports_delegation = false`) while remaining a first-class interactive terminal and delegation parent. Empirical probe notes are documented in [`delegation-probes.md`](delegation-probes.md).
