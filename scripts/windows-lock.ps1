# Lock screen test (CI): starts a debug Zima that shows its lock screen after 20 s (ZIMA_PROBE_LOCK), with locking only
# written to exit.log (ZIMA_POWER_DRY_RUN: a really locked runner could not go on). The page must cover the screen, stay
# until it is touched, then ask Windows to lock exactly once and go. Run twice: a key, then another window in front.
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
foreach ($way in "key", "other-window") {
  $before = Locks
  $p = Start-Process -FilePath $Exe -PassThru
  $up = $false
  foreach ($i in 1..90) { Start-Sleep -Milliseconds 500; if (PageUp $p.Id) { $up = $true; break } }
  if (-not $up) { $fail += "${way}: the lock screen never came to the front" }
  Start-Sleep -Seconds 6
  Shot "$way-up"
  if ($up -and -not (PageUp $p.Id)) { $fail += "${way}: the lock screen left by itself" }
  if ((Locks) -ne $before) { $fail += "${way}: Windows was locked before anyone touched it" }
  if ($way -eq "key") { [System.Windows.Forms.SendKeys]::SendWait(" ") } else { $n = Start-Process notepad -PassThru; Start-Sleep 2; try { (New-Object -ComObject WScript.Shell).AppActivate($n.Id) | Out-Null } catch {} }
  Start-Sleep -Seconds 6
  Shot "$way-after"
  if ((Locks) -ne $before + 1) { $fail += "${way}: expected 1 lock, got $((Locks) - $before)" }
  if (PageUp $p.Id) { $fail += "${way}: the lock screen stayed after locking" }
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
  if ($n) { Stop-Process -Id $n.Id -Force -ErrorAction SilentlyContinue }
  Start-Sleep -Seconds 2
}
$fail | ForEach-Object { Write-Host "FAIL $_" }
if ($fail.Count -gt 0) { exit 1 }
Write-Host "lock screen: ok"
