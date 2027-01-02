#Requires -Version 7
# Screenshots and timings on a Windows runner, with the fake op.exe: op-reason.exe (its entry face, and its runner face
# `--run` as a WSL call starts it) next to the PowerShell entry of the same tree (-Entry op-reason.ps1, -EntryCmd
# op-reason.cmd) and its launcher started directly (-Launcher launcher.ps1: the second half of every call through the
# PowerShell entry, and the fallback of a WSL call). The numbers help to choose a Windows entry (README).
#
#   pwsh -File .github/scripts/windows-exe-shots.ps1 -Exe target\release\op-reason.exe -FakeOp target\debug\op.exe `
#     -Launcher launcher\launcher.ps1 -Entry windows\op-reason.ps1 -EntryCmd windows\op-reason.cmd -Out shots
#
# Writes <Out>\*.png (the window per scene, and the whole screen once), <Out>\timing.json and <Out>\timing.md, and
# appends timing.md to the job summary. Every window of the exe shows its language switch ("English | " and the
# Japanese name); one scene clicks the Japanese name in an English window with the real mouse and shows the window
# after the switch. The scenes with an op inject template show the references it reads: ID references as links (an
# account.json is put in place first), "and N more", and, without account.json, the line that says why there are no
# links (docs/superpowers/specs/2026-11-17-refs-in-window-design.md). Timings are black-box: from starting the process until a visible window with the expected title
# exists (FindWindow), and until the process exits. Two scenes run a batch of three calls in one window, the first one
# running, and two show a pre-approval: its first call's window and the window that stays
# (docs/superpowers/specs/2026-12-06-batch-approval-design.md).
#
# With -FakeSsh (crates/op-reason-win/fake-ssh), the SSH relay (op-reason.exe --ssh-agent) too: its window for a call
# from WSL (a copy of fake-ssh named wsl.exe stands for the interop host, OPREASON_SSH_CALL for op-reason-ssh's facts),
# per-call for Claude Code in Japanese and for a person's command in English (with the button that allows the
# terminal), and show-only in English (docs/superpowers/specs/2026-11-17-ssh-relay-design.md). Then its toasts in
# Japanese: two calls allowed with a click each, then three signatures of the first and one of the second pass without
# a window; their client is a copy of fake-ssh named ssh.exe with an ssh command line (the second one long, with a long
# destination), so that the toasts show the command and the destination as for a real ssh; the toast window and the
# whole screen are saved with CAPTUREBLT, which layered windows need
# (docs/superpowers/specs/2026-11-18-pass-toasts-design.md). Then the relay's icon in the notification area with its
# menu open (the notification area's context-menu message posted to the icon's window).
#
# After a click on Allow (docs/superpowers/specs/2026-11-26-prompt-guide-design.md): with nothing from 1Password for two
# seconds, the window lights up and a pointer points at the tray (the window, the pointer and the whole screen; dark and
# light); with a window of the fake agent in front, which stands for 1Password's prompt, the window says to approve there.
#
# A call of Claude Code's PowerShell tool (claude.exe and ssh.exe copies of fake-ssh, the launcher's very line): the
# window asks for this ssh, with the process tree from Claude Code down to ssh.exe, the box on ssh.exe's row, the frames
# of this ssh and of this call, and three buttons (docs/superpowers/specs/2026-11-27-relay-process-tree-design.md), in
# Japanese and, in the light mode, in English.
#
# A WSL call of Claude Code whose root command and ssh command are longer than the window shows: the rows with their
# lengths and buttons under the box and the ssh command, then the full-text window that a click on the first button
# opens next to the window (the button found by clicking down the column of the rows' buttons), in Japanese and, in the
# light mode, in English (docs/superpowers/specs/2026-12-06-relay-full-command-design.md).
#
# A call from WSL whose reason op-reason's hook took from the description of a Bash call: the label above the reason
# says so, in English and in Japanese (docs/superpowers/specs/2026-12-06-ssh-reason-hook-design.md, section 7).
#
# Every scene runs in Windows' dark app mode (AppsUseLightTheme 0, which op-reason's windows and toasts follow); the
# window of an op call with references, the relay's windows and its toasts again in the light mode, named `<scene>-light`
# (docs/superpowers/specs/2026-11-26-modern-window-design.md). The value is put back at the end.
#
# The settings window (op-reason.exe --settings) in English and in Japanese, with a temporary profile where the skill is
# placed on Windows, and, with -FakeSsh, two WSL distributions through the fake wsl.exe: one that runs without the
# skill and one that does not run (docs/superpowers/specs/2026-11-23-settings-design.md). With -FakeSsh, then once
# more with a relay on the default pipe that remembers a denial (a click on Deny) and an allowance: the row of the
# remembered answers in the SSH relay group, the denial first and in red
# (docs/superpowers/specs/2026-12-10-forget-answers-design.md).
#
# ASCII only: Japanese strings are written as \u escapes (Windows PowerShell would misread a file without a BOM).
[CmdletBinding()]
param(
  [Parameter(Mandatory)] [string] $Exe,
  [Parameter(Mandatory)] [string] $FakeOp,
  [Parameter(Mandatory)] [string] $Launcher,
  [Parameter(Mandatory)] [string] $Entry,
  [Parameter(Mandatory)] [string] $EntryCmd,
  [Parameter(Mandatory)] [string] $Out,
  [string] $FakeSsh = '',
  [int] $Runs = 10
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class OpReasonShots {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint dx, uint dy, uint data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr h);
  [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr h, IntPtr dc);
  [DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr dst, int x, int y, int w, int h, IntPtr src, int sx, int sy, uint rop);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
  [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr h);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
}
'@
[void][OpReasonShots]::SetProcessDPIAware()

# Windows' app mode, which op-reason's windows read when they open: dark or light for the scenes, put back at the end.
$personalize = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
$themeBefore = (Get-ItemProperty -Path $personalize -Name AppsUseLightTheme -ErrorAction SilentlyContinue).AppsUseLightTheme
function Set-AppTheme([ValidateSet('dark', 'light')] [string] $Theme) {
  if (-not (Test-Path $personalize)) { New-Item -Path $personalize -Force | Out-Null }
  Set-ItemProperty -Path $personalize -Name AppsUseLightTheme -Value ([int]($Theme -eq 'light')) -Type DWord
}
function Restore-AppTheme {
  if ($null -eq $themeBefore) {
    Remove-ItemProperty -Path $personalize -Name AppsUseLightTheme -ErrorAction SilentlyContinue
  } else {
    Set-ItemProperty -Path $personalize -Name AppsUseLightTheme -Value $themeBefore -Type DWord
  }
}

$u = { param($s) [regex]::Unescape($s) }
$TitleJa = & $u '1Password CLI \u306e\u627f\u8a8d\u306e\u4f9d\u983c'
$TitleEn = '1Password CLI approval request'
$ResolveTitleJa = & $u '\u30ea\u30f3\u30af\u8868\u793a\u306e\u305f\u3081\u306e\u5185\u90e8\u53d6\u5f97'
$ResolveTitleEn = 'Internal lookup for item links'

$Exe = (Resolve-Path $Exe).Path
$FakeOp = (Resolve-Path $FakeOp).Path
$Launcher = (Resolve-Path $Launcher).Path
$Entry = (Resolve-Path $Entry).Path
$EntryCmd = (Resolve-Path $EntryCmd).Path
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$work = Join-Path ([IO.Path]::GetTempPath()) ("op-reason-shots-" + [guid]::NewGuid())
New-Item -ItemType Directory -Force -Path $work | Out-Null

# Starts one process. LOCALAPPDATA points at a scratch directory so that records stay out of the runner profile.
# -OwnConsole: a console of its own without a window (what it starts may change its console's code page).
function Start-Proc([string] $File, [string[]] $Arguments, [hashtable] $Env, [switch] $OwnConsole) {
  $psi = [Diagnostics.ProcessStartInfo]::new($File)
  foreach ($a in $Arguments) { $psi.ArgumentList.Add($a) }
  $psi.UseShellExecute = $false
  $psi.CreateNoWindow = [bool]$OwnConsole
  $psi.RedirectStandardInput = $true
  $psi.RedirectStandardOutput = $true
  $psi.RedirectStandardError = $true
  $psi.Environment['OPREASON_OP_EXE'] = $FakeOp
  $psi.Environment['LOCALAPPDATA'] = $work
  $psi.Environment['OPREASON_SOUND'] = 'off'
  $psi.Environment['OPREASON_TEST_WINDOW'] = '0'
  foreach ($k in @('OP_SERVICE_ACCOUNT_TOKEN', 'OP_CONNECT_HOST', 'OP_CONNECT_TOKEN', 'CLAUDECODE', 'CLAUDE_PID', 'WT_SESSION')) {
    [void]$psi.Environment.Remove($k)
  }
  if ($Env) { foreach ($k in $Env.Keys) { $psi.Environment[$k] = [string]$Env[$k] } }
  $p = [Diagnostics.Process]::Start($psi)
  $p.StandardInput.Close()
  [void]$p.StandardOutput.ReadToEndAsync()
  [void]$p.StandardError.ReadToEndAsync()
  return $p
}

# The place as both entries show it (repo and branch from git, the directory with ~).
$origin = (git config --get remote.origin.url) -replace '\.git$', '' -replace '/$', ''
$repo = ($origin -split '[:/]')[-2] + '/' + ($origin -split '[:/]')[-1]
$branch = git symbolic-ref --short -q HEAD
if (-not $branch) { $branch = '(detached ' + (git rev-parse --short=7 HEAD) + ')' }
$cwd = (Get-Location).Path
if ($env:USERPROFILE -and $cwd.StartsWith($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase)) {
  $cwd = '~' + $cwd.Substring($env:USERPROFILE.Length)
}

