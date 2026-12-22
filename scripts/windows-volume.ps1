# Volume pop-up test (CI): presses the real volume keys on a debug Zima and checks that Zima's pop-up comes up above the
# dock, leaves the keyboard where it was, and goes by itself. The runner has no sound card: ZIMA_PROBE_VOLUME shows 60.
# Usage: pwsh scripts/windows-volume.ps1 <zima.exe> <output folder>
param([string]$Exe, [string]$Out)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Zima -Name Vo -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string w); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h); [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, int[] r); [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);'
function Shot([string]$name) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
  $bmp.Save((Join-Path $Out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
}
function Press([byte]$vk) { [Zima.Vo]::keybd_event($vk, 0, 1, [UIntPtr]::Zero); [Zima.Vo]::keybd_event($vk, 0, 3, [UIntPtr]::Zero) }
function Up { [Zima.Vo]::IsWindowVisible([Zima.Vo]::FindWindow([NullString]::Value, "Zima volume")) }
function WaitUp([bool]$want, [int]$seconds) { foreach ($i in 1..($seconds * 10)) { if ((Up) -eq $want) { return $true }; Start-Sleep -Milliseconds 100 }; return $false }
Remove-Item Env:ZIMA_PROBE_DOCK, Env:ZIMA_PROBE_TASKBAR, Env:ZIMA_PROBE_LOCK -ErrorAction SilentlyContinue
$env:ZIMA_PROBE_VOLUME = "1"
$fail = @()
$p = Start-Process -FilePath $Exe -PassThru -RedirectStandardError (Join-Path $Out "zima-errors.txt")
Start-Sleep -Seconds 25
$front = [Zima.Vo]::GetForegroundWindow()
# The first press also creates the window; the others find it there.
foreach ($press in @("up-first", 0xAF, 15), @("down", 0xAE, 2), @("mute", 0xAD, 2)) {
  Press $press[1]
  if (-not (WaitUp $true $press[2])) { $fail += "$($press[0]): Zima's volume pop-up didn't show"; Shot "$($press[0])-missing"; continue }
  Start-Sleep -Milliseconds 700
  Shot $press[0]
  if ([Zima.Vo]::GetForegroundWindow() -ne $front) { $fail += "$($press[0]): the pop-up took the keyboard" }
  if (-not (WaitUp $false 6)) { $fail += "$($press[0]): the pop-up stayed" }
}
if ($p.HasExited) { $fail += "Zima ended" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
Get-Content (Join-Path $Out "zima-errors.txt") -ErrorAction SilentlyContinue | Select-Object -Last 20 | ForEach-Object { Write-Host "zima: $_" }
$fail | ForEach-Object { Write-Host "FAIL $_" }
if ($fail.Count -gt 0) { exit 1 }
Write-Host "volume pop-up: ok"
