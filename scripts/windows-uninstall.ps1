# Uninstall test (CI), with the real installer: Zima changes Windows (wallpaper, tidied and hidden desktop icons, lock
# screen tips), then
# 1. a newer setup replacing it (the uninstaller run in place) must leave all that and the settings alone;
# 2. a real uninstall must put everything back and, answered Yes, delete Zima's settings.
# Usage: pwsh scripts/windows-uninstall.ps1 <setup.exe> <output folder>
param([string]$Setup, [string]$Out)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Zima -Name Un -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool SystemParametersInfoW(uint a, uint n, System.Text.StringBuilder p, uint f);
[DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SystemParametersInfoW")] public static extern bool SetWall(uint a, uint n, string p, uint f);
'@
$data = Join-Path $env:APPDATA "zima"
$inst = Join-Path $env:LOCALAPPDATA "Zima"
$exe = Join-Path $inst "zima.exe"
$cdm = "HKCU:\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager"
$fail = @()
function Wall { $b = New-Object System.Text.StringBuilder 1024; [void][Zima.Un]::SystemParametersInfoW(0x73, 1024, $b, 0); $b.ToString() }
function Tips { (Get-ItemProperty $cdm -ErrorAction SilentlyContinue).RotatingLockScreenOverlayEnabled }
function Picture([string]$path, [string]$color) {
  $bmp = New-Object System.Drawing.Bitmap 800, 500
  $g = [System.Drawing.Graphics]::FromImage($bmp); $g.Clear([System.Drawing.Color]::FromName($color))
  $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Jpeg); $g.Dispose(); $bmp.Dispose()
}
function Shot([string]$name) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
  $bmp.Save((Join-Path $Out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png); $g.Dispose(); $bmp.Dispose()
}
function Check([bool]$ok, [string]$what) { Write-Host ("{0} {1}" -f $(if ($ok) { "ok  " } else { "FAIL" }), $what); if (-not $ok) { $script:fail += $what } }
function Install { Start-Process $Setup -ArgumentList "/S" -Wait; if (-not (Test-Path $exe)) { throw "not installed in $inst" } }

Get-Process zima -ErrorAction SilentlyContinue | Stop-Process -Force
Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
$own = Join-Path $env:USERPROFILE "my-own.jpg"; $zima = Join-Path $env:TEMP "zima-pic.jpg"
Picture $own "SeaGreen"; Picture $zima "Purple"
[void][Zima.Un]::SetWall(0x14, 0, $own, 3)
$tips = Tips
Install
New-Item -ItemType Directory -Force -Path $data | Out-Null
Set-Content (Join-Path $data "mine.txt") "settings"
Start-Process $exe -ArgumentList "--probe-changes", "`"$zima`"" -Wait
Start-Sleep 2
Shot "1-changed"
Check ((Wall) -like "$data*") "Zima's wallpaper is on ($(Wall))"
Check (Test-Path (Join-Path $data "desktop_hidden")) "the desktop icons are hidden and noted"
Check ((Tips) -eq 0) "the lock screen tips are off"

# 1. As the newer setup does it: in place, waiting for it.
Start-Process (Join-Path $inst "uninstall.exe") -ArgumentList "/S _?=$inst" -Wait
Check (-not (Test-Path $exe)) "upgrade: the old version is gone"
Check ((Wall) -like "$data*") "upgrade: the wallpaper stays"
Check (Test-Path (Join-Path $data "desktop_hidden")) "upgrade: the icons stay hidden"
Check (Test-Path (Join-Path $data "mine.txt")) "upgrade: the settings stay"
Install

# 2. For real. /P skips the confirmation page, the question about the settings still comes: Enter = Yes.
Start-Process (Join-Path $inst "uninstall.exe") -ArgumentList "/P"
Start-Sleep 5
Shot "2-question"
[System.Windows.Forms.SendKeys]::SendWait("{ENTER}")
foreach ($i in 1..60) { Start-Sleep 1; if (-not (Test-Path $exe) -and -not (Test-Path $data)) { break } }
Start-Sleep 2
Shot "3-after"
Check (-not (Test-Path $exe)) "uninstall: Zima is gone"
Check ((Wall) -eq $own) "uninstall: my wallpaper is back ($(Wall))"
Check ((Tips) -eq $tips) "uninstall: the lock screen tips are as before"
Check ((Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced").HideIcons -ne 1) "uninstall: the desktop icons are shown"
Check (-not (Test-Path $data)) "uninstall: the settings are deleted"
Check ($null -eq (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run").zima) "uninstall: no start with Windows"
if ($fail.Count -gt 0) { exit 1 }
Write-Host "uninstall: ok"
