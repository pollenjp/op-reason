#Requires -Version 7
# Verifies that the built op-reason.exe embeds PE VS_VERSION_INFO (RT_VERSION) matching Cargo.toml, the full
# application manifest (RT_MANIFEST, type 24, id 1), and the multi-size application icon (RT_GROUP_ICON, type 14, id 1).
#
#   pwsh -File tests\windows\exe-resources.test.ps1 -Exe crates\op-reason-win\target\release\op-reason.exe
param(
  [Parameter(Mandatory)] [string] $Exe,
  [string] $CargoToml = ''
)
$ErrorActionPreference = 'Stop'

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $here 'lib.ps1')

$Exe = (Resolve-Path -LiteralPath $Exe).Path
if (-not $CargoToml) {
  $repoRoot = Split-Path -Parent (Split-Path -Parent $here)
  $CargoToml = Join-Path $repoRoot 'crates\op-reason-win\Cargo.toml'
}
$CargoToml = (Resolve-Path -LiteralPath $CargoToml).Path

$cargoText = Get-Content -LiteralPath $CargoToml -Raw
if ($cargoText -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"') {
  throw "Could not parse workspace version from $CargoToml"
}
$expectedStr = "$($Matches[1]).0"
$expectedVer = [version]$expectedStr

Write-Host "## 1. PE VS_VERSION_INFO ($Exe, expected $expectedStr)"
$vi = (Get-Item -LiteralPath $Exe).VersionInfo
$cmd = Get-Command -Name $Exe

Write-Host "  FileVersionRaw=$($vi.FileVersionRaw) ProductVersionRaw=$($vi.ProductVersionRaw) FileVersion=$($vi.FileVersion) ProductVersion=$($vi.ProductVersion) Get-Command.Version=$($cmd.Version)"
Write-Host "  ProductName=$($vi.ProductName) OriginalFilename=$($vi.OriginalFilename) InternalName=$($vi.InternalName) CompanyName=$($vi.CompanyName) FileDescription=$($vi.FileDescription)"

Check 'VersionInfo.FileVersionRaw matches Cargo.toml MAJOR.MINOR.PATCH.0' ($vi.FileVersionRaw -eq $expectedVer) "got=$($vi.FileVersionRaw) want=$expectedVer"
Check 'VersionInfo.ProductVersionRaw matches Cargo.toml MAJOR.MINOR.PATCH.0' ($vi.ProductVersionRaw -eq $expectedVer) "got=$($vi.ProductVersionRaw) want=$expectedVer"
Check 'VersionInfo.FileVersion string matches MAJOR.MINOR.PATCH.0' ($vi.FileVersion -eq $expectedStr) "got='$($vi.FileVersion)' want='$expectedStr'"
Check 'VersionInfo.ProductVersion string matches MAJOR.MINOR.PATCH.0' ($vi.ProductVersion -eq $expectedStr) "got='$($vi.ProductVersion)' want='$expectedStr'"
Check 'Get-Command Version matches MAJOR.MINOR.PATCH.0 (not 0.0.0.0)' ($cmd.Version -eq $expectedVer) "got=$($cmd.Version) want=$expectedVer"
Check 'ProductName is op-reason' ($vi.ProductName -eq 'op-reason') "got='$($vi.ProductName)'"
Check 'OriginalFilename is op-reason.exe' ($vi.OriginalFilename -eq 'op-reason.exe') "got='$($vi.OriginalFilename)'"
Check 'InternalName is op-reason' ($vi.InternalName -eq 'op-reason') "got='$($vi.InternalName)'"
Check 'CompanyName is pollenjp' ($vi.CompanyName -eq 'pollenjp') "got='$($vi.CompanyName)'"
Check 'FileDescription is non-empty' (-not [string]::IsNullOrWhiteSpace($vi.FileDescription)) "got='$($vi.FileDescription)'"