# The payload of one desktop call (the launcher contract, docs/architecture/README.md). $Herdr and $Notes are what only a
# WSL call sends.
function New-Payload([string[]] $OpArgs, [string] $Lang, [hashtable] $Caller, [string] $Reason, [string] $Command, $Herdr = $null, $Notes = @(), $Refs = $null) {
  $facts = [ordered]@{
    time    = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss')
    caller  = $Caller
    herdr   = $Herdr
    place   = [ordered]@{ repo = $repo; branch = $branch; cwd = $cwd }
    reason  = $Reason
    command = $Command
    notes   = @($Notes)
  }
  if ($Refs) { $facts.refs = $Refs }
  $payload = [ordered]@{
    v        = 1
    mode     = 'desktop'
    op       = $FakeOp
    args64   = @($OpArgs | ForEach-Object { [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($_)) })
    lang     = $Lang
    lock     = 'held'
    lockWait = 90
    stderr   = 'inherit'
    facts    = $facts
  }
  $payload | ConvertTo-Json -Compress -Depth 6 -EscapeHandling EscapeNonAscii
}

# Starts the launcher for one desktop call.
function Start-Launcher([string[]] $OpArgs, [string] $Lang, [hashtable] $Caller, [string] $Reason, [string] $Command, [hashtable] $Env) {
  $all = @{ OPREASON_PAYLOAD = (New-Payload $OpArgs $Lang $Caller $Reason $Command) }
  if ($Env) { foreach ($k in $Env.Keys) { $all[$k] = $Env[$k] } }
  Start-Proc 'powershell.exe' @('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-OutputFormat', 'Text', '-File', $Launcher) $all
}

# Starts op-reason.exe --run as a WSL call starts it (without a status file: the payload names none).
function Start-Run([string] $Payload, [hashtable] $Env) {
  $all = @{ OPREASON_PAYLOAD = $Payload }
  if ($Env) { foreach ($k in $Env.Keys) { $all[$k] = $Env[$k] } }
  Start-Proc $Exe @('--run') $all
}

# The PowerShell entry as a program or cmd.exe runs it (the shim starts powershell.exe -File op-reason.ps1), and
# powershell.exe -File op-reason.ps1 without cmd.exe in front.
function Start-EntryCmd([string[]] $Arguments, [hashtable] $Env) {
  Start-Proc 'cmd.exe' (@('/d', '/c', $EntryCmd) + $Arguments) $Env
}
function Start-EntryPs1([string[]] $Arguments, [hashtable] $Env) {
  Start-Proc 'powershell.exe' (@('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', $Entry) + $Arguments) $Env
}

# Waits until a visible top-level window with the title exists (matching launcher.ps1 titles as well as op-reason.exe's
# "op-reason -- <title>" and "[TEST] op-reason -- <title>" captions). Returns the handle (or zero on time-out).
$AppCaptionPrefix = & $u 'op-reason \u2014 '
function Wait-Window([string] $Title, [int] $TimeoutMs = 30000) {
  $candidates = @("$AppCaptionPrefix$Title", "[TEST] $AppCaptionPrefix$Title", $Title)
  $sw = [Diagnostics.Stopwatch]::StartNew()
  while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
    # [NullString]::Value: PowerShell would pass $null as "" (a class named ""), which matches no window
    foreach ($t in $candidates) {
      $h = [OpReasonShots]::FindWindowW([NullString]::Value, $t)
      if ($h -ne [IntPtr]::Zero -and [OpReasonShots]::IsWindowVisible($h)) { return $h }
    }
    [Threading.Thread]::Sleep(1)
  }
  return [IntPtr]::Zero
}

function Save-Rect([int] $Left, [int] $Top, [int] $Width, [int] $Height, [string] $Path, [switch] $Layered) {
  $bmp = [Drawing.Bitmap]::new($Width, $Height)
  $g = [Drawing.Graphics]::FromImage($bmp)
  if ($Layered) {
    # SRCCOPY | CAPTUREBLT (CopyFromScreen takes no combination of the two)
    $dst = $g.GetHdc()
    $src = [OpReasonShots]::GetDC([IntPtr]::Zero)
    [void][OpReasonShots]::BitBlt($dst, 0, 0, $Width, $Height, $src, $Left, $Top, 0x40CC0020)
    [void][OpReasonShots]::ReleaseDC([IntPtr]::Zero, $src)
    $g.ReleaseHdc($dst)
  } else {
    $g.CopyFromScreen($Left, $Top, 0, 0, $bmp.Size)
  }
  $bmp.Save($Path, [Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose()
  $bmp.Dispose()
}

function Save-Window([IntPtr] $Handle, [string] $Path, [switch] $Layered) {
  $r = [OpReasonShots+RECT]::new()
  [void][OpReasonShots]::GetWindowRect($Handle, [ref]$r)
  $m = 8
  Save-Rect ($r.Left - $m) ($r.Top - $m) ($r.Right - $r.Left + 2 * $m) ($r.Bottom - $r.Top + 2 * $m) $Path -Layered:$Layered
}

function Save-Screen([string] $Path, [switch] $Layered) {
  $b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
  Save-Rect $b.Left $b.Top $b.Width $b.Height $Path -Layered:$Layered
}

# Waits until a visible window of the class exists. Returns the handle (or zero on time-out).
function Wait-ClassWindow([string] $Class, [int] $TimeoutMs = 10000) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
    $h = [OpReasonShots]::FindWindowW($Class, [NullString]::Value)
    if ($h -ne [IntPtr]::Zero -and [OpReasonShots]::IsWindowVisible($h)) { return $h }
    [Threading.Thread]::Sleep(5)
  }
  return [IntPtr]::Zero
}

