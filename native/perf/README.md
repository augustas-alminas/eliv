# Native measurements

Tools for measuring the Tauri build and the native GPUI app the same way, against the same throwaway daemon and the
same synthetic dataset.

## Safety rules

- **Your everyday ELIV is never touched.** Its desktop app owns its daemon on port 7420: quitting it would end every
  session. The tools use port 7499 and refuse 7420.
- **Only our own processes are stopped,** checked by process id and executable path or command line, never by name.
- **The Tauri build under test is a separate app.** `target-desktop/` holds a release build with identifier
  `io.github.augustas-alminas.eliv.perf`, so it gets its own single-instance lock and WebView2 profile
  (`%LOCALAPPDATA%\io.github.augustas-alminas.eliv.perf`). Build it with:

  ```powershell
  $env:TAURI_CONFIG = '{"identifier":"io.github.augustas-alminas.eliv.perf"}'
  $env:CARGO_TARGET_DIR = "$PWD\native\perf\target-desktop"
  cargo build --release --manifest-path desktop/Cargo.toml
  ```

- **Keys only reach the window under test.** The latency test stops the moment any other window comes to the
  foreground.

## Tools

| File | What it does |
| --- | --- |
| `env.ps1` | The throwaway daemon: `init` (config, migrate, seed), `start`, `stop`, `live` (live `shell` or `echo` sessions), `reset` |
| `seed.py` | 6 made-up projects and 500 sessions, the same rows for every seed |
| `memory.ps1` | Private bytes, working set and private working set over an app's process tree, daemon excluded. Read-only |
| `coldstart.ps1`, `Perf.cs` | Cold start from screen pixels (GDI). **Prototype:** see below |
| `echo.ps1` | Echoes keys with the cursor hidden, for latency tests in any terminal |

## Findings that shaped the tools

- **GDI screen reads cost ~8 ms each** on this machine, whatever the size (a DWM readback), and ~17 ms for a whole
  1360×880 window. Fine for cold start at ~17 ms resolution; too coarse for keypress latency, where the aim is one
  refresh (8.3 ms at 120 Hz).
- **A window is "visible" before its first frame is composed,** so pixels sampled then show whatever is behind it.
  With a dark ELIV behind, that reads as data on screen. Sampling needs a known backdrop behind the window under test.
- **Next:** a Rust probe on DXGI desktop duplication, with a magenta backdrop: every composed frame with its present
  time, for cold start, launch flash, latency, live resize and monitor moves.

## Results

`results/` holds one JSON line per run. Only runs on a quiet machine should be kept, with the Tauri build and the
native app measured back to back.
