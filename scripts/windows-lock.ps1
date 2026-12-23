# Lock screen test (CI): starts a debug Zima that shows its lock screen after 20 s (ZIMA_PROBE_LOCK), with locking only
# written to exit.log (ZIMA_POWER_DRY_RUN: a really locked runner could not go on). The page must cover the screen, stay
# until it is touched, then ask Windows to lock exactly once and go. Run four times: a key, another window in front,
# a key again, and a key on a page with no code in it ("dead"): one that never loads must not trap anyone.
# Before those, Ctrl+Alt+L, held for a second and a half: it opens the page, and letting go of it is not a touch.
# Usage: pwsh scripts/windows-lock.ps1 <zima.exe> <output folder>
param([string]$Exe, [string]$Out)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Zima -Name Lk -MemberDefinition '[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, int[] r); [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);'
function Shot([string]$name) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
  $bmp.Save((Join-Path $Out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
}
# The page is in front: a window of Zima's as big as the screen.
function PageUp($id) {
  $h = [Zima.Lk]::GetForegroundWindow(); $r = New-Object int[] 4; $owner = [uint32]0
  [void][Zima.Lk]::GetWindowThreadProcessId($h, [ref]$owner)
  $s = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  return ([Zima.Lk]::GetWindowRect($h, $r) -and $owner -eq $id -and ($r[2] - $r[0]) -ge $s.Width -and ($r[3] - $r[1]) -ge $s.Height)
}
$log = Join-Path $env:APPDATA "zima\exit.log"
function Locks { if (Test-Path $log) { @(Select-String -Path $log -Pattern "dry run\): Lock").Count } else { 0 } }
$env:ZIMA_PROBE_LOCK = "1"; $env:ZIMA_POWER_DRY_RUN = "1"
Remove-Item Env:ZIMA_PROBE_DOCK, Env:ZIMA_PROBE_TASKBAR -ErrorAction SilentlyContinue
$fail = @()
# A wallpaper of one plain colour, 4K like a real one: the lock screen has to be made of it.
Add-Type -Namespace Zima -Name Wl -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SystemParametersInfoW")] public static extern bool SetWall(uint a, uint n, string p, uint f);'
$wall = Join-Path $env:TEMP "lock-wall.jpg"
$b = New-Object System.Drawing.Bitmap 3840, 2160; $g = [System.Drawing.Graphics]::FromImage($b); $g.Clear([System.Drawing.Color]::FromArgb(0, 60, 220))
$b.Save($wall, [System.Drawing.Imaging.ImageFormat]::Jpeg); $g.Dispose(); $b.Dispose()
[void][Zima.Wl]::SetWall(0x14, 0, $wall, 3)
# The shortcut, on a Zima that shows nothing by itself. First: four quick starts in a row (below) look like a crash loop
# to Zima's safe mode, which turns the lock screen setting, and so the shortcut, off.
Add-Type -Namespace Zima -Name Kb -MemberDefinition '[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);'
Remove-Item Env:ZIMA_PROBE_LOCK -ErrorAction SilentlyContinue
$before = Locks
$p = Start-Process -FilePath $Exe -PassThru
Start-Sleep -Seconds 25
if (PageUp $p.Id) { $fail += "shortcut: the lock screen came up without it" }
foreach ($k in 0x11, 0x12, 0x4C) { [Zima.Kb]::keybd_event($k, 0, 0, [UIntPtr]::Zero) }
Start-Sleep -Milliseconds 1500
foreach ($k in 0x4C, 0x12, 0x11) { [Zima.Kb]::keybd_event($k, 0, 2, [UIntPtr]::Zero) }
$up = $false
foreach ($i in 1..16) { if (PageUp $p.Id) { $up = $true; break }; Start-Sleep -Milliseconds 500 }
if (-not $up) { $fail += "shortcut: Ctrl+Alt+L did not open the lock screen"; Get-Content $log -Tail 15 -ErrorAction SilentlyContinue | ForEach-Object { Write-Host "zima: $_" } }
Start-Sleep -Seconds 4
Shot "shortcut-up"
if ($up -and -not (PageUp $p.Id)) { $fail += "shortcut: the lock screen left by itself" }
if ((Locks) -ne $before) { $fail += "shortcut: Windows was locked before anyone touched it" }
[System.Windows.Forms.SendKeys]::SendWait(" ")
Start-Sleep -Seconds 6
if ((Locks) -ne $before + 1) { $fail += "shortcut: expected 1 lock, got $((Locks) - $before)" }
if (PageUp $p.Id) { $fail += "shortcut: the lock screen stayed after locking" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
Start-Sleep -Seconds 2
foreach ($way in "key", "other-window", "key-again", "key-dead") {
  $env:ZIMA_PROBE_LOCK = if ($way -eq "key-dead") { "dead" } else { "1" }
  $before = Locks
  $p = Start-Process -FilePath $Exe -PassThru
  $up = $false
  foreach ($i in 1..90) { Start-Sleep -Milliseconds 500; if (PageUp $p.Id) { $up = $true; break } }
  if (-not $up) { $fail += "${way}: the lock screen never came to the front" }
  Start-Sleep -Seconds 2
  Shot "$way-up"
  $seen = New-Object System.Drawing.Bitmap (Join-Path $Out "$way-up.png"); $px = $seen.GetPixel(40, 40); $seen.Dispose()
  if ($way -ne "key-dead" -and ($px.B -lt 90 -or $px.B -lt 2 * $px.R)) { $fail += "${way}: the wallpaper isn't behind the lock screen after 2 s ($px)" }
  Start-Sleep -Seconds 4
  if ($up -and -not (PageUp $p.Id)) { $fail += "${way}: the lock screen left by itself" }
  if ((Locks) -ne $before) { $fail += "${way}: Windows was locked before anyone touched it" }
  if ($way -like "key*") { [System.Windows.Forms.SendKeys]::SendWait(" ") } else { $n = Start-Process notepad -PassThru; Start-Sleep 2; try { (New-Object -ComObject WScript.Shell).AppActivate($n.Id) | Out-Null } catch {} }
  Start-Sleep -Seconds 6
  Shot "$way-after"
  if ((Locks) -ne $before + 1) { $fail += "${way}: expected 1 lock, got $((Locks) - $before)" }
  if (PageUp $p.Id) { $fail += "${way}: the lock screen stayed after locking" }
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
  if ($n) { Stop-Process -Id $n.Id -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Seconds 2
}
# A PC too slow to open the page in time: Windows is locked without it, and the late page must not stay on the desktop.
$env:ZIMA_PROBE_LOCK = "slow"
$before = Locks
$p = Start-Process -FilePath $Exe -PassThru
$locked = $false
foreach ($i in 1..100) { Start-Sleep -Milliseconds 500; if ((Locks) -gt $before) { $locked = $true; break } }
if (-not $locked) { $fail += "slow: Windows was not locked while the page was still opening" }
$seen = 0
foreach ($i in 1..30) { Start-Sleep -Milliseconds 500; if (PageUp $p.Id) { $seen++ } else { $seen = 0 } }
Shot "slow-after"
if ($seen -gt 0) { $fail += "slow: the late lock screen stayed on the desktop" }
if ((Locks) -ne $before + 1) { $fail += "slow: expected 1 lock, got $((Locks) - $before)" }
if ($p.HasExited) { $fail += "slow: Zima ended" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
$fail | ForEach-Object { Write-Host "FAIL $_" }
if ($fail.Count -gt 0) { exit 1 }
Write-Host "lock screen: ok"