try {
Set-AppTheme dark

# --- screenshots

$reasonJa = & $u '\u30c7\u30d7\u30ed\u30a4\u306e\u305f\u3081\u306b Proxmox \u306e API \u306e token \u3092\u8aad\u3080'
$longReason = 'Read the API token of the staging cluster to rotate the deploy key, then write the new key back to the vault item so that the nightly job can pick it up without anyone copying secrets by hand'
$readArgs = @('read', 'op://Private/proxmox/token')
$claudeEnv = @{ OPREASON_LANG = 'ja'; CLAUDECODE = '1'; CLAUDE_PID = '4242'; CLAUDE_CODE_SESSION_ID = 'demo' }
# What a WSL call from Claude Code in a herdr pane sends, after the watchdog cleared a shared approval
$wslPayload = New-Payload $readArgs 'ja' ([ordered]@{ type = 'claude'; pid = 4242; session = 'demo'; detail = $null }) $reasonJa `
  'op read op://Private/proxmox/token' ([ordered]@{ workspace = 'w1'; label = (& $u '\u30c7\u30d7\u30ed\u30a4'); pane = 'w1:p2' }) `
  @([ordered]@{ kind = 'shared-cleared' })
# An op inject template with ten references, three of them ID references (made-up IDs), and the account copy that
# links them
$tplRefs = @(
  'op://abcdefghijklmnopqrstuvwxyz/0123456789abcdefghijklmnop/password',
  'op://abcdefghijklmnopqrstuvwxyz/0123456789abcdefghijklmnop/username',
  'op://Private/proxmox/token',
  'op://$APP_ENV/sentry/dsn',
  'op://Shared/aws/access-key-id',
  'op://Shared/aws/secret-access-key',
  'op://zyxwvutsrqponmlkjihgfedcba/abcdefghij0123456789klmnop/token',
  'op://Shared/slack/webhook',
  'op://Private/ssh/private key',
  'op://Shared/smtp/password'
)
$tplPath = Join-Path $work 'app.env.tpl'
$tplLines = @('DB_HOST=db.internal') + @($tplRefs | ForEach-Object { 'VALUE_' + [array]::IndexOf($tplRefs, $_) + '={{ ' + $_ + ' }}' })
Set-Content -LiteralPath $tplPath -Value ($tplLines -join "`n") -Encoding utf8NoBOM
New-Item -ItemType Directory -Force -Path (Join-Path $work 'op-reason') | Out-Null
Set-Content -LiteralPath (Join-Path $work 'op-reason\account.json') -NoNewline -Encoding utf8NoBOM `
  -Value '{"v":1,"accounts":[{"id":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","host":"example.1password.com"}]}'
$firstDir = Join-Path $work 'first-call'
New-Item -ItemType Directory -Force -Path $firstDir | Out-Null
$reasonTpl = & $u '\u30c6\u30f3\u30d7\u30ec\u30fc\u30c8\u304b\u3089 .env \u3092\u4f5c\u308b'
$injectArgs = @('inject', '-i', $tplPath, '-o', '.env')
$injectCommand = 'op inject -i ' + $tplPath + ' -o .env'
$wslRefs = [ordered]@{ total = 10; from = @([ordered]@{ kind = 'stdin' }); list = @($tplRefs | Select-Object -First 8) }
$wslRefsPayload = New-Payload @('inject', '-o', '.env') 'ja' ([ordered]@{ type = 'claude'; pid = 4242; session = 'demo'; detail = $null }) $reasonTpl `
  'op inject -o .env' $null @() $wslRefs
# A batch of three calls (design 2026-12-06-batch-approval-design.md §3): a read, a change and a deletion, with made-up
# item IDs; each fake call sleeps, so that the window shows the first call running and the others waiting
function Write-Batch([string] $Path, [string] $Reason, [string] $ChangeReason, [string] $DeleteReason) {
  $batch = [ordered]@{
    reason = $Reason
    calls  = @(
      [ordered]@{ args = @('item', 'get', 'deploy token', '--vault', 'Private', '--fields', 'notesPlain') },
      [ordered]@{ args = @('item', 'edit', 'kv2xr7c3fy6bqpuxl5ttm4wa3e', '--vault', 'Private', 'notesPlain=rotated'); reason = $ChangeReason },
      [ordered]@{ args = @('item', 'delete', 'h4b2d7nq3x5mzr8wt6ycpk9eau', '--vault', 'Private'); reason = $DeleteReason }
    )
  }
  Set-Content -LiteralPath $Path -Value (ConvertTo-Json -InputObject $batch -Depth 6) -Encoding utf8NoBOM
}
$batchJa = Join-Path $work 'batch-ja.json'
Write-Batch $batchJa (& $u '\u5931\u6557\u3057\u305f\u30c7\u30d7\u30ed\u30a4\u304c\u6b8b\u3057\u305f API \u306e token \u306e\u91cd\u8907\u3092\u7247\u4ed8\u3051\u308b') `
  (& $u '\u6b8b\u3059\u65b9\u306e\u9805\u76ee\u306e\u30e1\u30e2\u306b\u3001\u56de\u3057\u305f\u3053\u3068\u3092\u66f8\u304f') (& $u '\u53e4\u3044\u65b9\u306e\u9805\u76ee\u3092\u6d88\u3059')
$batchEn = Join-Path $work 'batch-en.json'
Write-Batch $batchEn 'Clean up the duplicate API tokens left by the failed deploy' 'Note on the copy that stays that it was rotated' 'Delete the older copy'
$fakeItemsJson = '[{"id":"ponmlkjihgfedcba9876543210","title":"proxmox","vault":{"id":"abcdefghijklmnopqrstuvwxyz","name":"Private"}},' +
  '{"id":"11111111111111111111111111","title":"deploy token","vault":{"id":"abcdefghijklmnopqrstuvwxyz","name":"Private"}},' +
  '{"id":"kv2xr7c3fy6bqpuxl5ttm4wa3e","title":"API token (active)","vault":{"id":"abcdefghijklmnopqrstuvwxyz","name":"Private"}},' +
  '{"id":"h4b2d7nq3x5mzr8wt6ycpk9eau","title":"API token (old)","vault":{"id":"abcdefghijklmnopqrstuvwxyz","name":"Private"}},' +
  '{"id":"22222222222222222222222222","title":"aws","vault":{"id":"zyxwvutsrqponmlkjihgfedcba","name":"Shared"}},' +
  '{"id":"33333333333333333333333333","title":"slack","vault":{"id":"zyxwvutsrqponmlkjihgfedcba","name":"Shared"}}]'
$fakeWhoamiJson = '{"url":"https://example.1password.com/","account_uuid":"ABCDEFGHIJKLMNOPQRSTUVWXYZ"}'
$resolveMetaEnv = @{ FAKE_WHOAMI_RC = '0'; FAKE_WHOAMI_OUT = $fakeWhoamiJson; FAKE_ITEM_LIST_OUT = $fakeItemsJson }
$reasonDeleteJa = & $u '\u53e4\u3044\u30c7\u30d7\u30ed\u30a4\u7528\u306e API token \u306e\u9805\u76ee\u3092\u6d88\u3059'
$idDeleteArgs = @('--reason', $reasonDeleteJa, 'item', 'delete', 'kv2xr7c3fy6bqpuxl5ttm4wa3e', '--vault', 'abcdefghijklmnopqrstuvwxyz')
$namedDeleteArgsJa = @('--reason', $reasonDeleteJa, 'item', 'delete', 'deploy token', '--vault', 'Private')
$namedDeleteArgsEn = @('--reason', 'Delete the duplicate deploy token item', 'item', 'delete', 'deploy token', '--vault', 'Private')
$missingDeleteArgsJa = @('--reason', $reasonDeleteJa, 'item', 'delete', 'no-such-item', '--vault', 'Private')
$batchNotFoundEn = Join-Path $work 'batch-notfound-en.json'
Set-Content -LiteralPath $batchNotFoundEn -Encoding utf8NoBOM -Value (ConvertTo-Json -Depth 6 -InputObject ([ordered]@{
  reason = 'Inspect resolved link and missing items before deleting'
  calls  = @(
    [ordered]@{ args = @('item', 'get', 'deploy token', '--vault', 'Private', '--fields', 'notesPlain') },
    [ordered]@{ args = @('item', 'delete', 'missing-deploy-token', '--vault', 'Private'); reason = 'Delete the missing item' },
    [ordered]@{ args = @('read', 'op://Private/missing-secret/token'); reason = 'Read a missing reference' }
  )
}))
$scenes = @(
  @{ name = '01-exe-claude-ja'; title = $TitleJa; env = ($claudeEnv + $resolveMetaEnv); args = @('--reason', $reasonJa) + $readArgs },
  @{ name = '02-entry-claude-ja'; title = $TitleJa; entry = $true; env = $claudeEnv; args = @('--reason', $reasonJa) + $readArgs },
  @{ name = '03-exe-person-en'; title = $TitleEn; env = (@{ OPREASON_LANG = 'en'; WT_SESSION = '00000000-0000-0000-0000-000000000000' } + $resolveMetaEnv);
     args = @('--reason', 'Read the Proxmox API token to create a VM') + $readArgs },
  @{ name = '04-exe-others-ja'; title = $TitleJa; env = (@{ OPREASON_LANG = 'ja' } + $resolveMetaEnv); others = $true;
     args = @('--reason', $reasonJa, 'item', 'get', 'proxmox', '--fields', 'password') },
  @{ name = '05-exe-long-en'; title = $TitleEn; env = @{ OPREASON_LANG = 'en' };
     args = @('--reason', $longReason, 'item', 'create', '--category', 'login', '--title', 'deploy key', 'username=ci', 'password=not-shown') },
  @{ name = '06-run-wsl-ja'; title = $TitleJa; run = $wslPayload; env = $resolveMetaEnv },
  @{ name = '09-exe-refs-links-ja'; title = $TitleJa; env = ($claudeEnv + $resolveMetaEnv); args = @('--reason', $reasonTpl) + $injectArgs },
  @{ name = '10-exe-refs-first-call-en'; title = $TitleEn; env = @{ OPREASON_LANG = 'en'; LOCALAPPDATA = $firstDir };
     args = @('--reason', 'Write .env from the template') + $injectArgs },
  @{ name = '11-run-refs-wsl-ja'; title = $TitleJa; run = $wslRefsPayload; env = $resolveMetaEnv },
  @{ name = '12-entry-refs-links-ja'; title = $TitleJa; entry = $true; env = $claudeEnv; args = @('--reason', $reasonTpl) + $injectArgs },
  @{ name = '13-exe-batch-ja'; title = $TitleJa; env = ($claudeEnv + $resolveMetaEnv); args = @('--batch', $batchJa) },
  @{ name = '14-exe-batch-en'; title = $TitleEn; env = (@{ OPREASON_LANG = 'en'; WT_SESSION = '00000000-0000-0000-0000-000000000000' } + $resolveMetaEnv);
     args = @('--batch', $batchEn) },
  @{ name = '25-exe-test-mode-ja'; title = $TitleJa; env = ($claudeEnv + $resolveMetaEnv + @{ OPREASON_TEST_WINDOW = '1' }); args = @('--reason', $reasonJa) + $readArgs },
  @{ name = '26-exe-item-link-id-ja'; title = $TitleJa; env = $claudeEnv; args = $idDeleteArgs },
  @{ name = '26-entry-item-link-id-ja'; title = $TitleJa; entry = $true; env = $claudeEnv; args = $idDeleteArgs },
  @{ name = '27-exe-resolve-prestage-ja'; title = $ResolveTitleJa;
     env = ($claudeEnv + $resolveMetaEnv + @{ FAKE_RESOLVE_SLEEP_MS = '4000'; FAKE_SLEEP_MS = '100' }); args = $namedDeleteArgsJa },
  @{ name = '27-exe-resolve-prestage-en'; title = $ResolveTitleEn;
     env = (@{ OPREASON_LANG = 'en'; WT_SESSION = '00000000-0000-0000-0000-000000000000'; FAKE_RESOLVE_SLEEP_MS = '4000'; FAKE_SLEEP_MS = '100' } + $resolveMetaEnv);
     args = $namedDeleteArgsEn },
  @{ name = '28-exe-item-link-resolved-ja'; title = $TitleJa; env = ($claudeEnv + $resolveMetaEnv); args = $namedDeleteArgsJa },
  @{ name = '29-exe-item-link-notfound-ja'; title = $TitleJa; env = ($claudeEnv + $resolveMetaEnv); args = $missingDeleteArgsJa },
  @{ name = '30-exe-batch-notfound-en'; title = $TitleEn;
     env = (@{ OPREASON_LANG = 'en'; WT_SESSION = '00000000-0000-0000-0000-000000000000'; FAKE_SLEEP_MS = '2000' } + $resolveMetaEnv);
     args = @('--batch', $batchNotFoundEn) }
)
# Minimize the runner's own windows (its console shows job logs), so that the screen shot shows only our window.
(New-Object -ComObject Shell.Application).MinimizeAll()
[Threading.Thread]::Sleep(1000)
$screenTaken = $false
# One scene of $scenes, saved as <Name>.png.
function Invoke-Scene($s, [string] $Name) {
  $other = $null
  if ($s.others) {
    # an op.exe that is not ours: the window shows the orange line
    $other = Start-Proc $FakeOp @('vault', 'list') @{ FAKE_SLEEP_MS = '15000' }
    [Threading.Thread]::Sleep(300)
  }
  $runEnv = @{ FAKE_SLEEP_MS = if ($s.entry) { '6000' } else { '4000' } }
  if ($s.env) { foreach ($k in $s.env.Keys) { $runEnv[$k] = $s.env[$k] } }
  if ($s.entry) {
    $p = Start-EntryPs1 $s.args $runEnv
  } elseif ($s.run) {
    $p = Start-Run $s.run $runEnv
  } else {
    $p = Start-Proc $Exe $s.args $runEnv
  }
  $h = Wait-Window $s.title
  if ($h -eq [IntPtr]::Zero) { throw "no window for scene $Name" }
  [Threading.Thread]::Sleep(800)
  Save-Window $h (Join-Path $Out "$Name.png")
  if (-not $script:screenTaken) {
    Save-Screen (Join-Path $Out '00-screen.png')
    $script:screenTaken = $true
  }
  $p.WaitForExit()
  if ($p.ExitCode -ne 0) { throw "scene $Name exited with $($p.ExitCode)" }
  if ($other) { $other.Kill(); $other.WaitForExit() }
}
foreach ($s in $scenes) { Invoke-Scene $s $s.name }
# A pre-approval (docs/superpowers/specs/2026-12-06-batch-approval-design.md §4): the first call's window while 1Password
# would ask, then the window that stays while the other calls may run; then op-reason --pre-approve end. Not fatal: the
# behaviour is tested in crates/op-reason-win/tests/exe.rs, these are its pictures.
try {
  $aheadTitle = & $u '\u524d\u3082\u3063\u3066\u8a31\u3057\u305f\u547c\u3073\u51fa\u3057'
  $p = Start-Proc $Exe @('--pre-approve', $batchJa) (@{ FAKE_SLEEP_MS = '4000'; OPREASON_HOLD_SECONDS = '120' } + $claudeEnv + $resolveMetaEnv)
  $h = Wait-Window $TitleJa
  if ($h -eq [IntPtr]::Zero) { throw 'no window for the first call of the pre-approval' }
  [Threading.Thread]::Sleep(800)
  Save-Window $h (Join-Path $Out '15-exe-ahead-ask-ja.png')
  $p.WaitForExit()
  if ($p.ExitCode -ne 0) { throw "the pre-approval exited with $($p.ExitCode)" }
  $h = Wait-Window $aheadTitle
  if ($h -eq [IntPtr]::Zero) { throw 'no window that stays' }
  [Threading.Thread]::Sleep(800)
  Save-Window $h (Join-Path $Out '16-exe-ahead-held-ja.png')
} catch {
  Write-Host "::warning::the pre-approval's screenshots: $_"
} finally {
  $e = Start-Proc $Exe @('--pre-approve', 'end') @{}
  $e.WaitForExit()
}
# the window of an op call with references, the pre-stage lookup window, and the not-found emphasis scenes in light mode
Set-AppTheme light
foreach ($s in @($scenes | Where-Object { $_.name -in @('09-exe-refs-links-ja', '27-exe-resolve-prestage-ja', '29-exe-item-link-notfound-ja', '30-exe-batch-notfound-en') })) { Invoke-Scene $s "$($s.name)-light" }
Set-AppTheme dark

# Clicks the Japanese name at the right end of the window's language switch with the real mouse: 26 DIPs left of the client area's
# right edge and 21 DIPs above its bottom (as crates/op-reason-win/tests/exe.rs does).
function Invoke-SwitchClick([IntPtr] $Handle) {
  $rc = [OpReasonShots+RECT]::new()
  [void][OpReasonShots]::GetClientRect($Handle, [ref]$rc)
  $k = [math]::Max(96, [OpReasonShots]::GetDpiForWindow($Handle)) / 96.0
  $pt = [OpReasonShots+POINT]::new()
  $pt.X = $rc.Right - [int][math]::Round(26 * $k)
  $pt.Y = $rc.Bottom - [int][math]::Round(21 * $k)
  [void][OpReasonShots]::ClientToScreen($Handle, [ref]$pt)
  [void][OpReasonShots]::SetCursorPos($pt.X, $pt.Y)
  [Threading.Thread]::Sleep(100)
  [OpReasonShots]::mouse_event(0x2, 0, 0, 0, [UIntPtr]::Zero)
  [Threading.Thread]::Sleep(60)
  [OpReasonShots]::mouse_event(0x4, 0, 0, 0, [UIntPtr]::Zero)
}

# A call from WSL in English; a click on the Japanese name switches the window (its own LOCALAPPDATA: the choice is written there,
# and the scenes and timings that follow stay English).
$clickDir = Join-Path $work 'click'
New-Item -ItemType Directory -Force -Path $clickDir | Out-Null
$clickPayload = New-Payload $readArgs 'en' ([ordered]@{ type = 'human'; pid = $null; session = $null; detail = $null }) `
  'Read the Proxmox API token to create a VM' 'op read op://Private/proxmox/token'
$p = Start-Run $clickPayload @{ FAKE_SLEEP_MS = '6000'; LOCALAPPDATA = $clickDir }
$h = Wait-Window $TitleEn
if ($h -eq [IntPtr]::Zero) { throw 'no window for the click scene' }
[Threading.Thread]::Sleep(800)
Save-Window $h (Join-Path $Out '07-run-before-click-en.png')
$before = [OpReasonShots]::GetForegroundWindow()
Invoke-SwitchClick $h
$hJa = Wait-Window $TitleJa 3000
$after = [OpReasonShots]::GetForegroundWindow()
[Threading.Thread]::Sleep(300)
if ($hJa -ne [IntPtr]::Zero) {
  Save-Window $hJa (Join-Path $Out '08-run-after-click-ja.png')
} else {
  Write-Warning 'the click on the language switch did not switch the window'
  Save-Window $h (Join-Path $Out '08-run-after-click-not-switched.png')
}
$p.WaitForExit()
$clickNote = "Click on the language switch: switched=$($hJa -ne [IntPtr]::Zero), foreground unchanged=$($before -eq $after), " +
  "settings.json: $(Get-Content -Raw -ErrorAction SilentlyContinue (Join-Path $clickDir 'op-reason\settings.json'))"
Write-Host $clickNote

# --- the SSH relay

if ($FakeSsh) {
  $FakeSsh = (Resolve-Path $FakeSsh).Path
  $relayLad = Join-Path $work 'relay'
  $agentDir = Join-Path $work 'agent'
  $wslDir = Join-Path $work 'wslhost'
  New-Item -ItemType Directory -Force -Path $relayLad, $agentDir, $wslDir | Out-Null
  Copy-Item -LiteralPath $FakeSsh -Destination (Join-Path $wslDir 'wsl.exe')
  $pipe = '\\.\pipe\op-reason-shots-' + $PID
  $up = '\\.\pipe\op-reason-shots-up-' + $PID
  $agent = Start-Proc $FakeSsh @('agent', $up, $agentDir) @{}
  $sw = [Diagnostics.Stopwatch]::StartNew()
  while (-not (Test-Path (Join-Path $agentDir 'agent.ready')) -and $sw.ElapsedMilliseconds -lt 10000) { Start-Sleep -Milliseconds 50 }

  # One call from WSL: the relay in a mode and a language, the client through the fake wsl.exe, the window saved.
  function Show-Relay([string] $Name, [string] $Mode, [string] $Lang, [string] $Title, $Call) {
    $relay = Start-Proc $Exe @('--ssh-agent', '--mode', $Mode, '--pipe', $pipe, '--upstream', $up, '--answer-wait', '30s') `
      @{ LOCALAPPDATA = $relayLad; OPREASON_LANG = $Lang }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    do {
      Start-Sleep -Milliseconds 100
      & $Exe --ssh-agent --status --pipe $pipe *> $null
    } while ($LASTEXITCODE -ne 0 -and $sw.ElapsedMilliseconds -lt 10000)
    $json = $Call | ConvertTo-Json -Compress -Depth 6 -EscapeHandling EscapeNonAscii
    $client = Start-Proc (Join-Path $wslDir 'wsl.exe') @('spawn', $FakeSsh, 'client', $pipe, 'list', 'bind', 'sign') `
      @{ OPREASON_SSH_CALL = $json }
    $h = Wait-Window $Title
    if ($h -eq [IntPtr]::Zero) { Write-Warning "no window for scene $Name" } else {
      [Threading.Thread]::Sleep(800)
      Save-Window $h (Join-Path $Out "$Name.png")
    }
    foreach ($q in @($client, $relay)) { if (-not $q.HasExited) { $q.Kill() }; $q.WaitForExit() }
  }

  $herdrFacts = [ordered]@{ workspace = 'w1'; label = (& $u '\u30c7\u30d7\u30ed\u30a4'); pane = 'w1:p2' }
  $claudeCall = [ordered]@{
    v = 1; distro = 'Ubuntu'; rule = 'claude'
    root = [ordered]@{ pid = 31337; start = 1; name = 'bash'; cmd = 'bash -c -l "git push origin fix/login"' }
    caller = [ordered]@{ type = 'claude'; claude_pid = 4242; herdr = $herdrFacts; cwd = '~/src/op-reason'; repo = 'pollenjp/op-reason'; branch = 'fix/login' }
    session = 'demo'; reason = (& $u '\u4fee\u6b63\u3092 GitHub \u306b push \u3059\u308b')
  }
  Show-Relay '13-relay-claude-ja' 'per-call' 'ja' `
    (& $u 'SSH \u306e\u9375: \u3053\u306e\u547c\u3073\u51fa\u3057\u3092\u8a31\u53ef\u3057\u307e\u3059\u304b') $claudeCall
  $personCall = [ordered]@{
    v = 1; distro = 'Ubuntu'; rule = 'shell'
    root = [ordered]@{ pid = 2718; start = 2; name = 'git'; cmd = 'git pull --rebase' }
    shell = [ordered]@{ pid = 2000; start = 1; name = 'fish'; cmd = '' }
    caller = [ordered]@{ type = 'human'; claude_pid = $null; herdr = $null; cwd = '~/src/infra'; repo = 'me/infra'; branch = 'main' }
    session = $null; reason = ''
  }
  Show-Relay '14-relay-person-en' 'per-call' 'en' 'SSH key: allow this call?' $personCall
  Set-AppTheme light
  Show-Relay '13-relay-claude-ja-light' 'per-call' 'ja' `
    (& $u 'SSH \u306e\u9375: \u3053\u306e\u547c\u3073\u51fa\u3057\u3092\u8a31\u53ef\u3057\u307e\u3059\u304b') $claudeCall
  Show-Relay '14-relay-person-en-light' 'per-call' 'en' 'SSH key: allow this call?' $personCall
  Set-AppTheme dark

  # Clicks the first button of the relay's window (Allow this call) with the real mouse: 20 DIPs inside the client
  # area's left edge and 26 DIPs above its bottom (as crates/op-reason-win/tests/relay.rs does).
  function Invoke-AllowClick([IntPtr] $Handle) {
    $rc = [OpReasonShots+RECT]::new()
    [void][OpReasonShots]::GetClientRect($Handle, [ref]$rc)
    $k = [math]::Max(96, [OpReasonShots]::GetDpiForWindow($Handle)) / 96.0
    $pt = [OpReasonShots+POINT]::new()
    $pt.X = [int][math]::Round(20 * $k)
    $pt.Y = $rc.Bottom - [int][math]::Round(26 * $k)
    [void][OpReasonShots]::ClientToScreen($Handle, [ref]$pt)
    [void][OpReasonShots]::SetCursorPos($pt.X, $pt.Y)
    [Threading.Thread]::Sleep(100)
    [OpReasonShots]::mouse_event(0x2, 0, 0, 0, [UIntPtr]::Zero)
    [Threading.Thread]::Sleep(60)
    [OpReasonShots]::mouse_event(0x4, 0, 0, 0, [UIntPtr]::Zero)
    # out of the way of the screenshots
    [void][OpReasonShots]::SetCursorPos(400, 600)
  }

  # The toasts: the calls of $Calls are allowed one by one, then each signs $Signs[i] times without a window, the first
  # $Together of them at once and each later one after the one before. The client of call i is ssh.exe (a copy of
  # fake-ssh) with the ssh arguments $SshArgs[i].
  $sshDir = Join-Path $work 'openssh'
  New-Item -ItemType Directory -Force -Path $sshDir | Out-Null
  Copy-Item -LiteralPath $FakeSsh -Destination (Join-Path $sshDir 'ssh.exe')
  function Show-Toasts([string] $Name, [string] $Lang, [string] $Title, $Calls, [int[]] $Signs, $SshArgs, [int] $Together = 0) {
    $relay = Start-Proc $Exe @('--ssh-agent', '--mode', 'per-call', '--pipe', $pipe, '--upstream', $up, '--answer-wait', '30s') `
      @{ LOCALAPPDATA = $relayLad; OPREASON_LANG = $Lang }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    do {
      Start-Sleep -Milliseconds 100
      & $Exe --ssh-agent --status --pipe $pipe *> $null
    } while ($LASTEXITCODE -ne 0 -and $sw.ElapsedMilliseconds -lt 10000)
    $jsons = @($Calls | ForEach-Object { $_ | ConvertTo-Json -Compress -Depth 6 -EscapeHandling EscapeNonAscii })
    $ssh = Join-Path $sshDir 'ssh.exe'
    for ($i = 0; $i -lt $jsons.Count; $i++) {
      $client = Start-Proc (Join-Path $wslDir 'wsl.exe') (@('spawn', $ssh) + $SshArgs[$i]) `
        @{ OPREASON_SSH_CALL = $jsons[$i]; FAKE_SSH_PIPE = $pipe; FAKE_SSH_STEPS = 'list bind sign' }
      $h = Wait-Window $Title
      if ($h -eq [IntPtr]::Zero) { Write-Warning "no window to allow for scene $Name" } else {
        [Threading.Thread]::Sleep(700)
        Invoke-AllowClick $h
      }
      if (-not $client.WaitForExit(15000)) { $client.Kill() }
    }
    $running = @()
    for ($i = 0; $i -lt $jsons.Count; $i++) {
      $steps = (@('bind') + @(1..$Signs[$i] | ForEach-Object { 'sign' })) -join ' '
      $running += Start-Proc (Join-Path $wslDir 'wsl.exe') (@('spawn', $ssh) + $SshArgs[$i]) `
        @{ OPREASON_SSH_CALL = $jsons[$i]; FAKE_SSH_PIPE = $pipe; FAKE_SSH_STEPS = $steps }
      if ($i -ge $Together - 1) {
        foreach ($q in $running) { if (-not $q.WaitForExit(15000)) { $q.Kill() } }
        $running = @()
      }
    }
    $t = Wait-ClassWindow 'op-reason-pass-toast' 5000
    if ($t -eq [IntPtr]::Zero) { Write-Warning "no toast for scene $Name" } else {
      # the last card's slide (240 ms) and glow (420 ms) are over
      [Threading.Thread]::Sleep(700)
      Save-Window $t (Join-Path $Out "$Name.png") -Layered
      Save-Screen (Join-Path $Out "$Name-screen.png") -Layered
    }
    if (-not $relay.HasExited) { $relay.Kill() }
    $relay.WaitForExit()
  }

  # After Allow: the fake agent answers after nine seconds, with a window of its own in front (-Prompt) or nothing
  $askingJa = & $u 'SSH \u306e\u9375: 1Password \u304c\u78ba\u8a8d\u3057\u3066\u3044\u307e\u3059'
  function Show-AfterAllow([string] $Name, [string] $Lang, [string] $Title, [string] $Asking, $Call, [switch] $Prompt) {
    $relay = Start-Proc $Exe @('--ssh-agent', '--mode', 'per-call', '--pipe', $pipe, '--upstream', $up, '--answer-wait', '30s') `
      @{ LOCALAPPDATA = $relayLad; OPREASON_LANG = $Lang }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    do {
      Start-Sleep -Milliseconds 100
      & $Exe --ssh-agent --status --pipe $pipe *> $null
    } while ($LASTEXITCODE -ne 0 -and $sw.ElapsedMilliseconds -lt 10000)
    Set-Content -LiteralPath (Join-Path $agentDir 'sign-delay-ms') -Value '9000' -NoNewline
    if ($Prompt) { Set-Content -LiteralPath (Join-Path $agentDir 'prompt-window') -Value '' -NoNewline }
    $json = $Call | ConvertTo-Json -Compress -Depth 6 -EscapeHandling EscapeNonAscii
    $client = Start-Proc (Join-Path $wslDir 'wsl.exe') @('spawn', $FakeSsh, 'client', $pipe, 'list', 'bind', 'sign') `
      @{ OPREASON_SSH_CALL = $json }
    $h = Wait-Window $Title
    if ($h -eq [IntPtr]::Zero) { Write-Warning "no window for scene $Name" } else {
      [Threading.Thread]::Sleep(700)
      Invoke-AllowClick $h
      # past the two seconds of the watch, and the pointer's first frame
      [Threading.Thread]::Sleep(3200)
      $asking = Wait-Window $Asking 2000
      if ($asking -eq [IntPtr]::Zero) { Write-Warning "no window after Allow for scene $Name" } else {
        Save-Window $asking (Join-Path $Out "$Name.png")
      }
      if (-not $Prompt) {
        $pointer = Wait-ClassWindow 'op-reason-tray-pointer' 3000
        if ($pointer -eq [IntPtr]::Zero) { Write-Warning "no pointer for scene $Name" } else {
          Save-Window $pointer (Join-Path $Out "$Name-pointer.png") -Layered
        }
      }
      Save-Screen (Join-Path $Out "$Name-screen.png") -Layered
    }
    foreach ($q in @($client, $relay)) { if (-not $q.HasExited) { $q.Kill() }; $q.WaitForExit() }
    Remove-Item -LiteralPath (Join-Path $agentDir 'prompt-window') -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath (Join-Path $agentDir 'sign-delay-ms') -ErrorAction SilentlyContinue
  }
  $askJa = & $u 'SSH \u306e\u9375: \u3053\u306e\u547c\u3073\u51fa\u3057\u3092\u8a31\u53ef\u3057\u307e\u3059\u304b'
  Show-AfterAllow '20-relay-hint-ja' 'ja' $askJa $askingJa $claudeCall
  Set-AppTheme light
  Show-AfterAllow '20-relay-hint-ja-light' 'ja' $askJa $askingJa $claudeCall
  Set-AppTheme dark
  Show-AfterAllow '21-relay-prompt-seen-ja' 'ja' $askJa $askingJa $claudeCall -Prompt

  # One call of Claude Code's PowerShell tool on Windows: claude.exe (the fake, copied) starts the tool's launcher as
  # Claude Code 2.1.332 does (cmd.exe with chcp 65001, then PowerShell running the script from an environment
  # variable, its output to a file), and the script runs ssh.exe (the fake, copied): the window asks for this ssh, its
  # tree runs from Claude Code down to ssh.exe, and the box with the ssh command is on ssh.exe's row.
  function Show-PowerShellCall([string] $Name, [string] $Lang, [string] $Title) {
    $relay = Start-Proc $Exe @('--ssh-agent', '--mode', 'per-call', '--pipe', $pipe, '--upstream', $up, '--answer-wait', '30s') `
      @{ LOCALAPPDATA = $relayLad; OPREASON_LANG = $Lang }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    do {
      Start-Sleep -Milliseconds 100
      & $Exe --ssh-agent --status --pipe $pipe *> $null
    } while ($LASTEXITCODE -ne 0 -and $sw.ElapsedMilliseconds -lt 10000)
    $claudeDir = Join-Path $work 'claude'
    New-Item -ItemType Directory -Force -Path $claudeDir | Out-Null
    Copy-Item -LiteralPath $FakeSsh -Destination (Join-Path $claudeDir 'claude.exe') -Force
    Copy-Item -LiteralPath $FakeSsh -Destination (Join-Path $claudeDir 'ssh.exe') -Force
    $system = Join-Path $env:SystemRoot 'System32'
    $shell = (Get-Command pwsh.exe -ErrorAction SilentlyContinue).Source
    if (-not $shell) { $shell = Join-Path $system 'WindowsPowerShell\v1.0\powershell.exe' }
    $code = '$__claudeCodeScript = $env:CLAUDE_CODE_SHELL_LAUNCHER_SCRIPT; $env:CLAUDE_CODE_SHELL_LAUNCHER_SCRIPT = $null; ' +
      'Invoke-Expression -Command $__claudeCodeScript'
    $shellOut = Join-Path $claudeDir 'shell-out.txt'
    $line = '/d /s /c ""' + (Join-Path $system 'chcp.com') + '" 65001 >nul & "' + $shell + '" -NoProfile -NonInteractive ' +
      '-ExecutionPolicy Bypass -Command "' + $code + '" > "' + $shellOut + '" 2>&1"'
    $client = Start-Proc (Join-Path $claudeDir 'claude.exe') @('spawn-raw', (Join-Path $system 'cmd.exe'), $line) @{
      CLAUDE_CODE_SHELL_LAUNCHER_SCRIPT = "& '" + (Join-Path $claudeDir 'ssh.exe') + "' -T git@github.com"
      FAKE_SSH_PIPE = $pipe
      FAKE_SSH_STEPS = 'list bind sign'
      OPREASON_SSH_REASON = (& $u 'GitHub \u3078\u306e\u63a5\u7d9a\u3092\u78ba\u304b\u3081\u308b')
    } -OwnConsole
    $h = Wait-Window $Title
    if ($h -eq [IntPtr]::Zero) {
      Write-Warning "no window for scene $Name (the launcher wrote: $(Get-Content -Raw -ErrorAction SilentlyContinue $shellOut))"
    } else {
      [Threading.Thread]::Sleep(800)
      Save-Window $h (Join-Path $Out "$Name.png")
    }
    # the relay first: the script's ssh then fails, and the launcher's processes end
    if (-not $relay.HasExited) { $relay.Kill() }
    $relay.WaitForExit()
    if (-not $client.WaitForExit(15000)) { $client.Kill() }
    Get-Process | Where-Object { $_.Path -and $_.Path.StartsWith($claudeDir) } | Stop-Process -Force -ErrorAction SilentlyContinue
  }
  $askSshJa = & $u 'SSH \u306e\u9375: \u3053\u306e ssh \u3092\u8a31\u53ef\u3057\u307e\u3059\u304b'
  Show-PowerShellCall '22-relay-claude-powershell-ja' 'ja' $askSshJa
  Set-AppTheme light
  Show-PowerShellCall '22-relay-claude-powershell-en-light' 'en' 'SSH key: allow this ssh?'
  Set-AppTheme dark

  # Clicks down a column of the window ($FromRight DIPs inside its client area's right edge) with the real mouse, every
  # 10 DIPs from the top and no lower than 60 DIPs above its bottom (clear of the answer buttons), until the full-text
  # window shows: the button of the first row under a command shown in part (a click elsewhere in the window does
  # nothing; the runner has no mouse, so the pointer's shape cannot be read). Returns that window, or zero.
  function Open-FullText([IntPtr] $Handle, [double] $FromRight) {
    $rc = [OpReasonShots+RECT]::new()
    [void][OpReasonShots]::GetClientRect($Handle, [ref]$rc)
    $k = [math]::Max(96, [OpReasonShots]::GetDpiForWindow($Handle)) / 96.0
    $step = [math]::Max(1, [int][math]::Round(10 * $k))
    $start = [int][math]::Round(95 * $k)
    $end = $rc.Bottom - [int][math]::Round(60 * $k)
    for ($y = $start; $y -lt $end; $y += $step) {
      $pt = [OpReasonShots+POINT]::new()
      $pt.X = $rc.Right - [int][math]::Round($FromRight * $k)
      $pt.Y = $y
      [void][OpReasonShots]::ClientToScreen($Handle, [ref]$pt)
      [void][OpReasonShots]::SetCursorPos($pt.X, $pt.Y)
      [Threading.Thread]::Sleep(100)
      [OpReasonShots]::mouse_event(0x2, 0, 0, 0, [UIntPtr]::Zero)
      [Threading.Thread]::Sleep(60)
      [OpReasonShots]::mouse_event(0x4, 0, 0, 0, [UIntPtr]::Zero)
      $full = Wait-ClassWindow 'op-reason-full-text' 400
      if ($full -ne [IntPtr]::Zero) { return $full }
    }
    return [IntPtr]::Zero
  }

  # A WSL call of Claude Code with a long command: the window with its rows, then the full-text window of its first row.
  # The client is ssh.exe (a copy of fake-ssh) started through the fake wsl.exe with a long ssh command line.
  function Show-FullText([string] $Name, [string] $Lang, [string] $Title) {
    $relay = Start-Proc $Exe @('--ssh-agent', '--mode', 'per-call', '--pipe', $pipe, '--upstream', $up, '--answer-wait', '30s') `
      @{ LOCALAPPDATA = $relayLad; OPREASON_LANG = $Lang }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    do {
      Start-Sleep -Milliseconds 100
      & $Exe --ssh-agent --status --pipe $pipe *> $null
    } while ($LASTEXITCODE -ne 0 -and $sw.ElapsedMilliseconds -lt 10000)
    $sshDir = Join-Path $work 'full-text'
    New-Item -ItemType Directory -Force -Path $sshDir | Out-Null
    Copy-Item -LiteralPath $FakeSsh -Destination (Join-Path $sshDir 'ssh.exe') -Force
    # what op-reason-ssh sends: Claude Code's wrapper around a command of some 1300 characters (made-up hosts, values
    # masked), whole, with its length
    $q = "'\''"
    $hosts = 11..22 | ForEach-Object { "ssh deploy@203.0.113.$_ ${q}sudo systemctl restart actions-runner.service${q} && " }
    $eval = "ssh deploy@203.0.113.10 ${q}sudo tee /etc/actions-runner/runner.env >/dev/null${q} <<${q}EOF${q} " +
      'RUNNER_URL=*** RUNNER_TOKEN=*** RUNNER_LABELS=*** EOF && ' + ($hosts -join '') +
      "ssh deploy@203.0.113.10 ${q}sudo nixos-rebuild switch --flake /etc/nixos#runner${q}"
    $rootCmd = 'bash -c "source /home/u/.claude/shell-snapshots/snapshot-bash-1-x.sh 2>/dev/null || true && ' +
      '\builtin shopt -u extglob 2>/dev/null || true && eval ' + "'" + $eval + "'" +
      ' \< /dev/null && pwd -P >| /tmp/claude-1a2b-cwd"'
    $call = [ordered]@{
      v = 1; distro = 'Ubuntu'; rule = 'claude'
      root = [ordered]@{ pid = 31337; start = 1; name = 'bash'; cmd = $rootCmd; cmd_chars = $rootCmd.Length }
      caller = [ordered]@{ type = 'claude'; claude_pid = 4242; herdr = $null; cwd = '~/src/infra'; repo = 'me/infra'; branch = 'main' }
      session = 'demo'; reason = (& $u '\u30e9\u30f3\u30ca\u30fc\u306e\u8a2d\u5b9a\u3092\u66f8\u3044\u3066\u53cd\u6620\u3059\u308b')
    }
    $json = $call | ConvertTo-Json -Compress -Depth 6 -EscapeHandling EscapeNonAscii
    $remote = 'sudo install -d -m 0750 /etc/actions-runner && sudo tee /etc/actions-runner/runner.env >/dev/null && ' +
      'sudo systemctl daemon-reload && sudo systemctl restart actions-runner.service && ' +
      'sudo systemctl --no-pager status actions-runner.service && sudo journalctl -u actions-runner.service -n 20 --no-pager'
    $client = Start-Proc (Join-Path $wslDir 'wsl.exe') @('spawn', (Join-Path $sshDir 'ssh.exe'), '-o', 'ControlMaster=auto',
      '-o', 'ServerAliveInterval=30', 'deploy@203.0.113.10', $remote) @{
      OPREASON_SSH_CALL = $json
      FAKE_SSH_PIPE = $pipe
      FAKE_SSH_STEPS = 'list bind sign'
    }
    $h = Wait-Window $Title
    if ($h -eq [IntPtr]::Zero) { Write-Warning "no window for scene $Name" } else {
      [Threading.Thread]::Sleep(800)
      Save-Window $h (Join-Path $Out "$Name.png")
      # the rows' buttons end 14 DIPs (the tree's boxes) or 0 inside the text area, 14 DIPs inside the client area
      $full = Open-FullText $h 48
      # out of the way of the screenshots
      [void][OpReasonShots]::SetCursorPos(400, 600)
      if ($full -eq [IntPtr]::Zero) { Write-Warning "no full-text window for scene $Name" } else {
        [Threading.Thread]::Sleep(500)
        Save-Window $full (Join-Path $Out "$Name-full.png")
        Save-Screen (Join-Path $Out "$Name-screen.png")
      }
    }
    foreach ($p in @($client, $relay)) { if (-not $p.HasExited) { $p.Kill() }; $p.WaitForExit() }
  }
  Show-FullText '23-relay-full-text-ja' 'ja' `
    (& $u 'SSH \u306e\u9375: \u3053\u306e\u547c\u3073\u51fa\u3057\u3092\u8a31\u53ef\u3057\u307e\u3059\u304b')
  Set-AppTheme light
  Show-FullText '23-relay-full-text-en-light' 'en' 'SSH key: allow this call?'
  Set-AppTheme dark
  # a reason from the description of a Bash call (op-reason --hook claude)
  $describedCall = [ordered]@{}
  foreach ($k in $claudeCall.Keys) { $describedCall[$k] = $claudeCall[$k] }
  $describedCall['reason'] = 'Push the login fix to the review branch'
  $describedCall['reason_source'] = 'bash-description'
  Show-Relay '24-relay-claude-description-en' 'per-call' 'en' 'SSH key: allow this call?' $describedCall
  Show-Relay '24-relay-claude-description-ja' 'per-call' 'ja' `
    (& $u 'SSH \u306e\u9375: \u3053\u306e\u547c\u3073\u51fa\u3057\u3092\u8a31\u53ef\u3057\u307e\u3059\u304b') $describedCall

  # three fetches of other repositories first: the two later calls push two of them out (+2 under the third card)
  # (ForEach-Object runs in this scope: its variables must not take a name of the script's, such as $repo)
  $fetchNames = @('infra', 'app', 'docs')
  $fetchCalls = @(0..2 | ForEach-Object {
    $fetchName = $fetchNames[$_]
    [ordered]@{
      v = 1; distro = 'Ubuntu'; rule = 'shell'
      root = [ordered]@{ pid = 2801 + $_; start = 2; name = 'git'; cmd = "git -C ~/src/$fetchName fetch" }
      shell = [ordered]@{ pid = 2000; start = 1; name = 'fish'; cmd = '' }
      caller = [ordered]@{ type = 'human'; claude_pid = $null; herdr = $null; cwd = "~/src/$fetchName"; repo = "me/$fetchName"; branch = 'main' }
      session = $null; reason = ''
    }
  })
  Show-Toasts '16-relay-toasts-ja' 'ja' `
    (& $u 'SSH \u306e\u9375: \u3053\u306e\u547c\u3073\u51fa\u3057\u3092\u8a31\u53ef\u3057\u307e\u3059\u304b') `
    ($fetchCalls + @($personCall, $claudeCall)) @(1, 1, 1, 3, 1) @(
      , @('git@github.com', "git-upload-pack 'me/infra.git'")
      , @('git@github.com', "git-upload-pack 'me/app.git'")
      , @('git@github.com', "git-upload-pack 'me/docs.git'")
      , @('-T', 'git@github.com')
      , @('-o', 'ControlMaster=auto', '-o', 'ControlPersist=60s', '-o', 'ServerAliveInterval=30',
        'deploy@build-runner-07.staging.internal.example.com', "/bin/sh -c 'echo ~ && sleep 0'")
    ) 3
  Set-AppTheme light
  Show-Toasts '16-relay-toasts-ja-light' 'ja' `
    (& $u 'SSH \u306e\u9375: \u3053\u306e\u547c\u3073\u51fa\u3057\u3092\u8a31\u53ef\u3057\u307e\u3059\u304b') `
    ($fetchCalls + @($personCall, $claudeCall)) @(1, 1, 1, 3, 1) @(
      , @('git@github.com', "git-upload-pack 'me/infra.git'")
      , @('git@github.com', "git-upload-pack 'me/app.git'")
      , @('git@github.com', "git-upload-pack 'me/docs.git'")
      , @('-T', 'git@github.com')
      , @('-o', 'ControlMaster=auto', '-o', 'ControlPersist=60s', '-o', 'ServerAliveInterval=30',
        'deploy@build-runner-07.staging.internal.example.com', "/bin/sh -c 'echo ~ && sleep 0'")
    ) 3
  Set-AppTheme dark
  # show-only: the fake agent answers after six seconds, as while 1Password asks
  Set-Content -LiteralPath (Join-Path $agentDir 'sign-delay-ms') -Value '6000' -NoNewline
  $ansibleCall = [ordered]@{
    v = 1; distro = 'Ubuntu'; rule = 'shell'
    root = [ordered]@{ pid = 1414; start = 3; name = 'ansible-playboo'; cmd = 'python3 /usr/bin/ansible-playbook site.yml --limit db' }
    shell = [ordered]@{ pid = 1000; start = 1; name = 'fish'; cmd = '' }
    caller = [ordered]@{ type = 'human'; claude_pid = $null; herdr = $null; cwd = '~/src/infra'; repo = 'me/infra'; branch = 'main' }
    session = $null; reason = 'Rotate the database password on the db hosts'
  }
  Show-Relay '15-relay-show-only-en' 'show-only' 'en' 'SSH key: 1Password is asking' $ansibleCall
  Set-AppTheme light
  Show-Relay '15-relay-show-only-en-light' 'show-only' 'en' 'SSH key: 1Password is asking' $ansibleCall
  Set-AppTheme dark
  $agent.Kill(); $agent.WaitForExit()

  # The relay's icon and its menu (docs/superpowers/specs/2026-11-23-settings-design.md section 12)
  $relay = Start-Proc $Exe @('--ssh-agent', '--pipe', $pipe, '--upstream', $up) @{ LOCALAPPDATA = $relayLad; OPREASON_LANG = 'en' }
  $tray = [IntPtr]::Zero
  $sw = [Diagnostics.Stopwatch]::StartNew()
  while ($tray -eq [IntPtr]::Zero -and $sw.ElapsedMilliseconds -lt 10000) {
    Start-Sleep -Milliseconds 100
    $tray = [OpReasonShots]::FindWindowW('op-reason-ssh-relay-tray', [NullString]::Value)
  }
  if ($tray -eq [IntPtr]::Zero) { Write-Warning 'no icon window for scene 19-relay-tray-menu-en' } else {
    [Threading.Thread]::Sleep(1000)
    # WM_CONTEXTMENU as the notification area sends it with NOTIFYICON_VERSION_4: the point in wParam, the event and
    # the icon's ID in lParam, to the callback message WM_APP + 1
    $b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $x = $b.Right - 160
    $y = $b.Bottom - 56
    [void][OpReasonShots]::PostMessageW($tray, 0x8001, [IntPtr](($y -shl 16) -bor $x), [IntPtr]((1 -shl 16) -bor 0x007B))
    $menu = Wait-ClassWindow '#32768' 5000
    if ($menu -eq [IntPtr]::Zero) { Write-Warning 'no menu for scene 19-relay-tray-menu-en' } else {
      [Threading.Thread]::Sleep(400)
      Save-Window $menu (Join-Path $Out '19-relay-tray-menu-en.png')
      Save-Screen (Join-Path $Out '19-relay-tray-menu-en-screen.png')
    }
    # WM_CANCELMODE to the menu's owner closes the menu
    [void][OpReasonShots]::PostMessageW($tray, 0x001F, [IntPtr]::Zero, [IntPtr]::Zero)
  }
  if (-not $relay.HasExited) { $relay.Kill() }
  $relay.WaitForExit()
}

# --- the settings window (docs/superpowers/specs/2026-11-23-settings-design.md section 11)

# Waits until the control $Id of the settings window acts (Refresh: the window's first read is over).
function Wait-Enabled([IntPtr] $Window, [int] $Id, [int] $TimeoutMs = 60000) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  while ($sw.ElapsedMilliseconds -lt $TimeoutMs) {
    $c = [OpReasonShots]::GetDlgItem($Window, $Id)
    if ($c -ne [IntPtr]::Zero -and [OpReasonShots]::IsWindowEnabled($c)) { return $true }
    Start-Sleep -Milliseconds 100
  }
  return $false
}

# Closes the settings window (one per logon session) and waits until it is gone.
function Close-Settings {
  $h = [OpReasonShots]::FindWindowW('op-reason-settings', [NullString]::Value)
  if ($h -eq [IntPtr]::Zero) { return }
  [void][OpReasonShots]::PostMessageW($h, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
  $sw = [Diagnostics.Stopwatch]::StartNew()
  while ([OpReasonShots]::FindWindowW('op-reason-settings', [NullString]::Value) -ne [IntPtr]::Zero -and $sw.ElapsedMilliseconds -lt 30000) {
    Start-Sleep -Milliseconds 100
  }
}

$settingsDir = Join-Path $work 'settings'
$settingsEnv = @{
  LOCALAPPDATA = (Join-Path $settingsDir 'lad')
  USERPROFILE  = (Join-Path $settingsDir 'profile')
  APPDATA      = (Join-Path $settingsDir 'appdata')
}
New-Item -ItemType Directory -Force -Path $settingsEnv.USERPROFILE, (Join-Path $settingsEnv.LOCALAPPDATA 'op-reason') | Out-Null
if ($FakeSsh) {
  $settingsWsl = Join-Path $settingsDir 'wsl'
  New-Item -ItemType Directory -Force -Path $settingsWsl | Out-Null
  Copy-Item -LiteralPath $FakeSsh -Destination (Join-Path $settingsDir 'wsl.exe')
  Set-Content -LiteralPath (Join-Path $settingsWsl 'list') -Value "Ubuntu`r`nDebian`r`n" -NoNewline
  Set-Content -LiteralPath (Join-Path $settingsWsl 'running') -Value "Ubuntu`r`n" -NoNewline
  Set-Content -LiteralPath (Join-Path $settingsWsl 'answer-look') -NoNewline `
    -Value "op-reason-skill 1 missing - - /home/you/.claude/skills/op-reason/SKILL.md`n"
  $settingsEnv.OPREASON_WSL_EXE = Join-Path $settingsDir 'wsl.exe'
  $settingsEnv.FAKE_WSL_DIR = $settingsWsl
}
# the skill placed on Windows and the Start menu entry made, so that the window shows them on
$p = Start-Proc $Exe @('--settings', 'set', 'skill.windows=on', 'start-menu=on') $settingsEnv
if (-not $p.WaitForExit(60000)) { $p.Kill() }
foreach ($scene in @(@('17-settings-en', 'en'), @('18-settings-ja', 'ja'))) {
  Set-Content -LiteralPath (Join-Path $settingsEnv.LOCALAPPDATA 'op-reason\settings.json') -NoNewline `
    -Value ('{"v":1,"lang":"' + $scene[1] + '"}')
  $p = Start-Proc $Exe @('--settings') $settingsEnv
  [void]$p.WaitForExit(10000)
  $h = Wait-ClassWindow 'op-reason-settings' 15000
  if ($h -eq [IntPtr]::Zero) { Write-Warning "no settings window for scene $($scene[0])" } else {
    # 152: Refresh (crates/op-reason-win/src/settings_ui.rs, ids::REFRESH)
    if (-not (Wait-Enabled $h 152)) { Write-Warning "the settings window did not finish reading for scene $($scene[0])" }
    [Threading.Thread]::Sleep(500)
    Save-Window $h (Join-Path $Out "$($scene[0]).png")
  }
  Close-Settings
}

# The remembered answers: a relay on the default pipe (the window reads that one), a denial and an allowance
if ($FakeSsh) {
  $agentDir2 = Join-Path $work 'agent-answers'
  New-Item -ItemType Directory -Force -Path $agentDir2 | Out-Null
  $up2 = '\\.\pipe\op-reason-shots-answers-up-' + $PID
  $agent2 = Start-Proc $FakeSsh @('agent', $up2, $agentDir2) @{}
  $sw = [Diagnostics.Stopwatch]::StartNew()
  while (-not (Test-Path (Join-Path $agentDir2 'agent.ready')) -and $sw.ElapsedMilliseconds -lt 10000) { Start-Sleep -Milliseconds 50 }
  $defaultPipe = '\\.\pipe\op-reason-ssh-agent'
  # the relay's windows speak settings.json's language first: English, for the title waited for below
  Set-Content -LiteralPath (Join-Path $settingsEnv.LOCALAPPDATA 'op-reason\settings.json') -NoNewline `
    -Value '{"v":1,"lang":"en"}'
  $relay2 = Start-Proc $Exe @('--ssh-agent', '--pipe', $defaultPipe, '--upstream', $up2) `
    @{ LOCALAPPDATA = $settingsEnv.LOCALAPPDATA; OPREASON_LANG = 'en' }
  $sw = [Diagnostics.Stopwatch]::StartNew()
  do {
    Start-Sleep -Milliseconds 100
    & $Exe --ssh-agent --status --pipe $defaultPipe *> $null
  } while ($LASTEXITCODE -ne 0 -and $sw.ElapsedMilliseconds -lt 10000)
  # Clicks the last button of the relay's window (Deny): 20 DIPs inside the client area's right edge, 26 above its bottom
  function Invoke-DenyClick([IntPtr] $Handle) {
    $rc = [OpReasonShots+RECT]::new()
    [void][OpReasonShots]::GetClientRect($Handle, [ref]$rc)
    $k = [math]::Max(96, [OpReasonShots]::GetDpiForWindow($Handle)) / 96.0
    $pt = [OpReasonShots+POINT]::new()
    $pt.X = $rc.Right - [int][math]::Round(20 * $k)
    $pt.Y = $rc.Bottom - [int][math]::Round(26 * $k)
    [void][OpReasonShots]::ClientToScreen($Handle, [ref]$pt)
    [void][OpReasonShots]::SetCursorPos($pt.X, $pt.Y)
    [Threading.Thread]::Sleep(100)
    [OpReasonShots]::mouse_event(0x2, 0, 0, 0, [UIntPtr]::Zero)
    [Threading.Thread]::Sleep(60)
    [OpReasonShots]::mouse_event(0x4, 0, 0, 0, [UIntPtr]::Zero)
    [void][OpReasonShots]::SetCursorPos(400, 600)
  }
  foreach ($answer in @(@('push the release tag', 'allow'), @('sync the dotfiles', 'deny'))) {
    $client = Start-Proc $FakeSsh @('client', $defaultPipe, 'list', 'sign') @{ OPREASON_SSH_REASON = $answer[0] }
    $h = Wait-Window 'SSH key: allow this call?' 15000
    if ($h -eq [IntPtr]::Zero) { Write-Warning "no relay window for the answer $($answer[1])" } else {
      [Threading.Thread]::Sleep(800)
      if ($answer[1] -eq 'deny') { Invoke-DenyClick $h } else { Invoke-AllowClick $h }
    }
    if (-not $client.WaitForExit(30000)) { $client.Kill() }
  }
  foreach ($scene in @(@('20-settings-answers-en', 'en'), @('21-settings-answers-ja', 'ja'))) {
    Set-Content -LiteralPath (Join-Path $settingsEnv.LOCALAPPDATA 'op-reason\settings.json') -NoNewline `
      -Value ('{"v":1,"lang":"' + $scene[1] + '"}')
    $p = Start-Proc $Exe @('--settings') $settingsEnv
    [void]$p.WaitForExit(10000)
    $h = Wait-ClassWindow 'op-reason-settings' 15000
    if ($h -eq [IntPtr]::Zero) { Write-Warning "no settings window for scene $($scene[0])" } else {
      if (-not (Wait-Enabled $h 152)) { Write-Warning "the settings window did not finish reading for scene $($scene[0])" }
      [Threading.Thread]::Sleep(500)
      Save-Window $h (Join-Path $Out "$($scene[0]).png")
    }
    Close-Settings
  }
  foreach ($q in @($relay2, $agent2)) { if (-not $q.HasExited) { $q.Kill() }; $q.WaitForExit() }
}

# --- timings

function Measure-Runs([string] $Name, [scriptblock] $One) {
  $vals = @()
  for ($i = 0; $i -lt $Runs; $i++) { $vals += & $One }
  $sorted = $vals | Sort-Object
  [pscustomobject]@{
    name   = $Name
    runs   = $Runs
    min    = [math]::Round($sorted[0])
    median = [math]::Round($sorted[[int][math]::Floor(($sorted.Count - 1) / 2)])
    max    = [math]::Round($sorted[-1])
  }
}

function Measure-Window([scriptblock] $Start) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $p = & $Start
  $h = Wait-Window $TitleEn
  $t = $sw.Elapsed.TotalMilliseconds
  $p.WaitForExit()
  if ($h -eq [IntPtr]::Zero) { throw 'no window while timing' }
  $t
}

