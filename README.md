# ELIV

**Execution Layer & Interactive View** — a local-first desktop workbench for running and coordinating coding CLI sessions across repositories from one window.

ELIV hosts your unmodified first-party CLIs — **Claude Code** (`claude`), **Codex** (`codex`), **Antigravity** (`agy`), **Pi** (`pi`), and local shells — side by side with an attention-first session rail, native terminals, searchable transcripts, live diffs, and plain-CLI delegation.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/workbench-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/workbench-light.png" />
  <img alt="ELIV desktop workbench showing the session rail, live terminal, side diff panel, and Activity sidebar" src="docs/assets/workbench-dark.png" />
</picture>

## What ELIV does

- **Attention-first session rail** — Real CLI hooks pin permission prompts to **Waiting**, warn before idle prompt caches expire, track active background subagents, and keep finished work tucked away in **Settled** history. Organize sessions flat or grouped by project.
- **Real terminals and instant transcripts** — Active sessions run the real CLI inside a native PTY (`ConPTY` on Windows, POSIX PTY on macOS/Linux) so TUIs, slash commands, and approvals work unmodified. Stopped and settled sessions open in a fast read-only Transcript View with full-text search across every session and one-click native **Resume**.
- **Files, diffs, PRs, and actions beside the terminal** — Toggle **Panel** (`Ctrl+Shift+F`) for a file tree, working and branch diffs (including multi-repo worktrees), live-reloaded Markdown/Mermaid, sandboxed HTML, image zoom/pan, `eliv open <path>[:line]`, and companion side terminals (`` Ctrl+` ``). Toggle **Activity** (`Ctrl+Shift+I`) for delegations, custom per-project runnable actions, outputs, GitHub pull request checks (read-only via your `gh` login), and changed files.
- **Draft composer** — Press `Ctrl+N` to write a prompt, choose a project, profile, model, and reasoning effort, and launch through each CLI's official prompt channel. Drafts persist until sent.
- **Cross-harness delegation without MCP** — Agents can hand subtasks to another enabled profile with plain CLI commands (`eliv delegate`, `eliv runs`). Delegated children open as live, watchable interactive terminals nested under their parent, with ToS-safe defaults (`pi` enabled by default, `claude` and `codex` explicit opt-in, `agy` available as a parent).

## Install (Windows x64)

Windows 10/11 (x64) is the primary tested platform.

1. Download **`ELIV_x.y.z_x64-setup.exe`** from [GitHub Releases](https://github.com/augustas-alminas/eliv/releases/latest) (standalone CLI zip and `SHA256SUMS.txt` are also attached to every release).
2. Run the per-user installer — installs to `%LOCALAPPDATA%\Programs\ELIV\` (no UAC prompt), puts `eliv.exe` on your user `PATH`, and checks Ed25519-signed updates automatically.

> **Verification & SmartScreen:** 0.x releases are currently unsigned open-source builds, so Windows SmartScreen may prompt on first run (**More info → Run anyway**). Verify downloads with `gh attestation verify <file> -R augustas-alminas/eliv` or `SHA256SUMS.txt` — see [`SECURITY.md`](SECURITY.md#release-verification--integrity).

### First run

1. **Add profiles:** Open **Settings → Profiles**. Fresh installs start at zero profiles and detect installed CLIs on `PATH` for one-click setup. Create extra profiles for API-key setups, model/flag presets, or alternate binaries *(running multiple consumer accounts on the same machine for Claude or Antigravity is not recommended)*.
2. **Add a project:** Open **Settings → Projects** (or run `eliv projects add <path>`) to register a repository or multi-repo workspace.
3. **Start working:** Press `Ctrl+N` to start a new session, or import existing CLI transcripts from your project's menu.

## Principles

- **Official first-party CLI binaries only.** ELIV spawns your installed `claude`, `codex`, `agy`, and `pi` binaries directly. It never extracts, replays, or proxies consumer OAuth tokens.
- **Zero global harness config writes.** ELIV never modifies `~/.claude/*`, `~/.codex/*`, `~/.gemini/*`, or `~/.pi/*`. Codex reports activity directly through the terminal ([setup](docs/usage.md#codex)). `claude` and `pi` use ephemeral per-launch hooks in ELIV's own data directory; `agy` uses explicit per-project opt-in (`.agents/hooks.json`).
- **Zero MCP overhead.** Agent helpers (`eliv open`, `eliv delegate`, `eliv runs`) are plain CLI commands documented in [`skills/eliv/SKILL.md`](skills/eliv/SKILL.md).
- **Local-first and large-repo safe.** All state lives locally in SQLite, git probes run asynchronously with `--no-optional-locks`, file watching is non-recursive, HTML previews render inside `<iframe sandbox="allow-scripts">` (never `allow-same-origin`), and the local daemon enforces same-origin host and origin checks.

> **Disclaimer:** ELIV is an independent open-source project and is not affiliated with, endorsed by, or sponsored by Anthropic, Google, or Pi.

## Build from Source

### Prerequisites

- **Rust** (stable toolchain, edition 2024)
- **Node.js** 22+ and **pnpm** (Corepack-managed via `web/package.json`)
- On Windows for the Tauri desktop wrapper: WebView2 runtime (included in Windows 10/11) and MSVC build tools

### Run locally

```sh
# 1. Build the web UI embedded into the daemon
cd web && pnpm install && pnpm run build && cd ..

# 2. Check installed CLIs, hooks, and local paths
cargo run --bin eliv -- doctor

# 3. Start the local daemon (default: http://127.0.0.1:7420)
cargo run --bin eliv -- serve
```

For frontend hot-reload during development, run `cargo run --bin eliv -- serve` in one terminal and `cd web && pnpm --filter eliv-web run dev` in another (Vite proxies `/api/*` and `/ws/*` to `127.0.0.1:7420`).

To build the Tauri v2 desktop wrapper, run `cargo build --manifest-path desktop/Cargo.toml`. See [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`AGENTS.md`](AGENTS.md) for verification gates and contributor guidelines.

## Documentation

| Document | Contents |
| --- | --- |
| [`docs/usage.md`](docs/usage.md) | Local storage & `config.toml`, Windows installer, `eliv` CLI reference, shortcuts, and troubleshooting |
| [`docs/architecture.md`](docs/architecture.md) | System design, workspace boundaries, SQLite schema, preview security, and large-repo invariants |
| [`docs/providers.md`](docs/providers.md) | `HarnessProvider` contract, launch prompts, hook mappings, transcript parsers, and Windows ConPTY / Pi details |
| [`docs/delegation.md`](docs/delegation.md) | Cross-harness delegation architecture, ToS-safe defaults, notification contract, and UI |
| [`docs/workspaces.md`](docs/workspaces.md) | Single-repo vs. wrapper workspaces, change attribution, pull requests, and project settings |
| [`docs/api.md`](docs/api.md) | HTTP REST & WebSocket API contracts (`/api/*`, `/ws/events`, `/ws/pty/:id`) |
| [`docs/delegation-probes.md`](docs/delegation-probes.md) | Empirical probe notes behind the delegation design |
| [`web/README.md`](web/README.md) | **Veil** design system workspace (`veil-tokens`, `veil-ui`, `architecture`) |
| [`AGENTS.md`](AGENTS.md) | Contributor & coding-agent constraints, conventions, and verification gates |

## License

Licensed under the [MIT License](LICENSE). Bundled fonts in `web/packages/veil-tokens/src/fonts/` carry their respective SIL Open Font License (`OFL-*.txt`) notices.
