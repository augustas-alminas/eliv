# ELIV Architecture

> **Related docs:** [`AGENTS.md`](../AGENTS.md) · [`providers.md`](providers.md) · [`api.md`](api.md) · [`usage.md`](usage.md) · [`delegation.md`](delegation.md) · [`workspaces.md`](workspaces.md) · [`web/README.md`](../web/README.md)

## 1. Goals, Design Boundaries & Hard Constraints

### Goals
- **One host for `claude`, `codex`, `agy`, `pi`, and `shell`** across user-configured SQLite profiles (e.g. `claude`, `claude-api`, `agy`, `pi`, `shell`).
- **Real unmodified interactive CLIs** inside embedded PTYs—preserving every harness's native TUI, slash commands, approval prompts, and upstream cadence.
- **Zero-global-config lifecycle hooks** driving accurate session state (`working`, `waiting`, `idle`, `error`, true last-turn timestamps, captured files, and native resume IDs) without mutating global harness config directories.
- **Fast read-only Transcript View** so settled or active sessions can be reviewed cleanly without spawning a PTY, with one-click native resume back into the live terminal.
- **Panel & Activity sidebar:** a collapsible Panel (file tree, File, Diff, and companion shell Terminal tabs) previewing `.html`, `.md` (GFM + Mermaid), images, syntax-highlighted code with `:line` jumps, diffs and open-in-editor with `notify` live reload, beside an Activity sidebar for delegations, custom runnable project actions, outputs, pull requests, git changes, and details.
- **Cross-harness delegation** ([`delegation.md`](delegation.md)): delegated children run as watchable, interruptible interactive PTY sessions under their parent, driven by a pure CLI (`eliv delegate`, `eliv runs`) with zero MCP overhead; parents receive replies only as the output of their own commands.
- **Cross-platform & portable** across Windows (ConPTY) and macOS/Linux (POSIX PTY) with zero machine-specific paths checked into git.

