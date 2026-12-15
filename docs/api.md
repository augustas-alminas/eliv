# HTTP & WebSocket API Contract

All endpoints live under one Axum router (default `http://127.0.0.1:7420`). Every route answers only requests whose `Host` names the daemon and whose `Origin`, when sent, is its own (`403` otherwise); `/api/*` and `/ws/*` routes also reject browser `Sec-Fetch-Site` values other than `same-origin` or `none`. Error responses return `{ "error": "<message>" }` with standard HTTP status codes (`400`, `403`, `404`, `409`, `413`, `500`).

---

## 1. REST Endpoints (Implemented)

### Health, Bootstrap & Filesystem
| Method & Path | Purpose |
| --- | --- |
| `GET /api/health` | Daemon status, version, uptime seconds, OS platform |
| `GET /api/bootstrap` | Initial UI snapshot: `version`, `config_path`, `ui`, `preferences` (`PreferencesView`), `workbench_state` (`WorkbenchState`), `session_ui` (per-session panel/tab map, up to 200 most recent), `model_catalog` (built-in models & reasoning efforts), `profiles` (SQLite profiles, including `badge`, `resolved_path`, cached `version`, `supports_update`, `supports_usage`, `is_batch_shim`, optional `config_dir` and per-profile `cache_warning`), `projects` (with `actions`), `project_hooks`, `sessions` (with runtime `pty_alive`, `spawned_version`, `active_subagents`, `work`, matched `prs`, `compacted_at`, `unread_done`, and `cache_warning_dismissed_at`), `drafts` (every `DraftRecord` of a project that is not archived, the most recently edited first), `profile_updates` (active or recent ephemeral CLI update PTY runs) |
| `GET /api/preferences` | Effective user preferences (`theme`, `register`, `wide_layout`, `terminal`, `cache_warnings`, `recent_models`, `last_draft_project_id`, `auto_download_updates`) |
| `PATCH /api/preferences` | Update user preferences in SQLite (`400` on invalid value); broadcasts `preferences.updated` |
| `GET /api/ui-state` | Persisted global workbench layout (`rail_mode`, `rail_width`, `rail_collapsed`, `preview_width`, `preview_ratio`, `file_tree_open`, `session_sidebar_open`, `session_width`, `sidebar_collapsed`) |
| `PATCH /api/ui-state` | Update global workbench layout in SQLite; broadcasts `ui_state.updated` |
| `GET /api/fs/browse?path=...` | Local directory browser for adding projects (git repos sorted first, drive/home shortcuts) |
| `POST /api/fs/pick-folder` | Opens native OS folder picker (`rfd`) on the local host |
| `POST /api/internal/shutdown` | Opt-in graceful daemon shutdown (`{ token }`, gated on `ELIV_SHUTDOWN_TOKEN` env var; returns `404` when unset, `403` on mismatch). Used by the desktop wrapper to stop an auto-started daemon cleanly. |

