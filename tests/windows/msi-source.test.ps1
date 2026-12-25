# Static checks for installer/windows/op-reason.wxs, installer/windows/LICENSE.rtf, and .github/scripts/windows-msi.ps1.
# Runs on Windows PowerShell 5.1 and PowerShell 7 without WiX installed.
#
#   powershell -ExecutionPolicy Bypass -File tests\windows\msi-source.test.ps1
$ErrorActionPreference = 'Stop'

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = (Resolve-Path (Join-Path $here '..\..')).Path
. (Join-Path $here 'lib.ps1')

$wxsPath = Join-Path $root 'installer\windows\op-reason.wxs'
$rtfPath = Join-Path $root 'installer\windows\LICENSE.rtf'
$iconPath = Join-Path $root 'crates\op-reason-win\assets\icon.ico'
$distPath = Join-Path $root 'internal\windist\dist.go'
$msiScriptPath = Join-Path $root '.github\scripts\windows-msi.ps1'
$shortcutRsPath = Join-Path $root 'crates\op-reason-win\src\win\settings\shortcut.rs'

Write-Host '## WiX source (installer/windows/op-reason.wxs)'

Check 'op-reason.wxs exists' (Test-Path -LiteralPath $wxsPath) $wxsPath
Check 'LICENSE.rtf exists' (Test-Path -LiteralPath $rtfPath) $rtfPath
Check 'app icon exists' (Test-Path -LiteralPath $iconPath) $iconPath
Check 'windows-msi.ps1 exists' (Test-Path -LiteralPath $msiScriptPath) $msiScriptPath

[xml]$xml = Get-Content -LiteralPath $wxsPath -Raw
$ns = New-Object System.Xml.XmlNamespaceManager($xml.NameTable)
$ns.AddNamespace('w', 'http://schemas.microsoft.com/wix/2006/wi')

$product = $xml.SelectSingleNode('/w:Wix/w:Product', $ns)
$package = $xml.SelectSingleNode('/w:Wix/w:Product/w:Package', $ns)

Check 'Product Id is * (new ProductCode per build)' ($product.Id -eq '*') "got '$($product.Id)'"
Check 'Product Name is op-reason' ($product.Name -eq 'op-reason') "got '$($product.Name)'"
Check 'Product Version comes from $(var.ProductVersion)' ($product.Version -eq '$(var.ProductVersion)') "got '$($product.Version)'"
Check 'Product UpgradeCode is a valid GUID' ($product.UpgradeCode -match '^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}$') "got '$($product.UpgradeCode)'"

Check 'Package InstallScope is perUser' ($package.InstallScope -eq 'perUser') "got '$($package.InstallScope)'"
Check 'Package Compressed is yes' ($package.Compressed -eq 'yes') "got '$($package.Compressed)'"
Check 'Package omits deprecated Platform attribute (-arch x64 sets it)' ([string]::IsNullOrEmpty($package.GetAttribute('Platform'))) "got '$($package.GetAttribute('Platform'))'"

$allUsersProp = $xml.SelectSingleNode('/w:Wix/w:Product/w:Property[@Id="ALLUSERS"]', $ns)
Check 'no ALLUSERS property (strictly per-user, no UAC)' ($null -eq $allUsersProp) "found ALLUSERS=$($allUsersProp.Value)"

$majorUpgrade = $xml.SelectSingleNode('/w:Wix/w:Product/w:MajorUpgrade', $ns)
Check 'MajorUpgrade is present' ($null -ne $majorUpgrade) 'missing MajorUpgrade'

$mediaTemplate = $xml.SelectSingleNode('/w:Wix/w:Product/w:MediaTemplate', $ns)
Check 'MediaTemplate embeds cabinet' ($null -ne $mediaTemplate -and $mediaTemplate.EmbedCab -eq 'yes') "EmbedCab=$($mediaTemplate.EmbedCab)"

$uiRef = $xml.SelectSingleNode('/w:Wix/w:Product/w:UI/w:UIRef[@Id="WixUI_FeatureTree"]', $ns)
Check 'uses WixUI_FeatureTree' ($null -ne $uiRef) 'missing WixUI_FeatureTree'