Write-Host "## 2. Embedded RT_MANIFEST (type=24, id=1)"
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class OpReasonPeManifestReader {
    private const uint LOAD_LIBRARY_AS_DATAFILE = 0x00000002;

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr LoadLibraryExW(string path, IntPtr hFile, uint flags);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool FreeLibrary(IntPtr hModule);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr FindResourceW(IntPtr hModule, IntPtr lpName, IntPtr lpType);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr LoadResource(IntPtr hModule, IntPtr hResInfo);

    [DllImport("kernel32.dll")]
    private static extern IntPtr LockResource(IntPtr hResData);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint SizeofResource(IntPtr hModule, IntPtr hResInfo);

    public static byte[] ReadResourceBytes(string path, int resourceId, int resourceType) {
        IntPtr hMod = LoadLibraryExW(path, IntPtr.Zero, LOAD_LIBRARY_AS_DATAFILE);
        if (hMod == IntPtr.Zero) {
            throw new InvalidOperationException("LoadLibraryExW failed: " + Marshal.GetLastWin32Error());
        }
        try {
            IntPtr hRes = FindResourceW(hMod, new IntPtr(resourceId), new IntPtr(resourceType));
            if (hRes == IntPtr.Zero) {
                throw new InvalidOperationException("Resource (type=" + resourceType + ", id=" + resourceId + ") not found: " + Marshal.GetLastWin32Error());
            }
            uint size = SizeofResource(hMod, hRes);
            if (size == 0) {
                throw new InvalidOperationException("SizeofResource returned 0: " + Marshal.GetLastWin32Error());
            }
            IntPtr hData = LoadResource(hMod, hRes);
            if (hData == IntPtr.Zero) {
                throw new InvalidOperationException("LoadResource failed: " + Marshal.GetLastWin32Error());
            }
            IntPtr ptr = LockResource(hData);
            if (ptr == IntPtr.Zero) {
                throw new InvalidOperationException("LockResource returned null");
            }
            byte[] buf = new byte[size];
            Marshal.Copy(ptr, buf, 0, (int)size);
            return buf;
        } finally {
            FreeLibrary(hMod);
        }
    }

    public static string ReadManifest(string path) {
        return Encoding.UTF8.GetString(ReadResourceBytes(path, 1, 24));
    }
}
'@

$manifestText = [OpReasonPeManifestReader]::ReadManifest($Exe)
Check 'RT_MANIFEST starts directly with XML declaration (no leading whitespace)' ($manifestText.StartsWith('<?xml ')) "prefix='$($manifestText.Substring(0, [Math]::Min(40, $manifestText.Length)))'"

[xml]$doc = $manifestText
$ns = [System.Xml.XmlNamespaceManager]::new($doc.NameTable)
$ns.AddNamespace('asm', 'urn:schemas-microsoft-com:asm.v1')
$ns.AddNamespace('asmv3', 'urn:schemas-microsoft-com:asm.v3')
$ns.AddNamespace('ws2005', 'http://schemas.microsoft.com/SMI/2005/WindowsSettings')
$ns.AddNamespace('ws2016', 'http://schemas.microsoft.com/SMI/2016/WindowsSettings')
$ns.AddNamespace('ws2019', 'http://schemas.microsoft.com/SMI/2019/WindowsSettings')
$ns.AddNamespace('ws2024', 'http://schemas.microsoft.com/SMI/2024/WindowsSettings')

$appId = $doc.SelectSingleNode('/asm:assembly/asm:assemblyIdentity', $ns)
Check 'assemblyIdentity has name=op-reason, processorArchitecture=*, version=MAJOR.MINOR.PATCH.0' `
  ($null -ne $appId -and $appId.GetAttribute('name') -eq 'op-reason' -and $appId.GetAttribute('processorArchitecture') -eq '*' -and $appId.GetAttribute('version') -eq $expectedStr) `
  "got=$($appId.OuterXml)"

$cc = $doc.SelectSingleNode('/asm:assembly/asm:dependency/asm:dependentAssembly/asm:assemblyIdentity[@name="Microsoft.Windows.Common-Controls"]', $ns)
Check 'Common-Controls v6.0.0.0 dependency is present' `
  ($null -ne $cc -and $cc.GetAttribute('version') -eq '6.0.0.0' -and $cc.GetAttribute('publicKeyToken') -eq '6595b64144ccf1df') `
  "got=$($cc.OuterXml)"

