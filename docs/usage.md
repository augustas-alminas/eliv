# Configuration, CLI & Usage Guide

## 1. Machine-Local Configuration (`config.toml`)

All machine-specific paths, profile credentials directories, binary overrides, and registered projects stay outside the repository.

### Default Paths
| Purpose | Env Override | Windows Default | macOS / Linux Default |
| --- | --- | --- | --- |
| Config file | `ELIV_CONFIG` | `%APPDATA%\eliv\config.toml` | `~/.config/eliv/config.toml` |
| Data dir (SQLite, transcript search index `search.db`, ephemeral hooks, desktop daemon log) | `ELIV_DATA_DIR` | `%LOCALAPPDATA%\eliv\` | `~/.local/share/eliv/` |

`~` in any config path or profile `env` value is expanded on load. Running `eliv serve` or `eliv doctor` creates a starter `config.toml` if one does not exist yet.

### Example `config.toml`

```toml
version = 1

[server]
host = "127.0.0.1"
port = 7420

[ui]
theme = "dark"                            # "dark" | "light" | "auto"
register = "default"                      # "default" (IBM Plex) | "studio" | "grid" | "terminal"
editor_command = "code -g {path}:{line}"  # Shell-free argv template for "Open in editor"

[terminal]
scrollback_bytes = 262144                 # 256 KiB per live PTY ring buffer
font_size = 14
font_family = "Cascadia Mono"
line_height = 1.0
renderer = "webgl"                        # "webgl" | "dom" (same ClearType text; WebGL is faster)

[hooks]
discover_external = false
timeout_ms = 300                          # Fail-open timeout for `eliv hook`

[delegation]
max_concurrent_per_profile = 3            # Extra runs queue per profile
max_depth = 1                             # Children cannot delegate further by default
reply_cap_bytes = 32768                   # 32 KiB cap on CLI stdout replies
startup_prompt_timeout_secs = 20          # Seconds before unstarted child lands in Waiting
idle_child_stop_secs = 600                # Stop a finished child's idle terminal (0 = never); `eliv runs send` restarts it

# Optional per-harness prompt-cache expiry warning defaults (also editable in Settings → Profiles)
# [cache_warnings.claude]
# warn_after_mins = 50                    # Promote unsettled idle sessions (stopped terminals too, but not ones left at a compaction) into the "Cache expiring" strip
# expire_after_mins = 60                  # Drop the warning automatically once expired
# notify = true                           # Send a one-shot OS desktop notification

# Registered projects (also addable from the UI or `eliv projects add`)
[[projects]]
id = "my-project"
name = "my-project"
path = "~/projects/my-project"
default_profile = "claude"
# base_branches = ["origin/develop"]      # Optional extra base refs for Branch diffs; the nearest existing one wins (an open PR's base wins outright)
# layout = "wrapper"                      # Optional: "single" | "wrapper", overriding detection (docs/workspaces.md)
#                                         # Settings → Projects edits the same settings; a key set here wins there
#                                         # (also tried: origin/HEAD, origin/main, origin/master, main, master)
#
# Optional custom runnable actions shown in Activity & Command Palette (also editable in Project settings)
# [[projects.actions]]
# label = "Run tests"
# command = "cargo test"
# cwd = "crates"                          # Optional: relative to project root, "{session_cwd}", or "{project_root}"
# mode = "terminal"                       # "terminal" (default, opens a side terminal tab) | "background"

# Profiles can be managed in Settings → Profiles (stored in SQLite, starting at 0 profiles with 1-click PATH presets),
# or declared here under [profiles.<id>]. Entries in config.toml overlay matching IDs and show read-only in the UI.
# [profiles.claude]
# harness = "claude"
# label = "Claude"
# binary = "claude"
# badge = "A"                               # Optional 1-2 char alphanumeric icon badge
# Uses default ~/.claude when CLAUDE_CONFIG_DIR is omitted.
# models = ["opus", "sonnet", "haiku"]      # Optional extra model presets shown in New session
# cache_warning = { warn_after_mins = 4, expire_after_mins = 5, notify = false } # Optional per-profile override
# interactive_args = []
# delegate_args = ["--permission-mode", "acceptEdits"]
# allow_delegation = true                   # Claude requires explicit opt-in (recommended with ANTHROPIC_API_KEY)

