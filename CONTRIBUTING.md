# Contributing to ELIV

Thanks for your interest in contributing to **ELIV (Execution Layer & Interactive View)**.

## Prerequisites

- **Rust** (stable toolchain, edition 2024)
- **Node.js** 22+ and **pnpm** (pinned via Corepack in `web/package.json`; run `cd web` before `pnpm` so Corepack selects the workspace version)
- On Windows for the desktop wrapper: WebView2 runtime (built into Windows 10/11) and MSVC build tools

## Local Setup

```sh
pnpm --dir web install
pnpm --dir web run build
cargo build --bin eliv
```

For frontend hot-reload during development, run `cargo run --bin eliv -- serve` in one terminal and `pnpm --dir web --filter eliv-web run dev` in another (Vite proxies `/api/*` and `/ws/*` to `127.0.0.1:7420`).

## Constraints & Architecture

Read [`AGENTS.md`](AGENTS.md) before making changes — it lists ELIV's non-negotiable constraints (first-party CLI binaries only, zero global harness config edits, preview security boundaries, large-repo safety) and links to the relevant design docs under [`docs/`](docs/).

## Commit Format

Use Conventional Commits:

```text
<type>(<scope>): <imperative summary>
```

- **Types:** `feat`, `fix`, `refactor`, `docs`, `test`, `chore`, `ci`
- **Scopes:** `core`, `providers`, `pty`, `delegate`, `server`, `cli`, `desktop`, `ui`, `veil`, `docs`, `ci`, `repo`
- Keep summaries lowercase, ≤72 characters, with no trailing period.

## Verification Gates

Pull requests must pass all checks with zero errors and zero warnings:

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
