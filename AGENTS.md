# AGENTS.md

Guide for contributors and coding agents working in `eliv` (**ELIV — Execution Layer & Interactive View**).

## Hard Constraints (Non-Negotiable)

1. **Official first-party CLI binaries only.** Always spawn official `claude`, `agy`, and `pi` binaries directly. Never extract, replay, or proxy consumer OAuth tokens into third-party API loops, and never wrap consumer subscriptions through third-party ACP shims.
2. **Zero global harness config edits.** Never write to `~/.claude/*`, `~/.gemini/*`, or `~/.pi/*`.
   - `claude` and `pi` use ephemeral hooks inside ELIV's own `data_dir` (`--settings` / `--extension`).
   - `agy` uses explicit per-project opt-in (`.agents/hooks.json`, merging only the `"eliv"` key and adding local `.git/info/exclude` entries for untracked files).
   - Never pass a theme-name string to Pi's `ctx.ui.setTheme(string)` (that writes `~/.pi/agent/settings.json`); pass an in-memory `Theme` instance only.
   - Never auto-answer a harness trust or permission prompt (accepting workspace trust writes global harness config); surface it to the user via the `Waiting` strip instead.
3. **Zero MCP bloat.** Agent helpers (`eliv open`, `eliv delegate`, `eliv runs`) are plain CLI commands documented in [`skills/eliv/SKILL.md`](skills/eliv/SKILL.md).
4. **No machine-specific paths in git.** Profile settings, custom `CLAUDE_CONFIG_DIR` paths, and registered projects belong only in local SQLite / `config.toml`, never in git. Keep personal scratch notes under `.local/` (git-ignored).
5. **Large-repo safety.** Target repositories may contain tens of thousands of files:
   - Never run blocking `git` commands inline on HTTP/hook handlers; always dispatch deduplicated async probes with `--no-optional-locks`.
   - Never create recursive directory watchers; `FileWatcher` watches only non-recursive parent directories of actively previewed files with zero-syscall sibling filtering.
6. **Preview & daemon security boundary.**
   - Never add `allow-same-origin` to the HTML preview `<iframe sandbox="allow-scripts">`.
   - Keep `Content-Security-Policy: frame-src 'none'` on ELIV's own pages and keep the daemon restricted to its own origin and host (`same_origin_only`).
   - Always validate preview file paths after symlink canonicalization.
7. **Never drive a harness by typing into its PTY.** Delegated children and sessions started from a draft get their first prompt via official launch arguments or the provider's own extension, and later messages via official hook/extension channels; ELIV never pushes updates into a parent session (see [`docs/delegation.md`](docs/delegation.md)). Free text is never an argument to a `.cmd`/`.bat` shim ([`docs/providers.md`](docs/providers.md) §1.1).
8. **Delegation target policy (ToS-safe defaults).** `pi` (BYOK/API-key) allows delegation by default; `claude` requires explicit per-profile opt-in (`allow_delegation = true` in Settings → Profiles, recommended with an `ANTHROPIC_API_KEY` profile); `agy` is disabled as a delegation target (`supports_delegation = false`, kept first-class as an interactive terminal and parent session); `shell` is never a delegation target.

## Workspace Layout

- `crates/eliv-core` — Domain types, `config.toml`, SQLite store & migrations, lock-free git probes.
- `crates/eliv-providers` — Per-provider implementations (`claude`, `agy`, `pi`, `shell`): specs, hooks, transcripts.
- `crates/eliv-pty` — Cross-platform `portable-pty` lifecycle, unattached DSR auto-reply, 64 KiB reader, bounded ring buffer.
- `crates/eliv-delegate` — Delegation run state machine, request/reply sequencing, inbox bookkeeping, preamble & reply truncation.
- `crates/eliv-server` — Axum HTTP/WS daemon, hook ingestion, session drafts, delegation coordinator, LRU transcript cache, scoped preview API, `notify` watcher.
- `crates/eliv-cli` — Thin `eliv` binary (synchronous Tokio-free `eliv hook` path, `delegate`, `runs`).
- `desktop/` — Tauri v2 desktop wrapper (excluded from the root Cargo workspace; see [`desktop/AGENTS.md`](desktop/AGENTS.md)).
- `native/` — Experimental GPUI native client workspace (`eliv-native`, `veil-ui`, `guardrails`, plus `perf/` measurement scripts; excluded from the root Cargo workspace, Rust `1.100.0`).
- `web/` — Svelte 5 pnpm workspace: **Veil** design system (`veil-tokens`, `veil-ui`, `architecture`) and `eliv-web` (see [`web/AGENTS.md`](web/AGENTS.md)).