# Optional isolated second Claude account (distinct credentials, history, and transcripts)
# [profiles.claude-alt]
# harness = "claude"
# label = "Claude Alt"
# binary = "claude"
# badge = "B"
# env = { CLAUDE_CONFIG_DIR = "~/.claude-alt" }
# interactive_args = []
# delegate_args = ["--permission-mode", "acceptEdits"]
```

---

## 2. Desktop App & Windows Installer (Tauri v2)

### Packaged Installer (Windows x64)

Release tags (`v*.*.*`) build a per-user Windows NSIS installer (`ELIV_x.y.z_x64-setup.exe`) via `.github/workflows/release.yml`:
- Installs per-user into `%LOCALAPPDATA%\Programs\ELIV\` (no UAC prompt) with `eliv.exe` bundled as a sibling sidecar and adds `%LOCALAPPDATA%\Programs\ELIV` to your user `PATH` (removed cleanly on uninstall), keeping binaries cleanly separate from runtime data in `%LOCALAPPDATA%\eliv\`.
- **Signed auto-updates:** `eliv-desktop` checks GitHub Releases (`latest.json`) on startup, every 6 hours, from **Settings → General**, and from the tray menu (**Check for Updates…**). Installing an update verifies the Ed25519 signature first, asks before stopping live sessions, and shuts down the managed `eliv.exe` daemon cleanly before launching NSIS.
- To enable Ed25519 release signing on a fork or new release pipeline, run `cargo tauri signer generate -w ~/.tauri/eliv.key`, commit the generated public key to `plugins.updater.pubkey` in `desktop/tauri.conf.json`, and store the private key and password in GitHub Actions Secrets (`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`).

### Local Development Install from Source

To build and install ELIV locally from source on Windows (Start Menu shortcut + automatic daemon lifecycle + system tray):

```pwsh
.\scripts\dev-install.ps1
```

This builds the embedded frontend, `eliv.exe`, and `eliv-desktop.exe` (release), copies both binaries into `%LOCALAPPDATA%\eliv\bin\` (avoiding Windows file locks in `target/` during development), and creates a Start Menu shortcut (`ELIV.lnk`) you can pin to the taskbar.

- **Attach or auto-start:** if `eliv serve` is already listening on the configured `host:port`, the desktop app attaches to it; otherwise it starts the sibling `eliv.exe serve` silently (no console window) and writes daemon logs to `%LOCALAPPDATA%\eliv\eliv-daemon.log`.
- **Single instance & tray:** launching ELIV again focuses the existing window. Closing the window (`×`) minimizes to the system tray so active agent PTYs keep running; choose **Quit ELIV** from the tray menu to shut down an auto-started daemon cleanly (an externally started `eliv serve` is left untouched).

---

## 3. CLI Reference (`eliv`)

Global flags accepted before any subcommand:
- `--config <path>` (or `ELIV_CONFIG`)
- `--data-dir <path>` (or `ELIV_DATA_DIR`)

### Implemented Commands

```sh
# Start the local daemon and serve the web UI (default http://127.0.0.1:7420)
eliv serve [--host 127.0.0.1] [--port 7420] [--ui-dir <dir>]

# Verify config, binaries, CLAUDE_CONFIG_DIR isolation, per-project hook readiness, and GitHub (`gh`) for pull requests
eliv doctor

# List configured profiles, harnesses, binary availability, and delegation status (delegate=on|opt-in|off)
eliv profiles

