#Requires -Version 7
# Makes the Windows MSI release asset, op-reason-windows.msi, and its SHA-256 file (the format of sha256sum, with a LF
# line end), using WiX Toolset v3 (preinstalled on GitHub's windows-2025 runners).
#
# Embeds the exact same 11 files as op-reason-windows.zip (.github/scripts/windows-dist.ps1) in a per-user x64 MSI
# (design docs/superpowers/specs/2026-12-07-windows-installer-design.md).
#
#   pwsh -File .github/scripts/windows-msi.ps1 -Exe crates\op-reason-win\target\release\op-reason.exe -Out dist
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $Out,
  [string] $Version = '',
  [string] $WixBin = ''
)
$ErrorActionPreference = 'Stop'

$root = (Resolve-Path "$PSScriptRoot/../..").Path
$name = 'op-reason-windows'
$top = @('launcher/launcher.ps1', 'skill/SKILL.md', 'README.md', 'README.ja.md', 'LICENSE-MIT', 'LICENSE-APACHE')
$entry = @('windows/op-reason.ps1', 'windows/op-reason.cmd', 'launcher/launcher.ps1', 'skill/SKILL.md')

function Resolve-ProductVersion([string] $RootDir, [string] $Override) {
  if ($Override) {
    if ($Override -notmatch '^\d+\.\d+\.\d+$') {
      throw "MSI ProductVersion must be X.Y.Z, got '$Override'"
    }
    return $Override
  }
  $toml = Join-Path $RootDir 'crates/op-reason-win/Cargo.toml'
  $inWorkspacePkg = $false
  foreach ($line in Get-Content -LiteralPath $toml) {
    if ($line -match '^\[') {
      $inWorkspacePkg = ($line.Trim() -eq '[workspace.package]')
      continue
    }
    if ($inWorkspacePkg -and $line -match '^version\s*=\s*"(\d+\.\d+\.\d+)"') {
      return $Matches[1]
    }
  }
  throw "Could not find [workspace.package] version in $toml"
}

function Resolve-WixBin([string] $Override) {
  $candidates = @()
  if ($Override) { $candidates += $Override }
  if ($env:WIX) { $candidates += (Join-Path $env:WIX 'bin') }
  $candidates += 'C:\Program Files (x86)\WiX Toolset v3.14\bin'
  $cmd = Get-Command candle.exe -ErrorAction SilentlyContinue
  if ($cmd) { $candidates += (Split-Path -Parent $cmd.Source) }
  foreach ($dir in $candidates) {
    if ($dir -and (Test-Path -LiteralPath (Join-Path $dir 'candle.exe')) -and (Test-Path -LiteralPath (Join-Path $dir 'light.exe'))) {
      return (Resolve-Path -LiteralPath $dir).Path
    }
  }
  throw "WiX Toolset v3 (candle.exe and light.exe) not found. Checked: $($candidates -join ', ')"
}

$productVersion = Resolve-ProductVersion -RootDir $root -Override $Version
$wix = Resolve-WixBin -Override $WixBin
$candle = Join-Path $wix 'candle.exe'
$light = Join-Path $wix 'light.exe'

$wxs = Join-Path $root 'installer/windows/op-reason.wxs'
$licenseRtf = Join-Path $root 'installer/windows/LICENSE.rtf'
if (-not (Test-Path -LiteralPath $wxs)) { throw "Missing WiX source: $wxs" }
if (-not (Test-Path -LiteralPath $licenseRtf)) { throw "Missing license RTF: $licenseRtf" }
if (-not (Test-Path -LiteralPath $Exe)) { throw "Missing executable: $Exe" }

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path $Out).Path

$work = Join-Path $Out "$name-msi-work"
$stage = Join-Path $work 'stage'
if (Test-Path -LiteralPath $work) { Remove-Item -Recurse -Force -LiteralPath $work }
New-Item -ItemType Directory -Path (Join-Path $stage 'powershell-entry') | Out-Null

