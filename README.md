# ELIV

**ELIV — Execution Layer & Interactive View**

`eliv` is a standalone, local-first desktop workbench for running and coordinating unmodified first-party coding CLIs (`claude`, `agy`, `pi`, plus local `shell`) from one window.

It pairs a native Rust daemon (`eliv serve`), CLI (`eliv`), and Tauri v2 desktop wrapper (`eliv-desktop`) with a Svelte 5 interface built on the **Veil** design system:

- **Attention-first session rail** — `Waiting`, `Cache expiring`, and `Drafts` strips at the top, flat or project-grouped sessions, bottom `Working` and collapsible `Settled` drawers, live hook-driven status with true last-turn activity timestamps, compacted-session indicators, transcript search, and one-click native resume.
- **Live PTY terminals & read-only transcripts** — spawns real first-party CLIs over `portable-pty` (Windows ConPTY / POSIX PTY) and `xterm.js` (DEC Mode 2026 + frame coalescing, clickable file/URL links, lazy WebGL mounting), paired with a fast paginated Transcript View for reviewing stopped or settled sessions without launching a PTY.
- **Draft composer (`New session`)** — write a first prompt in a persisted draft, pick project, profile, model, and reasoning effort, and launch through each harness's own official prompt channel (never typed into a PTY).
- **Panel & Activity sidebar** — split **Panel** (file tree, pinned/transient File & Diff tabs, sandboxed `.html`, GFM + Mermaid `.md`, zoom/pan image viewer, syntax-highlighted code with `:line` jumps, `eliv open`, `notify` live reload, companion side terminals) beside a collapsible **Activity** sidebar (delegations, custom per-project runnable actions, outputs, GitHub PR status, multi-repo/worktree git changes, details).
- **Cross-harness delegation** — interactive child PTY sessions coordinated through plain CLI commands (`eliv delegate`, `eliv runs`) with ToS-safe per-harness defaults and zero MCP overhead.

## Principles

- **Official first-party CLI binaries only.** ELIV spawns your installed `claude`, `agy`, and `pi` binaries directly. It never extracts, replays, or proxies consumer OAuth tokens.
- **Zero global harness config writes.** ELIV never modifies `~/.claude/*`, `~/.gemini/*`, or `~/.pi/*`. `claude` and `pi` use ephemeral per-launch hooks in ELIV's own data directory; `agy` uses explicit per-project opt-in (`.agents/hooks.json`).
- **Zero MCP overhead.** Agent helpers (`eliv open`, `eliv delegate`, `eliv runs`) are plain CLI commands documented in [`skills/eliv/SKILL.md`](skills/eliv/SKILL.md).
- **Large-repo & local-first safety.** All git probes run asynchronously with `--no-optional-locks`, file watching is non-recursive, HTML previews render in `<iframe sandbox="allow-scripts">` (never `allow-same-origin`), and the local daemon enforces same-origin host/origin checks.

> **Disclaimer:** ELIV is an independent open-source project and is not affiliated with, endorsed by, or sponsored by Anthropic, Google, or Pi.

## Quick Start (Build from Source)

> **Platform status:** Windows 10/11 (x64) is the primary tested platform (packaged NSIS installers with `eliv.exe` bundled on user `PATH` and signed auto-updates are built via GitHub Releases; unsigned installers may trigger a Windows SmartScreen prompt — choose *More info → Run anyway*).

### Prerequisites

- **Rust** (stable, edition 2024)
- **Node.js** 22+ and **pnpm** (Corepack-managed in `web/package.json`)
- On Windows for the desktop wrapper: WebView2 runtime and MSVC build tools

### Build & Run

```sh
# 1. Install frontend dependencies and build the embedded web UI
cd web && pnpm install && pnpm run build && cd ..

# 2. Verify local config, binaries, and hook readiness
cargo run --bin eliv -- doctor

# 3. Start the local daemon (default: http://127.0.0.1:7420)
cargo run --bin eliv -- serve
```

To build and install the Windows desktop wrapper from source during development:

```pwsh
.\scripts\dev-install.ps1 -Launch
```

For frontend hot-reload during development, run `cargo run --bin eliv -- serve` in one terminal and `cd web && pnpm --filter eliv-web run dev` in another (Vite proxies `/api/*` and `/ws/*` to `127.0.0.1:7420`).

## Verification Gates

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --bin eliv
cargo test --manifest-path desktop/Cargo.toml
cargo clippy --manifest-path desktop/Cargo.toml --all-targets -- -D warnings
cargo build --manifest-path desktop/Cargo.toml
cd web && pnpm run gate
```

## Documentation

| Document | Contents |
| --- | --- |
| [`docs/architecture.md`](docs/architecture.md) | System design, workspace boundaries, SQLite schema, preview security & large-repo invariants |
| [`docs/providers.md`](docs/providers.md) | `HarnessProvider` contract, launch prompts, hook mappings, transcript parsers, Windows ConPTY & Pi ergonomics |
| [`docs/api.md`](docs/api.md) | HTTP REST & WebSocket contracts (`/api/*`, `/ws/events`, `/ws/pty/:id`, `/api/delegations`) |
| [`docs/usage.md`](docs/usage.md) | `config.toml` schema, `eliv` CLI reference, shortcuts, and troubleshooting |
| [`docs/delegation.md`](docs/delegation.md) | Cross-harness delegation architecture, policy, notification contract, and UI |
| [`docs/delegation-probes.md`](docs/delegation-probes.md) | Empirical probe notes behind the delegation design |
| [`docs/workspaces.md`](docs/workspaces.md) | Single-repo vs. wrapper workspaces, session attribution, pull requests, and project settings |
| [`docs/roadmap.md`](docs/roadmap.md) | Milestone history and planned work |
| [`web/README.md`](web/README.md) | **Veil** design system workspace (`veil-tokens`, `veil-ui`, `architecture`) |
| [`AGENTS.md`](AGENTS.md) | Contributor & coding-agent constraints, conventions, and verification gates |

## Repository Layout

```text
eliv/
├── AGENTS.md                  # Canonical contributor & coding-agent guide (CLAUDE.md imports it)
├── Cargo.toml                 # Rust workspace
├── crates/
│   ├── eliv-core/             # Config, SQLite store & migrations, lock-free git probes, shared types
│   ├── eliv-providers/        # Harness providers (claude, agy, pi, shell): specs, hooks, transcripts
│   ├── eliv-pty/              # Cross-platform PTY lifecycle, DSR auto-reply & scrollback ring buffer
│   ├── eliv-delegate/         # Pure delegation run state machine, inbox bookkeeping & framing
│   ├── eliv-server/           # Axum HTTP/WS daemon, hook ingestion, drafts, delegation, preview & watcher
│   └── eliv-cli/              # Thin `eliv` binary (`serve`, `open`, `delegate`, `runs`, `hooks`, `doctor`, `hook`)
├── desktop/                   # Tauri v2 desktop wrapper (tray, single-instance, notifications, daemon lifecycle)
├── web/                       # Svelte 5 pnpm workspace (Veil design system + eliv-web)
├── docs/                      # Architecture, provider, API, usage, delegation & workspace docs
├── scripts/                   # Local development build/install helper
└── skills/eliv/SKILL.md       # Agent skill describing ELIV's CLI helpers
```

## License

Licensed under the [Apache License, Version 2.0](LICENSE). Bundled fonts in `web/packages/veil-tokens/src/fonts/` carry their respective SIL Open Font License (`OFL-*.txt`) notices.
