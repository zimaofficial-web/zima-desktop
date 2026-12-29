# Builds the engine's tests, then runs them without an administrator's powers: they delete and move real files.
# Extra arguments go to the tests. ZIMA_TEST_OTHER_DRIVE: a folder on a second drive, for moves between drives.
param([Parameter(ValueFromRemainingArguments = $true)] [string[]] $More)
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
$bins = cargo test -p zima-files-engine --lib --tests --no-run --message-format=json | ForEach-Object { try { $_ | ConvertFrom-Json } catch {} } | Where-Object { $_.executable } | ForEach-Object executable
if (-not $bins) { throw "the tests did not build" }
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if ($admin -and -not $env:CI) { throw "Run this from an ordinary window, not as administrator" }
$bad = 0
try {
  if ($admin) {
    # A test machine only offers an administrator: make an ordinary person there, and let them run the tests.
    $name = "zimatest"
    $word = ConvertTo-SecureString ([guid]::NewGuid().ToString() + "aA1!") -AsPlainText -Force
    if (Get-LocalUser $name -ErrorAction SilentlyContinue) { Remove-LocalUser $name }
    New-LocalUser $name -Password $word | Out-Null
    Add-LocalGroupMember -Group Users -Member $name -ErrorAction SilentlyContinue
    $who = New-Object Management.Automation.PSCredential("$env:COMPUTERNAME\$name", $word)
    $work = "C:\zima-tests"
    New-Item -ItemType Directory $work -Force | Out-Null
    icacls $work /grant "${name}:(OI)(CI)M" | Out-Null
    if ($env:ZIMA_TEST_OTHER_DRIVE) { icacls $env:ZIMA_TEST_OTHER_DRIVE /grant "${name}:(OI)(CI)M" | Out-Null }
    $i = 0
    foreach ($b in $bins) {
      $i++
      Copy-Item $b "$work\t$i.exe"
      Set-Content "$work\t$i.cmd" -Encoding ascii "@set RUST_BACKTRACE=0`r`n@set USERNAME=$name`r`n@set USERPROFILE=C:\Users\$name`r`n@set APPDATA=%USERPROFILE%\AppData\Roaming`r`n@set LOCALAPPDATA=%USERPROFILE%\AppData\Local`r`n@set TEMP=%LOCALAPPDATA%\Temp`r`n@set TMP=%LOCALAPPDATA%\Temp`r`n@if not exist %TEMP% mkdir %TEMP%`r`n@set ZIMA_TEST_OTHER_DRIVE=$env:ZIMA_TEST_OTHER_DRIVE`r`n@$work\t$i.exe $More > $work\t$i.txt 2>&1`r`n@exit /b %ERRORLEVEL%"
      $p = Start-Process cmd.exe -ArgumentList "/c $work\t$i.cmd" -Credential $who -LoadUserProfile -WorkingDirectory $work -PassThru -WindowStyle Hidden
      if (-not $p.WaitForExit(600000)) { $p.Kill(); $bad = 1 }
      Get-Content "$work\t$i.txt" -ErrorAction SilentlyContinue
      if ($p.ExitCode -ne 0) { $bad = 1 }
    }
  } else {
    foreach ($b in $bins) {
      & $b @More
      if ($LASTEXITCODE -ne 0) { $bad = 1 }
    }
  }
} finally { if ($admin) { Remove-LocalUser zimatest -ErrorAction SilentlyContinue } }
exit $bad