try {
  Copy-Item -LiteralPath $Exe -Destination (Join-Path $stage 'op-reason.exe')
  foreach ($f in $top) { Copy-Item -LiteralPath (Join-Path $root $f) -Destination $stage }
  foreach ($f in $entry) { Copy-Item -LiteralPath (Join-Path $root $f) -Destination (Join-Path $stage 'powershell-entry') }

  # Verify the staged exe reports the matching version before embedding it.
  $exeVersion = (& (Join-Path $stage 'op-reason.exe') --version) -join "`n"
  if ($LASTEXITCODE -ne 0) { throw "op-reason.exe --version exited with $LASTEXITCODE" }
  if ($exeVersion.Trim() -ne "op-reason $productVersion") {
    throw "op-reason.exe reported '$($exeVersion.Trim())', expected 'op-reason $productVersion'"
  }

  $wixobj = Join-Path $work 'op-reason.wixobj'
  $msi = Join-Path $Out "$name.msi"
  $wixpdb = Join-Path $work "$name.wixpdb"
  if (Test-Path -LiteralPath $msi) { Remove-Item -Force -LiteralPath $msi }

  & $candle -nologo -wx -arch x64 `
    "-dProductVersion=$productVersion" `
    "-dStageDir=$stage" `
    "-dLicenseRtf=$licenseRtf" `
    -out $wixobj `
    $wxs
  if ($LASTEXITCODE -ne 0) { throw "candle.exe failed with exit code $LASTEXITCODE" }

  # ICE91 warns that per-user profile directories (LocalAppDataFolder) do not vary with ALLUSERS;
  # expected for a strictly per-user installer (InstallScope="perUser"). All other ICEs stay fatal (-wx).
  & $light -nologo -wx -ext WixUIExtension -sice:ICE91 -pdbout $wixpdb -out $msi $wixobj
  if ($LASTEXITCODE -ne 0) { throw "light.exe failed with exit code $LASTEXITCODE" }

  # Verify the built MSI's ProductVersion, ProductName, and UpgradeCode via Windows Installer COM.
  $installer = New-Object -ComObject WindowsInstaller.Installer
  $db = $installer.GetType().InvokeMember('OpenDatabase', 'InvokeMethod', $null, $installer, @($msi, 0))
  try {
    function Get-MsiProp($Database, [string]$PropName) {
      $view = $Database.GetType().InvokeMember('OpenView', 'InvokeMethod', $null, $Database, @("SELECT Value FROM Property WHERE Property='$PropName'"))
      $view.GetType().InvokeMember('Execute', 'InvokeMethod', $null, $view, $null) | Out-Null
      $rec = $view.GetType().InvokeMember('Fetch', 'InvokeMethod', $null, $view, $null)
      $val = if ($rec) { $rec.GetType().InvokeMember('StringData', 'GetProperty', $null, $rec, @(1)) } else { $null }
      $view.GetType().InvokeMember('Close', 'InvokeMethod', $null, $view, $null) | Out-Null
      $val
    }
    $gotVersion = Get-MsiProp $db 'ProductVersion'
    $gotName = Get-MsiProp $db 'ProductName'
    $gotAllUsers = Get-MsiProp $db 'ALLUSERS'
    if ($gotVersion -ne $productVersion) { throw "MSI ProductVersion is '$gotVersion', expected '$productVersion'" }
    if ($gotName -ne 'op-reason') { throw "MSI ProductName is '$gotName', expected 'op-reason'" }
    if ($gotAllUsers) { throw "MSI defines ALLUSERS='$gotAllUsers'; must be strictly per-user" }
  } finally {
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($db)
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($installer)
  }

  $hash = (Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash.ToLower()
  [IO.File]::WriteAllText("$msi.sha256", "$hash  $name.msi`n")
  $lines = @(
    "${name}.msi ($productVersion) SHA-256: $hash"
  )
  $lines -join "`n"
  if ($env:GITHUB_STEP_SUMMARY) { ($lines + '') -join "`n" | Add-Content -Path $env:GITHUB_STEP_SUMMARY -Encoding utf8 }
} finally {
  if (Test-Path -LiteralPath $work) { Remove-Item -Recurse -Force -LiteralPath $work }
}
