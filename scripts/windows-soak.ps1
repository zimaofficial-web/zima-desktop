# Windows long run (nightly CI): starts a debug Zima on a fresh profile and keeps it running for hours, moving the
# mouse over the dock and away every minute. Every 10 minutes Zima writes its diagnostics (ZIMA_PROBE_DOCK and
# ZIMA_PROBE_AT) and this script screenshots the screen and records the memory Zima and its web views use.
# Fails when Zima quits or crashes, the dock is hidden or empty, a page had to be reloaded or a worker restarted
# (they recover, but each one is a bug to find), or memory keeps growing.
# Usage: pwsh scripts/windows-soak.ps1 <zima.exe> <output folder> [minutes]
param([string]$Exe, [string]$Out, [int]$Minutes = 180)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing

function Shot([string]$name) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
  $bmp.Save((Join-Path $Out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
}

# Zima plus every web view process it started (the dock page runs in msedgewebview2.exe children).
function MemoryMB([int]$ZimaPid) {
  $all = Get-CimInstance Win32_Process
  $ids = [System.Collections.Generic.HashSet[int]]::new()
  [void]$ids.Add($ZimaPid)
  do {
    $added = $false
    foreach ($p in $all) {
      if ($ids.Contains([int]$p.ParentProcessId) -and $ids.Add([int]$p.ProcessId)) { $added = $true }
    }
  } while ($added)
  $sum = 0
  foreach ($id in $ids) { $proc = Get-Process -Id $id -ErrorAction SilentlyContinue; if ($proc) { $sum += $proc.WorkingSet64 } }
  [math]::Round($sum / 1MB)
}

$every = 600
$checks = @(); for ($t = $every; $t -le $Minutes * 60; $t += $every) { $checks += $t }
$env:ZIMA_PROBE_DOCK = (Resolve-Path $Out).Path
# The last time listed is when Zima quits: well after the last check, whose mouse loop runs past it.
$env:ZIMA_PROBE_AT = ($checks + @($Minutes * 60 + 300)) -join ","
$p = Start-Process -FilePath $Exe -PassThru
$t0 = Get-Date
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$memory = @()
$died = $null
foreach ($at in $checks) {
  # Until the next check: over the dock (bottom centre) and away again, once a minute.
  while (((Get-Date) - $t0).TotalSeconds -lt $at + 15) {
    if ($p.HasExited) { break }
    [System.Windows.Forms.Cursor]::Position = [System.Drawing.Point]::new([int]($screen.Width / 2), $screen.Bottom - 20)
    Start-Sleep -Seconds 3
    [System.Windows.Forms.Cursor]::Position = [System.Drawing.Point]::new([int]($screen.Width / 2), [int]($screen.Height / 2))
    Start-Sleep -Seconds 57
  }
  if ($p.HasExited) { $died = "Zima ended after $([int](((Get-Date) - $t0).TotalMinutes)) min (exit code $($p.ExitCode))"; break }
  Shot ("shot-{0:000}min" -f ($at / 60))
  $mb = MemoryMB $p.Id
  $memory += [pscustomobject]@{ minute = $at / 60; mb = $mb }
  Write-Host ("{0,4} min: running, {1} MB" -f ($at / 60), $mb)
}
$memory | Export-Csv (Join-Path $Out "memory.csv") -NoTypeInformation
if (-not $p.HasExited) { if (-not $p.WaitForExit(360000)) { $p.Kill() } }

$fail = @()
if ($died) { $fail += $died }
$problems = @{}
foreach ($at in $checks) {
  $file = Join-Path $Out "diag-${at}s.json"
  if (-not (Test-Path $file)) { if (-not $died) { $fail += "$($at / 60) min: no diagnostics written" }; continue }
  $d = Get-Content $file -Raw | ConvertFrom-Json
  $dock = $d.state.windows | Where-Object { $_.label -eq "dock" }
  if (-not $dock) { $fail += "$($at / 60) min: no dock window"; continue }
  if (-not $dock.visible -or $dock.cloaked -ne 0) { $fail += "$($at / 60) min: dock hidden (visible=$($dock.visible), cloaked=$($dock.cloaked))" }
  if (-not $dock.hitTest.rectsCss -or $dock.hitTest.rectsCss.Count -eq 0) { $fail += "$($at / 60) min: the dock page reported no bar" }
  foreach ($e in $d.recentErrors) {
    if ($e.source -in "watchdog", "worker") { $problems["$($e.source): $($e.message)"] = $true }
  }
}
$problems.Keys | ForEach-Object { $fail += "recovered, but should not happen: $_" }

# Memory: compared with 20 minutes in (start-up caches filled), it may not grow by more than half and 200 MB.
if ($memory.Count -ge 3) {
  $base = $memory[1].mb; $last = $memory[-1].mb
  Write-Host "memory: $base MB at $($memory[1].minute) min, $last MB at $($memory[-1].minute) min"
  if ($last -gt $base * 1.5 -and $last - $base -gt 200) { $fail += "memory grew from $base MB to $last MB" }
}

$fail | ForEach-Object { Write-Host "FAIL $_" }
if ($fail.Count -gt 0) { exit 1 }
Write-Host "long run: Zima ran $Minutes min with the dock whole and memory steady"
