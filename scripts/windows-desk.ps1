# Desktop cards test (CI): shows the board on a debug Zima and checks that it lies behind an ordinary window, leaves the
# keyboard alone, and is still there after Win+D; that a desktop icon under a card moves to the left edge and comes back
# when Zima is quit and once the cards are off; and that the board follows another resolution. Prints a small picture of
# each step in the log.
# Usage: pwsh scripts/windows-desk.ps1 <zima.exe> <output folder>
param([string]$Exe, [string]$Out)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Zima -Name De -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string w); [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string w); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h); [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint c); [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
public struct RECT { public int L, T, R, B; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
[DllImport("user32.dll", EntryPoint="SystemParametersInfoW")] public static extern bool WorkArea(uint a, uint n, ref RECT r, uint f);
[StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct DEVMODE { [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string Name; public ushort Spec, Driver, Size, Extra; public uint Fields; public int X, Y; public uint Orientation, Fixed; public short Color, Duplex, YRes, TT, Collate; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string Form; public ushort LogPixels; public uint Bits, Width, Height, Flags, Frequency, a, b, c, d, e, f, g, h; }
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool EnumDisplaySettingsW(string d, int n, ref DEVMODE m);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int ChangeDisplaySettingsW(ref DEVMODE m, uint f);'
function Shot([string]$name) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
  $bmp.Save((Join-Path $Out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  $file = Join-Path $Out "$name.jpg"
  $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Jpeg)
  $g.Dispose(); $bmp.Dispose()
  Write-Host "PICTURE $name $([Convert]::ToBase64String([IO.File]::ReadAllBytes($file)))"
}
function Above([IntPtr]$a, [IntPtr]$b) { for ($h = [Zima.De]::GetWindow($b, 3); $h -ne [IntPtr]::Zero; $h = [Zima.De]::GetWindow($h, 3)) { if ($h -eq $a) { return $true } }; return $false }
Remove-Item Env:ZIMA_PROBE_DOCK, Env:ZIMA_PROBE_TASKBAR, Env:ZIMA_PROBE_LOCK, Env:ZIMA_PROBE_VOLUME -ErrorAction SilentlyContinue
$env:ZIMA_PROBE_DESK = "1"
$fail = @()
function Area { $r = New-Object Zima.De+RECT; [void][Zima.De]::WorkArea(0x30, 0, [ref]$r, 0); "$($r.L),$($r.T),$($r.R),$($r.B)" }
function Board { $r = New-Object Zima.De+RECT; [void][Zima.De]::GetWindowRect($board, [ref]$r); "$($r.L),$($r.T),$($r.R),$($r.B)" }
function Icons { & $Exe --probe-icons | ForEach-Object { if ($_ -match '^ICON (-?\d+) (-?\d+) (.*)$') { [pscustomobject]@{ X = [int]$Matches[1]; Y = [int]$Matches[2]; Name = $Matches[3] } } } }
function Mine { Icons | Where-Object Name -eq $icon.Name }
function Home0($now) { [Math]::Abs($now.X - $home0.X) -lt 40 -and [Math]::Abs($now.Y - $home0.Y) -lt 40 }
Add-Type -Namespace Zima -Name Kb -MemberDefinition '[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);'
# One icon goes where the weather card will be.
$icon = Icons | Where-Object Name -like "*.lnk" | Select-Object -Last 1
if (-not $icon) { $icon = Icons | Select-Object -Last 1 }
& $Exe --probe-icons $icon.Name 800 340 | ForEach-Object { Write-Host "before: $_" }
$home0 = Mine
if ($home0.X -lt 600) { $fail += "the test could not put an icon under a card" }
$form = New-Object System.Windows.Forms.Form
$form.Text = "an ordinary window"; $form.StartPosition = "Manual"
$area = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$form.Bounds = New-Object System.Drawing.Rectangle ($area.Right - 420), 60, 260, 420
$p = Start-Process -FilePath $Exe -PassThru -RedirectStandardError (Join-Path $Out "zima-errors.txt")
$board = [IntPtr]::Zero
foreach ($i in 1..60) { $board = [Zima.De]::FindWindow([NullString]::Value, "Zima Widgets"); if ($board -ne [IntPtr]::Zero -and [Zima.De]::IsWindowVisible($board)) { break }; Start-Sleep -Milliseconds 500 }
Start-Sleep -Seconds 4
if ($board -eq [IntPtr]::Zero -or -not [Zima.De]::IsWindowVisible($board)) { $fail += "the desktop cards didn't show" }
else {
  $desktop = [IntPtr]::Zero
  foreach ($c in "Progman", "WorkerW") { for ($w = [Zima.De]::FindWindowEx([IntPtr]::Zero, [IntPtr]::Zero, $c, [NullString]::Value); $w -ne [IntPtr]::Zero; $w = [Zima.De]::FindWindowEx([IntPtr]::Zero, $w, $c, [NullString]::Value)) { if ([Zima.De]::FindWindowEx($w, [IntPtr]::Zero, "SHELLDLL_DefView", [NullString]::Value) -ne [IntPtr]::Zero) { $desktop = $w } } }
  if ($desktop -eq [IntPtr]::Zero) { $fail += "the test found no desktop window" }
  $shell = New-Object -ComObject Shell.Application
  # Nothing in front: only the desktop and the cards.
  $shell.MinimizeAll(); Start-Sleep -Seconds 2
  Shot "cards"
  $now = Mine
  Write-Host "the icon under the weather card: $($home0.X),$($home0.Y) -> $($now.X),$($now.Y)"
  if ($now.X -gt 300) { $fail += "the desktop icon under a card didn't move to the left edge" }
  if (-not (Above $board $desktop)) { $fail += "the cards lie under the desktop" }
  if ([Zima.De]::GetForegroundWindow() -eq $board) { $fail += "the cards took the keyboard" }
  $form.Show(); [void][Zima.De]::SetForegroundWindow($form.Handle); $form.Activate()
  foreach ($i in 1..20) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 50 }
  Shot "behind-a-window"
  if ([Zima.De]::GetWindowLong($board, -20) -band 8) { $fail += "the cards are kept above every window" }
  if (-not (Above $form.Handle $board)) { $fail += "an ordinary window is not above the cards" }
  $form.Hide()
  $shell.ToggleDesktop(); Start-Sleep -Seconds 2
  Shot "after-win-d"
  if (-not ([Zima.De]::IsWindowVisible($board) -and (Above $board $desktop))) { $fail += "Win+D hides the cards" }
  # And back: the windows return in front of the cards.
  $shell.ToggleDesktop(); $form.Show(); [void][Zima.De]::SetForegroundWindow($form.Handle); $form.Activate()
  foreach ($i in 1..40) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 50 }
  if (-not (Above $board $desktop)) { $fail += "the cards fell under the desktop after Win+D" }
  if (-not (Above $form.Handle $board)) { $fail += "the cards stayed in front of a window after Win+D" }
  $form.Hide()
  # A bar takes a strip of the screen, then gives it back.
  $before = Area
  $r = New-Object Zima.De+RECT; [void][Zima.De]::WorkArea(0x30, 0, [ref]$r, 0); $r.B -= 150
  [void][Zima.De]::WorkArea(0x2F, 0, [ref]$r, 2); Start-Sleep -Seconds 3
  Write-Host "free area $before -> $(Area), board $(Board)"
  if ((Board) -ne (Area)) { $fail += "the board didn't follow a smaller free area" }
  $r.B += 150; [void][Zima.De]::WorkArea(0x2F, 0, [ref]$r, 2); Start-Sleep -Seconds 3
  if ((Board) -ne (Area)) { $fail += "the board didn't grow back" }
  # Another resolution, where the machine has one.
  $m = New-Object Zima.De+DEVMODE; $m.Size = [Runtime.InteropServices.Marshal]::SizeOf($m)
  $old = New-Object Zima.De+DEVMODE; $old.Size = $m.Size; [void][Zima.De]::EnumDisplaySettingsW([NullString]::Value, -1, [ref]$old)
  $modes = @(); for ($i = 0; [Zima.De]::EnumDisplaySettingsW([NullString]::Value, $i, [ref]$m); $i++) { $modes += $m }
  Write-Host "resolutions: $(($modes | ForEach-Object { "$($_.Width)x$($_.Height)" } | Select-Object -Unique) -join " ")"
  $other = $modes | Where-Object { $_.Width -ge 1152 -and $_.Height -ge 720 -and $_.Width -ne $old.Width } | Select-Object -First 1
  if ($other) {
    $done = [Zima.De]::ChangeDisplaySettingsW([ref]$other, 0); Start-Sleep -Seconds 5
    Write-Host "now $($other.Width)x$($other.Height) (answer $done): free area $(Area), board $(Board)"
    if ((Board) -ne (Area)) { $fail += "the board didn't follow another resolution" }
    Shot "another-resolution"
    [void][Zima.De]::ChangeDisplaySettingsW([ref]$old, 0); Start-Sleep -Seconds 5
    if ((Board) -ne (Area)) { $fail += "the board didn't come back to the first resolution" }
  }
}
if ($p.HasExited) { $fail += "Zima ended" }
else {
  # The user quits (Ctrl+Alt+Shift+R does the same as Quit in the menu): the cards go, so the icon goes back.
  foreach ($k in 0x11, 0x12, 0x10, 0x52) { [Zima.Kb]::keybd_event($k, 0, 0, [UIntPtr]::Zero) }
  foreach ($k in 0x52, 0x10, 0x12, 0x11) { [Zima.Kb]::keybd_event($k, 0, 2, [UIntPtr]::Zero) }
  if (-not $p.WaitForExit(25000)) { $fail += "Ctrl+Alt+Shift+R didn't close Zima" }
  Start-Sleep -Seconds 4; $now = Mine
  Write-Host "Zima quit: the icon is at $($now.X),$($now.Y)"
  if (-not (Home0 $now)) { $fail += "the desktop icon didn't go back when Zima was quit" }
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
  # The next start makes room again.
  $p = Start-Process -FilePath $Exe -PassThru -RedirectStandardError (Join-Path $Out "zima-errors-1.txt")
  foreach ($i in 1..40) { Start-Sleep -Seconds 1; $now = Mine; if ($now.X -le 300) { break } }
  Write-Host "Zima started again: the icon is at $($now.X),$($now.Y)"
  if ($now.X -gt 300) { $fail += "the desktop icon didn't make room at the next start" }
}
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
$form.Dispose()
# The cards are off at the next start: the icon goes back where it was.
Remove-Item Env:ZIMA_PROBE_DESK
$p = Start-Process -FilePath $Exe -PassThru -RedirectStandardError (Join-Path $Out "zima-errors-2.txt")
$note = Join-Path $env:APPDATA "zima\desktop_aside.json"
Write-Host "noted: $(Get-Content $note -Raw -ErrorAction SilentlyContinue)"
foreach ($i in 1..30) { Start-Sleep -Seconds 1; $now = Mine; if (Home0 $now) { break } }
Write-Host "cards off: the icon is at $($now.X),$($now.Y)"
if (-not (Home0 $now)) { $fail += "the desktop icon didn't go back (still noted: $(Get-Content $note -Raw -ErrorAction SilentlyContinue))" }
# It stays there: nothing writes its old place back later.
Start-Sleep -Seconds 5; $now = Mine
if ([Math]::Abs($now.X - $home0.X) -ge 40) { $fail += "the desktop icon left its place again" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
Get-Content (Join-Path $Out "zima-errors.txt"), (Join-Path $Out "zima-errors-1.txt"), (Join-Path $Out "zima-errors-2.txt") -ErrorAction SilentlyContinue | Select-Object -Last 20 | ForEach-Object { Write-Host "zima: $_" }
$fail | ForEach-Object { Write-Host "FAIL $_" }
if ($fail.Count -gt 0) { exit 1 }
Write-Host "desktop cards: ok"
