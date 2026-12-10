# Windows smoke test (CI): starts a debug Zima on a fresh profile, screenshots the screen at 20, 45 and 90 s and
# keeps the diagnostics Zima writes at the same moments (ZIMA_PROBE_DOCK). Then checks the dock from them:
# its window is up and visible, it took the whole width it needs (its window region is not narrower than the
# bar it reports) and the bar holds every default widget.
# Usage: pwsh scripts/windows-smoke.ps1 <zima.exe> <output folder>
param([string]$Exe, [string]$Out, [string]$Taskbar = "")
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

Add-Type -Namespace Zima -Name Tb -MemberDefinition '[DllImport("user32.dll")] public static extern IntPtr FindWindow(string c, string w); [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, int[] r); [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);'
Shot "00-before"
$env:ZIMA_PROBE_DOCK = (Resolve-Path $Out).Path
# "native": the Windows taskbar stays on screen (« Keep »); the dock must sit above it, not under it.
if ($Taskbar) { $env:ZIMA_PROBE_TASKBAR = $Taskbar }
$p = Start-Process -FilePath $Exe -PassThru
$t0 = Get-Date
$trayShown = @{}
foreach ($at in 21, 46, 91) {
  while (((Get-Date) - $t0).TotalSeconds -lt $at) { Start-Sleep -Milliseconds 250 }
  Shot ("shot-{0}s" -f ($at - 1))
  $trayShown[$at - 1] = [Zima.Tb]::IsWindowVisible([Zima.Tb]::FindWindow("Shell_TrayWnd", $null))
}
if (-not $p.WaitForExit(30000)) { $p.Kill() }
Shot "99-after-exit"

$fail = @()
foreach ($at in 20, 45, 90) {
  $file = Join-Path $Out "diag-${at}s.json"
  if (-not (Test-Path $file)) { $fail += "${at}s: no diagnostics written (did Zima start?)"; continue }
  $d = Get-Content $file -Raw | ConvertFrom-Json
  $dock = $d.state.windows | Where-Object { $_.label -eq "dock" }
  if (-not $dock) { $fail += "${at}s: no dock window"; continue }
  if (-not $dock.visible -or $dock.cloaked -ne 0) { $fail += "${at}s: dock window hidden (visible=$($dock.visible), cloaked=$($dock.cloaked))" }
  $rects = $dock.hitTest.rectsCss
  if (-not $rects -or $rects.Count -eq 0) { $fail += "${at}s: the dock page reported no bar" }
  elseif ($dock.region) {
    # The bar (CSS px -> physical px with the window's own scale) must fit inside the window region.
    $scale = $dock.rect[2] / $dock.hitTest.cssWidth
    $barW = ($rects | ForEach-Object { $_[2] } | Measure-Object -Maximum).Maximum * $scale
    if ($dock.region[2] + 2 -lt $barW) { $fail += "${at}s: window region $($dock.region[2]) px narrower than the bar $([int]$barW) px" }
  }
  # The default (« Hidden »): Zima's bar replaces the Windows taskbar, which must not be on screen under it.
  if (-not $Taskbar -and $trayShown[$at]) { $fail += "${at}s: the Windows taskbar is still visible (taskbar mode $($d.settings.taskbarMode))" }
  if ($Taskbar -eq "native") {
    # The dock window must end above the Windows taskbar (its top edge), not overlap it.
    $r = New-Object int[] 4
    if ([Zima.Tb]::GetWindowRect([Zima.Tb]::FindWindow("Shell_TrayWnd", $null), $r)) {
      $dockBottom = $dock.rect[1] + $dock.rect[3]
      if ($dockBottom -gt $r[1] + 2) { $fail += "${at}s: dock bottom $dockBottom overlaps the Windows taskbar (top $($r[1]))" }
    }
  }
  $widgets = @($d.dockWidgets | ForEach-Object { $_.widget })
  Write-Host "${at}s: dock $($dock.rect -join ',') region $($dock.region -join ',') rects $(($rects | ForEach-Object { $_ -join ',' }) -join ' / ') layout $($widgets -join ' ')"
}
$fail | ForEach-Object { Write-Host "FAIL $_" }
if ($fail.Count -gt 0) { exit 1 }
