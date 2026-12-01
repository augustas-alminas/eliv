# Echoes each key with the cursor hidden, so the only pixels a keypress changes are its own glyph. latency.ps1 types
# into a terminal running this; the same script runs in the Tauri build, the native spike and Windows Terminal.
# Clears its line every 60 keys; Escape quits.
$e = [char]27
[Console]::Write("$e[?25l$e[2J$e[H")
$n = 0
while ($true) {
  $key = [Console]::ReadKey($true)
  if ($key.Key -eq [ConsoleKey]::Escape) { break }
  [Console]::Write($key.KeyChar)
  $n++
  if ($n -ge 60) { [Console]::Write("`r$e[K"); $n = 0 }
}
[Console]::Write("$e[?25h")
