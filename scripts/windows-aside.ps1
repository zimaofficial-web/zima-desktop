# « Click the wallpaper to see the desktop » (CI): with two apps' windows open and the desktop cards on, a click on the
# empty wallpaper turns the windows and the desktop icons to the sides; a window that stands there, or the wallpaper
# again, brings everything back exactly where it was; the icons turn back alone when they are clicked; an icon or a drag
# does nothing; a window opened meanwhile, quitting Zima, and killing it, bring things back too.
# Usage: pwsh scripts/windows-aside.ps1 <zima.exe> <output folder>
param([string]$Exe, [string]$Out)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Zima -Name As -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string w); [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string w); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h); [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h); [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow(); [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint c); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e); [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
public struct RECT { public int L, T, R, B; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr a, IntPtr b);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool SystemParametersInfo(uint a, uint u, string p, uint f);
[DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(System.Drawing.Point p);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);' -ReferencedAssemblies System.Drawing.Primitives
$fail = @()
function Shot([string]$name) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
  $file = Join-Path $Out "$name.jpg"; $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Jpeg)
  $g.Dispose(); $bmp.Dispose()
  Write-Host "PICTURE $name $([Convert]::ToBase64String([IO.File]::ReadAllBytes($file)))"
}
function Rect($h) { $r = New-Object Zima.As+RECT; [void][Zima.As]::GetWindowRect($h, [ref]$r); "$($r.L),$($r.T),$($r.R),$($r.B)" }
function Under($x, $y) { $s = New-Object System.Text.StringBuilder 80; [void][Zima.As]::GetClassName([Zima.As]::WindowFromPoint((New-Object System.Drawing.Point $x, $y)), $s, 80); $s.ToString() }
function Click($x, $y) { [void][Zima.As]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 250; [Zima.As]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60; [Zima.As]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
function Edges { $h = [IntPtr]::Zero; while (($h = [Zima.As]::FindWindowEx([IntPtr]::Zero, $h, "ZimaAside", [NullString]::Value)) -ne [IntPtr]::Zero) { $r = New-Object Zima.As+RECT; [void][Zima.As]::GetWindowRect($h, [ref]$r); $r } }
function App([string]$title, [int]$x, [int]$y, [int]$w, [int]$h, [string]$color) {
  $code = "Add-Type -AssemblyName System.Windows.Forms, System.Drawing; `$f = New-Object System.Windows.Forms.Form; `$f.Text = '$title'; `$f.StartPosition = 'Manual'; `$f.SetBounds($x, $y, $w, $h); `$f.BackColor = '$color'; [System.Windows.Forms.Application]::Run(`$f)"
  # No console, and nothing that hides its first window (« -WindowStyle Hidden » does).
  $how = New-Object System.Diagnostics.ProcessStartInfo "pwsh", "-NoProfile -EncodedCommand $([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code)))"
  $how.UseShellExecute = $false; $how.CreateNoWindow = $true
  $p = [System.Diagnostics.Process]::Start($how)
  foreach ($i in 1..60) { $found = [Zima.As]::FindWindow([NullString]::Value, $title); if ($found -ne [IntPtr]::Zero -and [Zima.As]::IsWindowVisible($found)) { break }; Start-Sleep -Milliseconds 250 }
  $script:apps += $p; return $found
}
function Wait([scriptblock]$until) { foreach ($i in 1..40) { if (& $until) { return $true }; Start-Sleep -Milliseconds 100 }; return $false }
function Icons { [Zima.As]::IsWindowVisible($list) }
function Gone { [Zima.As]::IsIconic($red) -and [Zima.As]::IsIconic($green) -and @(Edges | Where-Object { $_.R -gt $width - 40 }).Count -eq 2 -and @(Edges).Count -ge 3 -and -not (Icons) }
function State { "edges $(@(Edges).Count), red minimized $([Zima.As]::IsIconic($red)) at $(Rect $red), green minimized $([Zima.As]::IsIconic($green)) at $(Rect $green), icons shown $(Icons)" }
# The console Zima's own test start may open: out of the way of the click.
function Consoles { $h = [IntPtr]::Zero; while (($h = [Zima.As]::FindWindowEx([IntPtr]::Zero, $h, "CASCADIA_HOSTING_WINDOW_CLASS", [NullString]::Value)) -ne [IntPtr]::Zero) { [void][Zima.As]::PostMessage($h, 0x112, [IntPtr]0xF020, [IntPtr]::Zero) } }
function Boxes { $h = [IntPtr]::Zero; while (($h = [Zima.As]::FindWindowEx([IntPtr]::Zero, $h, "#32770", [NullString]::Value)) -ne [IntPtr]::Zero) { if ([Zima.As]::IsWindowVisible($h)) { Write-Host "closing a message box of the test machine"; [void][Zima.As]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) } } }
function Home1 { -not [Zima.As]::IsIconic($red) -and -not [Zima.As]::IsIconic($green) -and @(Edges).Count -eq 0 -and (Icons) -and (Rect $red) -eq $redHome -and (Rect $green) -eq $greenHome }
function Above([IntPtr]$a, [IntPtr]$b) { for ($h = [Zima.As]::GetWindow($b, 3); $h -ne [IntPtr]::Zero; $h = [Zima.As]::GetWindow($h, 3)) { if ($h -eq $a) { return $true } }; return $false }
$apps = @()
# A wallpaper with detail: what is lifted off it shows in the pictures.
$wall = New-Object System.Drawing.Bitmap 1024, 768; $g = [System.Drawing.Graphics]::FromImage($wall)
$g.FillRectangle((New-Object System.Drawing.Drawing2D.LinearGradientBrush (New-Object System.Drawing.Rectangle 0, 0, 1024, 768), ([System.Drawing.Color]::DarkOrange), ([System.Drawing.Color]::DarkSlateBlue), 50), 0, 0, 1024, 768); $g.Dispose()
$file = Join-Path (Resolve-Path $Out) "wall.bmp"; $wall.Save($file, [System.Drawing.Imaging.ImageFormat]::Bmp); [void][Zima.As]::SystemParametersInfo(20, 0, $file, 3)
(New-Object -ComObject Shell.Application).MinimizeAll()
$env:ZIMA_PROBE_DESK = "1"
$p = Start-Process -FilePath $Exe -PassThru -RedirectStandardError (Join-Path $Out "zima-errors.txt")
foreach ($i in 1..60) { $board = [Zima.As]::FindWindow([NullString]::Value, "Zima Widgets"); if ($board -ne [IntPtr]::Zero -and [Zima.As]::IsWindowVisible($board)) { break }; Start-Sleep -Milliseconds 500 }
Start-Sleep -Seconds 5
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep -Seconds 2 # the console of this test build
Boxes
$red = App "red app" 130 60 330 330 "Firebrick"
$green = App "green app" 520 90 420 300 "SeaGreen"
$redHome = Rect $red; $greenHome = Rect $green
$x = 300; $y = 640
$width = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Width
Write-Host "windows at $redHome and $greenHome; under the click: $(Under $x $y)"
Start-Sleep -Milliseconds 600; Shot "1-before"
if ((Under $x $y) -ne "SysListView32") { Boxes; Start-Sleep 1 }
if ((Under $x $y) -ne "SysListView32") { $fail += "the test did not find the wallpaper under its click" }
$list = [Zima.As]::WindowFromPoint((New-Object System.Drawing.Point $x, $y))
Click $x $y
if (-not (Wait { Gone })) { $fail += "a click on the wallpaper didn't put everything aside: $(State)" }
Start-Sleep -Milliseconds 700; [void][Zima.As]::SetCursorPos(500, 560); Shot "2-aside"
$edges = @(Edges); $edges | ForEach-Object { Write-Host "edge: $($_.L),$($_.T),$($_.R),$($_.B)" }
if (@($edges | Where-Object { $_.L -ge 0 -and $_.R -lt 260 }).Count -lt 1) { $fail += "the icons do not stand on the left" }
if (@($edges | Where-Object { $_.R -le $width -and $_.L -gt $width - 230 }).Count -ne 2) { $fail += "the windows do not stand on the right" }
Start-Sleep -Milliseconds 400; Click $x $y
if (-not (Wait { Home1 })) { $fail += "a second click didn't bring them back: $(State)" }
Start-Sleep -Milliseconds 700; Shot "3-back"
Click $x $y; [void](Wait { Gone }); Start-Sleep -Milliseconds 700
# The icons alone.
$e = @(Edges) | Where-Object { $_.R -lt 260 } | Select-Object -First 1
if ($e) { Click ([int](($e.L + $e.R) / 2)) ([int](($e.T + $e.B) / 2)) }
if (-not (Wait { (Icons) -and @(Edges).Count -eq 2 -and [Zima.As]::IsIconic($red) -and [Zima.As]::IsIconic($green) })) { $fail += "a click on the icons didn't bring them back alone: $(State)" }
Start-Sleep -Milliseconds 700; Shot "3b-icons-back"
# The red one, second from the top: it comes back in front.
$e = @(Edges) | Sort-Object { $_.T } | Select-Object -Last 1
if ($e) { Click ([int](($e.L + $e.R) / 2)) ([int](($e.T + $e.B) / 2)) }
if (-not (Wait { Home1 })) { $fail += "a click on a turned window didn't bring them back: $(State)" }
Start-Sleep -Milliseconds 500
if ([Zima.As]::GetForegroundWindow() -ne $red) { $fail += "the turned window that was clicked is not in front" }
# A selection box is not a click.
[void][Zima.As]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 200; [Zima.As]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 80
[void][Zima.As]::SetCursorPos($x + 60, $y + 50); Start-Sleep -Milliseconds 80; [Zima.As]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Seconds 1
if (-not (Home1)) { $fail += "drawing a selection box put the windows aside" }
# Nor is a click on an icon.
$icon = & $Exe --probe-icons | ForEach-Object { if ($_ -match '^ICON (-?\d+) (-?\d+) ') { [pscustomobject]@{ X = [int]$Matches[1]; Y = [int]$Matches[2] } } } | Where-Object { $_.X -lt 90 } | Select-Object -First 1
if ($icon) {
  Write-Host "icon at $($icon.X),$($icon.Y); under it: $(Under ($icon.X + 25) ($icon.Y + 25))"
  Click ($icon.X + 25) ($icon.Y + 25); Start-Sleep -Milliseconds 1200
  if (-not (Home1)) { $fail += "a click on a desktop icon put the windows aside" }
}
# Another window opens while they are aside.
Start-Sleep -Milliseconds 500; Click $x $y; if (-not (Wait { Gone })) { $fail += "the third click didn't put them aside: $(State)" }
Start-Sleep -Milliseconds 700
$blue = App "blue app" 300 200 300 200 "SteelBlue"; [void](New-Object -ComObject WScript.Shell).AppActivate("blue app")
if (-not (Wait { Home1 })) { $fail += "a new window didn't bring them back" }
Start-Sleep -Milliseconds 800; Shot "4-new-window"
if (-not ((Above $blue $red) -and (Above $blue $green))) { $fail += "the new window is behind the ones that came back" }
Stop-Process -Id $apps[-1].Id -Force; Start-Sleep -Seconds 1
# Quit while they are aside.
Click $x $y; if (-not (Wait { Gone })) { $fail += "the fourth click didn't put them aside" }
Start-Sleep -Milliseconds 700
foreach ($k in 0x11, 0x12, 0x10, 0x52) { [Zima.As]::keybd_event($k, 0, 0, [UIntPtr]::Zero) }
foreach ($k in 0x52, 0x10, 0x12, 0x11) { [Zima.As]::keybd_event($k, 0, 2, [UIntPtr]::Zero) }
if (-not $p.WaitForExit(25000)) { $fail += "Zima didn't quit" }
if (-not (Wait { Home1 })) { $fail += "quitting Zima left things aside: $(State)" }
# Killed while the icons are turned: the guardian shows them again.
$p = Start-Process -FilePath $Exe -PassThru -RedirectStandardError (Join-Path $Out "zima-errors-2.txt")
foreach ($i in 1..60) { $board = [Zima.As]::FindWindow([NullString]::Value, "Zima Widgets"); if ($board -ne [IntPtr]::Zero -and [Zima.As]::IsWindowVisible($board)) { break }; Start-Sleep -Milliseconds 500 }
Start-Sleep -Seconds 4; Boxes; Consoles; Start-Sleep 1
Write-Host "in front after the restart: $([Zima.As]::GetForegroundWindow()), under the click: $(Under $x $y)"
Click $x $y
if (-not (Wait { -not (Icons) })) { $fail += "a click after a restart didn't turn the icons: $(State)" }
Start-Sleep -Milliseconds 700; Stop-Process -Id $p.Id -Force
if (-not (Wait { Icons })) { $fail += "Zima was killed, and the icons stayed hidden" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
$apps | ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
Get-Content (Join-Path $Out "zima-errors.txt") -ErrorAction SilentlyContinue | Select-Object -Last 15 | ForEach-Object { Write-Host "zima: $_" }
$fail | ForEach-Object { Write-Host "FAIL $_" }
if ($fail.Count -gt 0) { exit 1 }
Write-Host "wallpaper click: ok"
