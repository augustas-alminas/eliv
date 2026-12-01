<#
.SYNOPSIS
  A throwaway ELIV daemon for measurements, isolated from the everyday one.

.DESCRIPTION
  Everything lives in native/perf/env/: its own config.toml, data directory, made-up project folders and log. The
  daemon listens on port 7499, never 7420, and this script only ever stops the process it started, checked by id and
  command line. Your everyday ELIV, its daemon and its sessions are never touched.

  init   Write the env, migrate its database, seed made-up projects and sessions (seed.py).
  start  Start the env daemon (debug logging for PTY lag resyncs) and wait until healthy.
  stop   Stop the env daemon: graceful shutdown first, then only the recorded process.
  live   Start -Count live sessions of -Kind `shell` (prints a few thousand lines) or `echo` (echo.ps1, for latency).
  reset  Stop the daemon and delete the env.

.EXAMPLE
  pwsh native/perf/env.ps1 init
  pwsh native/perf/env.ps1 start
  pwsh native/perf/env.ps1 live -Count 10
  pwsh native/perf/env.ps1 stop
#>
param(
  [Parameter(Mandatory, Position = 0)] [ValidateSet('init', 'start', 'stop', 'live', 'reset')] [string] $Command,
  [int] $Sessions = 500,
  [int] $Count = 10,
  [ValidateSet('shell', 'echo')] [string] $Kind = 'shell',
  [ValidateSet('dom', 'webgl')] [string] $Renderer = 'dom',
  [string] $ElivBin = (Join-Path $env:LOCALAPPDATA 'Programs\ELIV\eliv.exe'),
  [int] $Port = 7499
)

$ErrorActionPreference = 'Stop'
$Env = Join-Path $PSScriptRoot 'env'
$Data = Join-Path $Env 'data'
$Config = Join-Path $Env 'config.toml'
$State = Join-Path $Env 'daemon.json'
$Busy = Join-Path $Env 'busy.ps1'
$Base = "http://127.0.0.1:$Port"

if ($Port -eq 7420) { throw 'Port 7420 is the everyday daemon; the env must use another port' }

function Test-Healthy {
  try { Invoke-RestMethod "$Base/api/health" -TimeoutSec 1 | Out-Null; $true } catch { $false }
}

function Write-Env {
  New-Item -ItemType Directory -Force $Data, (Join-Path $Env 'projects') | Out-Null
  @'
# Output in the shape agents produce: coloured status lines, paths, a table, then an interactive prompt.
$colours = 31, 32, 33, 34, 35, 36, 90
foreach ($i in 1..3000) {
  $c = $colours[$i % $colours.Count]
  "`e[${c}m●`e[0m step $i  `e[2msrc/module_$($i % 97)/file_$($i % 13).rs:$($i % 400)`e[0m  lorem ipsum dolor sit amet, consectetur"
  if ($i % 250 -eq 0) { Get-ChildItem $env:WINDIR -File | Select-Object -First 12 Name, Length | Format-Table | Out-String }
}
'@ | Set-Content -Encoding utf8 $Busy

  @"
version = 1

[server]
host = "127.0.0.1"
port = $Port

[terminal]
scrollback_bytes = 262144
"@ | Set-Content -Encoding utf8 $Config
}

function Configure-Env {
  $prefs = @{
    theme                 = 'dark'
    register              = 'current'
    font_family           = 'Cascadia Mono'
    font_size             = 14
    line_height           = 1.0
    renderer              = $Renderer
    auto_download_updates = $false
    cache_warnings        = @{ claude = @{ warn_after_mins = 0; expire_after_mins = 0; notify = $false } }
  } | ConvertTo-Json -Depth 4
  Invoke-RestMethod "$Base/api/preferences" -Method Patch -ContentType 'application/json' -Body $prefs | Out-Null

  $existing = @((Invoke-RestMethod "$Base/api/profiles") | ForEach-Object name)
  $echoScript = Join-Path $PSScriptRoot 'echo.ps1'
  $profiles = @(
    @{ name = 'claude'; harness = 'claude'; label = 'Claude'; binary = 'claude'; interactive_args = @() },
    @{ name = 'pi'; harness = 'pi'; label = 'Pi'; binary = 'pi'; interactive_args = @() },
    @{ name = 'agy'; harness = 'agy'; label = 'Antigravity'; binary = 'agy'; interactive_args = @() },
    @{ name = 'shell'; harness = 'shell'; label = 'Shell'; binary = 'pwsh'; interactive_args = @('-NoLogo', '-NoExit', '-File', $Busy) },
    @{ name = 'echo'; harness = 'shell'; label = 'Echo'; binary = 'pwsh'; interactive_args = @('-NoLogo', '-NoProfile', '-File', $echoScript) }
  )
  foreach ($p in $profiles) {
    if ($existing -contains $p.name) {
      $patch = @{ label = $p.label; binary = $p.binary; interactive_args = $p.interactive_args } | ConvertTo-Json -Depth 3
      Invoke-RestMethod "$Base/api/profiles/$($p.name)" -Method Patch -ContentType 'application/json' -Body $patch | Out-Null
    } else {
      $create = $p | ConvertTo-Json -Depth 3
      Invoke-RestMethod "$Base/api/profiles" -Method Post -ContentType 'application/json' -Body $create | Out-Null
    }
  }
}

