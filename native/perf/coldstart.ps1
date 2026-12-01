<#
.SYNOPSIS
  Cold start: process spawn to window, to data on screen, plus any launch flash. Median and p95 over -Runs.

.DESCRIPTION
  Needs the env daemon running (env.ps1 start). Each run launches the app against it, watches screen pixels
  (Perf.cs ColdStart), then stops that app by process id and waits for its whole tree to exit. Run 0 is a warm-up and
  is reported apart. "Data on screen" means session rows painted in the rail: ink in a fixed DIP region of the
  client area (-DataRegion x,y,w,h), the same spot in either app. The window is made topmost so it can be sampled;
  nothing is typed or clicked.

.EXAMPLE
  pwsh native/perf/coldstart.ps1 -App tauri -Runs 10
  pwsh native/perf/coldstart.ps1 -App tauri -Runs 1 -Snapshots
#>
param(
  [ValidateSet('tauri', 'native')] [string] $App = 'tauri',
  [int] $Runs = 10,
  [string] $Exe,
  [int[]] $DataRegion = @(24, 96, 190, 300),
  [double] $InkThreshold = 0.02,
  [switch] $Snapshots,
  [int] $Port = 7499
)

$ErrorActionPreference = 'Stop'
Add-Type -Path (Join-Path $PSScriptRoot 'Perf.cs')
$envDir = Join-Path $PSScriptRoot 'env'
try { Invoke-RestMethod "http://127.0.0.1:$Port/api/health" -TimeoutSec 2 | Out-Null } catch { throw "No env daemon on port ${Port}; run env.ps1 start" }

if (-not $Exe) {
  $Exe = switch ($App) {
    'tauri' { Join-Path $PSScriptRoot 'target-desktop\release\eliv-desktop.exe' }
    'native' { Join-Path $PSScriptRoot '..\target\release\eliv-native.exe' }
  }
}
$Exe = (Resolve-Path $Exe).Path
$appArgs = "--config `"$envDir\config.toml`" --data-dir `"$envDir\data`" --port $Port"

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$resultsDir = Join-Path $PSScriptRoot 'results'
New-Item -ItemType Directory -Force $resultsDir | Out-Null
$out = Join-Path $resultsDir "$stamp-coldstart-$App.jsonl"
$snapRoot = if ($Snapshots) { Join-Path $envDir "snapshots-$stamp" } else { $null }

function Stop-AppTree([int] $id) {
  $proc = Get-CimInstance Win32_Process -Filter "ProcessId=$id"
  if ($proc -and $proc.ExecutablePath -ne $Exe) { throw "Process $id is not $Exe; not stopping it" }
  if ($proc) { Stop-Process -Id $id -Force }
  $deadline = (Get-Date).AddSeconds(10)
  do {
    Start-Sleep -Milliseconds 200
    $left = @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object CommandLine -like '*io.github.augustas-alminas.eliv.perf*')
  } while ($left.Count -and (Get-Date) -lt $deadline)
}

$rows = foreach ($run in 0..$Runs) {
  $snapDir = $null
  if ($snapRoot) { $snapDir = Join-Path $snapRoot "run-$run"; New-Item -ItemType Directory -Force $snapDir | Out-Null }
  $json = [ElivPerf.Probe]::ColdStart($Exe, $appArgs, 20000, $DataRegion[0], $DataRegion[1], $DataRegion[2],
    $DataRegion[3], $InkThreshold, $snapDir)
  $r = $json | ConvertFrom-Json
  Stop-AppTree $r.pid
  Start-Sleep -Seconds 2
  $row = [ordered]@{ app = $App; run = $run; warmup = ($run -eq 0); window_ms = $r.window_ms; data_ms = $r.data_ms
    frames = $r.frames; display = $r.display; samples = $r.samples; sample_gap_ms = $r.sample_gap_ms }
  ($row | ConvertTo-Json -Compress -Depth 5) | Add-Content $out
  [pscustomobject]$row
}

function Get-Quantile([double[]] $values, [double] $q) {
  $sorted = $values | Sort-Object
  if (-not $sorted) { return $null }
  $sorted[[math]::Min($sorted.Count - 1, [math]::Ceiling($q * $sorted.Count) - 1)]
}
$measured = @($rows | Where-Object { -not $_.warmup })
$data = @($measured | Where-Object data_ms -ne $null | ForEach-Object data_ms)
$win = @($measured | Where-Object window_ms -ne $null | ForEach-Object window_ms)
$flashes = @($rows | ForEach-Object { $_.frames | Where-Object frame -ne 'themed' } )
[pscustomobject]@{
  App            = $App
  Runs           = $measured.Count
  WarmupDataMs   = $rows[0].data_ms
  WindowMedianMs = Get-Quantile $win 0.5
  DataMedianMs   = Get-Quantile $data 0.5
  DataP95Ms      = Get-Quantile $data 0.95
  Missed         = $measured.Count - $data.Count
  SampleGapMs    = Get-Quantile @($rows | ForEach-Object sample_gap_ms) 0.5
  FlashFrames    = ($flashes | ForEach-Object { "$($_.frame)@$($_.at_ms)" }) -join ' '
  Display        = ($rows[0].display | ConvertTo-Json -Compress)
  Results        = $out
} | Format-List
if ($snapRoot) { "snapshots: $snapRoot" }
