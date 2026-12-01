# Security Policy

## Reporting a Vulnerability

Please report security issues privately using **GitHub Private Vulnerability Reporting** (the **Security → Advisories → Report a vulnerability** button on this repository).

Do not open a public GitHub issue for security vulnerabilities. Include reproduction steps, the affected component (daemon, PTY/providers, web preview, or desktop wrapper), and impact where possible.

## Security Boundaries

ELIV runs locally on the developer's machine and spawns user-configured CLI processes. Key design boundaries we enforce and treat as security bugs if broken:

- **Loopback & same-origin enforcement:** The HTTP/WS daemon binds to loopback by default and rejects requests whose `Host` or `Origin` does not match ELIV's own origin (`same_origin_only`).
- **Scoped preview access:** File preview endpoints validate paths after symlink canonicalization and restrict reads to registered project roots, active session working directories, or explicitly approved paths.
- **Sandboxed HTML previews:** HTML previews render inside `<iframe sandbox="allow-scripts">` (never `allow-same-origin`), and ELIV's own pages serve `Content-Security-Policy: frame-src 'none'`.
- **Safe command-line launches:** Prompt text is never interpolated through Windows `.cmd`/`.bat` batch shims (`is_batch_shim`) and never typed into a harness PTY.
- **Zero global harness config writes:** ELIV never modifies `~/.claude/*`, `~/.gemini/*`, or `~/.pi/*`.

## Release Verification & Integrity

`0.x` Windows releases (`ELIV_x.y.z_x64-setup.exe`, `eliv.exe`, and `eliv-desktop.exe`) are currently unsigned open-source builds produced directly by `.github/workflows/release.yml` on GitHub-hosted runners. Because they do not yet carry an Authenticode certificate, Windows SmartScreen may show an **Unknown publisher** prompt on first run (**More info → Run anyway**).

You can independently verify any release binary before running it:

- **GitHub SLSA Build Provenance Attestations:** Tagged releases publish Sigstore/OIDC build provenance attestations for the NSIS installer, the standalone CLI zip, `eliv.exe`, and `eliv-desktop.exe`:
  ```sh
  gh attestation verify ELIV_x.y.z_x64-setup.exe -R augustas-alminas/eliv
  gh attestation verify eliv-vX.Y.Z-x86_64-pc-windows-msvc.zip -R augustas-alminas/eliv
  ```
- **SHA-256 Checksums (`SHA256SUMS.txt`):** Every GitHub Release attaches `SHA256SUMS.txt` for the installer and standalone CLI archive:
  ```powershell
  Get-FileHash -Algorithm SHA256 ELIV_x.y.z_x64-setup.exe
  ```
- **Ed25519 Signed Auto-Updates:** `eliv-desktop` verifies every update download against the Ed25519 public key pinned in `desktop/tauri.conf.json` before stopping the managed daemon or launching the installer.
- **Build from Source & False Positives:** You can also build directly from source (see [`README.md`](README.md#build-from-source)). If Windows Defender or another scanner flags a release artifact, please open a GitHub issue with the release tag, SHA-256 hash, and detection name.