Write-Host '## ExitDialog cloud extension prompt'

$exitText = $xml.SelectSingleNode('/w:Wix/w:Product/w:Property[@Id="WIXUI_EXITDIALOGOPTIONALTEXT"]', $ns)
$exitCbText = $xml.SelectSingleNode('/w:Wix/w:Product/w:Property[@Id="WIXUI_EXITDIALOGOPTIONALCHECKBOXTEXT"]', $ns)
$exitCbDefault = $xml.SelectSingleNode('/w:Wix/w:Product/w:Property[@Id="WIXUI_EXITDIALOGOPTIONALCHECKBOX"]', $ns)
$shellExecTarget = $xml.SelectSingleNode('/w:Wix/w:Product/w:Property[@Id="WixShellExecTarget"]', $ns)
$cloudAction = $xml.SelectSingleNode('/w:Wix/w:Product/w:CustomAction[@Id="OpenCloudExtensionGuide"]', $ns)
$cloudPublish = $xml.SelectSingleNode('/w:Wix/w:Product/w:UI/w:Publish[@Dialog="ExitDialog" and @Control="Finish" and @Event="DoAction" and @Value="OpenCloudExtensionGuide"]', $ns)
$cloudInExec = $xml.SelectSingleNode('//w:InstallExecuteSequence/w:Custom[@Action="OpenCloudExtensionGuide"]', $ns)
$cloudInUi = $xml.SelectSingleNode('//w:InstallUISequence/w:Custom[@Action="OpenCloudExtensionGuide"]', $ns)

Check 'ExitDialog optional guidance text mentions op-reason-cloud' `
  ($null -ne $exitText -and $exitText.Value -match 'op-reason-cloud') `
  "Value=$($exitText.Value)"
Check 'ExitDialog optional checkbox text mentions op-reason-cloud' `
  ($null -ne $exitCbText -and $exitCbText.Value -match 'op-reason-cloud') `
  "Value=$($exitCbText.Value)"
Check 'ExitDialog checkbox is OFF by default (WIXUI_EXITDIALOGOPTIONALCHECKBOX unset)' `
  ($null -eq $exitCbDefault) `
  "found Value=$($exitCbDefault.Value)"
Check 'WixShellExecTarget points to op-reason-cloud README' `
  ($null -ne $shellExecTarget -and $shellExecTarget.Value -eq 'https://github.com/pollenjp/op-reason-cloud#readme') `
  "Value=$($shellExecTarget.Value)"
Check 'OpenCloudExtensionGuide uses WixShellExec (WixCA, Impersonate=yes, Return=ignore)' `
  ($null -ne $cloudAction -and $cloudAction.BinaryKey -eq 'WixCA' -and $cloudAction.DllEntry -eq 'WixShellExec' -and $cloudAction.Impersonate -eq 'yes' -and $cloudAction.Return -eq 'ignore') `
  "BinaryKey=$($cloudAction.BinaryKey) DllEntry=$($cloudAction.DllEntry) Impersonate=$($cloudAction.Impersonate) Return=$($cloudAction.Return)"
Check 'ExitDialog Finish triggers OpenCloudExtensionGuide only when checked and NOT Installed' `
  ($null -ne $cloudPublish -and $cloudPublish.InnerText.Trim() -eq 'WIXUI_EXITDIALOGOPTIONALCHECKBOX = 1 AND NOT Installed') `
  "cond='$($cloudPublish.InnerText.Trim())'"
Check 'OpenCloudExtensionGuide is absent from InstallExecuteSequence and InstallUISequence (silent /qn never opens browser)' `
  ($null -eq $cloudInExec -and $null -eq $cloudInUi) `
  "inExec=$($null -ne $cloudInExec) inUi=$($null -ne $cloudInUi)"

