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
