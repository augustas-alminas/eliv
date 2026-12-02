# Desktop Wrapper Guidelines

Applies to `desktop/` (`eliv-desktop`, Tauri v2).

## Workspace & Build

- `desktop/` is excluded from the root Cargo workspace (`cargo test --manifest-path desktop/Cargo.toml`, `cargo clippy --manifest-path desktop/Cargo.toml --all-targets -- -D warnings`, `cargo build --manifest-path desktop/Cargo.toml`).
- Keep `eliv` and `eliv-desktop` as sibling binaries (`eliv hook` requires a console-subsystem binary on Windows).

## Security & Platform Invariants

- **Remote-origin boundary:** The main WebView navigates to the local daemon URL (`http://127.0.0.1:<port>`). Never grant broad static capabilities to arbitrary remote URLs; scope custom Tauri commands (`check_update`, `download_update`, `apply_update`) at runtime to the exact `daemon_origin` and `main` window label, never expose raw `updater:default` permissions to the remote origin, and gate native `WindowEvent::DragDrop` forwarding (`file_drop.rs` → `eliv:file-drop`) to the exact `daemon_origin`.
- **Release bundling & sidecar:** Keep `externalBin: ["binaries/eliv"]`, `createUpdaterArtifacts: true`, and NSIS `template`/`installerHooks` in `desktop/tauri.release.conf.json` (merged during installer builds via `--config tauri.release.conf.json`) so plain `cargo test` / `cargo build` work without staging a sidecar first.
- **Daemon working directory:** Always spawn the sibling `eliv serve` with `current_dir` set to `data_dir` so installed builds never accidentally pick up a repo's `web/apps/eliv-web/dist`.
- **Clean daemon teardown:** Shut down an owned daemon via `POST /api/internal/shutdown` (with the per-launch `ELIV_SHUTDOWN_TOKEN`) before exiting or handing off to the NSIS updater (only after the update download and signature check succeed); refuse installation if an externally started `eliv serve` holds the port.
- **Windows notifications & titlebar:** Register the per-user AUMID (`HKCU\Software\Classes\AppUserModelId\io.github.augustas-alminas.eliv`) for release binaries so native Windows toasts display under "ELIV". Keep `onmousedown` (not `PointerEvent.detail`) for titlebar drag + double-click maximize on WebView2.