$iconElem = $xml.SelectSingleNode('/w:Wix/w:Product/w:Icon[@Id="OpReasonIcon.ico"]', $ns)
$arpIconProp = $xml.SelectSingleNode('/w:Wix/w:Product/w:Property[@Id="ARPPRODUCTICON"]', $ns)
Check 'Icon OpReasonIcon.ico references $(var.AppIcon)' `
  ($null -ne $iconElem -and $iconElem.SourceFile -eq '$(var.AppIcon)') `
  "SourceFile=$($iconElem.SourceFile)"
Check 'ARPPRODUCTICON points to OpReasonIcon.ico' `
  ($null -ne $arpIconProp -and $arpIconProp.Value -eq 'OpReasonIcon.ico') `
  "got '$($arpIconProp.Value)'"

Write-Host '## Features, PATH, and shortcuts'

$installLevel = $xml.SelectSingleNode('/w:Wix/w:Product/w:Property[@Id="INSTALLLEVEL"]', $ns)
Check 'INSTALLLEVEL is 100' ($null -ne $installLevel -and $installLevel.Value -eq '100') "got '$($installLevel.Value)'"

$featCore = $xml.SelectSingleNode('//w:Feature[@Id="Core"]', $ns)
$featPathExe = $xml.SelectSingleNode('//w:Feature[@Id="PathExe"]', $ns)
$featPathPs = $xml.SelectSingleNode('//w:Feature[@Id="PathExe"]/w:Feature[@Id="PathPowerShellEntry"]', $ns)
$featStartMenu = $xml.SelectSingleNode('//w:Feature[@Id="StartMenuShortcut"]', $ns)
$featDesktop = $xml.SelectSingleNode('//w:Feature[@Id="DesktopShortcut"]', $ns)

Check 'Core feature is required (Level 1, Absent=disallow, ConfigurableDirectory=INSTALLFOLDER)' `
  ($null -ne $featCore -and $featCore.Level -eq '1' -and $featCore.Absent -eq 'disallow' -and $featCore.ConfigurableDirectory -eq 'INSTALLFOLDER') `
  "Level=$($featCore.Level) Absent=$($featCore.Absent) ConfigurableDirectory=$($featCore.ConfigurableDirectory)"
Check 'PathExe feature is on by default (Level 1)' ($null -ne $featPathExe -and $featPathExe.Level -eq '1') "Level=$($featPathExe.Level)"
Check 'PathPowerShellEntry is child of PathExe and opt-in (Level 1000)' ($null -ne $featPathPs -and $featPathPs.Level -eq '1000') "Level=$($featPathPs.Level)"
Check 'StartMenuShortcut feature is on by default (Level 1)' ($null -ne $featStartMenu -and $featStartMenu.Level -eq '1') "Level=$($featStartMenu.Level)"
Check 'DesktopShortcut feature is opt-in (Level 1000)' ($null -ne $featDesktop -and $featDesktop.Level -eq '1000') "Level=$($featDesktop.Level)"

$envExe = $xml.SelectSingleNode('//w:Environment[@Id="UserPathExe"]', $ns)
$envPs = $xml.SelectSingleNode('//w:Environment[@Id="UserPathPowerShellEntry"]', $ns)
Check 'PathExe appends [INSTALLFOLDER] to per-user PATH (System=no, Part=last, Permanent=no)' `
  ($null -ne $envExe -and $envExe.Name -eq 'PATH' -and $envExe.Value -eq '[INSTALLFOLDER]' -and $envExe.Part -eq 'last' -and $envExe.System -eq 'no' -and $envExe.Permanent -eq 'no') `
  "Name=$($envExe.Name) Value=$($envExe.Value) Part=$($envExe.Part) System=$($envExe.System) Permanent=$($envExe.Permanent)"
Check 'PathPowerShellEntry prepends [POWERSHELLENTRYDIR] to per-user PATH (System=no, Part=first, Permanent=no)' `
  ($null -ne $envPs -and $envPs.Name -eq 'PATH' -and $envPs.Value -eq '[POWERSHELLENTRYDIR]' -and $envPs.Part -eq 'first' -and $envPs.System -eq 'no' -and $envPs.Permanent -eq 'no') `
  "Name=$($envPs.Name) Value=$($envPs.Value) Part=$($envPs.Part) System=$($envPs.System) Permanent=$($envPs.Permanent)"