### Hard Constraints
All non-negotiable constraints (first-party binaries only, zero global config writes, zero MCP, delegation policy, preview security, large-repo safety, no PTY keystroke injection) are maintained canonically in [`AGENTS.md`](../AGENTS.md#hard-constraints-non-negotiable).

### Design Boundaries
- Interactive turns always run in the official CLI PTY (Transcript View is a read-only history reader rather than a custom chat replacement).
- No built-in git worktree orchestration, issue tracker, or PR management engine (read-only git/GitHub visibility only).
- Local loopback daemon by default (no multi-user auth or cloud sync).

---

## 2. Repository & Workspace Boundaries

Core logic lives in Rust library crates with `eliv` as a thin CLI binary and `eliv-desktop` (`desktop/`) as a thin Tauri v2 desktop wrapper talking to `eliv serve` without duplicating backend or UI code.

```text
eliv/
├── Cargo.toml
├── crates/
│   ├── eliv-core/          # Domain models, config.toml loader, SQLite store & migrations,
│   │                       # transcript document types, lock-free git status/diff probe,
│   │                       # workspace layouts & attribution (workspace.rs), read-only `gh` (github.rs),
│   │                       # transcript search index (search.rs, `search.db`),
│   │                       # local token usage store & repo-bundled pricing catalog (usage.rs, usage_pricing.rs, data/model_prices.json, `usage.db`)
│   ├── eliv-providers/     # Per-provider crate (claude, codex, agy, pi, shell): HarnessProvider trait,
│   │                       # SpawnSpec builders, ephemeral/project-local hooks, git info/exclude,
│   │                       # JSONL transcript parsers, read-only local token/cache parsers (usage.rs)
│   ├── eliv-pty/           # portable-pty (ConPTY / POSIX) lifecycle, unattached DSR auto-reply,
│   │                       # 64 KiB reader, resize deduplication, bounded reconnect ring buffer
│   ├── eliv-delegate/      # Pure delegation run state machine, inbox bookkeeping, preamble & framing
│   ├── eliv-server/        # Axum HTTP & WS API, hook ingestion, delegation coordinator, 24-entry LRU
│   │                       # transcript cache, async git refresh, native folder picker & FS browser,
│   │                       # scoped preview API, non-recursive notify file watcher, static UI serving,
│   │                       # pull request caches (pulls.rs), compaction state (compaction.rs),
│   │                       # native title sync (titles.rs), transcript search (search.rs),
│   │                       # local usage indexer & API (usage.rs), per-project settings (projects.rs),
│   │                       # companion terminals (companions.rs)
│   └── eliv-cli/           # Thin `eliv` binary (synchronous Tokio-free `eliv hook`, `delegate`, `runs`)
├── web/                    # Svelte 5 pnpm workspace (Veil design system + web frontend)
│   ├── spec/               # Design principles, component map, OKLCH token generator
│   ├── packages/
│   │   ├── veil-tokens/    # CSS custom properties (--vl-*), fonts, APCA/WCAG contrast tests
│   │   ├── veil-ui/        # Svelte 5 primitives + HoverCard top-layer host
│   │   └── architecture/   # Workspace guardrails (motion, tokens, surface boundaries)
│   └── apps/
│       └── eliv-web/       # ELIV Svelte 5 web/PWA frontend
├── desktop/                # Thin Tauri v2 desktop wrapper (frameless custom titlebar, tray,
│                           # single-instance, attach-or-spawn sibling `eliv` daemon, OS toast notifications,
│                           # native OS file drag-and-drop bridge)
├── docs/                   # Topic documentation (architecture, providers, api, usage, delegation,
│                           # delegation-probes, workspaces)
└── skills/
    └── eliv/
        └── SKILL.md        # Minimal agent skill for CLI helpers
```

### Frontend-to-Daemon Transport Boundary
- `web/apps/eliv-web` builds to a static Vite bundle (`web/apps/eliv-web/dist/`).
- In dev, Vite proxies `/api/*` and `/ws/*` to `127.0.0.1:7420`.
- `eliv-server` embeds `web/apps/eliv-web/dist/` via `rust-embed` (overridable via `--ui-dir`).
- All HTTP/WS URLs resolve through `web/apps/eliv-web/src/core/api.ts`, keeping the frontend transport-clean across browser/PWA and the Tauri desktop shell (`desktop/`).

---

## 3. Data Model & SQLite Schema

Stored at `<data_dir>/eliv.db` with `WAL` mode, `foreign_keys = ON`, `synchronous = NORMAL`, `cache_size = -16000`, `temp_store = MEMORY`, and `busy_timeout = 5000`. Versioned SQL migrations (`schema_migrations`) run automatically on `eliv serve` boot.

High-volume streams never write row-by-row into SQLite:
- Live PTY output stays in an in-memory bounded ring buffer per session (`eliv-pty`).
- Native transcripts remain in each harness's on-disk JSONL files and are read on demand through a 24-entry `(path, len, mtime)` LRU cache.
- Delegated children are ordinary PTY sessions, so their output uses the same ring buffer and native transcripts; only run state, parent messages and replies go into SQLite (no NDJSON run logs).

```sql
CREATE TABLE projects (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    root_path       TEXT NOT NULL UNIQUE,
    default_profile TEXT,
    archived        INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    layout          TEXT,           -- 'single' | 'wrapper' chosen in the UI; NULL = detected
    base_branches   TEXT,           -- JSON array of extra base refs chosen in the UI
    actions         TEXT,           -- JSON array of user-configured runnable ProjectActions
    launch_args     TEXT,           -- JSON object of per-harness extra CLI args (claude | codex | agy | pi)
    project_context TEXT,           -- shared folder selections, NULL when empty
    codex_context   TEXT,           -- ordered JSON array of selected context folders, NULL when empty
    env             TEXT            -- JSON object of project environment variables
);

CREATE TABLE sessions (
    id                TEXT PRIMARY KEY,          -- ULID
    project_id        TEXT NOT NULL REFERENCES projects(id),
    profile_name      TEXT NOT NULL,
    harness           TEXT NOT NULL,             -- claude | codex | agy | pi | shell
    kind              TEXT NOT NULL,             -- interactive | delegated | external
    parent_session_id TEXT REFERENCES sessions(id),

    title             TEXT NOT NULL,
    title_source      TEXT NOT NULL DEFAULT 'auto', -- auto | user
    status            TEXT NOT NULL,             -- starting | working | waiting | idle | settled | error
    cwd               TEXT NOT NULL,

    git_branch        TEXT,
    git_dirty_files   INTEGER,
    git_insertions    INTEGER,
    git_deletions     INTEGER,

    native_session_id TEXT,
    transcript_path   TEXT,

    exit_code         INTEGER,
    error_message     TEXT,

    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL,
    last_activity_at  INTEGER NOT NULL,          -- advances only on real agent turns/actions
    settled_at        INTEGER
);

CREATE TABLE session_files (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id    TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    path          TEXT NOT NULL,
    rel_path      TEXT,
    source        TEXT NOT NULL,                 -- hook | cli_open | terminal_link
    tool_name     TEXT,
    line          INTEGER,
    first_seen_at INTEGER NOT NULL,
    last_seen_at  INTEGER NOT NULL,
    UNIQUE(session_id, path)
);

CREATE TABLE delegation_runs (
    session_id      TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    prompt          TEXT NOT NULL,
    model_override  TEXT,
    effort_override TEXT,
    notify_parent   INTEGER NOT NULL DEFAULT 0,  -- legacy unused
    log_path        TEXT NOT NULL,               -- legacy unused ('')
    result_summary  TEXT,
    started_at      INTEGER NOT NULL,
    finished_at     INTEGER,
    state           TEXT NOT NULL DEFAULT 'queued', -- queued | running | replied | failed | cancelled
    last_message    TEXT,
    replied_seq     INTEGER,
    user_stepped_in INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE delegation_messages (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id    TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    seq           INTEGER NOT NULL,              -- 0 = initial prompt, 1+ = follow-ups
    body          TEXT NOT NULL,
    created_at    INTEGER NOT NULL,
    delivered_at  INTEGER,
    delivered_via TEXT,
    UNIQUE(session_id, seq)
);

-- Repos and files a session wrote (hooks + streaming transcript indexer)
CREATE TABLE session_repos (session_id TEXT, repo_root TEXT, last_seen_at INTEGER, repo_slug TEXT, branch TEXT, PRIMARY KEY (session_id, repo_root));
CREATE TABLE session_touched_paths (session_id TEXT, path TEXT, last_seen_at INTEGER, PRIMARY KEY (session_id, path));

-- Transcript PR links and incremental (file_len, mtime_ms) scan cursors
CREATE TABLE session_pr_links (session_id TEXT, pr_url TEXT, last_seen_at INTEGER, PRIMARY KEY (session_id, pr_url));
CREATE TABLE session_transcript_scans (session_id TEXT PRIMARY KEY, file_len INTEGER, mtime_ms INTEGER, scanned_at INTEGER);

-- Whether the session's transcript ends in a compaction, and the cursor it was read at
-- (docs/providers.md §3.1). A hook sets or clears compacted_at ahead of the file and zeroes the cursor.
CREATE TABLE session_compactions (
    session_id   TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    compacted_at INTEGER,            -- NULL once a prompt or reply follows the last compaction
    file_len     INTEGER NOT NULL,
    mtime_ms     INTEGER NOT NULL,
    scanned_at   INTEGER NOT NULL
);

-- Per-session title provenance (`TitleOrigin`) and read cursor for native harness title sync (Migration V3)
CREATE TABLE session_titles (
    session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    origin     TEXT NOT NULL,        -- default | prompt | native_auto | native_custom | agent | user
    file_len   INTEGER NOT NULL DEFAULT 0,
    mtime_ms   INTEGER NOT NULL DEFAULT 0,
    scanned_at INTEGER NOT NULL
);

-- New sessions being composed ("Session Drafts" below)
CREATE TABLE session_drafts (
    id           TEXT PRIMARY KEY,   -- becomes the session's ID when the draft is sent
    project_id   TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    profile_name TEXT NOT NULL,
    model        TEXT,
    effort       TEXT,
    cwd          TEXT,               -- a subfolder or worktree, as typed; NULL = project root
    body         TEXT NOT NULL,      -- the prompt as Markdown: what the harness receives
    editor_state TEXT,               -- the composer's own document (JSON); the daemon never reads it
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL
);

-- Files attached to a draft, stored in <data_dir>/attachments/<draft-id>/ (Migration V4)
CREATE TABLE draft_attachments (
    id         TEXT PRIMARY KEY,
    draft_id   TEXT NOT NULL REFERENCES session_drafts(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,        -- the stored file name: what the session sees
    size       INTEGER NOT NULL,
    mime       TEXT,
    created_at INTEGER NOT NULL,
    UNIQUE (draft_id, name COLLATE NOCASE)
);
-- Migration V4 also adds sessions.attachments_id: the draft folder a session started from it reads

-- User-managed CLI profiles stored in SQLite
CREATE TABLE profiles (
    name             TEXT PRIMARY KEY,
    harness          TEXT NOT NULL,   -- claude | codex | agy | pi | shell
    label            TEXT,
    binary           TEXT NOT NULL,
    badge            TEXT,            -- optional 1-2 char alphanumeric icon badge
    env              TEXT NOT NULL DEFAULT '{}',
    interactive_args TEXT NOT NULL DEFAULT '[]',
    delegate_args    TEXT NOT NULL DEFAULT '[]',
    allow_delegation INTEGER,
    model            TEXT,
    models           TEXT NOT NULL DEFAULT '[]',
    effort           TEXT,
    cache_warning    TEXT,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL
);

-- Rust-owned preferences, workbench UI state, per-session UI state, and attention flags
CREATE TABLE kv_state (
    key        TEXT PRIMARY KEY,     -- 'preferences' | 'workbench_state' | 'usage_config'
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE session_ui_state (
    session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    state_json TEXT NOT NULL,
    touched_at INTEGER NOT NULL
);

CREATE TABLE session_attention (
    session_id                 TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    unread_done                INTEGER NOT NULL DEFAULT 0,
    cache_warning_dismissed_at INTEGER,
    updated_at                 INTEGER NOT NULL
);

-- A wrapper-workspace session's own work summary (docs/workspaces.md)
CREATE TABLE session_work (
    session_id  TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
    label       TEXT NOT NULL,      -- latest task, else branch / repo
    extra       INTEGER NOT NULL,   -- other tasks touched
    files       INTEGER NOT NULL,
    insertions  INTEGER NOT NULL,
    deletions   INTEGER NOT NULL,
    probed_at   INTEGER NOT NULL
);
```

In a **wrapper** project ([`workspaces.md`](workspaces.md)) a session view clears the stored `git_*` fields (they
describe the wrapper root) and carries `work` from `session_work` instead; `spawn_git_refresh` recomputes it, and
recomputes it again when the base branch of a pull request from one of its repos changes (`reprobe_if_pr_bases_changed`).
A project's `layout`, `base_branches`, and `actions` come from the SQLite columns above, falling back to detection
(layout) or empty (bases/actions); `AppState::project_layouts` caches the detected and effective layout per project.

### Session Drafts
- **A draft is not a session.** `New session` opens a composer, not a terminal. What is written there is a row in `session_drafts` (`eliv-core/src/drafts.rs`), never a `sessions` row, so search, cache warnings, git probes, filters and settling never meet a session that is not real yet.
- **Kept while it has text or files.** The web client saves a draft 500 ms after typing rests (`DraftsStore` in `$core`), creating it on its first words or its first file and deleting it when it has neither; the project, profile, model, effort and subfolder chosen in the composer travel with it. The rail lists drafts in their own `Drafts` section.
- **Sent once.** `POST /api/sessions` with `prompt` and `draft_id` starts the session under the draft's ID and removes the draft (`eliv-server/src/drafts.rs`, `LaunchPlan`). A prompt delivered as a launch argument is with the harness once the process runs, so the draft goes then; a prompt the harness pulls (Pi) is held in memory and its draft goes only when it is collected, so a prompt that is never collected is never lost: the draft is still there after a restart. If the process cannot be started, no session row is kept and the draft stays.
- **The prompt reaches the harness through its own channels only** ([`providers.md`](providers.md) §1.1): a launch argument for `claude`, `codex` and `agy`, the ELIV extension for `pi`. ELIV never types it into the terminal, and never passes free text as an argument to a `.cmd`/`.bat` shim.
- **Attachments are copies in ELIV's data folder.** Files picked, pasted or dropped in the composer are copied to `<data_dir>/attachments/<draft-id>/` (`eliv-core/src/attachments.rs`, `eliv-server/src/attachments.rs`), never referenced where they lie and never written into the project. Sending appends an `<attachments>` block of their absolute paths to the prompt, and the session reads the folder through `permissions.additionalDirectories` in its own settings file (`claude`), `--add-dir` (`agy`) or the paths alone (`codex` and `pi`); the folder stays the session's (`sessions.attachments_id`) and is deleted, with Claude's settings file for it, when the draft is discarded or the project archived, when the session is settled or deleted, or by a sweep at start-up, whenever no draft and no unsettled session still reads it. Title rules strip the block (`titles.rs` `ADDED_BLOCKS`).

### Session Lifecycle & Activity Semantics
- **Durable `status`** (SQLite): `starting` → `idle` ⇄ `working` ⇄ `waiting` → `settled` (or `error`).
- **Runtime `pty_alive`** (derived from `eliv-pty`, flattened into `SessionView`): `true` when a live PTY process is running.
- **Daemon restart reconciliation:** `reconcile_on_startup()` resets active interactive sessions to `idle` and active delegated runs to `error`. Clicking a stopped or `settled` session opens its Transcript View immediately; **Resume** re-spawns the PTY via the provider's native resume flag.
- **True last-turn activity (`last_activity_at`):** Advances only on session creation and real agent turns/actions (`UserPromptSubmit`, `PostToolUse`, `Stop`, `Notification`, `agent_start`, `tool_result`, `agent_settled`, `PreInvocation`). Resuming (`set_session_settled(..., false)`), `SessionStart`/`session_start`, `session_info_changed`, title updates, stopping a PTY, or PTY exit only update `updated_at` and preserve `last_activity_at`.
- **Automatic session naming & user lock (`eliv-core/src/titles.rs`, `eliv-server/src/titles.rs`):** Auto-titles progress monotonically along `Default < Prompt < NativeAuto < NativeCustom < Agent` and follow updates at the same or higher tier while `title_source = 'auto'`, without touching `last_activity_at`. Once the user renames a session in ELIV or supplies an explicit `--title` (`title_source = 'user'`), automatic hooks, native probes, startup sweeps, and `eliv title` (without `--force`) never overwrite it.

---

## 4. Security & Performance Invariants

### Preview Security Model
- Daemon binds `127.0.0.1` only by default, and answers only requests whose `Host` names it (`127.0.0.1`, `localhost` or `[::1]` at its port, or the address it was bound to) and whose `Origin`, when there is one, is its own: a web page the person visits, or a name rebound to 127.0.0.1, gets nothing. Its pages carry `Content-Security-Policy: frame-src 'none'`, so a frame inside them holds `srcdoc` documents only.
- `/api/preview/file` resolves symlinks before checking scope and rejects any path outside:
  1. registered project roots,
  2. the active session's `cwd`,
  3. files already recorded in `session_files`, or
  4. paths explicitly approved by `eliv open`.
- Text responses cap at **2 MiB** (JSON metadata + UTF-8 text); raw binary streams cap at **16 MiB** with `X-Content-Type-Options: nosniff` and `Content-Security-Policy: sandbox` on SVG/HTML.
- `.html` previews render in `<iframe sandbox="allow-scripts">` **without** `allow-same-origin`, delivered via `srcdoc` with injected light/dark `--vl-*` tokens—so agent-generated JS cannot touch ELIV's API, WebSockets, or `localStorage`. The only other injection is a one-line bridge that posts the constant `eliv:preview-interact` to the parent on the first click, scroll or key (so a transient tab can be pinned); the parent accepts it only when `event.source` is that iframe's own window.
- `POST /api/preview/open-in-editor` parses `ui.editor_command` into argv tokens directly (shell-free, preventing command injection via filenames).

### Transcript Search
- **A separate, derived index:** `eliv_core::search` keeps an FTS5 table in `<data_dir>/search.db`, beside `eliv.db`. It can be deleted and is rebuilt from the harnesses' transcripts, a version stamp (`PRAGMA user_version`) drops an index built by other rules, and bulk indexing never contends with hook writes on the main database.
- **What is indexed:** one row per turn's prose (user prompts, assistant text), per turn's tool inputs (the tool name and the first line, up to 300 characters, of each string it was given: a command, a path, a pattern) and per compaction summary. Tool output is not indexed. A long turn is packed into rows of about 8 KiB, so nothing is cut and "all terms in one row" means "close together".
- **Trigram tokenizer:** any substring of three or more characters matches in any letter case (non-ASCII included), so identifiers, paths and parts of words are findable (whereas word-token indexes cannot find `framebuf` inside `SocketFrameBuffer`). Keeping full positional trigrams preserves case-insensitive matching across non-ASCII text at a modest disk footprint relative to raw transcripts.
- **Harness-neutral indexing** (`eliv-server/src/search.rs`): one worker thread owns the write connection and feeds each transcript's new lines to its provider's `parse_transcript_lines`, so a provider with a parser is searchable. A row carries the line its item starts at in the whole file (`eliv_core::transcript::item_line`: every provider ends its item IDs in that line index), which is how a hit opens the transcript at its turn (`?around_line=`).
- **Incremental and bounded:** a per-session cursor (`path`, `bytes`, `lines`) is committed with each 8 MiB chunk, so a transcript is read once, never held in memory whole, and a stopped daemon resumes where the index ends. A file that shrank or moved is indexed again from the start; an unfinished last line waits for the next read. Reads happen in a startup sweep (most recently active sessions first), after an import, and 1.5 s after a turn ends; a deleted session's rows are dropped.
- **Queries** use a second connection, so they are answered while the first backfill runs: one `MATCH` over at most 20,000 rows grouped by session, then the bodies of only the rows shown. Initial backfill indexes hundreds of sessions in seconds on release builds, and specific substring queries complete in single-digit milliseconds.

### Local Token Usage & Cost Index
- **Separate SQLite store (`<data_dir>/usage.db`):** `eliv_core::usage` stores normalized file metadata and cursors (`usage_files`), deduplicated per-turn events (`usage_events`), and 15-minute aggregate rollups (`usage_rollups`, exact for all IANA timezone offsets including half-hour and quarter-hour zones) in its own WAL database beside `eliv.db` and `search.db`. Keeping usage history in `usage.db` prevents write contention with hooks, preserves long-term history across schema migrations and harness log pruning (e.g. Claude Code's 30-day default cleanup), and answers uncached multi-month summary queries in milliseconds. Retention is configurable (`Unlimited` by default, or `365` / `92` / `30` days, with confirmation before shortening).
- **Strictly local and read-only:** `eliv-server/src/usage.rs` scans only local transcript files for ELIV-tracked sessions and, when opted in per profile (`kv_state["usage_config"]`), each profile's harness config directory (`claude`, `codex`, `agy`, `pi`). It never reads credentials or OAuth tokens and never calls remote billing or quota endpoints.
- **Incremental background indexing & cross-file deduplication:** A dedicated `eliv-usage-index` worker thread reads transcript files in 8 MiB chunks, tracks `(file_path, byte_offset, file_len, mtime_ms)` cursors, attributes ELIV sessions first without downgrading pre-`/clear` files while their session exists, deduplicates profiles sharing the same config directory, and enforces cross-file uniqueness (`global_key`) on provider-issued message IDs (`msg:`, `req:`, `pi:`) so resumed/forked transcripts never double-count copied history (ELIV-owned files win over external logs, and ties favor the earlier-modified file regardless of scan order). Queries run off the async runtime (`spawn_blocking`) on a separate read connection with an epoch-guarded response cache.
- **Offline pricing & overrides (`eliv_core::usage_pricing`, `crates/eliv-core/data/model_prices.json`):** Estimates API-equivalent value and prompt-cache savings offline from the repo-bundled JSON rate table with precedence `custom override` > `Map to alias` > `recorded cost` (including `$0` from local/self-hosted Pi endpoints) > `bundled catalog` (including `:free` models) > `unpriced`. Custom rates and aliases persist in `kv_state["usage_config"]` and re-evaluate live at query time without rescanning logs.

### Large-Repo & Runtime Performance
- **Zero recursive filesystem watchers:** `crates/eliv-server/src/watcher.rs` uses a ref-counted, non-recursive parent-directory `notify` watcher ONLY for the currently open preview file(s) (120ms debounce, automatic cleanup on WebSocket disconnect). Unrelated sibling file events are rejected in-memory via a normalized path key with zero extra syscalls; `canonicalize` runs only when a basename matches a watched target.
- **Non-blocking, lock-free git probes:** every git call passes `--no-optional-locks` and runs off the request path, so large repos never stall HTTP/hook latency or contend on `.git/index.lock`. Because spawning git processes is relatively expensive on Windows in large repos, the probe minimizes process count:
  - **Refs from files** (`eliv-core/src/git_refs.rs`): `HEAD`, the branch, loose refs and `packed-refs` (parsed once per change of its modified time and size) are read without git; a reftable repo falls back to one `for-each-ref`.
  - **Branch base cached by commit IDs** (`git_base.rs`): one `for-each-ref --format=%(ahead-behind:<HEAD>)` ranks every candidate base (Git 2.41+, else one `rev-list --count` each), then one `merge-base`; the answer is cached by the SHAs of `HEAD` and the candidates (1,024 entries), so it costs no process until a commit, fetch or rebase.
  - **One diff pass:** Branch mode runs `diff --raw --numstat -M -z <fork>` and `ls-files --others` side by side; Working mode runs `status` and `diff --numstat HEAD` side by side. Totals count every file (untracked lines within an 8 MiB read budget); the list is capped at 300 only for display (`cap_files`).
  - **Per-repo probes** (`eliv-server/src/git_probes.rs`): a probe belongs to a repo, mode and set of bases, not a session, so sessions sharing a checkout, the rail card and the Session sidebar share it; each session's view (its files marked, a shared checkout narrowed) is applied in memory. A request is answered by a probe that started at or after it: a running one is waited for and run once more for what queued behind it. At most four probes run at once.
  - **Per-session refresh queue:** `AppState::spawn_git_refresh` never drops a request for a session that is already refreshing; it queues one more run (`git_refresh_queue`). The Changes route passes when its probes started, so opening the sidebar probes once for both the sidebar and the card.
  - Reading refs from disk and caching fork points cuts a typical Branch refresh down to two git processes.
- **Non-blocking PTY input & lossless output:** each PTY has its own writer thread fed by a channel, so keystrokes, pastes and ConPTY's startup DSR reply never block an async task, even when the child stops reading input. A WebSocket client that lags the 512-chunk output queue is resynced from a fresh ring-buffer snapshot (`replay_start` … `replay_end`) rather than silently missing bytes.
- **Zero framework overhead on PTY bytes:** Binary WebSocket frames bypass Svelte reactivity and stream straight from `ws_pty` (64 KiB reads + `try_recv()` batching) through `SyncOutputBuffer` (DEC Mode 2026 + `requestAnimationFrame` coalescing) into `xterm.js`.
- **Stable, bounded terminal instances:** `TerminalPane.svelte` keys `<TerminalInstance>` on plain string IDs from `selectMountedTerminals` (`$core`): the on-screen session plus the most recently shown live sessions, 8 in total, in `store.liveSessionIds` order. Frequent `session.upsert` events never remount live `xterm.js` terminals, and unopened sessions get no browser terminal (no WebGL context or WebSocket). Reopening an evicted session replays the daemon's 256 KiB ring buffer.
- **Paused off-screen terminals:** a mounted terminal that is not on screen sits outside its stage's clip at full size, so `xterm.js` pauses its renderer (it keeps parsing output and never resizes; `visibility: hidden` alone does not pause it). `SlotPresence` (`$core`) paints a newly shown terminal only after its first fresh frame and keeps the terminal it replaces painted underneath until then, so a switch shows neither a stale frame nor a blank stage.
- **Flat reactivity & bounded caches:** Transcript turns and session lists use `$state.raw`, paired with a 24-entry backend transcript LRU cache, 500-entry frontend markdown LRU cache, and 200-entry SQLite-backed per-session UI state (`session_ui_state`).

---

## 5. Frontend Architecture (`web/apps/eliv-web`)

Built on `veil-tokens` (OKLCH scales, APCA text contrast, WCAG 2.2 3:1 non-text contrast) and `veil-ui` (including the shared single-host `<div popover="manual">` `HoverCard` primitive so rail cards add zero dormant hover DOM).

| Surface | Path | Responsibility |
| --- | --- | --- |
| **Shell** | `src/shell/` | Full-viewport (`100dvh`) layout: rail, center pane, Activity sidebar and Panel with drag split handles; `TitleBar` (`>_ ELIV` Overview button, left sessions toggle, right Panel / Activity toggles, window captions in the desktop app); command palette (`WorkbenchPalette`: `Ctrl/Cmd+Shift+P` anywhere, `Ctrl/Cmd+K` outside a terminal) with `RenameSessionDialog` and project actions; global shortcuts (`Ctrl/Cmd+B`, `Ctrl/Cmd+N`, `Ctrl/Cmd+U`, `Ctrl/Cmd+\``, `Ctrl/Cmd+Shift+F`, `Ctrl/Cmd+Shift+I`) |
| **Core** | `src/core/` | `WorkbenchStore`, `CompanionActionsStore`, `UnreadDoneStore`, `CacheWarningStore`, `ApiClient` (including `UsageApi`), `EventSocketHandle`, `PreviewWatchClient`, SQLite-backed preferences and workspace tab state, `HarnessMark` glyphs, `link-parser.ts`, `sync-output.ts`, usage formatters & share-card builders |
| **Session Rail** | `src/rail/` | Single-row toolbar (search, filter popover with a `Compacted` state filter above the project list, Flat / Grouped toggle, compose `Ctrl+N`), collapsible `Waiting`, `Cache expiring` & `Drafts` strips (a `DraftCard` opens its draft in the composer; discard has an Undo), flat or project-grouped list with sticky `Working` + `Settled` drawers, footer `Usage` + `Settings` buttons, compact `SessionCard` (harness glyph, unread `✓ Done` badge, violet fold mark (`CompactedMark`) for a session left at a compaction, subagent count, shared 30s tick), context menu, `F2` rename, `↑`/`↓`/`Home`/`End` card navigation, `SessionHoverPreview` |
| **Overview** | `src/overview/` | Centered `1320px` operational dashboard: KPI cards, attention strip, filterable/sortable sessions table, recent Projects & `Sessions with open PRs` panels |
| **Usage** | `src/usage/` | Centered `1180px` local token & estimated API cost dashboard (`Estimated cost`, `Total tokens`, `Cache savings`, `Activity`), full-width keyboard-accessible monotone-spline line chart (`Linear` / `Log`) with compact token-mix footer, per-profile breakdown, sortable models table with clickable `Set price` / `Map to`, top sessions, and header `⋯` menu (`Include external local logs`, `Log sources & retention…`, `Share snapshot…`, `Rescan local logs`) |
| **Settings** | `src/settings/` | Centered `1080px` 2-column settings shell (`Projects` + per-project `Actions` editor, `Profiles` CRUD with `PATH` presets, icon badges & prompt-cache warning settings, `Terminal` with live font preview & Nerd Font presets, `General` theme/register) |
| **Terminal** | `src/terminal/` | `TerminalControl` (`xterm.js`, FitAddon, WebGL renderer with DOM fallback & non-collapsing layered visibility, Unicode 11 widths, OSC color handler, link provider, Pi ConPTY wheel bridge, `Shift+Enter` / `` Ctrl+` `` key bridge, native OS file drop with hover overlay) |
| **Transcript** | `src/transcript/` | Centered `760px` read-only history reader with token/cache summary line, collapsed thoughts, grouped tool calls, clickable file links, paginated loading, and bottom Resume dock |
| **Panel** | `src/preview/` | Collapsible file tree (`FilesExplorerPane`), unified File, Diff, and companion shell Terminal tabs (transient preview tabs pinned on double-click or interaction; middle-click closes), sandboxed `.html`, GFM + lazy Mermaid `.md`, zoom/fit images, `highlight.js` code with `:line` highlight, diffs, open-in-editor, live reload |
| **Activity** | `src/session/` | `Task` (a delegated child's prompt and run state), `Delegations` (every child run, active first), `Actions` (custom per-project runnable buttons), `Outputs` (files the agent wrote or `eliv open`ed; removable), `Pull requests` (uniform 2-line rows with PR state glyphs & `PrHoverCard`), `Changes` (Working / Branch diffs across the session's repos and worktrees), collapsible `Details` (including per-session model, tokens, cache hit rate & est. cost) |
| **Draft composer** | `src/draft/` | The `New session` page: a centered auto-growing plain-text composer (text sent verbatim as Markdown / plain text) with rotating headings, a project picker, a profile / model / reasoning picker and a `+` menu (subfolder, import, discard). `Enter` / `Ctrl/Cmd+Enter` starts the session, `Shift+Enter` inserts a new line. With no text it opens a bare terminal |
| **Dialogs** | `src/dialogs/` | Session import, add project, settle parent confirmation, always-confirm `Delete session…` dialog |