## Documentation Map

Read only the doc relevant to your task:

- [`docs/architecture.md`](docs/architecture.md) — System design, crate/web boundaries, SQLite schema, security & performance invariants.
- [`docs/providers.md`](docs/providers.md) — `HarnessProvider` trait, launch prompts, hook mappings, transcript parsers, and Windows ConPTY / Pi quirks (read before touching PTY, terminal, or provider code).
- [`docs/api.md`](docs/api.md) — HTTP REST & WebSocket API contracts (`/api/*`, `/ws/events`, `/ws/pty/:id`).
- [`docs/usage.md`](docs/usage.md) — `config.toml` schema, `eliv` CLI reference, shortcuts, and troubleshooting.
- [`docs/delegation.md`](docs/delegation.md) — Delegated children as interactive PTY sessions, ToS-safe target policy, notification contract, parent → child messages, CLI/API/schema design.
- [`docs/delegation-probes.md`](docs/delegation-probes.md) — Empirical evidence for the delegation design.
- [`docs/workspaces.md`](docs/workspaces.md) — Wrapper vs single-repo workspaces, session attribution, pull requests, per-project settings, and the Projects screen.
- [`web/README.md`](web/README.md) — Veil design system workspace (`veil-tokens`, `veil-ui`, `architecture` rules).

## Code & Architecture Rules

- **Rust:** Avoid `unwrap()` on untrusted or external input; keep HTTP/hook handlers non-blocking; keep Rust unit tests free of long-lived real PTY child processes (Windows ConPTY teardown under MSYS/Git Bash can hang panicking tests); test against temporary `--data-dir` / `--config`, never the user's live database.
- **Web & Veil:** Follow [`web/AGENTS.md`](web/AGENTS.md) (`--vl-*` tokens only, reduced-motion media query on every transition/animation, `max-lines <= 400`, `max-lines-per-function <= 50`, no cross-surface imports, no case-colliding `Foo.svelte` / `foo.svelte.ts`).
- **Desktop:** Follow [`desktop/AGENTS.md`](desktop/AGENTS.md) (Tauri v2 remote-origin capability boundaries, sibling `eliv` sidecar, Windows AUMID/toast rules).

## Git & Commit Rules

- **Conventional Commits:** `<type>(<scope>): <imperative summary>`
  - Types: `feat`, `fix`, `refactor`, `docs`, `test`, `chore`, `ci`
  - Scopes: `core`, `providers`, `pty`, `delegate`, `server`, `cli`, `desktop`, `native`, `ui`, `veil`, `docs`, `ci`, `repo`
  - Lowercase summary, no trailing period, ≤72 characters; body explains *why* for non-obvious changes.
- **Safety:** Never `git push`, `git reset --hard`, or amend/rewrite published commits without explicit user approval. Never commit temporary artifacts, screenshots, or `.local/` files.

## Verification Gates

Run all relevant gates after code changes — green means zero errors and zero warnings:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --bin eliv
cargo test --manifest-path desktop/Cargo.toml
cargo clippy --manifest-path desktop/Cargo.toml --all-targets -- -D warnings
cargo build --manifest-path desktop/Cargo.toml
pnpm --dir web run fmt
pnpm --dir web run gate
```

For changes under `native/`, run the native workspace gate from `native/` (zero errors and zero warnings):

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo build
cargo test
```