function Measure-Whole([scriptblock] $Start) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $p = & $Start
  $p.WaitForExit()
  $sw.Elapsed.TotalMilliseconds
}

$argsTiming = @('--reason', 'timing', 'vault', 'list')
$humanCaller = [ordered]@{ type = 'human'; pid = $null; session = $null; detail = $null }
$results = @()
$results += Measure-Runs 'op-reason.exe: start -> window visible' {
  Measure-Window { Start-Proc $Exe $argsTiming @{ OPREASON_LANG = 'en'; FAKE_SLEEP_MS = '1500' } }
}
$results += Measure-Runs 'op-reason.exe: whole desktop call (window, toast, op, whoami, signout)' {
  Measure-Whole { Start-Proc $Exe $argsTiming @{ OPREASON_LANG = 'en'; FAKE_WHOAMI_RC = '0' } }
}
$results += Measure-Runs 'op-reason.exe: help call (op vault --help: op.exe, no window)' {
  Measure-Whole { Start-Proc $Exe @('vault', '--help') @{ OPREASON_LANG = 'en' } }
}
$results += Measure-Runs 'op-reason.exe: op-reason --version (no op.exe)' {
  Measure-Whole { Start-Proc $Exe @('--version') @{} }
}
$runTiming = New-Payload @('vault', 'list') 'en' $humanCaller 'timing' 'op vault list'
$results += Measure-Runs 'op-reason.exe --run (as a WSL call starts it, without WSL): start -> window visible' {
  Measure-Window { Start-Run $runTiming @{ FAKE_SLEEP_MS = '1500' } }
}
$results += Measure-Runs 'op-reason.exe --run: whole desktop call (window, toast, op, whoami, signout)' {
  Measure-Whole { Start-Run $runTiming @{ FAKE_WHOAMI_RC = '0' } }
}
$results += Measure-Runs 'PowerShell entry via op-reason.cmd: start -> window visible' {
  Measure-Window { Start-EntryCmd $argsTiming @{ OPREASON_LANG = 'en'; FAKE_SLEEP_MS = '1500' } }
}
$results += Measure-Runs 'PowerShell entry via op-reason.cmd: whole desktop call' {
  Measure-Whole { Start-EntryCmd $argsTiming @{ OPREASON_LANG = 'en'; FAKE_WHOAMI_RC = '0' } }
}
$results += Measure-Runs 'PowerShell entry via powershell -File op-reason.ps1: start -> window visible' {
  Measure-Window { Start-EntryPs1 $argsTiming @{ OPREASON_LANG = 'en'; FAKE_SLEEP_MS = '1500' } }
}
$results += Measure-Runs 'PowerShell entry via powershell -File op-reason.ps1: whole desktop call' {
  Measure-Whole { Start-EntryPs1 $argsTiming @{ OPREASON_LANG = 'en'; FAKE_WHOAMI_RC = '0' } }
}
$results += Measure-Runs 'PowerShell entry via powershell -File op-reason.ps1: op-reason --version' {
  Measure-Whole { Start-EntryPs1 @('--version') @{} }
}
$results += Measure-Runs 'launcher alone: start -> window visible' {
  Measure-Window { Start-Launcher @('vault', 'list') 'en' $humanCaller 'timing' 'op vault list' @{ FAKE_SLEEP_MS = '1500' } }
}
$results += Measure-Runs 'launcher alone: whole desktop call (window, toast, op, whoami, signout)' {
  Measure-Whole { Start-Launcher @('vault', 'list') 'en' $humanCaller 'timing' 'op vault list' @{ FAKE_WHOAMI_RC = '0' } }
}
# what one more powershell.exe start costs (the PowerShell entry starts one before the launcher)
$results += Measure-Runs 'reference: powershell.exe -NoProfile -Command exit' {
  Measure-Whole { Start-Proc 'powershell.exe' @('-NoProfile', '-NonInteractive', '-Command', 'exit') @{} }
}
$results += Measure-Runs 'reference: the fake op.exe alone' {
  Measure-Whole { Start-Proc $FakeOp @('vault', 'list') @{} }
}