function Start-Daemon {
  if (Test-Healthy) { throw "Something already answers on port $Port" }
  if (-not (Test-Path $ElivBin)) { throw "No eliv binary at $ElivBin" }
  $token = [guid]::NewGuid().ToString('N')
  $log = Join-Path $Env 'daemon.log'
  $env:ELIV_SHUTDOWN_TOKEN = $token
  $env:RUST_LOG = 'info,eliv_server=debug'
  $proc = Start-Process -FilePath $ElivBin -PassThru -WindowStyle Hidden `
    -ArgumentList @('--config', $Config, '--data-dir', $Data, 'serve', '--host', '127.0.0.1', '--port', "$Port") `
    -RedirectStandardOutput $log -RedirectStandardError (Join-Path $Env 'daemon.err.log')
  Remove-Item Env:ELIV_SHUTDOWN_TOKEN, Env:RUST_LOG
  @{ pid = $proc.Id; token = $token; started = (Get-Date).ToString('o') } | ConvertTo-Json | Set-Content $State
  $deadline = (Get-Date).AddSeconds(15)
  while (-not (Test-Healthy)) {
    if ($proc.HasExited) { throw "The env daemon exited ($($proc.ExitCode)); see $log" }
    if ((Get-Date) -gt $deadline) { throw "The env daemon did not become healthy; see $log" }
    Start-Sleep -Milliseconds 100
  }
  "env daemon $($proc.Id) healthy on $Base"
}

function Stop-Daemon {
  if (-not (Test-Path $State)) { 'no env daemon recorded'; return }
  $info = Get-Content $State -Raw | ConvertFrom-Json
  try {
    Invoke-RestMethod "$Base/api/internal/shutdown" -Method Post -ContentType 'application/json' `
      -Body (@{ token = $info.token } | ConvertTo-Json) -TimeoutSec 3 | Out-Null
  } catch { }
  $deadline = (Get-Date).AddSeconds(5)
  while ((Get-Process -Id $info.pid -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 100
  }
  $proc = Get-CimInstance Win32_Process -Filter "ProcessId=$($info.pid)"
  if ($proc) {
    # Only ever the process this script started: same id and our own data directory on its command line.
    if ($proc.CommandLine -notlike "*$Data*") { throw "Process $($info.pid) is not the env daemon; not stopping it" }
    Stop-Process -Id $info.pid -Force
  }
  Remove-Item $State
  "env daemon $($info.pid) stopped"
}

switch ($Command) {
  'init' {
    if (Test-Path (Join-Path $Data 'eliv.db')) { throw "The env already exists; run reset first" }
    Write-Env
    Start-Daemon
    try {
      Configure-Env
    } finally {
      Stop-Daemon
    }
    & py -I (Join-Path $PSScriptRoot 'seed.py') $Env --sessions $Sessions
    if ($LASTEXITCODE) { throw 'seeding failed' }
  }
  'start' { Start-Daemon }
  'stop' { Stop-Daemon }
  'live' {
    $boot = Invoke-RestMethod "$Base/api/bootstrap"
    $project = $boot.projects | Where-Object name -eq 'eliv' | Select-Object -First 1
    if (-not $project) { $project = $boot.projects | Select-Object -First 1 }
    foreach ($i in 1..$Count) {
      $title = "Live $Kind $i"
      $body = @{ project_id = $project.id; profile = $Kind; title = $title; cols = 120; rows = 36 } | ConvertTo-Json
      $s = Invoke-RestMethod "$Base/api/sessions" -Method Post -ContentType 'application/json' -Body $body
      "$($s.id ?? $s.session.id)  $title"
    }
  }
  'reset' {
    Stop-Daemon
    if (Test-Path $Env) { Remove-Item -Recurse -Force $Env }
    'env removed'
  }
}
