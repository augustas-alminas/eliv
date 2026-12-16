# Configuration, CLI & Usage Guide

## 1. Machine-Local Configuration (`config.toml` & SQLite)

ELIV keeps all machine-specific settings outside your repositories:
- **SQLite (`eliv.db` in the data dir)** is the sole source of truth for **Profiles**, **Projects** (layout, base branches, launch arguments & environment, actions), **UI & Terminal preferences**, **Prompt-cache warning rules**, sessions, and drafts — managed live in **Settings** (or via `eliv projects`).
- **`config.toml`** holds daemon/bootstrap settings only (`[server]`, `[ui]` editor command, `[terminal]` scrollback cap, `[hooks]`, and `[delegation]` limits).

### Default Paths
| Purpose | Env Override | Windows Default | macOS / Linux Default |
| --- | --- | --- | --- |
| Daemon config | `ELIV_CONFIG` | `%APPDATA%\eliv\config.toml` | `~/.config/eliv/config.toml` |
| Data dir (SQLite `eliv.db`, search index `search.db`, usage store `usage.db`, ephemeral hooks, desktop daemon log) | `ELIV_DATA_DIR` | `%LOCALAPPDATA%\eliv\` | `~/.local/share/eliv/` |

`~` in any config path, profile `env`, or project `env` value is expanded on load. Running `eliv serve` or `eliv doctor` creates a starter `config.toml` if one does not exist yet.

### Example `config.toml`

```toml
version = 1

[server]
host = "127.0.0.1"
port = 7420

[ui]
editor_command = "code -g {path}:{line}"  # Shell-free argv template for "Open in editor"

[terminal]
scrollback_bytes = 262144                 # 256 KiB per live PTY ring buffer

[hooks]
discover_external = false
timeout_ms = 300                          # Fail-open timeout for `eliv hook`