$dpiAware = $doc.SelectSingleNode('/asm:assembly/asmv3:application/asmv3:windowsSettings/ws2005:dpiAware', $ns)
$dpiAwareness = $doc.SelectSingleNode('/asm:assembly/asmv3:application/asmv3:windowsSettings/ws2016:dpiAwareness', $ns)
Check 'DPI awareness is PerMonitorV2 (dpiAware=true/pm, dpiAwareness contains permonitorv2)' `
  ($null -ne $dpiAware -and $dpiAware.InnerText -eq 'true/pm' -and $null -ne $dpiAwareness -and $dpiAwareness.InnerText -match '(?i)permonitorv2') `
  "dpiAware='$($dpiAware.InnerText)' dpiAwareness='$($dpiAwareness.InnerText)'"

$exec = $doc.SelectSingleNode('/asm:assembly/asmv3:trustInfo/asmv3:security/asmv3:requestedPrivileges/asmv3:requestedExecutionLevel', $ns)
Check 'requestedExecutionLevel is asInvoker with uiAccess=false' `
  ($null -ne $exec -and $exec.GetAttribute('level') -eq 'asInvoker' -and $exec.GetAttribute('uiAccess') -eq 'false') `
  "got=$($exec.OuterXml)"

$console = $doc.SelectSingleNode('/asm:assembly/asmv3:application/asmv3:windowsSettings/ws2024:consoleAllocationPolicy', $ns)
Check 'consoleAllocationPolicy is detached' `
  ($null -ne $console -and $console.InnerText -eq 'detached') `
  "got=$($console.OuterXml)"

$codePage = $doc.SelectSingleNode('/asm:assembly/asmv3:application/asmv3:windowsSettings/ws2019:activeCodePage', $ns)
Check 'activeCodePage is UTF-8' `
  ($null -ne $codePage -and $codePage.InnerText -eq 'UTF-8') `
  "got=$($codePage.OuterXml)"

Write-Host "## 3. Embedded RT_GROUP_ICON (type=14, id=1)"
$grpBytes = [OpReasonPeManifestReader]::ReadResourceBytes($Exe, 1, 14)
$grpReserved = [BitConverter]::ToUInt16($grpBytes, 0)
$grpType = [BitConverter]::ToUInt16($grpBytes, 2)
$grpCount = [BitConverter]::ToUInt16($grpBytes, 4)
# GRPICONDIRENTRY is 14 bytes (vs 16 bytes in an .ico file): bWidth(1) bHeight(1) ... nID(2)
$grpSizes = @()
for ($i = 0; $i -lt $grpCount; $i++) {
  $off = 6 + $i * 14
  $w = $grpBytes[$off]; if ($w -eq 0) { $w = 256 }
  $grpSizes += [int]$w
}
$grpSizesSorted = ($grpSizes | Sort-Object) -join ','
Write-Host "  GRPICONDIR reserved=$grpReserved type=$grpType count=$grpCount sizes=$grpSizesSorted"
Check 'RT_GROUP_ICON id=1 has valid header (reserved=0, type=1)' ($grpReserved -eq 0 -and $grpType -eq 1) "reserved=$grpReserved type=$grpType"
Check 'RT_GROUP_ICON id=1 embeds all 7 sizes (16,24,32,48,64,128,256)' ($grpSizesSorted -eq '16,24,32,48,64,128,256') "got='$grpSizesSorted'"

Add-Type -AssemblyName System.Drawing
$extracted = [System.Drawing.Icon]::ExtractAssociatedIcon($Exe)
try {
  Check 'ExtractAssociatedIcon returns a non-null icon with positive dimensions' `
    ($null -ne $extracted -and $extracted.Width -gt 0 -and $extracted.Height -gt 0) `
    "icon=$($extracted.Width)x$($extracted.Height)"
} finally {
  if ($null -ne $extracted) { $extracted.Dispose() }
}

Complete-Tests
