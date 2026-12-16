# Providers, Hooks & Platform Ergonomics

> **Crate:** [`crates/eliv-providers/`](../crates/eliv-providers/) & [`crates/eliv-pty/`](../crates/eliv-pty/)
> **Read this before modifying** PTY handling, terminal rendering, or any provider hook/transcript code.

## 1. `HarnessProvider` Contract

All harness-specific logic sits behind `HarnessProvider` in [`crates/eliv-providers/src/lib.rs`](../crates/eliv-providers/src/lib.rs) (`claude.rs`, `codex/`, `agy.rs`, `pi.rs`, `shell.rs`), keeping `eliv-core` and `eliv-server` harness-agnostic:

- `capabilities()` — declares `HookMode` (`None` | `EphemeralCli` | `ProjectLocal`), `supports_resume`, `supports_transcript`, `supports_delegation`, `supports_import`, `supports_usage`.
- `prepare_ephemeral()` / `inspect_project_hooks()` / `install_project_hooks()` / `uninstall_project_hooks()` — hook provisioning, staleness checks, and non-destructive teardown.
- `build_interactive_spec(profile, ctx, prompt)` / `build_resume_spec()` / `build_delegate_spec()` — constructs `SpawnSpec` (binary, args, cwd, env, `env_remove`, pre-assigned native session ID). `prompt` is an interactive session's first message, when it starts with one (§1.1).
- `launch_prompt_delivery()` — how that first message reaches the harness: `Argument`, `Pull` or `Unsupported` (§1.1).
- `normalize_hook()` — translates raw provider payloads into `NormalizedHookEvent` (`native_session_id`, `transcript_path`, `prompt_text`, `native_title`, `touched_file`, `next_status`, `record_activity`, `refresh_git`).
- `resolve_transcript_path()` / `parse_transcript_lines()` — locates and normalizes native JSONL transcripts into `TranscriptDocument`.
- `probe_native_title()` / `probe_native_titles_batch()` — read-only, cursor-cached probes for harness-native titles (`claude` `custom-title` / `ai-title`, `codex` `state_*.sqlite`, `agy` `conversation_summaries.db`, `pi` `session_info`), synced one-way into ELIV while `title_source = 'auto'`.
- `discover_importable_sessions()` — read-only discovery of existing native sessions on disk (`claude` `history.jsonl` + bounded head/tail JSONL scans per `CLAUDE_CONFIG_DIR`, `codex` read-only `state_*.sqlite` + rollout header fallback per `CODEX_HOME`, `agy` read-only `conversation_summaries.db` + `history.jsonl` fallback, `pi` header-only session scans).
- `version_args()` / `parse_version()` / `build_update_spec()` — non-blocking `--version` probing (stat-cached by canonical binary path in `eliv-server`) and direct, shell-free `<binary> update` spawn specs for ephemeral in-app update PTYs (`claude`, `codex`, `agy`, `pi`; `None` for `shell`).
- `usage_config_dir()` / `discover_usage_files()` / `parse_usage_lines()` — read-only local transcript discovery and per-turn token/cache extraction for the Usage dashboard (`claude`, `codex`, `agy`, `pi`; unsupported on `shell`). Never reads credentials or makes network calls (§3.2).

### Command Matrix

| Capability | `claude` | `agy` | `pi` | `codex` | `shell` |
| --- | --- | --- | --- | --- | --- |
| **Hook mode** | `EphemeralCli` (`--settings`) | `ProjectLocal` (`.agents/hooks.json`) | `EphemeralCli` (`--extension`) | `EphemeralCli` for children and opt-in project context, native OSC 7501 for all sessions | `None` |
| **Interactive start** | `claude --session-id <uuid> --settings <data_dir>/hooks/claude-hooks.json` | `agy` | `pi --session-id <uuid> --extension <data_dir>/hooks/pi-eliv.ts` | `codex --no-daemon -c "tui.terminal_title=['session-id']"` | `<shell_binary>` |
| **Interactive start with a first prompt** | `… -- "<prompt>"` (positional, last) | `agy --prompt-interactive="<prompt>" …` | Same command plus `ELIV_LAUNCH_PROMPT=1`; `pi-eliv.ts` collects the prompt at `session_start` | `… -- "<prompt>"` | Refused: a shell takes no prompt |
| **Native resume** | `claude --resume <native_id> --settings <ephemeral>` | `agy --conversation <native_id>` | `pi --session <transcript_path> --extension <ephemeral>` | `codex resume … -- <native_id>` | `<shell_binary>` |
| **Delegated child start** | `claude --session-id <uuid> --settings <delegated hooks> -- "<preamble+prompt>"` *(opt-in: `allow_delegation = true`)* | Disabled as target (`supports_delegation = false`) | `pi --session-id <uuid> --extension <ephemeral>` *(default-on; `seq 0` delivered by extension)* | `codex … -- "<preamble+prompt>"` (opt-in) | N/A |
| **Message while working** | `PostToolUse` → `hookSpecificOutput.additionalContext` | Disabled as target | `pi.sendUserMessage(msg, { deliverAs: "steer" })` | `PostToolUse` additional context or `Stop` continuation | N/A |
| **Message while idle** | `Stop` hook with `asyncRewake: true`, exit 2 + stderr (fallback: `--resume`) | Disabled as target | `pi.sendUserMessage(msg)` | `codex resume … -- <native_id> "<follow-up>"` | N/A |
| **Profile isolation** | `CLAUDE_CONFIG_DIR=<dir>` | Default `agy` config (or profile env) | Profile env overrides | `CODEX_HOME=<dir>` | Profile env overrides |
| **Native ID capture** | Pre-assigned `--session-id` + `SessionStart` | `conversationId` from `SessionStart` | Pre-assigned `--session-id` + `session_start` | Terminal title and matching rollout header | None |
| **Transcript path** | `transcript_path` hook (+ `~/.claude/projects/...` fallback) | `transcriptPath` hook (+ `~/.gemini/.../brain/<id>` fallback) | `sessionFile` hook (+ `~/.pi/agent/sessions/` fallback) | `$CODEX_HOME/sessions/YYYY/MM/DD/rollout-…-<id>.jsonl` | None |