[delegation]
max_concurrent_per_profile = 3            # Extra runs queue per profile
max_depth = 1                             # Children cannot delegate further by default
reply_cap_bytes = 32768                   # 32 KiB cap on CLI stdout replies
startup_prompt_timeout_secs = 20          # Seconds before unstarted child lands in Waiting
idle_child_stop_secs = 600                # Stop a finished child's idle terminal (0 = never); `eliv runs send` restarts it
```

### Profiles (`Settings → Profiles`)

Fresh installs start with **0 profiles** and probe `PATH` for official CLIs (`claude`, `codex`, `agy`, `pi`, and your local shell) so you can add them in one click. You can create additional profiles for ToS-friendly workflows such as `ANTHROPIC_API_KEY` profiles, model/flag presets, alternate binaries, or separate config directories (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `PI_CODING_AGENT_DIR`, `ANTIGRAVITY_APP_DATA_DIR`).

### Codex

1. Install the [official Codex CLI](https://developers.openai.com/codex/cli/) and sign in through Codex. Check `codex --version`. ELIV targets the CLI features available in 0.177.3. The optional context hook was checked with 0.177.4.
2. Open **Settings → Profiles**, choose **Codex** and save. Leave the config directory blank to inherit `CODEX_HOME` (normally `~/.codex`), or choose a specific Codex home. On Windows ELIV resolves the standard npm install to its bundled `codex.exe`. If detection finds only a batch file, select the native executable.
3. Choose the profile in a new session or draft. Set a model and reasoning effort if desired. To select a named Codex profile, add `--profile` and its name to the interactive arguments. Use the project's **Launch** settings for extra flags such as `--add-dir`.
4. Answer sign-in, workspace trust, and approval prompts in the terminal. ELIV shows **Waiting** when Codex reports a blocked state. No hook installation is needed.

ELIV links a session to its local rollout once Codex saves the thread. If the terminal closes before a thread is linked, use **Import** to select the saved session. The provider never chooses the most recent thread on your behalf. Codex can delegate to enabled profiles and inspect runs with the ELIV CLI. To receive tasks, enable **Allow delegation** on that profile (off by default). We recommend a dedicated API-key profile. Review the ELIV commands in Codex when prompted or via `/hooks`. Delegated children use those hooks to deliver messages and report replies.

#### Additional folders

Under **Settings → Projects**, open a project and select **Add folder** below **Base branches**. Use the folder browser, **Browse…** or **Add current folder**. The project root and attached folders show **Added**. Each new folder starts with all three choices off. Projects with no additional folders keep their current behavior.

| Choice | Effect on interactive sessions |
| --- | --- |
| Access | Requests workspace access under the profile’s permission policy. This can allow edits. Turning it off leaves existing settings and CLI permissions in place. |
| Instructions | Supplies a trusted Markdown guide, such as `AGENTS.md`. Treat its contents as instructions to the model. |
| Skills | Makes the selected skills available for on-demand use. Each direct child directory should contain a `SKILL.md` with a name and description in its frontmatter. |

Select the info button next to a folder to see detected sources, choose between multiple matches, enter another relative path, or review each profile’s limits. Changes save automatically. Add up to eight folders. Removing one leaves its files intact. Restart or resume a session for changes to take effect. Earlier conversations can retain old instructions.

**From launch** offers paths found in existing project arguments or Codex-only context. It copies only the path. Edit raw flags in **Launch** separately. A raw `--add-dir` can still request access or trigger native instruction and skill discovery even when a shared checkbox is off. Existing Codex-only entries remain scoped to Codex.

| CLI | How ELIV applies these choices |
| --- | --- |
| Claude | Adds access to the session’s permission settings. ELIV’s SessionStart hook supplies guides and a list of skills. |
| Codex | Adds access with `--add-dir` on fresh launches and `sandbox_workspace_write.writable_roots` on resume. Only guides and skill lists need the [SessionStart hook](https://learn.chatgpt.com/docs/hooks). Codex controls trust. Review **ELIV · Load project context** under **SessionStart** in `/hooks`, then start a fresh session. Codex may ask for another review if you approved an earlier unnamed version. The skill list does not populate `/skills`. |
| Antigravity | Adds access with `--add-dir`. The CLI can discover folder instructions itself. Extra context needs the project’s hooks enabled and applies to new conversations. Resuming an existing conversation does not fire SessionStart. |
| Pi | Uses the profile’s existing file permissions. Appends guides with `--append-system-prompt` and includes native skills with `--skill`. |

Hooks supply up to 24 KiB of combined context and 64 skill listings. Each listing includes its file path. Reading the skill still depends on the CLI’s permissions. ELIV does not send the shared settings to shell sessions, companion terminals, actions or delegated children.

> **Note:** Running multiple consumer accounts on the same machine for **Claude**, **Codex**, or **Antigravity** is **not recommended**. Use extra profiles for API-key setups, model/flag presets, or alternate binaries instead.

---

## 2. Desktop App & Windows Installer (Tauri v2)

### Packaged Installer (Windows x64)

Release tags (`v*.*.*`) build a per-user Windows NSIS installer (`ELIV_x.y.z_x64-setup.exe`) via `.github/workflows/release.yml`:
- Installs per-user into `%LOCALAPPDATA%\Programs\ELIV\` (no UAC prompt) with `eliv.exe` bundled as a sibling sidecar and adds `%LOCALAPPDATA%\Programs\ELIV` to your user `PATH` (removed cleanly on uninstall), keeping binaries cleanly separate from runtime data in `%LOCALAPPDATA%\eliv\`.
- **Attach or auto-start:** if `eliv serve` is already listening on the configured `host:port`, the desktop app attaches to it; otherwise it starts the sibling `eliv.exe serve` silently (no console window) and writes daemon logs to `%LOCALAPPDATA%\eliv\eliv-daemon.log`.
- **Single instance & tray:** launching ELIV again focuses the existing window. Closing the window (`×`) minimizes to the system tray so active agent PTYs keep running; choose **Quit ELIV** from the tray menu to shut down an auto-started daemon cleanly (an externally started `eliv serve` is left untouched).
- **Signed auto-updates:** `eliv-desktop` checks GitHub Releases (`latest.json`) on startup, every 6 hours, from **Settings → General**, the command palette (**Check for updates**), and the tray menu (**Check for Updates…**). By default, verified Ed25519 updates download quietly in the background (configurable via **Download updates automatically** in **Settings → General**) and surface a titlebar pill with a popover showing rendered release notes, download progress, and any actively working/waiting sessions before shutting down the managed `eliv.exe` daemon cleanly and launching NSIS. Publishing or editing a GitHub Release automatically syncs its `## What's Changed` highlights into `latest.json`.
- **Release verification:** Tagged releases attach `SHA256SUMS.txt` and publish GitHub SLSA build provenance attestations (`gh attestation verify <file> -R augustas-alminas/eliv`) covering the NSIS installer, standalone CLI zip, `eliv.exe`, and `eliv-desktop.exe` — see [`SECURITY.md`](../SECURITY.md#release-verification--integrity).
- To enable Ed25519 release signing on a fork or new release pipeline, run `cargo tauri signer generate -w ~/.tauri/eliv.key`, commit the generated public key to `plugins.updater.pubkey` in `desktop/tauri.conf.json`, and store the private key and password in GitHub Actions Secrets (`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`).

---

## 3. CLI Reference (`eliv`)

Global flags accepted before any subcommand:
- `--config <path>` (or `ELIV_CONFIG`)
- `--data-dir <path>` (or `ELIV_DATA_DIR`)

### Implemented Commands

```sh
# Start the local daemon and serve the web UI (default http://127.0.0.1:7420)
eliv serve [--host 127.0.0.1] [--port 7420] [--ui-dir <dir>]

# Verify config, binaries, installed CLI versions, CLAUDE_CONFIG_DIR isolation, per-project hook readiness, and GitHub (`gh`) for pull requests
eliv doctor

# List configured profiles, harnesses, installed CLI versions, binary availability, and delegation status (delegate=on|opt-in|off)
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

# Set or update a session's title (defaults to $ELIV_SESSION_ID; respects user renames unless --force)
eliv title "<title>" [--session <id>] [--force]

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
eliv hook <claude|codex|agy|pi> [event]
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
- **`Ctrl/Cmd + N`** — Open the New session composer (outside a terminal). Write the first prompt, pick the project and the profile, model and reasoning effort from the buttons under the text, and press `Enter` (or `Ctrl/Cmd + Enter`) to start the session with that prompt. `Shift + Enter` inserts a new line. With no text, `Enter` opens a bare terminal. The `+` button attaches files, starts the session in a subfolder or worktree, imports existing sessions, or discards the draft.
- **`Ctrl/Cmd + U`** (or the Usage icon button next to **Settings** in the rail footer / command palette) — Open the local **Usage** dashboard (outside a terminal): estimated API-equivalent value (explicitly a standard base-tier API-rate estimate based on the repo-bundled `crates/eliv-core/data/model_prices.json` rate table — not a subscription bill, and not modeling long-context tier surcharges or fast-mode multipliers), total tokens, prompt-cache hit rate & estimated cache savings, full-width daily/hourly/weekly line chart (`Linear` / `Log` scale), per-profile breakdown, sortable model breakdown with clickable **Set price** and **Map to** alias overrides, top sessions, and a **Share snapshot** dialog (`Copy summary` / `Download SVG`). By default ELIV tracks only ELIV-managed sessions; scanning external local CLI history directories is strictly opt-in per profile via the header **`⋯`** menu (**Log sources & retention…**, `Unlimited` retention by default or `365` / `92` / `30` days), and all metrics come strictly from local session logs — never remote quota APIs or credentials. Per-session model, tokens, cache hit rate, and estimated cost also appear under **Activity → Details** and in the Transcript header.
- **Drafts** — What you write in the composer is saved as a draft from its first words and listed under `Drafts` in the rail, with its project and profile; it survives restarts. Click a draft to go on with it, or the `×` on its card to discard it (the toast offers `Undo`). A draft has no terminal and no harness session until you start it, and it leaves the rail when you do. The text is sent verbatim, up to 24,000 characters.
- **Attachments** — Attach files to a draft with `+` → **Attach files…**, by pasting a file or screenshot into the prompt, or by dropping files on the composer. They show above the prompt; `×` removes one. ELIV copies each file into its data folder (not your project), and the session receives their paths after your text, so the agent can read them from its first turn. Up to 20 files, 50 MB each and 200 MB in all; folders cannot be attached yet, and a Shell profile takes none. The copies are deleted when the session is settled.
- **`Ctrl/Cmd + Shift + F`** — Toggle right Panel (files, diffs, previews, companion terminals).
- **`Ctrl/Cmd + \``** — Open or toggle the companion side terminal tab inside Panel (works even when a terminal has focus).
- **`Ctrl/Cmd + Shift + I`** — Toggle right Activity sidebar (actions, outputs, PRs, changes, details).
- **`↑` / `↓`, `Home` / `End`** (with a session card focused) — Move between the rail's session cards; `Enter` opens one.
- **`F2`** (with a session card focused) or **Right-click → Rename** — Inline session rename.

Inside a terminal, xterm.js turns a plain `Ctrl+letter` into a control character for the shell or agent, so app chords that must work there use `Ctrl+Shift`.
- **Terminal links:**
  - Plain left-click opens file paths (`path:line[:col]`, OSC 8 hyperlinks) in Panel (and URLs in a new tab) when the CLI is not capturing mouse events and no text is selected.
  - **`Ctrl/Cmd + Click`** always activates links, including inside mouse-tracking TUIs.
- **Terminal file drop (desktop app):** Dragging one or more files or images onto a live session terminal or companion side terminal shows a drop indicator (`Paste path to file`) and pastes the formatted local path(s) via bracketed paste (so harnesses like Claude Code attach dropped images automatically and shells receive properly quoted paths).
- **Images in Transcript** — Switch to Transcript to see local Markdown images inline. Use `![Layout](screenshots/layout.png)` or `![Layout](<screenshots/new layout.png>)` for a path containing spaces. Click an image to open it in Panel for zoom and pan.
- **Image access** — Relative paths resolve from the session's working directory or project. Files outside preview scope require an explicit click or `eliv open`. Missing, unsupported or oversized files may have only a label. Remote Markdown images are links. ELIV stores no copy of the image, so keep the original file available.
- **Transcript & Markdown links:** Clicking local file paths in Transcript View or a Markdown preview opens them in Panel (relative paths resolve against the current file or session `cwd`).
- **Panel tabs:** single-click opens a file in a transient preview tab that the next file replaces; double-click or interacting with it pins it; middle-click closes a tab.
- **Per-session layout:** whether Panel is open, its wide mode and width, the file tree's root, open tabs and the active tab, file and line, and `Terminal` vs `Transcript` mode are remembered independently per session.
- **Wide windows:** with Panel closed on a stage wider than 1900px, the terminal is a centered 1680px column. Settings → Terminal → `Wide layout` (or `Fill window with terminal` in the command palette) switches it to the full width.
- **Agent helper snippet:** Point your agent instructions to [`skills/eliv/SKILL.md`](../skills/eliv/SKILL.md) so agents know `eliv open`, `eliv delegate`, and `eliv runs` without any MCP overhead.

---

## 5. Troubleshooting

- **Transcript search misses a session or looks stale:** the index is derived data. Stop ELIV, delete `search.db` (and `search.db-wal`, `search.db-shm`) from the data dir, and start it again; every transcript is indexed afresh in the background (seconds to a minute).
- **Usage totals look stale or missing local logs:** open the **`⋯`** menu in **Usage** to run **Rescan local logs**, or open **Log sources & retention…** to verify external log access is enabled for each profile. To rebuild from currently present logs on disk, stop ELIV and delete `usage.db` (note: deleting `usage.db` also removes any historical turns whose original harness JSONL files were already pruned).
- **`eliv doctor` reports a missing binary:** Ensure `claude`, `codex`, `agy`, or `pi` is on `PATH`, or set an explicit binary path on that profile in **Settings → Profiles**.
- **"… runs through a batch file …, which cannot take a prompt safely":** the profile's `binary` resolves to a `.cmd`/`.bat` shim, and ELIV never passes free text through one ([`providers.md`](providers.md) §1.1). Point `binary` at the program itself (for Claude, `claude.exe`), or start the session without text and type the prompt in the terminal.
- **Antigravity launch returns `409 Conflict`:** Enable project-local hooks for that repo in **Settings → Projects → <project> → Profiles** (the New session composer and the rail's profile menu lead there), or `eliv hooks enable --project <id> --harness agy`. If you rebuilt or moved the `eliv` binary, click **Sync** (or re-run `eliv hooks enable`).
- **Web UI says "eliv daemon running" placeholder:** Build the frontend (`pnpm --dir web run build`) or pass `--ui-dir <path/to/dist>`.
- **Antigravity sits at "Do you trust the contents of this project?":** agy requires per-folder trust (subfolders do not inherit it, and `--dangerously-skip-permissions` does not skip it). Answer it once in the terminal; ELIV never answers trust prompts for you.
- **Agents inside ELIV report `eliv: command not found`:** Every spawned session gets the running daemon's `eliv` directory prepended to `PATH`. Restart sessions that were started by an older daemon build; if a profile sets its own `PATH` in its extra environment variables, ELIV prepends to that value.
- **Claude children lose their transcript ("Transcript saving is off — inherited CLAUDE_CODE_CHILD_SESSION marker"):** Rebuild/restart `eliv` so the daemon includes the child env-scrubbing fix (session-scoped `CLAUDE_*` / `ANTIGRAVITY_*` markers are stripped before spawning every child).
- **Frontend hot reload during development:** Run `eliv serve` in one terminal and `pnpm --dir web --filter eliv-web run dev` in another; Vite proxies `/api/*` and `/ws/*` to `127.0.0.1:7420`.