### Profiles
| Method & Path | Purpose |
| --- | --- |
| `GET /api/profiles` | List configured SQLite profiles (`ProfilePublic[]`) |
| `GET /api/profiles/presets` | Probe `PATH` for official harnesses (`claude`, `codex`, `agy`, `pi`, OS shell) and return starter presets with `detected`, `resolved_path`, and `already_configured` |
| `GET /api/profiles/check-binary?binary=...[&harness=...]` | Read-only binary availability, `.cmd`/`.bat` batch-shim, and cached version check (never executes the binary) → `{ available, resolved_path?, version?, is_batch_shim }` |
| `POST /api/profiles/versions/refresh[?force=true]` | Trigger non-blocking, canonical-path-deduplicated `--version` probes (skips stat-fresh binaries unless `force=true`) → `{ versions, probing }`; resolved versions broadcast via `profile.versions_updated` |
| `POST /api/profiles/:name/update` | Spawn an ephemeral, non-persisted PTY running the harness's official `<binary> update` command `{ cols?, rows? }` → `201` + `ProfileUpdateView` (or `200` with the active run if that canonical binary is already updating). Streams over `WS /ws/pty/:pty_id`, invalidates and re-probes the binary version on exit, and broadcasts `profile.update_changed` + `profile.versions_updated` |
| `GET /api/profile-updates` | List active and recently finished ephemeral CLI update runs (`ProfileUpdateView[]`). Optional `warning` reports a provider diagnostic independently of exit status |
| `POST /api/profile-updates/:run_id/cancel` | Terminate a running ephemeral CLI update PTY |
| `DELETE /api/profile-updates/:run_id` | Dismiss an ephemeral CLI update run (terminating it first if still running) |
| `POST /api/profiles` | Create a SQLite-backed profile `{ name?, harness, label, binary, badge?, config_dir?, allow_delegation?, model?, models?, effort?, interactive_args?, delegate_args?, env?, cache_warning? }` → `201` + `ProfileDetails`; broadcasts `profile.upsert` (`409` on ID collision) |
| `GET /api/profiles/:name` | Full editable profile view (`ProfileDetails`, including `env`, args, and raw overrides) |
| `PATCH /api/profiles/:name` | Update a profile in SQLite; broadcasts `profile.upsert` |
| `DELETE /api/profiles/:name` | Delete a profile from SQLite (`409` if live sessions / active delegations use it). Clears matching `projects.default_profile` references (broadcasting `project.upsert`), keeps historical sessions/transcripts intact, and broadcasts `profile.removed` |