### 1.1 An Interactive Session's First Prompt

A session started from a draft ([`architecture.md`](architecture.md) "Session Drafts") begins with the prompt written there. Hard Constraint 7 holds for it as for delegated children: the prompt goes through the harness's own channels, never typed into the PTY.

| `launch_prompt_delivery()` | Harness | How |
| --- | --- | --- |
| `Argument` | `claude`, `codex`, `agy` | A launch argument, exactly as written (`claude … -- "<prompt>"`, `codex … -- "<prompt>"`, `agy --prompt-interactive="<prompt>"`). The daemon removes the draft once the process runs. |
| `Pull` | `pi` | `build_interactive_spec` sets `ELIV_LAUNCH_PROMPT=1`; at `session_start` `pi-eliv.ts` asks `POST /api/sessions/{id}/launch-prompt` once and passes the text to `pi.sendUserMessage`. The daemon holds the prompt in memory until then and removes the draft only when it is collected. |
| `Unsupported` | `shell` | `POST /api/sessions` refuses a prompt. |

- **Why Pi pulls.** On Windows `pi` resolves to `pi.cmd`. Windows runs a `.cmd`/`.bat` through `cmd.exe`, which reads the whole command line again by its own rules: a line break ends it, and a quote inside an argument can turn what follows into commands. Free text must never be an argument to a batch shim (`eliv_providers::is_batch_shim`). For the same reason `POST /api/sessions` refuses a prompt when an `Argument` profile's `binary` resolves to a `.cmd`/`.bat` (point the profile at the program itself).
- **Length.** A prompt is at most 24,000 UTF-16 units (`LAUNCH_PROMPT_MAX_CHARS`): Windows caps a whole command line at 32,767, and the prompt shares it with the harness's other arguments. The same limit applies to a pulled prompt, so a draft starts the same way under every profile.
- **Attachments.** A draft's files live in `<data_dir>/attachments/<draft-id>/`. The daemon ends the prompt with their absolute paths, one per line, between `<attachments>` and `</attachments>`, and passes the folder in `SessionContext::attachment_dir`, which each harness reads its own way (on launch and on resume):
  - `claude` asks before reading outside its working directories, and an interactive `claude` started with `--add-dir <folder>` stops at a trust dialog ("Adding a new directory … Is this a directory you created or one you trust?") for every folder it has not seen. So it gets no flag: `ClaudeProvider` writes one settings file per folder, `<data_dir>/hooks/attachments/<draft-id>.json`, holding ELIV's hooks plus `permissions.additionalDirectories: [<folder>]`, and passes it as the session's only `--settings` (a second `--settings` replaces the first rather than adding to it, which would drop ELIV's hooks). The daemon deletes the file with the folder.
  - `agy` gets `--add-dir <folder>` after the project's arguments.
  - `codex` and `pi` read the absolute paths from the `<attachments>` block directly without `--add-dir` (Codex treats `--add-dir` as additional writable roots and rejects it under its default `read-only` sandbox; when a user or shared folder configures `--add-dir` without specifying `-s`/`--sandbox`, ELIV prepends `-s workspace-write` so Codex boots cleanly while preserving workspace trust and approval prompts. On `codex resume`, `--add-dir` flags are converted to `-c sandbox_workspace_write.writable_roots=[...]` merged with any existing configured `writable_roots`, because `codex resume` rejects `--add-dir` before resuming).
  - `pi` reads absolute paths as they are and gets nothing.
  - A resume through a batch shim leaves the folder out when its path holds a character `cmd.exe` reads as syntax (`batch_shim_unsafe_char`).
  - Verified on Windows 11 (Claude Code 2.1.337, Antigravity CLI 1.5.25, Pi 1.8.0): interactive `claude` reads a folder listed in its settings with no dialog and no permission prompt, and stops at a permission prompt for the same read without it; interactive `agy` (`--prompt-interactive` + `--add-dir`, tested in `auto`, `accept-edits`, and `--sandbox`) reads attached text and image files with no trust dialog or permission prompt; `pi` reads both files from the block through its pulled prompt. Print-mode probes (`claude -p`, `agy --print=`, `pi -p`) cannot show start-up dialogs.
- **Verification status:** `claude` (positional argument), `agy` (`--prompt-interactive` + `--add-dir`), and `pi` (`session_start` pull) are verified interactively on Windows 11. Behaviour when a harness stops at an initial workspace trust dialog has been observed for `agy` (surfaces as `Waiting` via OSC 7501) and remains unverified for `claude`.

### 1.2 Per-Project Launch Arguments & Environment

Projects may store per-harness CLI arguments (`launch_args` for `claude`, `codex`, `agy`, `pi` — never `shell`) and environment variables (`env`) in SQLite ([`workspaces.md`](workspaces.md) §6).

- **Argument order:** Project arguments are appended **after** profile `interactive_args` (or `delegate_args` on delegated runs) on every interactive launch, resume, and delegated child spawn/resume — and always **before** Claude's `-- "<prompt>"` positional separator so an option flag cannot swallow the prompt.
- **Batch-shim guard (`batch_shim_unsafe_char`):** If a profile's `binary` resolves to a `.cmd`/`.bat` shim on Windows (such as `pi.cmd`), launches refuse project arguments containing `cmd.exe` metacharacters (`"`, `%`, `!`, `^`, `&`, `|`, `<`, `>`, `(`, `)`) or control characters (`400 Bad Request`). Point the profile at the executable directly or remove those characters.
- **Environment layering:** Profile `env` is applied first, then project `env` overrides it (matching keys case-insensitively on Windows, with `~` expanded), and ELIV's own `ELIV_*` variables and prepended `PATH` always win last. Project `env` also applies to companion side terminals and background project actions.

### Environment Injected Into Spawned Children
- `ELIV_URL=http://127.0.0.1:<port>`
- `ELIV_SESSION_ID=<session_id>`
- `ELIV_PROJECT_ID=<project_id>`
- `ELIV_PROFILE=<profile_name>`
- `TERM=xterm-256color` and `COLORTERM=truecolor` (for PTY sessions)
- Any key/value pairs configured in the profile's `env` settings, overlaid by the project's `env` settings (both with `~` expanded).
- `PATH` with the running daemon's own `eliv` binary directory prepended (on top of a profile or project `PATH` override if one is set, matched case-insensitively on Windows), so agents can run plain `eliv open` / `eliv delegate` / `eliv runs` and always reach the matching build.

**Environment scrubbing:** `eliv-pty` removes session-scoped harness markers and daemon-only env vars listed in `SpawnSpec.env_remove` (`CLAUDECODE`, `CLAUDE_CODE_CHILD_SESSION`, `CLAUDE_CODE_SESSION_ID`, `CLAUDE_CODE_SESSION_ATTENDED`, `CLAUDE_CODE_ENTRYPOINT`, `CLAUDE_CODE_EXECPATH`, `CLAUDE_CODE_MESSAGING_SOCKET`, `CLAUDE_CODE_MESSAGING_TOKEN`, `CLAUDE_CODE_CHILD_NOTES_DIR`, `CLAUDE_PID`, `CLAUDE_EFFORT`, `ANTIGRAVITY_*` session markers, `ELIV_DELEGATION_DEPTH`, `ELIV_LAUNCH_PROMPT`, `ELIV_SHUTDOWN_TOKEN`, and inherited `NO_COLOR`) before applying `SpawnSpec.env`, while preserving user config variables (`CLAUDE_CONFIG_DIR`, `CLAUDE_CODE_GIT_BASH_PATH`, `ANTIGRAVITY_APP_DATA_DIR`). Starting `eliv serve` inside an existing Claude Code or Antigravity session (or from a non-colorized parent environment) therefore cannot leak parent session markers or monochrome mode into children.

---

## 2. Lifecycle Hooks (Zero Global Config Edits)

#### Codex (`codex/`) — native terminal events

ELIV runs the [official TUI](https://developers.openai.com/codex/cli/reference/) with `--no-daemon` so the process inherits the session's ELIV environment. It passes model selection via `--model` and reasoning effort via `-c model_reasoning_effort=…`. Draft text follows `--`. The CLI handles all trust and permission decisions.

- Fullscreen Codex consumes wheel input directly. ELIV sets `tui.mouse_scroll_speed=3` for the invocation unless profile or project arguments specify a speed. In mouse capture mode, clicking a complete local path on a `Viewed image` row opens the session preview.
- On Windows, npm-managed Codex updates run an unchanged copy of the official executable in a temporary directory under ELIV's data directory. The installation stays the target for version checks. Other running sessions can still lock the old executable, so ELIV reports npm cleanup warnings even on exit code zero.
- [OSC 7501](https://github.com/openai/codex/blob/main/codex-rs/tui/src/terminal_program_status.rs) reports activity, blocking dialogs, completion and errors. ELIV scans only live bytes. Completion schedules Git, title, compaction, search, file and usage updates.
- The per-launch [terminal title](https://github.com/openai/codex/blob/main/codex-rs/tui/src/chatwidget/status_surfaces.rs) requests `session-id`. ELIV accepts a UUID or Codex's truncated 29-character prefix and resolves it in the local thread index (highest `state_*.sqlite`, read-only) or dated rollout files. A unique match with the same working directory and matching session header is required. A saved ID stays bound to the session.
- Import reads main-thread rollout headers and the native title when available. Legacy `user_message` and paginated `item_completed` user events supply prompts. Assistant messages and tool calls come from `response_item` so injected instructions and mirrored UI messages stay out of the transcript. ELIV extracts all paths from `apply_patch` calls.
- Delegated children receive [command hooks](https://developers.openai.com/codex/hooks/) for messaging via per-launch `-c hooks.<Event>=…` flags. Codex requires hook review. ELIV never bypasses review or writes a trust decision. See [delegation](delegation.md).
- The shared `ProjectContextSpec` expresses project-level intent. Before interactive starts and resumes, `ProjectLaunch` validates the selected sources on a blocking worker. Each provider’s `plan_context` returns extra arguments, per-session environment variables and public capability reports. Settings use the same planner and omit the private launch inputs. No shared settings reach delegation or side terminals.
- Claude combines additional workspace directories and attachments in its existing session settings. Claude and Antigravity consume `ELIV_PROJECT_CONTEXT` inside their respective SessionStart commands. The command posts the original lifecycle event first and adds local context only to its response. Antigravity requires explicit project hook setup. Pi receives file paths through its native CLI flags.
- [Optional project context](usage.md#additional-folders) adds a separate `SessionStart` command to interactive launches, drafts and native resumes. The fixed command invokes `eliv hook codex SessionStart`. It reads selections from `ELIV_CODEX_CONTEXT` in the PTY environment and returns JSON directly to Codex. No content travels through the daemon's hook API or the command line. A project or profile flag overriding that event or disabling hooks must be resolved before a configured launch.
- The hook canonicalizes file paths under each chosen root, skips targets outside it and reads guides before skill listings. It examines up to 256 directory entries per source and 8 KiB of frontmatter per skill. The hook limits total output context to 24 KiB and 64 skill entries, and times out after five seconds. Unavailable guides and empty or oversized selections can produce a warning. A project without selections gets no extra hook or variable.


### Synchronous Hook Bridge: `eliv hook`
Rather than shelling out to `curl`, `eliv hook <claude|codex|agy|pi> [event]` runs **synchronously without booting the Tokio runtime**:

1. If `ELIV_URL` or `ELIV_SESSION_ID` is unset, prints `{}` and exits `0` immediately (<5ms).
2. Reads the harness JSON hook payload from `stdin`.
3. POSTs `{ session_id, event, payload }` over raw `TcpStream` to `$ELIV_URL/api/hooks/<harness>` with a strict `300ms` timeout.
4. **Always fails open**: prints `{}` and exits `0` even if `eliv serve` is stopped.

### Per-Provider Hook Mapping

#### Claude Code (`claude.rs`) — `HookMode::EphemeralCli`
Writes `<data_dir>/hooks/claude-hooks.json` pointing to the active `eliv` executable and passes `--settings <file>`. Zero edits to `~/.claude/settings.json` or the repo.

| Event | Status | Activity (`last_activity_at`) | Side Effects |
| --- | --- | --- | --- |
| `SessionStart` | `idle` | No | Captures `session_id`, `transcript_path`. Clears active subagent and wait tracking. With `source: "compact"` it reports a finished compaction (§3.1) |
| `UserPromptSubmit` | `working` | Yes | Seeds prompt auto-title (skipping bare slash commands and trivial openers) if still placeholder; schedules early native-title probe |
| `Notification` (`permission_prompt`, `worker_permission_prompt`, `elicitation_dialog`, `elicitation_url_dialog`, `agent_needs_input`) | `waiting` | Yes | Pins session into `Waiting` strip, attributed to the main thread or the payload's `agent_id` (`worker_permission_prompt` without `agent_id` tracks an unattributed subagent wait). `idle_prompt` (~60 s idle reminder) and informational notifications are ignored for status and activity |
| `PreToolUse` / `PostToolUse` / `PostToolUseFailure` / `ElicitationResult` | `working` *(only if `waiting` and no other actor is still waiting)* | Yes | Clears `Waiting` for the hook's actor (main thread or `agent_id`) without flipping `Idle` to `Working`; `PostToolUse` also upserts mutating file paths into `session_files` and (for delegated children) delivers queued parent messages |
| `SubagentStart` / `SubagentStop` | `working` *(unless `waiting`)* / `idle` *(when last background subagent stops and main turn ended)* | Yes | Tracks live `active_subagents` count; `SubagentStart` never clears an active `Waiting` prompt, `SubagentStop` clears waits for that `agent_id` and spawns async lock-free git refresh |
| `Stop` | `idle` *(or `working` / `waiting` while background subagents remain)* | Yes | Spawns async lock-free git refresh and native-title sync (`custom-title` / `ai-title`) |

#### Pi (`pi.rs`) — `HookMode::EphemeralCli`
Writes `<data_dir>/hooks/pi-eliv.ts` and passes `--extension <path>`. Zero edits to `~/.pi/` or the repo. Posts directly via `fetch` with a `300ms` abort timeout and fails open.

| Event | Status | Activity (`last_activity_at`) | Side Effects |
| --- | --- | --- | --- |
| `session_start` | `idle` | No | Captures `sessionFile`, `sessionId`, `sessionName`; applies in-memory theme fallback on Windows ConPTY |
| `session_info_changed` | — | No | Updates auto-title immediately when `/name` or `pi.setSessionName()` runs |
| `agent_start` | `working` | Yes | Attaches raw user prompt captured on `input` (non-blocking) for prompt auto-titling; refreshes session metadata |
| `tool_result` | — | Yes | Extracts `input.path` / `args.path` / `path` into `session_files` |
| `agent_end` | — *(not reported)* | — | Fires between automatic retries / compaction retries; the extension only remembers the final assistant `stopReason` / `errorMessage` of that low-level run |
| `agent_settled` | `idle`, or `error` (with `errorMessage`) when the final run ended with `stopReason: "error"` | Yes | Final turn end (`aborted: true` from Esc is reported but is not a turn end); spawns async lock-free git refresh and `session_info` title check |

#### Antigravity (`agy.rs`) — `HookMode::ProjectLocal` (Opt-In per Project)
`agy` reads hooks from project-local `.agents/hooks.json` rather than a CLI flag. ELIV gates `agy` launches per project (`409 Conflict`) until explicitly enabled via Settings → Projects → <project> → Harnesses (Start session and the rail's profile menu lead there), or `eliv hooks enable --project <id> --harness agy`:

- **Safe JSON merge:** Writes **only** the `"eliv"` key in `<project>/.agents/hooks.json`, preserving all user/other-tool keys. Refuses to overwrite malformed JSON.
- **Local git hygiene (`git_exclude.rs`):** If `.agents/hooks.json` is untracked, appends an `# eliv-managed` exclusion block to `<gitdir>/info/exclude` (never touches `.gitignore`).
- **Stale binary check:** Flags when `"eliv"` points to an older binary path and offers a one-click `Sync`.
- **Clean uninstall:** Removes only the `"eliv"` key (deleting `.agents/hooks.json` and `.agents/` only if empty) and strips the `# eliv-managed` exclude block.

| Event | Status | Activity (`last_activity_at`) | Side Effects |
| --- | --- | --- | --- |
| `SessionStart` | `idle` | No | Captures `conversationId`, `transcriptPath` |
| `PreInvocation` | `working` | Yes | Seeds prompt auto-title from `lastUserInput` if still placeholder; schedules early `conversation_summaries.db` lookup |
| `PostToolUse` (`write_file\|edit_file`) | — | Yes | Extracts `toolCall.args.Path` into `session_files` |
| `Stop` | `error` or `idle` | Yes | Checks `terminationReason`/`error`; spawns async git refresh and read-only `conversation_summaries.db` title sync |

`agy` exposes no `Notification` or permission-prompt hook. To surface permission prompts (`Run this command?`), interactive questions (`ask_question`), and workspace trust prompts in the `Waiting` strip—and return immediately to `Working` upon approval—`agy.rs` sets `AGY_CLI_OSC7501=on` in `SpawnSpec.env` by default (respecting any explicit profile or project `env` override) and `eliv-pty` streams live **OSC 7501 (Program Status Protocol)** updates to `eliv-server` (§4 item 10).

### Hook Outputs & Turn Signals (Delegation)
Evidence and payload samples: [`delegation-probes.md`](delegation-probes.md).

- **claude 2.1.330:** `PostToolUse` may return `{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"…"}}` (applied mid-turn). A hook entry with `"asyncRewake": true` runs in the background and wakes the idle model when it exits `2` (stderr text arrives as a "Stop hook feedback" prompt). The `Stop` payload carries `last_assistant_message` and `stop_hook_active`.
- **agy 1.5.14:** `PreInvocation` / `PostInvocation` may return `injectSteps` (`userMessage` / `systemMessage` / `ephemeralMessage` / `errorMessage`); `Stop` may return `{"decision":"continue","reason":"…"}`; `PostToolUse` output is ignored. `PreInvocation` fires per model call (`invocationNum` 0 = turn start); `Stop` carries `fullyIdle` (false while background tasks run). Resume via `--conversation` fires no `SessionStart`. Untrusted folders block at a trust prompt before any hook fires.
- **pi 1.6.0:** extensions can call `pi.sendUserMessage(content, { deliverAs: "steer" | "followUp" })` (required while streaming; idle sends start a turn). `@file` arguments arrive wrapped in `<file name="…">…</file>`. Per Pi's `docs/extensions.md`, `agent_end` fires between retries / compaction retries and is **not** a final-idle signal; `agent_settled` is final but carries only `{ aborted }`. `pi-eliv.ts` therefore keeps the last `agent_end` outcome (final assistant `stopReason` / `errorMessage`) and reports it with `agent_settled`, and keeps its inbox `busy` flag set from `agent_start` until `agent_settled` so parent messages arriving between retry attempts are steered rather than sent as idle prompts.

---

## 3. Native JSONL Transcript Parsers

Each provider parses its own on-disk JSONL log into `TranscriptDocument` (`eliv-core::transcript`):
- Pre-filters giant base64/blob attachment lines before JSON parsing.
- Strips `<system-reminder>` wrappers and extracts native titles (Claude `custom-title` / `ai-title`, Pi `session_info`).
- Merges consecutive assistant/tool blocks into clean turn items.
- Cached in `eliv-server`'s 24-entry `(path, file_len, modified_ms)` LRU cache and paginated via `?limit=&before=`.
- **Two things a parser must keep, because the daemon also feeds it slices of a file** (the tail for compaction, new lines for search): it works on a slice that starts mid-file, and every item ID ends in the index of the line the item starts at (`cl-12`, `agy-tr-7`, `pi-3`). Transcript search places a slice's rows in the whole file from that index, and a search hit finds its turn again through it.
- Harness commands Claude logs as user entries (`<command-name>/model</command-name>…`) become a `Command` block in a
  user item, and what they printed (`<local-command-stdout>`) a system `Notice` with ANSI stripped.

### 3.1 Compaction (one contract for every harness)

ELIV flags a session whose transcript **ends in a compaction**: nothing was asked or answered after it
(`SessionView.compacted_at`, the fold mark on rail cards and the `Compacted` rail filter). Everything except recognising a harness's own
marker is shared, so a new provider has one thing to do:

- **Provider:** emit `TranscriptBlock::Compaction { summary, trigger, tokens_before, tokens_after }` (a `System`
  item, via `util::compaction_item`) from `parse_transcript_lines` where the harness compacted. The parser must also
  work on a slice that starts mid-file: the daemon feeds it only the transcript's tail.
- **Optional:** set `NormalizedHookEvent.compacted` on a hook that says a compaction just finished, so the card
  changes without waiting for the file.
- **ELIV (`eliv_core::compaction_tail`, `eliv-server/src/compaction.rs`):** reads items newest first until it meets a
  compaction (compacted) or a turn (continued). A turn is any assistant item, or a user item with anything other
  than `Command` blocks. An automatic compaction in the middle of a turn is therefore never flagged.

| Harness | Marker in the transcript | Hook signal |
| --- | --- | --- |
| `codex` | `compacted` with the summary in `payload.message`, or a `ContextCompaction` completion when the boundary is outside the tail | The daemon scans the tail when Codex becomes idle |
| `claude` (2.1.332) | `{"type":"system","subtype":"compact_boundary","compactMetadata":{trigger, preTokens, postTokens}}`, then a user entry with `isCompactSummary: true` (folded into the same item). The `/compact` echo and its output are logged *after* the boundary and dropped | `SessionStart` with `source: "compact"` (seen in the transcript as `hook_success` `SessionStart:compact`) |
| `agy` (1.5.14) | A `SYSTEM` step of type `CHECKPOINT` whose content is the resume summary; the `/compact` `USER_INPUT` comes before it | None used. A hook fires when the checkpoint is written (which one is not verified); the transcript is read after any hook that leaves the session idle |
| `pi` | `{"type":"compaction","summary":…}` (`tokensBefore` when present) | None used; not probed |

Only a manual `/compact` was observed for `agy`: whether it writes the same step when it compacts on its own, or
uses `CHECKPOINT` for anything else, is unverified.

### 3.2 Local Token & Prompt-Cache Extraction (`crates/eliv-providers/src/usage.rs`)

Each non-shell provider implements `usage_config_dir()`, `discover_usage_files()`, and `parse_usage_lines()` so `eliv-server`'s background usage indexer can incrementally extract per-turn token counts, cache reads/writes, models, and timestamps strictly from local JSONL transcripts:

| Harness | Local log locations | Counting & deduplication invariants |
| --- | --- | --- |
| `codex` | `<CODEX_HOME>/sessions/YYYY/MM/DD/rollout-*.jsonl` | Use per-response usage or the last token sample. Repeated thread totals count once. ELIV attributes native descendants listed in `thread_spawn_edges` to their root thread. Cached input is included in input and reasoning is included in output. |
| `claude` | `<CLAUDE_CONFIG_DIR>/projects/<slug>/<id>.jsonl` plus recursive subagent logs under `<id>/subagents/agent-*.jsonl` and `<id>/subagents/workflows/<wf>/agent-*.jsonl` | Streamed assistant content blocks repeat identical `message.usage` under the same `message.id` — deduplicated by `message.id` (max-merged across incremental chunks). Main logs skip `isSidechain: true`; subagent files keep `isSidechain: true` and attribute to their parent `sessionId`. Splits `cache_creation.ephemeral_5m_input_tokens` (1.25×) vs `ephemeral_1h_input_tokens` (2.0×). |
| `pi` | `<PI_CODING_AGENT_DIR>/sessions/<bucket>/<ts>_<id>.jsonl` | `usage.input`, `usage.cacheRead`, `usage.cacheWrite`, and `usage.output` are disjoint (`reasoning` is a subset of `output`). Preserves recorded `usage.cost.total` when present (including `$0` for self-hosted/local providers). |
| `agy` | `<ANTIGRAVITY_APP_DATA_DIR>/brain/<conv-id>/.system_generated/logs/` | Selects **exactly one** file per conversation (`transcript.jsonl`, falling back to `transcript_full.jsonl`) and **never** scans `chunks/` (which mirror the same turns and would multiply counts). On `PLANNER_RESPONSE` rows, `cache_read_tokens` is a **subset** of `input_tokens` (`uncached = input_tokens - cache_read_tokens`). Subagent conversations link to parents via read-only `conversation_summaries.db`. |

---

## 4. Windows ConPTY & Terminal Ergonomics (Critical Invariants)

Windows' inbox `conhost.exe` ConPTY differs substantially from POSIX PTYs. Preserve these invariants when modifying `eliv-pty`, `pi.rs`, or `terminal-control.svelte.ts`:

1. **Binary shim resolution:** `util::resolve_binary` uses `which` so Windows `.exe`/`.cmd`/`.bat` shims (e.g. `pi.cmd`) resolve cleanly.
2. **Unattached DSR auto-reply (`eliv-pty`):** ConPTY emits `ESC[6n` (cursor position query) at startup and blocks until a CPR reply arrives. When no WebSocket client is attached yet, `eliv-pty` replies `ESC[1;1R` automatically and strips `ESC[6n]` from the scrollback ring buffer so reconnecting browsers never send stray CPR replies into stdin.
3. **OSC 10/11/4 color queries & Pi theme fallback:**
   - Windows `conhost.exe` **swallows `OSC 10;?` and `OSC 11;?`**, **immediately answers `DA1` (`ESC[c`) itself**, and **still forwards `OSC 4;0..15;?`**.
   - Therefore `TerminalControl` only answers `OSC 4` if `OSC 10;?` or `OSC 11;?` was actually seen (active on POSIX/pass-through PTYs; silent on Windows ConPTY so 16 late unsolicited `OSC 4` replies are never dumped into Pi's stdin after DA1 closed its query).
   - `#replaying` clears inside a `terminal.write('', cb)` callback after `syncBuffer.flush()` so historical OSC queries in scrollback never fire live replies.
   - Because ConPTY blocks Pi's `system` theme detection (forcing Tier 3 plain text without colored user/tool panels), `pi-eliv.ts` checks `ui.theme.getBgAnsi('userMessageBg')` in `session_start` and applies Pi's built-in `dark`/`light` `Theme` **object instance** in-memory (never a theme-name string, which would write `~/.pi/agent/settings.json`).
4. **DEC Mode 2026 + vsync frame coalescing & split-clear hold (`SyncOutputBuffer`):**
   - `conhost.exe` breaks DEC 2026 atomicity: it emits empty `ESC[?2026h ESC[?2026l` or standalone `ESC[2J`/`ESC[3J` + blank `ESC[K\r\n` sweeps immediately and flushes painted characters 16–25ms later on its VtEngine tick.
   - `eliv-pty` reads 64 KiB chunks and `ws_pty` drains queued frames via `try_recv()` (up to 256 KiB); `SyncOutputBuffer` holds real DEC 2026 BSU..ESU frames and coalesces multi-chunk bursts on `requestAnimationFrame` (16ms fallback when tab is hidden) while flushing `<64B` typing echoes (without `ESC[2J`/`ESC[3J`) immediately with 0ms latency.
   - **Workaround (`CLEAR_REPAINT_HOLD_MS = 60` in `sync-output.ts`):** trailing `ESC[2J`/`ESC[3J` and non-printing sweeps are held up to 60ms until printable repaint bytes arrive so xterm.js never flashes black or collapses scrollback mid-redraw. Trade-off: adds ≤60ms to a genuinely empty `cls`. Removable if Windows ships a DEC-2026-preserving pass-through ConPTY.
5. **Resize timing, deduplication, drag deferral, replay sync & `ESC[3J` scroll-pin workaround:** Both `TerminalControl` and `PtyManager::resize` skip identical `(cols, rows)` calls to avoid redundant ConPTY redraws. `TerminalControl` fits in the `ResizeObserver` callback on the first size change of a run and once more `RESIZE_SETTLE_MS = 100` after the last (a window drag costs two PTY resizes). Fitting in the callback resizes the buffer in the same frame as the layout change, before Chromium's scroll clamp (a taller viewport over an unchanged scroll area) reaches xterm.js as a scroll event and silently stops it following output; whether the view followed the bottom is read once, at the first change. Splitter drags (`store.resizing`) defer `fit.fit()` + PTY resize until pointer release; a fit still pending when the drag starts is carried over to the release. On `replay_start` → `replay_end`, `TerminalControl` compares server `cols`/`rows` with `terminal.cols`/`terminal.rows` and force-sends a resize if they drifted (preventing wrapped alt-screen lines from pushing Pi's input composer off-screen).
   - **Replay keeps terminal modes (`eliv-pty` `ModeTracker`, `modes.rs`):** the scrollback ring holds the newest 256 KiB, so a full-screen program's startup sequences (`?1049h`, mouse reporting, bracketed paste) are soon dropped. The ring feeds every dropped byte to a small streaming scanner; a snapshot starts with the DEC private modes still in force (alternate screen first), then the head of a sequence or UTF-8 character cut at the drop point, then the ring. `replay_start` carries `truncated`; when a truncated replay ends in the alternate screen with no size drift, the client sends `rows - 1` and, 80ms later, `rows`, so the program repaints the whole screen (`requestFullRepaint`; sent back to back the two sizes cancel out and Node on ConPTY reports no resize). Not restored: cursor position, colours and scroll margins at the cut, so the first line of a truncated normal-screen replay can still be partial.
   - **Workaround (`attachResizeScrollPin` in `terminal-helpers.ts`, `RESIZE_SCROLL_PIN_WINDOW_MS = 650`):** `@xterm/xterm 5.5.0`'s `Viewport._innerRefresh()` shrinks `_scrollArea` before checking `scrollTop !== ydisp * rowHeight`, so when `agy`'s post-resize `ESC[3J` collapses scrollback to 0, Chromium queues a DOM `scroll` event with `scrollTop = 0` that `_handleScroll` later turns into `scrollLines(-N, suppressScrollEvent = true)` → stuck at line 0. We guard bottom-pinning for that window after a resize was actually sent to the program (including `.xterm-viewport`'s DOM `scroll` event) and end it at once on anything the user does to scroll or select (`wheel`, `touchstart`, any `pointerdown`, `PageUp`/`Home`). Outside the window nothing pins: an always-on pin snaps back drag-selection past the top edge and pulls a scrolled-up view down after a focus report. Re-check and remove on xterm.js 6+ or if `agy` stops emitting `ESC[3J` on resize.
6. **Pi ConPTY alternate-screen wheel bridge:** Pi writes SGR mouse-enable (`?1000h..?1006h`) before enabling `ENABLE_VIRTUAL_TERMINAL_INPUT`, so ConPTY drops the outbound mode switch while still forwarding inbound SGR wheel codes. When `harness === 'pi'` is in the alternate screen with `mouseTrackingMode === 'none'`, `TerminalControl` translates wheel events to `ESC[<64/65;col;rowM`.
7. **Bold & typography fidelity:** `xterm.js` runs with `drawBoldTextInBrightColors: false`, `fontWeight: '400'`, `fontWeightBold: '700'`, and `font-synthesis: weight style` so bold accents don't distort ANSI hues.
8. **Unicode 11 cell widths (`@xterm/addon-unicode11`):** Claude Code, Pi and ConPTY all count an emoji such as ✅ as two cells (verified from ConPTY's raw output, which sends `│ ok ✅│` with no cursor correction). xterm.js defaults to Unicode 6 widths (one cell), which shifted every table border after an emoji one column left and let in-place redraws leave stray characters behind. `TerminalControl` loads the addon and sets `terminal.unicode.activeVersion = '11'` before any output is written, the same as VS Code. Emoji with a variation selector (⚠️) or newer than Unicode 11 can still be off by one cell.
9. **`Shift+Enter` multiline newline bridge (`key-bridge.ts`):** `@xterm/xterm` 5.x maps both `Enter` and `Shift+Enter` to plain `CR` (`\r`), causing agent composers to submit instead of inserting a newline. For interactive agent harnesses (`claude`, `codex`, `pi`, `agy`), `TerminalControl` intercepts `Shift+Enter` via `attachCustomKeyEventHandler` and sends `LF` (`\n` / `0x0a`, identical to `Ctrl+J`), which passes through Windows ConPTY and POSIX PTYs cleanly without Kitty CSI-u negotiation (which Claude ignores when unnegotiated) and without colliding with Pi's `Alt+Enter` (`\x1b\r`) follow-up queue binding. Plain `shell` sessions pass `Shift+Enter` through untouched.
10. **Live OSC 7501 Program Status scanning (`eliv-pty` `osc7501.rs`):** Windows inbox ConPTY (`conhost.exe`) passes `ESC ] 7501 ; ... (BEL | ST)` through intact, but answers `DA1` immediately before a downstream terminal can answer `ESC ] 7501 ; ?`. `eliv-pty` therefore scans live PTY output for OSC 7501 status records (`idle`, `working`, `blocked`, `done`, `error`, `clear` plus base64 `msg`) on `agy` and `codex` sessions — without replaying stale transitions on WebSocket reconnect and without auto-replying to `?` probes — and `agy.rs` enables reporting explicitly via `AGY_CLI_OSC7501=on`. `eliv-server` ignores OSC 7501 updates for other harnesses and coordinates transitions with `SessionSubagentState` so terminal status never reopens `Settled` sessions and never erases `Error` on `idle`/`clear`.
