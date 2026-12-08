#Requires -Version 7
# End-to-end test of a built op-reason-windows.msi on Windows:
#   1. Default silent install (Core, PathExe, StartMenuShortcut):
#      - installs all 11 files to %LOCALAPPDATA%\Programs\op-reason
#      - adds install folder to HKCU\Environment\Path (without powershell-entry)
#      - a new cmd.exe and a new pwsh process with the updated user PATH can run `op-reason --version`
#      - creates %APPDATA%\Microsoft\Windows\Start Menu\Programs\op-reason.lnk and `op-reason.exe --settings check
#        start-menu=on --json` recognizes it as same=true, state=ok
#      - does not create Desktop shortcut
#      - preserves pre-existing user PATH entries and %LOCALAPPDATA%\op-reason user data on uninstall
#   2. Clean uninstall removes files, PATH entry, Start Menu shortcut, and HKCU installer keys.
#   3. Custom install with Smart App Control option + Desktop shortcut + custom INSTALLFOLDER:
#      - ADDLOCAL=Core,PathExe,PathPowerShellEntry,DesktopShortcut INSTALLFOLDER=<custom>
#      - prepends <custom>\powershell-entry ahead of <custom> in HKCU\Environment\Path
#      - a new cmd.exe resolves `where op-reason` to <custom>\powershell-entry\op-reason.cmd
#      - creates Desktop shortcut, omits Start Menu shortcut
#      - clean uninstall restores PATH (removing both custom entries!) and removes custom folder and Desktop shortcut.
#
#   pwsh -File tests\windows\msi-install.test.ps1 -Msi crates\op-reason-win\dist\op-reason-windows.msi
param(
  [Parameter(Mandatory)] [string] $Msi
)
$ErrorActionPreference = 'Stop'

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'lib.ps1')

