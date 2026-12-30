# Which ways of picturing the desktop icons work on this Windows, with a window over them. Prints one picture per way.
param([string]$Out = "probe-out")
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Out | Out-Null; $Out = (Resolve-Path $Out).Path
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Drawing.Primitives,System.Drawing.Common,System.Runtime,System.Console,System.Runtime.InteropServices,System.Private.Windows.GdiPlus,System.Private.Windows.Core,System.Collections -TypeDefinition @'
using System; using System.Text; using System.Drawing; using System.Drawing.Imaging; using System.Runtime.InteropServices;
public static class P {
  public struct RECT { public int L, T, R, B; }
  public delegate bool E(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(E e, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr p, E e, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string w);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] public static extern IntPtr GetWindowLongPtr(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool SystemParametersInfo(uint a, uint u, string p, uint f);
  static string C(IntPtr h) { var s = new StringBuilder(80); GetClassName(h, s, 80); return s.ToString(); }
  static void Tell(IntPtr h, string pad) { RECT r; GetWindowRect(h, out r); Console.WriteLine("{0}{1} {2:x} visible={3} ex={4:x} {5},{6},{7},{8}", pad, C(h), (long)h, IsWindowVisible(h), (long)GetWindowLongPtr(h, -20), r.L, r.T, r.R, r.B); }
  public static IntPtr View;
  public static void Tree() { EnumWindows((h, l) => { var c = C(h); if (c == "Progman" || c == "WorkerW") { Tell(h, ""); EnumChildWindows(h, (k, m) => { Tell(k, "   "); if (C(k) == "SHELLDLL_DefView") View = k; return true; }, IntPtr.Zero); } return true; }, IntPtr.Zero); }
  public static void Shot(IntPtr h, uint flags, uint fill, string file) {
    RECT r; GetWindowRect(h, out r); int w = r.R - r.L, t = r.B - r.T;
    using (var b = new Bitmap(w, t, PixelFormat.Format32bppArgb)) {
      using (var g = Graphics.FromImage(b)) { g.Clear(Color.FromArgb(unchecked((int)fill))); var dc = g.GetHdc(); var watch = System.Diagnostics.Stopwatch.StartNew(); bool ok = PrintWindow(h, dc, flags); Console.WriteLine("{0}: {1} in {2} ms", System.IO.Path.GetFileName(file), ok, watch.ElapsedMilliseconds); g.ReleaseHdc(dc); }
      b.Save(file, ImageFormat.Png);
    }
  }
}
'@
# A wallpaper with detail, so what is kept and what is not shows.
$wall = New-Object System.Drawing.Bitmap 1024, 768; $g = [System.Drawing.Graphics]::FromImage($wall)
$b = New-Object System.Drawing.Drawing2D.LinearGradientBrush (New-Object System.Drawing.Rectangle 0,0,1024,768), ([System.Drawing.Color]::Orange), ([System.Drawing.Color]::DarkSlateBlue), 40
$g.FillRectangle($b, 0, 0, 1024, 768); 0..40 | ForEach-Object { $g.DrawLine([System.Drawing.Pens]::White, $_ * 30, 0, $_ * 10, 768) }; $g.Dispose()
$wall.Save("$Out\wall.bmp", [System.Drawing.Imaging.ImageFormat]::Bmp)
[void][P]::SystemParametersInfo(20, 0, "$Out\wall.bmp", 3); (New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep -Seconds 4
[P]::Tree()
$view = [P]::View; $list = [P]::FindWindowEx($view, [IntPtr]::Zero, "SysListView32", [NullString]::Value); $root = [P]::GetAncestor($view, 2)
$f = New-Object System.Windows.Forms.Form; $f.StartPosition = "Manual"; $f.SetBounds(20, 60, 500, 400); $f.BackColor = "Firebrick"; $f.TopMost = $true; $f.Show(); [System.Windows.Forms.Application]::DoEvents(); Start-Sleep 1
foreach ($t in @(@("list", $list), @("view", $view), @("root", $root))) { foreach ($k in 0, 2) {
  [P]::Shot($t[1], $k, [uint32]4278190080, "$Out\$($t[0])-$k-black.png"); [P]::Shot($t[1], $k, [uint32]0, "$Out\$($t[0])-$k-clear.png") } }
[P]::Shot($list, 0, [uint32]4294967295, "$Out\list-0-white.png"); [P]::Shot($list, 2, [uint32]4294967295, "$Out\list-2-white.png")
[void][P]::ShowWindow($list, 0); Start-Sleep -Milliseconds 300
[P]::Shot($root, 2, [uint32]4278190080, "$Out\root-2-hidden.png"); [P]::Shot($view, 2, [uint32]4278190080, "$Out\view-2-hidden.png")
[void][P]::ShowWindow($list, 5); Start-Sleep -Milliseconds 300
$s = New-Object System.Drawing.Bitmap 1024, 768; $g = [System.Drawing.Graphics]::FromImage($s); $g.CopyFromScreen(0, 0, 0, 0, $s.Size); $s.Save("$Out\screen.png")
Get-ChildItem $Out -Filter *.png | ForEach-Object {
  $full = New-Object System.Drawing.Bitmap $_.FullName; $cut = $full.Clone((New-Object System.Drawing.Rectangle 0, 0, 200, 330), [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $m = New-Object IO.MemoryStream; $cut.Save($m, [System.Drawing.Imaging.ImageFormat]::Png); Write-Host "PICTURE $($_.BaseName) $([Convert]::ToBase64String($m.ToArray()))"; $full.Dispose() }