# what the last desktop call of the exe recorded (window, toast, sign-out)
$lastEnd = Get-Content (Join-Path $work 'op-reason\log.jsonl') |
  Where-Object { $_ -match '"event":"end"' -and $_ -notmatch '"window":"skipped"' } | Select-Object -Last 1
$size = (Get-Item $Exe).Length
$os = (Get-CimInstance Win32_OperatingSystem).Caption
$md = @(
  '### op-reason.exe and the PowerShell entry: timings',
  '',
  "Runner: $os. $Runs runs each, in milliseconds. Fake op.exe; black-box from process start.",
  'The PowerShell entry rows run op-reason.ps1 as a program or cmd.exe would; the launcher rows start the launcher directly (the second half of such a call).',
  '',
  '| measurement | min | median | max |',
  '| --- | ---: | ---: | ---: |'
)
foreach ($r in $results) { $md += "| $($r.name) | $($r.min) | $($r.median) | $($r.max) |" }
$md += ''
$md += $clickNote
$md += ''
$md += "op-reason.exe (release): $([math]::Round($size / 1KB)) KiB"
$md += ''
$md += 'Last desktop `end` record of the exe:'
$md += ''
$md += ('```json')
$md += $lastEnd
$md += ('```')
$md -join "`n" | Set-Content -Path (Join-Path $Out 'timing.md') -Encoding utf8
@{ runner = $os; exe_bytes = $size; results = $results } | ConvertTo-Json -Depth 4 |
  Set-Content -Path (Join-Path $Out 'timing.json') -Encoding utf8
if ($env:GITHUB_STEP_SUMMARY) { $md -join "`n" | Add-Content -Path $env:GITHUB_STEP_SUMMARY -Encoding utf8 }
$md -join "`n"
Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
} finally {
  Restore-AppTheme
}