$Msi = (Resolve-Path -LiteralPath $Msi).Path
$defaultDir = Join-Path $env:LOCALAPPDATA 'Programs\op-reason'
$stateDir = Join-Path $env:LOCALAPPDATA 'op-reason'
$startMenuLnk = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\op-reason.lnk'
$desktopLnk = Join-Path ([Environment]::GetFolderPath('Desktop')) 'op-reason.lnk'
$regKey = 'HKCU:\Software\pollenjp\op-reason'
$tempRoot = Join-Path $env:LOCALAPPDATA 'Temp'
$sentinelPathEntry = Join-Path $tempRoot 'op-reason-msi-test-sentinel-path'
$customDir = Join-Path $tempRoot ("op-reason-msi-custom-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
$logDir = Join-Path $tempRoot ("op-reason-msi-logs-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force -Path $logDir | Out-Null

function Get-UserPathEntries {
  $raw = [Environment]::GetEnvironmentVariable('Path', 'User')
  if (-not $raw) { return @() }
  @($raw -split ';' | Where-Object { $_ -ne '' })
}

function Normalize-Dir([string]$Path) {
  $Path.Trim().TrimEnd('\', '/').ToLowerInvariant()
}

function Find-PathIndex([string[]]$Entries, [string]$TargetDir) {
  $want = Normalize-Dir $TargetDir
  for ($i = 0; $i -lt $Entries.Count; $i++) {
    if ((Normalize-Dir $Entries[$i]) -eq $want) { return $i }
  }
  -1
}

function Invoke-MsiExec([string[]]$MsiArgs, [string]$LogName) {
  $logFile = Join-Path $logDir "$LogName.log"
  $allArgs = $MsiArgs + @('/l*v', $logFile)
  $proc = Start-Process -FilePath 'msiexec.exe' -ArgumentList $allArgs -Wait -PassThru -NoNewWindow
  if ($proc.ExitCode -ne 0) {
    Write-Host "msiexec exited with $($proc.ExitCode). Tail of ${logFile}:"
    if (Test-Path -LiteralPath $logFile) {
      Get-Content -LiteralPath $logFile -Tail 40 | ForEach-Object { Write-Host "  $_" }
    }
  }
  $proc.ExitCode
}

function Build-FreshPath {
  $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
  $user = [Environment]::GetEnvironmentVariable('Path', 'User')
  (@($machine, $user) | Where-Object { $_ }) -join ';'
}

function Run-WithFreshPath([string]$FilePath, [string[]]$Arguments) {
  $psi = [Diagnostics.ProcessStartInfo]::new($FilePath)
  foreach ($a in $Arguments) { [void]$psi.ArgumentList.Add($a) }
  $psi.UseShellExecute = $false
  $psi.RedirectStandardOutput = $true
  $psi.RedirectStandardError = $true
  $psi.Environment['PATH'] = Build-FreshPath
  $p = [Diagnostics.Process]::Start($psi)
  $stdout = $p.StandardOutput.ReadToEnd()
  $stderr = $p.StandardError.ReadToEnd()
  $p.WaitForExit()
  [pscustomobject]@{ Code = $p.ExitCode; Out = $stdout.Trim(); Err = $stderr.Trim() }
}

$origUserPath = [Environment]::GetEnvironmentVariable('Path', 'User')
$stateMarker = Join-Path $stateDir 'msi-test-keep.txt'
$stateDirExisted = Test-Path -LiteralPath $stateDir
$isInstalled = $false

try {
  # Plant a pre-existing user PATH entry to prove install/uninstall never clobbers unrelated entries.
  $seedPath = if ($origUserPath) { "$origUserPath;$sentinelPathEntry" } else { $sentinelPathEntry }
  [Environment]::SetEnvironmentVariable('Path', $seedPath, 'User')

  # Plant a marker in %LOCALAPPDATA%\op-reason to prove uninstall preserves user data/logs.
  New-Item -ItemType Directory -Force -Path $stateDir | Out-Null
  Set-Content -LiteralPath $stateMarker -Value 'keep-me' -Encoding utf8

  Write-Host '## 1. Default silent install'
  $rc = Invoke-MsiExec -MsiArgs @('/i', $Msi, '/qn') -LogName 'install-default'
  if ($rc -eq 0) { $isInstalled = $true }
  Check 'default silent install exits 0' ($rc -eq 0) "exit=$rc"

  $expectedFiles = @(
    'op-reason.exe', 'launcher.ps1', 'SKILL.md', 'README.md', 'README.ja.md', 'LICENSE-MIT', 'LICENSE-APACHE',
    'powershell-entry\op-reason.ps1', 'powershell-entry\op-reason.cmd', 'powershell-entry\launcher.ps1', 'powershell-entry\SKILL.md'
  )
  $missing = @($expectedFiles | Where-Object { -not (Test-Path -LiteralPath (Join-Path $defaultDir $_) -PathType Leaf) })
  Check 'all 11 files installed in %LOCALAPPDATA%\Programs\op-reason' ($missing.Count -eq 0) "missing: $($missing -join ', ')"

  $entries = Get-UserPathEntries
  $idxExe = Find-PathIndex -Entries $entries -TargetDir $defaultDir
  $idxPs = Find-PathIndex -Entries $entries -TargetDir (Join-Path $defaultDir 'powershell-entry')
  $idxSentinel = Find-PathIndex -Entries $entries -TargetDir $sentinelPathEntry
  Check 'user PATH contains install folder' ($idxExe -ge 0) "PATH=$($entries -join ';')"
  Check 'user PATH does not contain powershell-entry by default' ($idxPs -lt 0) "PATH=$($entries -join ';')"
  Check 'pre-existing user PATH entry is preserved' ($idxSentinel -ge 0) "PATH=$($entries -join ';')"

  $cmdVer = Run-WithFreshPath -FilePath 'cmd.exe' -Arguments @('/c', 'op-reason --version')
  Check 'fresh cmd.exe runs op-reason --version via PATH' ($cmdVer.Code -eq 0 -and $cmdVer.Out -match '^op-reason \d+\.\d+\.\d+$') "code=$($cmdVer.Code) out='$($cmdVer.Out)' err='$($cmdVer.Err)'"

  $pwshVer = Run-WithFreshPath -FilePath 'pwsh.exe' -Arguments @('-NoProfile', '-Command', 'op-reason --version')
  Check 'fresh pwsh runs op-reason --version via PATH' ($pwshVer.Code -eq 0 -and $pwshVer.Out -match '^op-reason \d+\.\d+\.\d+$') "code=$($pwshVer.Code) out='$($pwshVer.Out)' err='$($pwshVer.Err)'"

  $wantFourPart = if ($pwshVer.Out -match '^op-reason (\d+\.\d+\.\d+)$') { "$($Matches[1]).0" } else { '' }
  $cmdInfoVer = Run-WithFreshPath -FilePath 'pwsh.exe' -Arguments @('-NoProfile', '-Command', '(Get-Command op-reason).Version.ToString()')
  Check 'fresh pwsh Get-Command op-reason reports PE FileVersion (not 0.0.0.0)' `
    ($cmdInfoVer.Code -eq 0 -and $wantFourPart -ne '' -and $cmdInfoVer.Out -eq $wantFourPart) `
    "code=$($cmdInfoVer.Code) got='$($cmdInfoVer.Out)' want='$wantFourPart' err='$($cmdInfoVer.Err)'"

  Check 'Start Menu shortcut exists by default' (Test-Path -LiteralPath $startMenuLnk -PathType Leaf) $startMenuLnk
  Check 'Desktop shortcut does not exist by default' (-not (Test-Path -LiteralPath $desktopLnk)) $desktopLnk

  $exePath = Join-Path $defaultDir 'op-reason.exe'
  $checkOut = (& $exePath --settings check start-menu=on --json 2>&1) -join "`n"
  $checkRc = $LASTEXITCODE
  $checkJson = $null
  try { $checkJson = $checkOut | ConvertFrom-Json } catch { $checkJson = $null }
  Check 'op-reason.exe --settings check start-menu=on recognizes MSI shortcut as ok' `
    ($checkRc -eq 0 -and $null -ne $checkJson -and $checkJson.same -eq $true -and $checkJson.settings[0].state -eq 'ok') `
    "rc=$checkRc out=$checkOut"

  Write-Host '## 2. Clean uninstall of default install'
  $rc = Invoke-MsiExec -MsiArgs @('/x', $Msi, '/qn') -LogName 'uninstall-default'
  if ($rc -eq 0) { $isInstalled = $false }
  Check 'default silent uninstall exits 0' ($rc -eq 0) "exit=$rc"
  Check 'install folder is removed' (-not (Test-Path -LiteralPath $defaultDir)) $defaultDir
  Check 'Start Menu shortcut is removed' (-not (Test-Path -LiteralPath $startMenuLnk)) $startMenuLnk
  Check 'installer HKCU registry key is removed' (-not (Test-Path -LiteralPath $regKey)) $regKey

  $entriesAfter = Get-UserPathEntries
  Check 'install folder is removed from user PATH' ((Find-PathIndex -Entries $entriesAfter -TargetDir $defaultDir) -lt 0) "PATH=$($entriesAfter -join ';')"
  Check 'pre-existing user PATH entry survives uninstall' ((Find-PathIndex -Entries $entriesAfter -TargetDir $sentinelPathEntry) -ge 0) "PATH=$($entriesAfter -join ';')"
  Check '%LOCALAPPDATA%\op-reason user data survives uninstall' (Test-Path -LiteralPath $stateMarker -PathType Leaf) $stateMarker

  Write-Host '## 3. Custom install: Smart App Control (powershell-entry first) + Desktop shortcut + custom INSTALLFOLDER'
  $rc = Invoke-MsiExec -MsiArgs @(
    '/i', $Msi, '/qn',
    "INSTALLFOLDER=$customDir",
    'ADDLOCAL=Core,PathExe,PathPowerShellEntry,DesktopShortcut'
  ) -LogName 'install-custom'
  if ($rc -eq 0) { $isInstalled = $true }
  Check 'custom silent install exits 0' ($rc -eq 0) "exit=$rc"
  Check 'op-reason.exe installed in custom folder' (Test-Path -LiteralPath (Join-Path $customDir 'op-reason.exe') -PathType Leaf) $customDir
  Check 'default folder was not created' (-not (Test-Path -LiteralPath $defaultDir)) $defaultDir

  $customPsDir = Join-Path $customDir 'powershell-entry'
  $entriesCustom = Get-UserPathEntries
  $idxCustomExe = Find-PathIndex -Entries $entriesCustom -TargetDir $customDir
  $idxCustomPs = Find-PathIndex -Entries $entriesCustom -TargetDir $customPsDir
  Check 'user PATH contains both custom powershell-entry and custom folder' ($idxCustomPs -ge 0 -and $idxCustomExe -ge 0) "PATH=$($entriesCustom -join ';')"
  Check 'powershell-entry precedes install folder in user PATH' ($idxCustomPs -ge 0 -and $idxCustomExe -ge 0 -and $idxCustomPs -lt $idxCustomExe) "idxPs=$idxCustomPs idxExe=$idxCustomExe PATH=$($entriesCustom -join ';')"

  $whereCmd = Run-WithFreshPath -FilePath 'cmd.exe' -Arguments @('/c', 'where op-reason')
  $firstResolved = ($whereCmd.Out -split "`r?`n")[0].Trim()
  $wantCmd = Join-Path $customPsDir 'op-reason.cmd'
  Check 'fresh cmd.exe resolves op-reason to powershell-entry\op-reason.cmd first' `
    ($whereCmd.Code -eq 0 -and [string]::Equals($firstResolved, $wantCmd, [StringComparison]::OrdinalIgnoreCase)) `
    "code=$($whereCmd.Code) first='$firstResolved' want='$wantCmd' all='$($whereCmd.Out)'"

  Check 'Desktop shortcut exists when selected' (Test-Path -LiteralPath $desktopLnk -PathType Leaf) $desktopLnk
  Check 'Start Menu shortcut omitted when not in ADDLOCAL' (-not (Test-Path -LiteralPath $startMenuLnk)) $startMenuLnk

  Write-Host '## 4. Clean uninstall of custom install (Remember Property Pattern)'
  $rc = Invoke-MsiExec -MsiArgs @('/x', $Msi, '/qn') -LogName 'uninstall-custom'
  if ($rc -eq 0) { $isInstalled = $false }
  Check 'custom silent uninstall exits 0' ($rc -eq 0) "exit=$rc"
  Check 'custom install folder is removed' (-not (Test-Path -LiteralPath $customDir)) $customDir
  Check 'Desktop shortcut is removed' (-not (Test-Path -LiteralPath $desktopLnk)) $desktopLnk

  $entriesFinal = Get-UserPathEntries
  Check 'custom powershell-entry is removed from user PATH' ((Find-PathIndex -Entries $entriesFinal -TargetDir $customPsDir) -lt 0) "PATH=$($entriesFinal -join ';')"
  Check 'custom install folder is removed from user PATH' ((Find-PathIndex -Entries $entriesFinal -TargetDir $customDir) -lt 0) "PATH=$($entriesFinal -join ';')"
  Check 'pre-existing user PATH entry still survives' ((Find-PathIndex -Entries $entriesFinal -TargetDir $sentinelPathEntry) -ge 0) "PATH=$($entriesFinal -join ';')"
} finally {
  # Best-effort cleanup if a test aborted mid-way, and restore original user PATH.
  if ($isInstalled) {
    try { Start-Process -FilePath 'msiexec.exe' -ArgumentList @('/x', $Msi, '/qn') -Wait -NoNewWindow | Out-Null } catch {}
  }
  [Environment]::SetEnvironmentVariable('Path', $origUserPath, 'User')
  if (Test-Path -LiteralPath $stateMarker) { Remove-Item -Force -LiteralPath $stateMarker }
  if (-not $stateDirExisted -and (Test-Path -LiteralPath $stateDir) -and (@(Get-ChildItem -LiteralPath $stateDir -Force).Count -eq 0)) {
    Remove-Item -Force -LiteralPath $stateDir
  }
  if (Test-Path -LiteralPath $customDir) { Remove-Item -Recurse -Force -LiteralPath $customDir }
  if (Test-Path -LiteralPath $logDir) { Remove-Item -Recurse -Force -LiteralPath $logDir }
}

Complete-Tests
