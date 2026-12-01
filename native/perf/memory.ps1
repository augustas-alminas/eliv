<#
.SYNOPSIS
  Memory of one app's whole process tree, without the daemon it shares with other clients.

.DESCRIPTION
  Walks the process tree from -RootPid (for the Tauri app, eliv-desktop.exe and its msedgewebview2.exe children) and
  sums three figures per process: private bytes (commit), working set, and private working set (Task Manager's
  "Memory" column). Subtrees rooted at a process named in -Exclude are skipped, so an `eliv` daemon the app spawned,
  and every PTY under it, never counts. Read-only: it starts and stops nothing.

.EXAMPLE
  pwsh native/perf/memory.ps1 -RootPid 51364
  pwsh native/perf/memory.ps1 -RootPid 51364 -Detail
  pwsh native/perf/memory.ps1 -RootPid 51364 -Json
#>
param(
  [Parameter(Mandatory)] [int] $RootPid,
  [string[]] $Exclude = @('eliv.exe'),
  [switch] $Detail,
  [switch] $Json
)

$ErrorActionPreference = 'Stop'

$all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name, CreationDate, CommandLine
$byPid = @{}
$children = @{}
foreach ($p in $all) {
  $byPid[[int]$p.ProcessId] = $p
  $parent = [int]$p.ParentProcessId
  if (-not $children.ContainsKey($parent)) { $children[$parent] = [System.Collections.Generic.List[int]]::new() }
  $children[$parent].Add([int]$p.ProcessId)
}
if (-not $byPid.ContainsKey($RootPid)) { throw "No process with id $RootPid" }

# Windows reuses process ids, so a child must have started after its parent to count as one.
$tree = [System.Collections.Generic.List[int]]::new()
$queue = [System.Collections.Generic.Queue[int]]::new()
$queue.Enqueue($RootPid)
while ($queue.Count -gt 0) {
  $id = $queue.Dequeue()
  $proc = $byPid[$id]
  if ($id -ne $RootPid -and $Exclude -contains $proc.Name) { continue }
  $tree.Add($id)
  if ($children.ContainsKey($id)) {
    foreach ($child in $children[$id]) {
      if ($byPid[$child].CreationDate -ge $proc.CreationDate) { $queue.Enqueue($child) }
    }
  }
}

$perf = @{}
Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property IDProcess, PrivateBytes, WorkingSet, WorkingSetPrivate |
  ForEach-Object { $perf[[int]$_.IDProcess] = $_ }

$rows = foreach ($id in $tree) {
  $counters = $perf[$id]
  if ($null -eq $counters) { continue } # exited between the two queries
  [pscustomobject]@{
    Pid          = $id
    Name         = $byPid[$id].Name
    Type         = if ($byPid[$id].CommandLine -match '--type=([\w-]+)') { $Matches[1] }
                   elseif ($byPid[$id].Name -eq 'msedgewebview2.exe') { 'browser' } else { 'app' }
    PrivateMB    = [math]::Round($counters.PrivateBytes / 1MB, 1)
    WorkingSetMB = [math]::Round($counters.WorkingSet / 1MB, 1)
    PrivateWsMB  = [math]::Round($counters.WorkingSetPrivate / 1MB, 1)
  }
}

$summary = [pscustomobject]@{
  RootPid      = $RootPid
  Root         = $byPid[$RootPid].Name
  Processes    = @($rows).Count
  PrivateMB    = [math]::Round(($rows | Measure-Object PrivateMB -Sum).Sum, 1)
  WorkingSetMB = [math]::Round(($rows | Measure-Object WorkingSetMB -Sum).Sum, 1)
  PrivateWsMB  = [math]::Round(($rows | Measure-Object PrivateWsMB -Sum).Sum, 1)
  At           = (Get-Date).ToString('o')
}

if ($Json) {
  $out = [ordered]@{ summary = $summary }
  if ($Detail) { $out.processes = @($rows) }
  $out | ConvertTo-Json -Depth 4 -Compress
} else {
  $summary | Format-List
  if ($Detail) { $rows | Sort-Object PrivateMB -Descending | Format-Table -AutoSize }
}