$startShortcut = $xml.SelectSingleNode('//w:DirectoryRef[@Id="ProgramMenuFolder"]//w:Shortcut[@Id="StartMenuShortcut"]', $ns)
$desktopShortcut = $xml.SelectSingleNode('//w:DirectoryRef[@Id="DesktopFolder"]//w:Shortcut[@Id="DesktopShortcut"]', $ns)
$shortcutRs = Get-Content -LiteralPath $shortcutRsPath -Raw

Check 'StartMenuShortcut matches shortcut.rs (op-reason, --settings, minimized, op-reason settings, non-advertised)' `
  ($null -ne $startShortcut `
    -and $startShortcut.Name -eq 'op-reason' `
    -and $startShortcut.Target -eq '[INSTALLFOLDER]op-reason.exe' `
    -and $startShortcut.Arguments -eq '--settings' `
    -and $startShortcut.WorkingDirectory -eq 'INSTALLFOLDER' `
    -and $startShortcut.Description -eq 'op-reason settings' `
    -and $startShortcut.Show -eq 'minimized' `
    -and $startShortcut.Advertise -eq 'no' `
    -and $shortcutRs -match 'const ARGS: &str = "--settings";' `
    -and $shortcutRs -match 'op-reason\.lnk' `
    -and $shortcutRs -match 'op-reason settings') `
  "Name=$($startShortcut.Name) Target=$($startShortcut.Target) Args=$($startShortcut.Arguments) Show=$($startShortcut.Show)"

Check 'DesktopShortcut creates op-reason.lnk targeting op-reason.exe --settings' `
  ($null -ne $desktopShortcut `
    -and $desktopShortcut.Name -eq 'op-reason' `
    -and $desktopShortcut.Target -eq '[INSTALLFOLDER]op-reason.exe' `
    -and $desktopShortcut.Arguments -eq '--settings' `
    -and $desktopShortcut.WorkingDirectory -eq 'INSTALLFOLDER' `
    -and $desktopShortcut.Description -eq 'op-reason settings' `
    -and $desktopShortcut.Show -eq 'minimized' `
    -and $desktopShortcut.Advertise -eq 'no') `
  "Name=$($desktopShortcut.Name) Target=$($desktopShortcut.Target) Args=$($desktopShortcut.Arguments)"

Write-Host '## Component GUIDs and per-user ICE compliance'

$components = @($xml.SelectNodes('//w:Component', $ns))
Check 'has 7 components' ($components.Count -eq 7) "got $($components.Count)"

$guids = @{}
$allGuidsValid = $true
$allKeyPathsHkcu = $true
$allFilesNotKeyPath = $true
foreach ($c in $components) {
  $g = $c.Guid
  if ($g -notmatch '^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}$') {
    $allGuidsValid = $false
  }
  if ($guids.ContainsKey($g.ToUpperInvariant())) {
    $allGuidsValid = $false
  }
  $guids[$g.ToUpperInvariant()] = $c.Id

  $kp = @($c.SelectNodes('w:RegistryValue[@Root="HKCU" and @KeyPath="yes"]', $ns))
  if ($kp.Count -ne 1) { $allKeyPathsHkcu = $false }

  $fileKp = @($c.SelectNodes('w:File[@KeyPath="yes"]', $ns))
  if ($fileKp.Count -ne 0) { $allFilesNotKeyPath = $false }
}
Check 'all component GUIDs are valid and unique' $allGuidsValid "checked $($components.Count) components"
Check 'UpgradeCode differs from all component GUIDs' (-not $guids.ContainsKey($product.UpgradeCode.ToUpperInvariant())) $product.UpgradeCode
Check 'every component has exactly one HKCU RegistryValue KeyPath (ICE38/43/57)' $allKeyPathsHkcu ''
Check 'no File is marked KeyPath=yes in per-user components' $allFilesNotKeyPath ''

$removeDirs = @($xml.SelectNodes('//w:RemoveFolder[@On="uninstall"]', $ns) | ForEach-Object { $_.Directory } | Sort-Object)
Check 'RemoveFolder cleans up INSTALLFOLDER, POWERSHELLENTRYDIR, and ProgramsFolder (ICE64)' `
  (($removeDirs -join ',') -eq 'INSTALLFOLDER,POWERSHELLENTRYDIR,ProgramsFolder') `
  "got '$($removeDirs -join ',')'"

Write-Host '## 1:1 file parity with internal/windist/dist.go (go tool windows-dist)'

$distText = Get-Content -LiteralPath $distPath -Raw
$msiScriptText = Get-Content -LiteralPath $msiScriptPath -Raw

function Extract-QuotedList([string]$Text, [string]$VarName) {
  if ($Text -notmatch ("(?m)^\`$" + [regex]::Escape($VarName) + "\s*=\s*@\(([^)]+)\)")) {
    throw "Could not find `$$VarName in script"
  }
  @([regex]::Matches($Matches[1], "'([^']+)'") | ForEach-Object { $_.Groups[1].Value })
}