### Projects & Per-Project Hooks
| Method & Path | Purpose |
| --- | --- |
| `GET /api/projects[?include_archived=true]` | List registered projects (archived ones only when asked). Each carries `layout` (`single` / `wrapper` / `null` = detected), `base_branches`, and `actions` |
| `POST /api/projects` | Register project `{ path, name?, default_profile? }`; registering an archived project's folder again restores it with its settings |
| `GET /api/projects/:id/settings` | The project's settings as the Projects screen shows them: `project`, the `layout` in effect, `layout_detected`, `base_branches`, `actions`, `launch_args` (per-harness extra CLI args for `claude`, `codex`, `agy`, `pi`), `project_context`, `folder_info`, `context_reports`, `codex_context` (ordered array of `{root, guide, skills}`), and `env` (project environment variables) |
| `PATCH /api/projects/:id` | Change `{ name?, default_profile?, layout?, base_branches?, actions?, launch_args?, project_context?, codex_context?, env? }` (`null` clears a choice) → the settings view. Base refs must be plain ref names (`400` otherwise); actions are capped at 16 with unique slugged IDs; `launch_args` accepts up to 32 args per harness (`claude`, `codex`, `agy`, `pi`; `shell` and control characters are refused); `env` accepts up to 64 variables (`ELIV_*` and case-colliding duplicates on Windows are refused). A layout change re-detects, reprobes the project's unsettled sessions and broadcasts `sessions.refresh` ([`workspaces.md`](workspaces.md) §6) |
| `PATCH /api/projects/:id` with `project_context` | Replace `{ folders: [{ root, access, instructions, skills }] }`. Up to eight unique absolute directory paths, excluding the primary folder and its aliases. `access` is `inherit` or `workspace`. Select a relative Markdown file and skills subdirectory independently, using `null` to disable either. An empty array clears the list. Omitting the field preserves it. The settings response includes discovered `folder_info` and per-profile `context_reports` with root, feature, readiness, delivery and detail. Folder paths are omitted from project lists and broadcasts. |
| `PATCH /api/projects/:id` with `codex_context` | Replace the list with up to eight unique absolute folder roots. Each row needs a relative Markdown `guide` or a relative `skills` directory, or both. Set either to `null` to omit it. Send `[]` to clear all rows. Omitting the field preserves it. Project listings and events omit these local paths. |
| `POST /api/projects/:id/actions/:action_id/run` | Execute a configured project action in background/one-shot mode `{ session_id? }` (resolving relative folders, `{project_root}`, and `{session_cwd}`; 120 s timeout; 32 KiB output tail cap) → `{ action_id, label, exit_code, ok, output }` |
| `DELETE /api/projects/:id` | Archive the project (its sessions and transcripts stay) |
| `GET /api/projects/:id/importable[?profile=&all_dirs=&limit=]` | Read-only discovery of existing native sessions (`claude`, `codex`, `agy`, `pi`) on disk for this project (returns `total_available` + sessions; default `limit=500` scoped / `100` for `all_dirs=true`, max `2000`), deduplicated against sessions already tracked in ELIV |
| `GET /api/projects/:id/tree[?dir=&root=&session_id=&show_all=]` | One directory level for the Files explorer (`entries` of `{ name, path, rel_path, is_dir, size }`, capped at 500 with `truncated`). `dir` is relative and may not contain `..`; `root` switches to another allowed root (registered projects, plus the session's `cwd` and repos when `session_id` is given). `.git`, `node_modules`, `target`, `__pycache__`, `.venv`, `.next` and `.turbo` are hidden unless `show_all=true` |
| `GET /api/projects/:id/hooks` | Inspect provider hook status for a project |
| `POST /api/projects/:id/hooks/:harness` | Enable or sync project-local hooks (e.g. `agy`) and broadcast `project.hooks_updated` |
| `DELETE /api/projects/:id/hooks/:harness` | Cleanly remove ELIV's project-local hook entry |

### Sessions & Hooks
| Method & Path | Purpose |
| --- | --- |
| `GET /api/sessions[?project_id=...]` | List persisted sessions (with `pty_alive`) ordered by `last_activity_at DESC` |
| `POST /api/sessions` | Spawn interactive PTY `{ project_id, profile, title?, cwd?, model?, effort?, prompt?, draft_id?, cols?, rows? }`. `prompt` is the first message, handed to the harness as it starts ([`providers.md`](providers.md) §1.1) and used for the title; it is refused (`400`) for a profile that takes none (`shell`), past 24,000 UTF-16 units, or when it would reach a `.cmd`/`.bat` shim as an argument. `draft_id` names the draft the session was composed in: the session takes the draft's ID and the draft is removed (`draft.removed` with `session_id`); `409 Conflict` if that draft is already gone. A draft with attachments ends the prompt with an `<attachments>` block of their absolute paths, one per line (the whole prompt counts against the limit), and the session reads the draft's folder (for `claude` through its per-session settings, for `agy` through `--add-dir`, and for `codex` and `pi` through the prompt paths directly, also on resume, until the session is settled); attachments with a profile that takes no prompt are refused (`400`). Returns `409 Conflict` if a `project_local` hook is not enabled/synced. If the process cannot be started nothing is kept: no session row, and the draft stays. |
| `POST /api/sessions/:id/launch-prompt` | Internal: Pi's extension (`pi-eliv.ts`) collects its session's first prompt, once → `{ text }` (`null` when there is none or it was already collected). The draft it came from is removed at this point. |
| `POST /api/sessions/import` | Idempotently import an existing native session `{ project_id, profile, native_session_id, title?, cwd?, git_branch?, transcript_path?, created_at?, last_activity_at?, settled?, resume? }` into ELIV (`resume: false` opens read-only Transcript View with zero PTY; `resume: true` checks hook readiness and launches native resume). Reopens if already imported and settled. |
| `POST /api/sessions/import-batch` | Bulk idempotent import `{ project_id, settled?: true, items: [...] }` (up to 2000 sessions per request). Preserves native timestamps & `git_branch`, never re-settles existing active sessions, runs at most one async git probe per batch when `settled: false` (zero when `settled: true`), and broadcasts `sessions.refresh` when >20 sessions are imported. |
| `POST /api/sessions/:id/resume` | Attach or re-spawn PTY via native resume flag (`{ cols?, rows? }` optional). Returns `409 Conflict` if a `project_local` hook is not enabled/synced. Un-settles if settled without bumping `last_activity_at`. |
| `PATCH /api/sessions/:id` | Rename (`title`, optional `title_source: "user" \| "agent"`, default `"user"`) and/or settle (`settled: true\|false`; settling kills any live PTY). `"user"` pins the title against all automatic updates; `"agent"` (used by `eliv title`) keeps `title_source = "auto"` and returns `409 Conflict` if the user already renamed the session. Passing `cascade_children: true` when settling cancels active delegated children and settles idle ones. Reopening (`settled: false`) always reopens the session's settled delegated children too (their run state is unchanged). |
| `POST /api/sessions/:id/kill` | Terminate live PTY process (keeps session record for transcript viewing & resume; preserves `last_activity_at`) |
| `PATCH /api/sessions/:id/ui-state` | Persist per-session panel, tab, file-tree root, terminal/transcript `mode`, and `changes_mode` (`working` \| `branch` \| `null`) state in SQLite (capped at 200 most recent sessions); broadcasts `session.ui_state_updated` and triggers an async git refresh when the effective `changes_mode` changes |
| `POST /api/sessions/:id/ack-done` | Clear the daemon-owned one-shot `unread_done` attention badge for a session; broadcasts `session.upsert` |
| `POST /api/sessions/:id/dismiss-cache-warning` | Dismiss the prompt-cache expiry warning for the session's current `last_activity_at` idle cycle; broadcasts `session.upsert` |
| `DELETE /api/sessions/:id` | Permanently delete the session record **and its delegated descendants** (one transaction, children first), cancelling active runs and terminating their live PTYs; emits `session.removed` for every deleted session. Harness transcript files on disk are untouched |
| `GET /api/sessions/:id/files` | List the session's Outputs (files the agent wrote, captured by hooks, or opened with `eliv open`) |
| `DELETE /api/sessions/:id/files` | Clear the session's Outputs list (records only; files on disk are untouched) |
| `DELETE /api/sessions/:id/files/:file_id` | Remove one entry from the Outputs list |
| `GET /api/sessions/:id/repos` | Repos and worktrees recorded for the session (`[{ repo_root, label }]`, existing git roots only) |
| `POST /api/sessions/:id/repos` | Add a repo or worktree to the session `{ path }` (must sit inside an allowed root) → `{ repo_root, label }` |
| `GET /api/sessions/:id/changes[?mode=working\|branch]` | Changed files across the session's repos (`layout`, `mode`, `repos`, `total_files`, `total_insertions`, `total_deletions`); `working` is uncommitted changes, `branch` compares against the open pull request's base or else the nearest base branch. Without `mode`, honors the session's saved `changes_mode` (`session_ui_state`) and falls back to `branch` in a `wrapper` or `working` in a `single` repo. Totals count every file; each repo lists at most 300 (`truncated`). In a `wrapper` layout each repo carries `task` and `scope` (`own` / `shared`: narrowed to the session's files; clean `own` task worktrees remain visible in `working` mode) and the starting folder is never a fallback ([`workspaces.md`](workspaces.md)) |
| `POST /api/prs/refresh` | Start a background GraphQL fetch of the user's open pull requests across registered projects' repos and match them onto sessions (`{ force? }`; unforced, a fetch under two minutes old is kept) → `{ started }`; changed sessions arrive as `session.upsert` (or `sessions.refresh`) ([`workspaces.md`](workspaces.md) §5) |
| `POST /api/sessions/:id/prs/refresh` | Start a background refresh of the session's pull requests (`{ force? }`; unforced, a fetch under two minutes old is kept) → `{ started }`. Results arrive as `session.upsert` with `SessionView.prs` (`repo`, `number`, `title`, `url`, `state` open/draft/merged/closed, `checks` passing/failing/pending/none, `review`, `head_branch`, `updated_at`, `own`); absent without `gh` or a login ([`workspaces.md`](workspaces.md)) |
| `GET /api/sessions/:id/diff?path=[&repo=&mode=&base=]` | One file's diff in `working` or `branch` mode, with an optional explicit base ref |
| `GET /api/sessions/:id/transcript[?limit=&before=&after=&around_line=]` | Paginated normalized `TranscriptDocument` (with `total_input_tokens`, `total_output_tokens`, `total_cache_read_tokens`, `total_cache_write_tokens`) backed by the 24-entry `(path, len, mtime)` LRU cache: the newest `limit` turns ending at `before`, or `limit` turns from item index `after`, or a window opened at the item holding transcript line `around_line` (a search hit; the response then carries `anchor_index`, that item's index in the whole transcript). Block kinds: `text`, `thinking`, `tool_call`, `tool_result`, `notice`, `command` (`name`, `args?`: a harness command such as `/model`), `compaction` (`summary?`, `trigger?`, `tokens_before?`, `tokens_after?`) |
| `GET /api/sessions/:id/usage` | Per-session token, prompt-cache hit rate, estimated cache savings, model list, and estimated API-equivalent cost from local transcripts (`SessionUsageResponse`) |
| `GET /api/search?q=[&limit=]` | Full-text search over every tracked session's transcript, settled ones included ([`architecture.md`](architecture.md) "Transcript Search"). Words are substrings of three or more characters that must all appear in one indexed text, in any letter case; double quotes keep a phrase together. → `{ terms, total_hits, total_sessions, truncated, indexing, results: [{ session_id, hits, matches: [{ line, kind, timestamp, before, hit, after }] }] }`: sessions most recently active first (`limit` 30, max 100), each with its three newest matches; `kind` is `user`, `assistant`, `tool` or `summary`; `truncated` means more than 20,000 rows matched, so the totals are a lower bound; `indexing` counts sessions still to be indexed; `terms` is empty when nothing typed is long enough |
| `GET /api/sessions/:id/terminals` | List live companion side-terminal PTYs scoped to the session (`[{ pty_id, session_id, title, cwd, alive, exit_code }]`) |
| `POST /api/sessions/:id/terminals` | Spawn a companion side-terminal shell PTY `{ cwd?, title?, command?, cols?, rows? }` (max 8 live per session; attaches over `WS /ws/pty/:pty_id`; cleaned up when the parent session is settled, killed, or deleted) |
| `DELETE /api/sessions/:id/terminals/:pty_id` | Terminate and remove a companion side-terminal PTY |
| `POST /api/hooks/:harness` | Lifecycle hook ingestion (`claude`, delegated `codex`, `agy`, `pi`) accepting `{ session_id, event?, payload }`. Returns harness hook JSON (`{}` or e.g. Claude or Codex `hookSpecificOutput.additionalContext` for queued delegation messages). |

### Session Drafts

A draft is a new session being composed: its prompt so far and where it will start. It has no terminal and no harness session until `POST /api/sessions` is called with its `draft_id` ([`architecture.md`](architecture.md) "Session Drafts").

| Endpoint | Description |
| --- | --- |
| `GET /api/drafts` | Every draft of a project that is not archived, the most recently edited first: `DraftRecord { id, project_id, profile_name, model, effort, cwd, body, editor_state, created_at, updated_at, attachments }`. `body` is the prompt as Markdown; `editor_state` is the composer's own document (opaque JSON the daemon never reads); `attachments` lists `DraftAttachment { id, name, size, mime, created_at }` in the order the files were added |
| `POST /api/drafts` | Create `{ project_id, profile, model?, effort?, cwd?, body?, editor_state? }` → `201` + `DraftRecord` (`404` unknown project, `400` unknown profile, text over 256 KiB or an editor document over 1 MiB) |
| `PATCH /api/drafts/:id` | Change any of `{ project_id, profile, model, effort, cwd, body, editor_state }`: an absent key is left as it is, `null` clears `model`, `effort`, `cwd` or `editor_state` |
| `DELETE /api/drafts/:id` | Discard the draft, and its attachment folder unless a session still reads it |
| `POST /api/drafts/:id/attachments?name=<file name>` | Attach a file: the body is its bytes, streamed into `<data_dir>/attachments/<draft-id>/` under a safe form of `name` (path parts dropped, characters Windows refuses replaced, a reserved device name prefixed with `_`, a clash numbered `name (2).ext`); `Content-Type` is kept as `mime` → `201` + `DraftAttachment`. `413` past 50 MiB; `400` past 20 files or 200 MiB in the draft; `404` unknown draft; `409` while the draft is starting a session. Not bound by the 2 MB body limit of buffered routes |
| `POST /api/drafts/:id/attachments/from-paths` | Copy files from local paths `{ paths }` (a desktop drop, which hands over paths rather than contents) → `{ added: DraftAttachment[], refused: [{ path, reason }] }`, `201` when any was added. Regular files only: a folder, a missing file or a relative path is refused with its reason; the same limits apply |
| `DELETE /api/drafts/:id/attachments/:attachment_id` | Remove one attachment and its file → `204` (`404` when it is not there, `409` while the draft is starting) |

### Cross-Harness Delegation
Design and semantics: [`delegation.md`](delegation.md). The run ID is the delegated child's session ID. Delegated children are ordinary PTY sessions, so `WS /ws/pty/:id`, transcripts, kill, and resume work on them unchanged.

| Method & Path | Purpose |
| --- | --- |
| `POST /api/delegations` | Start a delegated child `{ profile, prompt, parent_session_id, cwd?, title?, model?, effort? }` → `{ run_id, state }` (`400` if harness doesn't support delegation or max depth exceeded; `403` if profile lacks `allow_delegation = true`). Queues when the profile is at `max_concurrent_per_profile`. |
| `GET /api/delegations[?parent=<session_id>]` | List delegated runs (optionally filtered to a parent session) |
| `GET /api/delegations/:id[?wait=30]` | Run state, messages, latest reply, last message, and timestamps. With `wait`, long-polls until the current request is replied or the run ends (used by `eliv runs wait`). |
| `POST /api/delegations/:id/messages` | Queue a parent message `{ body }` → `{ seq, delivery }` (refused with `409` for cancelled/settled children; resumes failed/idle children as needed). |
| `POST /api/delegations/:id/cancel` | Cancel a run (kills the child PTY; preserves last partial message). |
| `GET /api/sessions/:id/inbox?wait=25` | Internal: long-poll used by Claude's `asyncRewake` listener (`eliv hook claude wait-inbox`) and Pi's extension (`pi-eliv.ts`); returns undelivered framed messages and marks them delivered (`410 Gone` once cancelled/settled). |

### Preview Panel
| Method & Path | Purpose |
| --- | --- |
| `POST /api/preview/open` | Triggered by `eliv open <path>[:line]` or terminal link clicks: `{ path, line?, session_id?, source? }`. Validates path scope, records in `session_files`, approves path, and broadcasts `preview.open`. |
| `GET /api/preview/file?path=...[&session_id=...][&raw=true]` | Symlink-safe scoped file reader. Default returns JSON metadata + UTF-8 text (2 MiB cap, `kind`: `html` \| `markdown` \| `image` \| `code` \| `binary`). With `raw=true`, streams raw bytes (16 MiB cap) with `X-Content-Type-Options: nosniff` and `Content-Security-Policy: sandbox` on SVG/HTML. |
| `POST /api/preview/open-in-editor` | Launches `ui.editor_command` for `{ path, line?, session_id? }` using shell-free token expansion (`{path}`, `{line}`). |
| `POST /api/preview/reveal` | Reveals `{ path, session_id? }` in the host OS file manager (`explorer.exe /select,"<path>"` on Windows, `open -R` on macOS, `xdg-open` on Linux), symlink-scope validated for files and folders (falling back to the parent folder if a diffed file was deleted). |

### Local Token Usage & Estimated Cost
Read-only local transcript aggregation stored in `<data_dir>/usage.db` ([`architecture.md`](architecture.md) "Local Token Usage & Cost Index"). Never reads credentials or calls remote provider APIs.

| Method & Path | Purpose |
| --- | --- |
| `GET /api/usage/summary[?range=24h\|7d\|30d\|90d\|all&source=all\|eliv&profile=&tz_offset_mins=]` | Aggregated KPI totals (`cost_usd`, `cache_savings_usd`, `cache_hit_rate`, token splits, `sessions`, `turns`, `active_days`), time-series buckets (`hour`, `day`, or `week`), per-profile and per-model breakdowns, top sessions, unpriced models, and background indexer status (`UsageSummaryResponse`) |
| `GET /api/usage/config` | Current opt-in external log access per profile, retention policy (`retention_days`: `null` = unlimited), custom per-model prices (`custom_prices`), and model aliases (`model_aliases`) |
| `PATCH /api/usage/config` | Update `{ external_log_access?, retention_days?, custom_prices?, model_aliases? }` (`null` entries clear an override/alias; `retention_days: null` sets unlimited). Triggers a background rescan/prune when access or retention changes |
| `POST /api/usage/refresh` | Queue a full non-blocking background sweep of local transcripts across ELIV sessions and opted-in profile config dirs → `{ queued, indexer }` |
| `GET /api/usage/pricing-catalog` | Bundled offline per-model API reference rates (`PricingCatalogEntry[]`) used to estimate API-equivalent value and populate `Map to` / `Set price` dialogs |

---

## 2. WebSocket Endpoints (Implemented)

### `WS /ws/events` — Multiplexed Workbench Event Bus
JSON text frames in both directions.

**Server → Client events:**
- `session.upsert` — `{ type, session: SessionView }` (create, status, title, git refresh, pull requests)
- `sessions.refresh` — `{ type }` (signals clients to refresh after large bulk imports or broad PR match updates)
- `session.removed` — `{ type, session_id }`
- `draft.upsert` — `{ type, draft: DraftRecord }` (created or changed)
- `draft.removed` — `{ type, draft_id, session_id? }` (discarded; or sent, and `session_id` names the session that took its place)
- `project.upsert` / `project.removed`
- `profile.upsert` / `profile.removed`
- `profile.versions_updated` — `{ type, updates: [{ name, resolved_path?, version? }] }`
- `profile.update_changed` — `{ type, update: ProfileUpdateView }`
- `project.hooks_updated` — `{ type, project_id, providers }`
- `session.file_added` — `{ type, session_id, file }`
- `preview.open` — `{ type, session_id, path, line }`
- `preview.file_changed` — `{ type, path, mtime_ms }`
- `delegation.updated` — `{ type, session_id, parent_session_id, status, state, result_summary, queued_messages, user_stepped_in, finished_at }`
- `preferences.updated` — `{ type, preferences: PreferencesView }`
- `ui_state.updated` — `{ type, workbench_state: WorkbenchState }`
- `session.ui_state_updated` — `{ type, session_id, state: SessionUiState }`
- `usage.updated` — `{ type, indexed_files, indexing, pending_files }`

**Client → Server control frames:**
- `{ "type": "preview.watch", "path": "<path>", "session_id": "<optional>" }` — registers a ref-counted, non-recursive parent-dir `notify` watch (scope-checked; auto-cleaned on socket disconnect).
- `{ "type": "preview.unwatch", "path": "<path>" }` — decrements watch ref-count.

### `WS /ws/pty/:session_id` — Live PTY Stream
Mixes JSON text control frames with raw binary PTY bytes (zero base64 overhead).

**Server → Client sequence:**
1. Text: `{ "type": "replay_start", "cols": 120, "rows": 36, "truncated": false }` (`truncated` is true once older output has been dropped from the ring)
2. Binary: current scrollback ring buffer snapshot (if non-empty); when truncated it begins with the terminal modes the dropped output had set, so a full-screen program replays into the alternate screen with its mouse modes
3. Text: `{ "type": "replay_end" }`
4. Binary: live PTY output chunks (server drains queued broadcast chunks via `try_recv()` up to 256 KiB per WS frame)
5. Text: `{ "type": "closed", "reason": "pty_exited" }` when the PTY ends

If a client falls more than 512 chunks behind, the server resends steps 1–3 mid-stream with a fresh snapshot instead of dropping output, so clients must handle `replay_start` at any time by resetting the terminal.

**Client → Server frames:**
- Binary: raw UTF-8 / VT input sequences written directly to PTY stdin
- Text: `{ "type": "resize", "cols": 120, "rows": 40 }`