# Register, list, or archive project roots
eliv projects list
eliv projects add <path> [--name <name>] [--default-profile <profile>]
eliv projects remove <id>

# Inspect or settle persisted sessions
eliv sessions list [--all]
eliv sessions settle <id>

# Inspect or manage project-local lifecycle hooks (e.g. opt-in `.agents/hooks.json` for agy)
eliv hooks status
eliv hooks enable --project <id> [--harness agy]
eliv hooks remove --project <id> [--harness agy]

# Push a file (optionally at :line) into the active session's Preview pane
eliv open <path>[:line] [--session <id>]

# Delegate a task to another enabled profile (real interactive child session)
eliv delegate --to <profile> [--wait] [--timeout <dur>] [--json] \
              [--title <text>] [--model <m>] [--effort <e>] [--cwd <dir>] \
              [--parent <session_id>] <prompt | ->

# Wait for, message, inspect, or cancel delegated runs
eliv runs wait <id>... [--timeout <dur>] [--json]
eliv runs send (<id>... | --all) [--wait] [--timeout <dur>] <message | ->
eliv runs list [--all]
eliv runs cancel <id>...

# Internal fast synchronous hook bridge (reads stdin JSON, prints daemon hook output or `{}`)
eliv hook <claude|agy|pi> [event]
# Internal (Claude delegated children): background Stop hook that long-polls the inbox
eliv hook claude wait-inbox
```

Delegation exit codes (`delegate` / `runs wait` / `runs send`): `0` replied/accepted · `1` daemon/internal error · `2` usage · `3` failed · `4` cancelled · `5` `--timeout` elapsed (still running). Full contract: [`delegation.md` §4](delegation.md#4-cli-contract-agent-facing).

---

## 4. Workbench Controls & Shortcuts

- **`Ctrl/Cmd + Shift + P`** — Command palette from anywhere, a focused terminal included: jump to a session, act on the session on screen (terminal / transcript, stop or resume, settle or reopen, rename), toggle panels, open the session's Outputs or tabs, add projects or import sessions.
- **`Ctrl/Cmd + K`** — The same palette when focus is outside a terminal (inside one, `Ctrl+K` stays the shell's / agent's key).
- **`Ctrl/Cmd + B`** — Toggle left session rail (outside a terminal).
- **Transcript search** — Type in the rail's search box and press `Enter` (or click `Search transcripts for …`), or run `Search transcripts…` from the palette. It finds what was said in any session, settled ones included: prompts, replies, compaction summaries and the commands and paths tools were given. Any part of a word of three or more characters matches, in any letter case; several words must appear close together; double quotes keep a phrase together. Clicking a match opens that session's transcript at the turn.
- **`Ctrl/Cmd + N`** — Open the New session composer (outside a terminal). Write the first prompt, pick the project and the profile, model and reasoning effort from the buttons under the text, and press `Enter` (or `Ctrl/Cmd + Enter`) to start the session with that prompt. `Shift + Enter` inserts a new line. With no text, `Enter` opens a bare terminal. The `+` button starts the session in a subfolder or worktree, imports existing sessions, or discards the draft.
- **Drafts** — What you write in the composer is saved as a draft from its first words and listed under `Drafts` in the rail, with its project and profile; it survives restarts. Click a draft to go on with it, or the `×` on its card to discard it (the toast offers `Undo`). A draft has no terminal and no harness session until you start it, and it leaves the rail when you do. The text is sent verbatim, up to 24,000 characters.
- **`Ctrl/Cmd + Shift + F`** — Toggle right Panel (files, diffs, previews, companion terminals).
- **`Ctrl/Cmd + \``** — Open or toggle the companion side terminal tab inside Panel (works even when a terminal has focus).
- **`Ctrl/Cmd + Shift + I`** — Toggle right Activity sidebar (actions, outputs, PRs, changes, details).
- **`↑` / `↓`, `Home` / `End`** (with a session card focused) — Move between the rail's session cards; `Enter` opens one.
- **`F2`** (with a session card focused) or **Right-click → Rename** — Inline session rename.

