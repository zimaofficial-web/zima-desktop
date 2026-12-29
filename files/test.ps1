# Builds the engine's tests, then runs them without an administrator's powers: they delete and move real files.
# Extra arguments go to the tests. ZIMA_TEST_OTHER_DRIVE: a folder on a second drive, for moves between drives.
param([Parameter(ValueFromRemainingArguments = $true)] [string[]] $More)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
$bins = cargo test -p zima-files-engine --lib --tests --no-run --message-format=json | ForEach-Object { try { $_ | ConvertFrom-Json } catch {} } | Where-Object { $_.executable } | ForEach-Object executable
if (-not $bins) { throw "the tests did not build" }
$work = Join-Path $env:TEMP ("zima-tests-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory $work | Out-Null
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
$bad = 0
try {
  foreach ($b in $bins) {
    if ($admin) {
      # An ordinary user's rights for this one program.
      $out = Join-Path $work "out.txt"; $end = Join-Path $work "end.txt"
      Remove-Item $out, $end -ErrorAction SilentlyContinue
      $bat = Join-Path $work "run.cmd"
      Set-Content $bat -Encoding ascii "@set RUST_BACKTRACE=1`r`n@`"$b`" $More > `"$out`" 2>&1`r`n@echo %ERRORLEVEL%> `"$end`""
      runas /trustlevel:0x20000 "cmd /c `"$bat`"" | Out-Null
      for ($i = 0; $i -lt 600 -and -not (Test-Path $end); $i++) { Start-Sleep -Milliseconds 500 }
      Start-Sleep -Milliseconds 300
      Get-Content $out -ErrorAction SilentlyContinue
      if (-not (Test-Path $end) -or (Get-Content $end).Trim() -ne "0") { $bad = 1 }
    } else {
      & $b @More
      if ($LASTEXITCODE -ne 0) { $bad = 1 }
    }
  }
} finally { Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue }
exit $bad