function Extract-GoStringSlice([string]$Text, [string]$VarName) {
  if ($Text -notmatch ("(?ms)^var\s+" + [regex]::Escape($VarName) + "\s*=\s*\[\]string\{([^}]+)\}")) {
    throw "Could not find var $VarName in Go source"
  }
  @([regex]::Matches($Matches[1], '"([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
}

$distTop = Extract-GoStringSlice -Text $distText -VarName 'TopFiles'
$distEntry = Extract-GoStringSlice -Text $distText -VarName 'EntryFiles'
$msiTop = Extract-QuotedList -Text $msiScriptText -VarName 'top'
$msiEntry = Extract-QuotedList -Text $msiScriptText -VarName 'entry'

Check 'windows-msi.ps1 $top matches windist.TopFiles' (($distTop -join ',') -eq ($msiTop -join ',')) "dist=$($distTop -join ',') msi=$($msiTop -join ',')"
Check 'windows-msi.ps1 $entry matches windist.EntryFiles' (($distEntry -join ',') -eq ($msiEntry -join ',')) "dist=$($distEntry -join ',') msi=$($msiEntry -join ',')"
Check 'windows-msi.ps1 passes -dAppIcon to candle.exe' ($msiScriptText -match '"-dAppIcon=\$appIcon"') 'missing -dAppIcon'
Check 'windows-msi.ps1 passes -ext WixUtilExtension to light.exe' ($msiScriptText -match '-ext\s+WixUtilExtension') 'missing -ext WixUtilExtension'

$wantFiles = @(
  @('op-reason.exe') + ($distTop | ForEach-Object { Split-Path -Leaf $_ })
  $distEntry | ForEach-Object { 'powershell-entry/' + (Split-Path -Leaf $_) }
) | Sort-Object

$wxsFiles = @($xml.SelectNodes('//w:File', $ns) | ForEach-Object {
  $src = $_.Source
  if (-not $src.StartsWith('$(var.StageDir)\')) {
    throw "Unexpected File Source '$src'"
  }
  $src.Substring('$(var.StageDir)\'.Length).Replace('\', '/')
}) | Sort-Object

Check 'op-reason.wxs embeds the exact 11 files of op-reason-windows.zip' `
  (($wantFiles -join ',') -eq ($wxsFiles -join ',')) `
  "want=$($wantFiles -join ',')`nhave=$($wxsFiles -join ',')"

Write-Host '## LICENSE.rtf'

$rtfText = Get-Content -LiteralPath $rtfPath -Raw
Check 'LICENSE.rtf starts with {\rtf1 and ends with }' ($rtfText.StartsWith('{\rtf1') -and $rtfText.TrimEnd().EndsWith('}')) ''
Check 'LICENSE.rtf includes MIT License and Apache License 2.0' ($rtfText -match 'MIT License' -and $rtfText -match 'Apache License' -and $rtfText -match 'Version 2\.0') ''

Complete-Tests
