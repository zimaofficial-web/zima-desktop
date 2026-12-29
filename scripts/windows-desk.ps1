# Desktop cards test (CI): shows the board on a debug Zima and checks that it lies behind an ordinary window, leaves the
# keyboard alone, and is still there after Win+D. Prints a small picture of each step in the log.
# Usage: pwsh scripts/windows-desk.ps1 <zima.exe> <output folder>
param([string]$Exe, [string]$Out)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Out | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Zima -Name De -MemberDefinition '[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string w); [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string w); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h); [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint c); [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();'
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
}
if ($p.HasExited) { $fail += "Zima ended" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
$form.Dispose()
Get-Content (Join-Path $Out "zima-errors.txt") -ErrorAction SilentlyContinue | Select-Object -Last 20 | ForEach-Object { Write-Host "zima: $_" }
$fail | ForEach-Object { Write-Host "FAIL $_" }
if ($fail.Count -gt 0) { exit 1 }
Write-Host "desktop cards: ok"