Inside a terminal, xterm.js turns a plain `Ctrl+letter` into a control character for the shell or agent, so app chords that must work there use `Ctrl+Shift`.
- **Terminal links:**
  - Plain left-click opens file paths (`path:line[:col]`, OSC 8 hyperlinks) in Panel (and URLs in a new tab) when the CLI is not capturing mouse events and no text is selected.
  - **`Ctrl/Cmd + Click`** always activates links, including inside mouse-tracking TUIs.
- **Transcript & Markdown links:** Clicking local file paths in Transcript View or a Markdown preview opens them in Panel (relative paths resolve against the current file or session `cwd`).
- **Panel tabs:** single-click opens a file in a transient preview tab that the next file replaces; double-click or interacting with it pins it; middle-click closes a tab.
- **Per-session layout:** whether Panel is open, its wide mode and width, the file tree's root, open tabs and the active tab, file and line, and `Terminal` vs `Transcript` mode are remembered independently per session.
- **Wide windows:** with Panel closed on a stage wider than 1900px, the terminal is a centered 1680px column. Settings → Terminal → `Wide layout` (or `Fill window with terminal` in the command palette) switches it to the full width; the choice is kept in the browser profile.
- **Agent helper snippet:** Point your agent instructions to [`skills/eliv/SKILL.md`](../skills/eliv/SKILL.md) so agents know `eliv open`, `eliv delegate`, and `eliv runs` without any MCP overhead.

---

## 5. Troubleshooting

- **Transcript search misses a session or looks stale:** the index is derived data. Stop ELIV, delete `search.db` (and `search.db-wal`, `search.db-shm`) from the data dir, and start it again; every transcript is indexed afresh in the background (seconds to a minute).
- **`eliv doctor` reports a missing binary:** Ensure `claude`, `agy`, or `pi` is on `PATH`, or set an explicit `binary = "/path/to/cli"` on that profile in `config.toml`.
- **"… runs through a batch file …, which cannot take a prompt safely":** the profile's `binary` resolves to a `.cmd`/`.bat` shim, and ELIV never passes free text through one ([`providers.md`](providers.md) §1.1). Point `binary` at the program itself (for Claude, `claude.exe`), or start the session without text and type the prompt in the terminal.
- **Antigravity launch returns `409 Conflict`:** Enable project-local hooks for that repo in **Settings → Projects → <project> → Harnesses** (the New session composer and the rail's profile menu lead there), or `eliv hooks enable --project <id> --harness agy`. If you rebuilt or moved the `eliv` binary, click **Sync** (or re-run `eliv hooks enable`).
- **Web UI says "eliv daemon running" placeholder:** Build the frontend (`pnpm --dir web run build`) or pass `--ui-dir <path/to/dist>`.
- **Antigravity sits at "Do you trust the contents of this project?":** agy requires per-folder trust (subfolders do not inherit it, and `--dangerously-skip-permissions` does not skip it). Answer it once in the terminal; ELIV never answers trust prompts for you.
- **Agents inside ELIV report `eliv: command not found`:** Every spawned session gets the running daemon's `eliv` directory prepended to `PATH`. Restart sessions that were started by an older daemon build; if a profile sets its own `PATH` in `[profiles.<name>.env]`, ELIV prepends to that value.
- **Claude children lose their transcript ("Transcript saving is off — inherited CLAUDE_CODE_CHILD_SESSION marker"):** Rebuild/restart `eliv` so the daemon includes the child env-scrubbing fix (session-scoped `CLAUDE_*` / `ANTIGRAVITY_*` markers are stripped before spawning every child).
- **Frontend hot reload during development:** Run `eliv serve` in one terminal and `pnpm --dir web --filter eliv-web run dev` in another; Vite proxies `/api/*` and `/ws/*` to `127.0.0.1:7420`.
