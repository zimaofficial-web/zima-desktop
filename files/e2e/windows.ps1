# The installed Zima Files with the real pointer, on a real desktop: dragging, other programs, one running copy.
#   pwsh files/e2e/windows.ps1 path\to\zima-files.exe
param([string] $Exe)
$ErrorActionPreference = "Stop"
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class W {
  delegate bool F(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(F f, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
  public static List<KeyValuePair<IntPtr, string>> All() {
    var l = new List<KeyValuePair<IntPtr, string>>();
    EnumWindows((h, p) => { if (IsWindowVisible(h)) { var s = new StringBuilder(400); GetWindowTextW(h, s, 400); if (s.ToString().EndsWith("Zima Files")) l.Add(new KeyValuePair<IntPtr, string>(h, s.ToString())); } return true; }, IntPtr.Zero);
    return l;
  }
}
"@
$bad = 0
function Check([string] $what, [scriptblock] $test) { if (& $test) { "ok   $what" } else { "FAIL $what"; $script:bad = 1 } }
function Window([string] $start) {
  for ($i = 0; $i -lt 100; $i++) { $w = [W]::All() | Where-Object { $_.Value.StartsWith("$start ") } | Select-Object -First 1; if ($w) { return $w.Key }; Start-Sleep -Milliseconds 200 }
  throw "no window for $start; there are: $([W]::All().Value -join ', ')"
}
function Drag([int] $x, [int] $y, [int] $x2, [int] $y2, [switch] $Ctrl, [string] $Show) {
  [void][W]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 200; [W]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 100
  for ($i = 1; $i -le 20; $i++) {
    [void][W]::SetCursorPos($x + ($x2 - $x) * $i / 20, $y + ($y2 - $y) * $i / 20); [W]::mouse_event(1, 1, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 40
    if ($i -eq 8 -and $Ctrl) { [W]::keybd_event(17, 0, 0, [IntPtr]::Zero) }
  }
  Start-Sleep -Milliseconds 500; if ($Show) { Picture $Show }; [W]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 300
  if ($Ctrl) { [W]::keybd_event(17, 0, 2, [IntPtr]::Zero) }
  Start-Sleep -Milliseconds 2000
}
function Picture([string] $name) {
  if (-not $env:PICTURES) { return }
  Add-Type -AssemblyName System.Drawing, System.Windows.Forms
  $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $b = New-Object Drawing.Bitmap $s.Width, $s.Height
  [Drawing.Graphics]::FromImage($b).CopyFromScreen(0, 0, 0, 0, $b.Size); $b.Save("$env:PICTURES\$name.png")
  # Also in the log, small: some networks can't fetch the picture files.
  $s = New-Object Drawing.Bitmap $b, 800, ([int](800 * $b.Height / $b.Width)); $m = New-Object IO.MemoryStream; $s.Save($m, [Drawing.Imaging.ImageFormat]::Jpeg)
  Write-Host "PICTURE $name $([Convert]::ToBase64String($m.ToArray()))"
}
$t = Join-Path $env:USERPROFILE "zima-drag"
New-Item -ItemType Directory "$t\A", "$t\B" -Force | Out-Null
"one", "two", "three" | ForEach-Object { Set-Content "$t\$_.txt" $_ }
try {
  $app = Start-Process $Exe $t -PassThru
  $w = Window "zima-drag"; [void][W]::MoveWindow($w, 0, 0, 1000, 700, $true); [void][W]::SetForegroundWindow($w); Start-Sleep 3
  Picture "windows-app"
  # The runner works as the administrator, and the line that says so sits above the list.
  $row = { param($i) 167 + 34 * $i }                                     # A B one three two
  Drag 330 (& $row 2) 330 (& $row 0) -Show "windows-dragging"
  Picture "windows-after"
  Check "dragging onto a folder moves" { (Test-Path "$t\A\one.txt") -and -not (Test-Path "$t\one.txt") }
  Drag 330 (& $row 3) 330 (& $row 1) -Ctrl                               # A B three two
  Check "with Ctrl it copies" { (Test-Path "$t\B\two.txt") -and (Test-Path "$t\two.txt") }
  # A second start opens a window in the running copy.
  Set-Content "$t\B\a-out.txt" out
  Start-Process $Exe "$t\B" -Wait
  $w2 = Window "B"
  Check "one running copy serves both windows" { @(Get-Process zima-files).Count -eq 1 }
  [void][W]::MoveWindow($w, 0, 0, 520, 600, $true); [void][W]::MoveWindow($w2, 520, 0, 500, 600, $true); Start-Sleep 2
  Picture "windows-two"
  Drag 770 205 330 430
  Check "to another window it copies" { (Test-Path "$t\a-out.txt") -and (Test-Path "$t\B\a-out.txt") }
  Picture "windows-dragged"
  # Folders from other programs: first to Explorer, as Windows does it, then here.
  $k = "HKCU:\Software\Classes\Directory\shell"
  Check "the installer leaves Explorer in charge of folders" { -not (Get-Item $k).GetValue("") }
  Check "the folder menu offers Zima Files" { (Get-Item "$k\ZimaFiles\command").GetValue("") -like "*zima-files.exe*%1*" }
} finally {
  Get-Process zima-files -ErrorAction SilentlyContinue | Stop-Process
  Start-Sleep 1
  Remove-Item $t -Recurse -Force -ErrorAction SilentlyContinue
}
exit $bad
