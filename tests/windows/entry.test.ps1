# Runs the Windows entry (windows/op-reason.ps1 and windows/op-reason.cmd) end to end on Windows PowerShell 5.1 with
# the real launcher and a fake op.exe (tests/windows/fake-op.cs). The call table itself is checked by
# entry-plan.test.ps1.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests/windows/entry.test.ps1
#
# What it checks:
#   - from PowerShell (& op-reason.ps1 ...): op gets the arguments, op's output can be captured in a variable, the exit
#     code is op's, the log (%LOCALAPPDATA%\op-reason\log.jsonl) has start (mode, kind, masked args, reason, caller with
#     cwd, repository and branch) and end (approved), the caller's environment variables and console encoding are put
#     back
#   - refusals: no reason → exit 2, usage on stderr, a refused record
#   - through op-reason.cmd: binary stdin and stdout byte for byte; empty arguments and -- arrive unchanged; a denial is
#     logged as denied and op's stderr reaches the caller
#   - an item template (op item create / edit) without the UTF-8 byte order mark that Windows PowerShell 5.1 puts in
#     front of what it pipes (with the console's input code page UTF-8): piped from PowerShell to op-reason.ps1 or to
#     op-reason.cmd, or a file with a mark through op-reason.cmd; only the mark gives op.exe NUL; other calls keep the
#     bytes; the input encoding is put back
#   - a held mutex: exit 75 and an end record with lock-timeout
#   - service account: op gets the token and OP_BIOMETRIC_UNLOCK_ENABLED=false; kind service-account
#   - --skill and --version
#   - the language chosen in op-reason.exe's window (settings.json) beats OPREASON_LANG; a broken file counts as none
#   - the references a call reads (docs/superpowers/specs/2026-11-17-refs-in-window-design.md): start.refs has those of
#     the arguments and of an op inject template file (read relative to the current directory); a template on stdin
#     is not read, and op still gets it
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lib.ps1')

$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$entry = Join-Path $root 'windows\op-reason.ps1'
$shim = Join-Path $root 'windows\op-reason.cmd'
$ps = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$work = Join-Path ([System.IO.Path]::GetTempPath()) ('op-reason-entry-' + [guid]::NewGuid().ToString('n'))
$fakeDir = Join-Path $work 'fake'
$binDir = Join-Path $work 'bin'
[void](New-Item -ItemType Directory -Force -Path $fakeDir, $binDir)
$env:FAKE_DIR = $fakeDir
$env:LOCALAPPDATA = Join-Path $work 'localappdata'
$opExe = Join-Path $binDir 'op.exe'
Add-Type -TypeDefinition ([System.IO.File]::ReadAllText((Join-Path $PSScriptRoot 'fake-op.cs'))) -OutputAssembly $opExe -OutputType ConsoleApplication
$env:OPREASON_OP_EXE = $opExe
$env:OPREASON_LANG = 'en'
$log = Join-Path $env:LOCALAPPDATA 'op-reason\log.jsonl'

function Reset-Fake {
  Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $fakeDir 'calls.jsonl'), $log
  foreach ($n in @('FAKE_RC', 'FAKE_WHOAMI_RC', 'FAKE_ERR_TEXT', 'FAKE_SLEEP_MS', 'FAKE_OUT', 'FAKE_NO_STDIN', 'FAKE_STDIN_FILE', 'OP_SERVICE_ACCOUNT_TOKEN', 'OP_CONNECT_HOST', 'OPREASON_LOCK_WAIT')) {
    [Environment]::SetEnvironmentVariable($n, $null, 'Process')
  }
}

# Callers wrap the result in @(): Windows PowerShell 5.1 unrolls a one-element array returned from a function, and a
# single PSCustomObject has no Count there.
function Get-Calls {
  $f = Join-Path $fakeDir 'calls.jsonl'
  if (-not (Test-Path -LiteralPath $f)) { return @() }
  return @([System.IO.File]::ReadAllLines($f, [System.Text.Encoding]::UTF8) | Where-Object { $_ } | ForEach-Object { $_ | ConvertFrom-Json })
}

function Get-Records([string]$event) {
  if (-not (Test-Path -LiteralPath $log)) { return @() }
  return @([System.IO.File]::ReadAllLines($log, [System.Text.Encoding]::UTF8) | Where-Object { $_ } | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.event -eq $event })
}

function Invoke-Cmd([string]$cmdline) {
  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = Join-Path $env:SystemRoot 'System32\cmd.exe'
  $psi.Arguments = '/d /s /c "' + $cmdline + '"'
  $psi.UseShellExecute = $false
  $p = [System.Diagnostics.Process]::Start($psi)
  $p.WaitForExit()
  return $p.ExitCode
}

function Test-SameBytes([string]$a, [string]$b) {
  return (Test-Bytes ([System.IO.File]::ReadAllBytes($a)) ([System.IO.File]::ReadAllBytes($b)))
}

function Test-Bytes([byte[]]$x, [byte[]]$y) {
  if ($x.Length -ne $y.Length) { return $false }
  for ($k = 0; $k -lt $x.Length; $k++) { if ($x[$k] -ne $y[$k]) { return $false } }
  return $true
}

# A git repository for the place (no git.exe needed: the entry reads the files)
$repo = Join-Path $work 'repo'
[void](New-Item -ItemType Directory -Force -Path (Join-Path $repo '.git'))
[System.IO.File]::WriteAllText((Join-Path $repo '.git\HEAD'), "ref: refs/heads/feat/x`n")
[System.IO.File]::WriteAllText((Join-Path $repo '.git\config'), "[remote `"origin`"]`n`turl = git@github.com:o/r.git`n")

Write-Host '== From PowerShell'
Reset-Fake
$env:FAKE_OUT = 'hello from op'
$env:FAKE_NO_STDIN = '1'
$env:OP_CONNECT_HOST = 'https://connect.example'
$encBefore = [Console]::OutputEncoding.CodePage
Push-Location $repo
$out = & $entry --reason 'read the settings' item get 'a b' password=hunter2
$rc = $LASTEXITCODE
Pop-Location
$calls = @(Get-Calls)
$start = @(Get-Records 'start') | Select-Object -Last 1
$end = @(Get-Records 'end') | Select-Object -Last 1
Check "op gets the arguments; its output can be captured; the exit code is op's" (
  $rc -eq 0 -and (@($out) -join "`n") -ceq 'hello from op' -and $calls.Count -ge 1 -and
  (@($calls[0].args) -join '|') -ceq 'item|get|a b|password=hunter2') ("rc=$rc out=$out calls=" + (@($calls | ForEach-Object { @($_.args) -join ' ' }) -join ','))
Check 'start record: mode, kind, masked args, reason, caller with repository and branch' (
  $null -ne $start -and $start.mode -eq 'desktop' -and $start.kind -eq 'desktop' -and $start.lock -eq 'held' -and
  (@($start.args) -join ' ') -ceq 'item get a b password=***' -and $start.reason -ceq 'read the settings' -and
  $start.caller.repo -eq 'o/r' -and $start.caller.branch -eq 'feat/x' -and $start.caller.type -eq 'human' -and
  $start.v -eq 1) ($start | ConvertTo-Json -Compress -Depth 5)
Check 'end record: approved, same id, window shown' ($null -ne $end -and $end.id -eq $start.id -and $end.result -eq 'approved' -and $end.window -eq 'shown') ($end | ConvertTo-Json -Compress -Depth 5)
Check "the caller's environment and console encoding are put back" ($env:OP_CONNECT_HOST -eq 'https://connect.example' -and [Console]::OutputEncoding.CodePage -eq $encBefore -and -not $env:OPREASON_PAYLOAD) "OP_CONNECT_HOST=$env:OP_CONNECT_HOST codepage=$([Console]::OutputEncoding.CodePage) before=$encBefore"

Reset-Fake
$piped = ('{"title":"piped"}' | & $entry --reason 'pipe a template' item create --dry-run -)
Check 'from PowerShell, pipeline input reaches op on stdin' ((@($piped) -join "`n") -ceq '{"title":"piped"}') ("got: " + (@($piped) -join '|'))

Write-Host '== A byte order mark in front of an item template'
# Windows PowerShell 5.1 writes the preamble of [Console]::InputEncoding first into a native command's stdin: with the
# console's input code page UTF-8 that is EF BB BF, whatever $OutputEncoding says. Make it so where there is a console
# (without one the checks still hold, with no mark to take off). Through op-reason.cmd, op's "-" (read the template from
# stdin) is left out: powershell.exe -File cannot take a bare "-" as an argument, and op reads a piped template without
# it.
$utf8 = New-Object System.Text.UTF8Encoding($false)
$bom = [byte[]](0xEF, 0xBB, 0xBF)
$stdinCopy = Join-Path $work 'stdin.bin'
$inBefore = $null
try { $inBefore = [Console]::InputEncoding; [Console]::InputEncoding = [System.Text.Encoding]::UTF8 } catch { $inBefore = $null }
$preamble = -1
try { $preamble = [Console]::InputEncoding.GetPreamble().Length } catch { }
Reset-Fake
$env:FAKE_STDIN_FILE = $stdinCopy
$null = ('{"title":"piped"}' | & $entry --reason 'pipe a template' item create -)
$got = [System.IO.File]::ReadAllBytes($stdinCopy)
$preambleAfter = -2
try { $preambleAfter = [Console]::InputEncoding.GetPreamble().Length } catch { $preambleAfter = -1 }
Check 'from PowerShell: op gets the piped item template without a byte order mark; the input encoding is put back' (
  (Test-Bytes $got $utf8.GetBytes("{`"title`":`"piped`"}`r`n")) -and $preambleAfter -eq $preamble) ("preamble=$preamble after=$preambleAfter got=" + [BitConverter]::ToString($got))

# Piped to op-reason.cmd: ASCII text, since how PowerShell encodes the rest depends on $OutputEncoding, which a script
# that another script runs (as a CI step does) cannot change for its pipes
Reset-Fake
$env:FAKE_STDIN_FILE = $stdinCopy
$null = ('{"title":"piped"}' | & $shim --reason 'pipe a template' item create --vault v)
$got = [System.IO.File]::ReadAllBytes($stdinCopy)
$calls = @(Get-Calls)
Check 'piped to op-reason.cmd: op gets the item template without the byte order mark' (
  (Test-Bytes $got $utf8.GetBytes("{`"title`":`"piped`"}`r`n")) -and $calls.Count -ge 1 -and $calls[0].stdin -eq 'pipe') ("got=" + [BitConverter]::ToString($got) + ' calls=' + ($calls | ConvertTo-Json -Compress))

# A file with a mark through op-reason.cmd, byte for byte (non-ASCII text too)
$want = $utf8.GetBytes('{"title":"caf' + [char]0xe9 + '"}' + "`r`n")
$bomFile = Join-Path $work 'bom-template.json'
[System.IO.File]::WriteAllBytes($bomFile, [byte[]](@($bom) + @($want)))
Reset-Fake
$env:FAKE_STDIN_FILE = $stdinCopy
$rc = Invoke-Cmd ('"' + $shim + '" --reason "a template file with a mark" item create --vault v < "' + $bomFile + '"')
$got = [System.IO.File]::ReadAllBytes($stdinCopy)
Check 'op-reason.cmd < a file with a byte order mark: op gets the item template without it' ($rc -eq 0 -and (Test-Bytes $got $want)) ("rc=$rc got=" + [BitConverter]::ToString($got))

$bomOnly = Join-Path $work 'bom-only.json'
[System.IO.File]::WriteAllBytes($bomOnly, $bom)
Reset-Fake
$env:FAKE_NO_STDIN = '1'
$rc = Invoke-Cmd ('"' + $shim + '" --reason "only the mark" item edit x notesPlain=a < "' + $bomOnly + '"')
$calls = @(Get-Calls)
Check 'op-reason.cmd: only the byte order mark (an empty template) gives op.exe NUL' ($rc -eq 0 -and $calls.Count -ge 1 -and $calls[0].stdin -eq 'char') ("rc=$rc calls=" + ($calls | ConvertTo-Json -Compress))

Reset-Fake
$env:FAKE_STDIN_FILE = $stdinCopy
$rc = Invoke-Cmd ('"' + $shim + '" --reason "read" item get x < "' + $bomFile + '"')
$got = [System.IO.File]::ReadAllBytes($stdinCopy)
Check 'other calls keep the bytes as they are (stdin with a mark)' ($rc -eq 0 -and (Test-Bytes $got ([System.IO.File]::ReadAllBytes($bomFile)))) ("rc=$rc got=" + [BitConverter]::ToString($got))
if ($null -ne $inBefore) { try { [Console]::InputEncoding = $inBefore } catch { } }

Write-Host '== The references a call reads'
Reset-Fake
$env:FAKE_NO_STDIN = '1'
$refsDir = Join-Path $work 'refs'
[void](New-Item -ItemType Directory -Force -Path $refsDir)
[System.IO.File]::WriteAllText((Join-Path $refsDir 'app.tpl'), 'x={{ op://Shared/db/password }}')
Push-Location $refsDir
$null = & $entry --reason 'template references' inject -i app.tpl op://Private/proxmox/token
Pop-Location
$start = @(Get-Records 'start') | Select-Object -Last 1
$refs = $null
if ($null -ne $start) { $refs = $start.refs }
Check 'start.refs: the references of the arguments and of the template file, from args and the file' (
  $null -ne $refs -and $refs.total -eq 2 -and (@($refs.list) -join '|') -ceq 'op://Private/proxmox/token|op://Shared/db/password' -and
  (ConvertTo-Json -InputObject @($refs.from) -Compress) -ceq '[{"kind":"args"},{"kind":"file","name":"app.tpl"}]') ($start | ConvertTo-Json -Compress -Depth 6)
Reset-Fake
$piped = ('x={{ op://Shared/db/password }}' | & $entry --reason 'template on stdin' inject)
$start = @(Get-Records 'start') | Select-Object -Last 1
Check 'a template on stdin is not read (no start.refs), and op still gets it' (
  $null -ne $start -and $null -eq $start.refs -and (@($piped) -join "`n") -ceq 'x={{ op://Shared/db/password }}') ("got: " + (@($piped) -join '|') + ' ' + ($start | ConvertTo-Json -Compress -Depth 6))

Write-Host '== The target item of a call'
Reset-Fake
$env:FAKE_NO_STDIN = '1'
$null = & $entry --reason 'delete deploy token' item delete kv2xr7c3fy6bqpuxl5ttm4wa3e --vault Private
$start = @(Get-Records 'start') | Select-Object -Last 1
Check 'start.target records kind, item, and vault' (
  $null -ne $start -and $null -ne $start.target -and $start.target.kind -ceq 'item' -and
  $start.target.item -ceq 'kv2xr7c3fy6bqpuxl5ttm4wa3e' -and $start.target.vault -ceq 'Private') ($start | ConvertTo-Json -Compress -Depth 6)
Reset-Fake
$null = ('{"title":"edited"}' | & $entry --reason 'edit via piped template' item edit kv2xr7c3fy6bqpuxl5ttm4wa3e --vault Private)
$start = @(Get-Records 'start') | Select-Object -Last 1
Check 'piped template on op item edit omits start.target' ($null -ne $start -and $null -eq $start.target) ($start | ConvertTo-Json -Compress -Depth 6)

Write-Host '== Refusal'
Reset-Fake
$errFile = Join-Path $work 'refuse.err'
$rc = Invoke-Cmd ('"' + $shim + '" item get a 2> "' + $errFile + '"')
$refused = @(Get-Records 'refused') | Select-Object -Last 1
$errText = [System.IO.File]::ReadAllText($errFile)
Check 'no reason: exit 2, usage with the hint for agents, a refused record' ($rc -eq 2 -and $errText.Contains('op-reason --skill') -and $null -ne $refused -and $refused.why -eq 'no-reason' -and @(Get-Calls).Count -eq 0) ("rc=$rc err=$errText")

Write-Host '== Through op-reason.cmd'
Reset-Fake
$bin = Join-Path $work 'in.bin'
$bytes = New-Object byte[] (256 * 40 + 6)
for ($k = 0; $k -lt 256 * 40; $k++) { $bytes[$k] = [byte]($k % 256) }
[Array]::Copy([byte[]](13, 10, 0, 101, 110, 100), 0, $bytes, 256 * 40, 6)
[System.IO.File]::WriteAllBytes($bin, $bytes)
$outFile = Join-Path $work 'shim.out'
$errFile = Join-Path $work 'shim.err'
$rc = Invoke-Cmd ('"' + $shim + '" --reason "binary check" document get x < "' + $bin + '" > "' + $outFile + '" 2> "' + $errFile + '"')
Check 'binary stdin and stdout pass byte for byte through the shim' ($rc -eq 0 -and (Test-SameBytes $bin $outFile)) ("rc=$rc out=" + (Get-Item $outFile).Length + " err=" + [System.IO.File]::ReadAllText($errFile) + " calls=" + (@(Get-Calls) | ConvertTo-Json -Compress))
Reset-Fake
$env:FAKE_NO_STDIN = '1'
$env:FAKE_OUT = 'stdout through the shim'
$outFile = Join-Path $work 'shim2.out'
$rc = Invoke-Cmd ('"' + $shim + '" --reason "stdout check" item get x < NUL > "' + $outFile + '"')
$outText = [System.IO.File]::ReadAllText($outFile)
Check "op's stdout reaches a redirection through the shim" ($rc -eq 0 -and $outText -ceq 'stdout through the shim') "rc=$rc out=[$outText]"
Reset-Fake
$env:FAKE_NO_STDIN = '1'
# "q""z" (a doubled quote inside quotes) keeps cmd.exe's own count of quotes even; "q\"z" would not
$rc = Invoke-Cmd ('"' + $shim + '" --reason "args check" run -- child "" "a b" "q""z" < NUL > NUL')
$calls = @(Get-Calls)
$got = ''
if ($calls.Count -gt 0) { $got = @($calls[0].args) -join '|' }
Check 'empty arguments, quotes and -- arrive unchanged through the shim' ($rc -eq 0 -and $got -ceq 'run|--|child||a b|q"z') "rc=$rc got=$got"
Reset-Fake
$env:FAKE_NO_STDIN = '1'
$env:FAKE_RC = '1'
$env:FAKE_ERR_TEXT = '[ERROR] 2026/11/08 00:00:00 authorization prompt dismissed, please try again'
$errFile = Join-Path $work 'denied.err'
$rc = Invoke-Cmd ('"' + $shim + '" --reason "denial check" item get x < NUL > NUL 2> "' + $errFile + '"')
$end = @(Get-Records 'end') | Select-Object -Last 1
$errText = [System.IO.File]::ReadAllText($errFile)
Check "a denial is logged as denied and op's stderr reaches the caller" ($rc -eq 1 -and $end.result -eq 'denied' -and $errText.Contains('authorization prompt dismissed')) ("rc=$rc err=$errText end=" + ($end | ConvertTo-Json -Compress))

Write-Host '== The named mutex'
Reset-Fake
$env:FAKE_NO_STDIN = '1'
$holdScript = Join-Path $work 'hold.ps1'
$ready = Join-Path $work 'mutex.ready'
[System.IO.File]::WriteAllText($holdScript, @'
$m = New-Object System.Threading.Mutex($false, 'Local\op-reason')
[void]$m.WaitOne()
New-Item -ItemType File -Path $env:READY | Out-Null
Start-Sleep -Seconds 30
'@)
$env:READY = $ready
$holder = Start-Process -FilePath $ps -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $holdScript) -PassThru -WindowStyle Hidden
for ($k = 0; $k -lt 200 -and -not (Test-Path -LiteralPath $ready); $k++) { Start-Sleep -Milliseconds 100 }
$env:OPREASON_LOCK_WAIT = '2'
$errFile = Join-Path $work 'mutex.err'
$rc = Invoke-Cmd ('"' + $shim + '" --reason "mutex check" item get x < NUL > NUL 2> "' + $errFile + '"')
$end = @(Get-Records 'end') | Select-Object -Last 1
$errText = [System.IO.File]::ReadAllText($errFile)
Check 'a held mutex: exit 75, end lock-timeout, the message names the wait' ($rc -eq 75 -and $end.result -eq 'lock-timeout' -and $end.exit -eq 75 -and $errText.Contains('still waiting') -and @(Get-Calls).Count -eq 0) ("rc=$rc err=$errText end=" + ($end | ConvertTo-Json -Compress))
Stop-Process -Id $holder.Id -Force -ErrorAction SilentlyContinue

Write-Host '== Service account'
Reset-Fake
$env:FAKE_NO_STDIN = '1'
$env:OP_SERVICE_ACCOUNT_TOKEN = 'tok-SECRET'
$out = & $entry --reason 'CI reads' vault list
$rc = $LASTEXITCODE
$calls = @(Get-Calls)
$start = @(Get-Records 'start') | Select-Object -Last 1
$logText = [System.IO.File]::ReadAllText($log)
Check 'service account: op gets the token and OP_BIOMETRIC_UNLOCK_ENABLED=false; kind service-account; no token in the log' (
  $rc -eq 0 -and $calls.Count -eq 1 -and $calls[0].sa -eq 'tok-SECRET' -and $calls[0].bio -eq 'false' -and
  $start.kind -eq 'service-account' -and -not $logText.Contains('tok-SECRET')) ("rc=$rc calls=" + ($calls | ConvertTo-Json -Compress))

Write-Host "== The language chosen in op-reason.exe's window"
$settingsFile = Join-Path $env:LOCALAPPDATA 'op-reason\settings.json'
[void](New-Item -ItemType Directory -Force -Path (Split-Path -Parent $settingsFile))
[System.IO.File]::WriteAllText($settingsFile, '{"v":1,"lang":"ja"}')
Reset-Fake
$errFile = Join-Path $work 'chosen.err'
$rc = Invoke-Cmd ('"' + $shim + '" item get a 2> "' + $errFile + '"')
$chosenErr = [System.IO.File]::ReadAllText($errFile, [System.Text.Encoding]::UTF8)
[System.IO.File]::WriteAllText($settingsFile, 'not json')
$errFile = Join-Path $work 'chosen-broken.err'
$rc2 = Invoke-Cmd ('"' + $shim + '" item get a 2> "' + $errFile + '"')
$brokenErr = [System.IO.File]::ReadAllText($errFile, [System.Text.Encoding]::UTF8)
Remove-Item -Force $settingsFile
Check 'settings.json ja beats OPREASON_LANG=en; a broken file counts as no choice' (
  $rc -eq 2 -and $chosenErr.Contains('理由 (--reason) がありません') -and $rc2 -eq 2 -and
  $brokenErr.Contains('There is no reason (--reason)')) ("chosen: $chosenErr`nbroken: $brokenErr")

Write-Host '== Wrapper options'
Reset-Fake
$skill = (& $entry --skill) -join "`n"
$version = (& $entry --version) -join "`n"
Check '--skill prints the skill; --version prints the version' ($skill.StartsWith("---`nname: op-reason") -and $version -match '^op-reason \d+\.\d+\.\d+$') ("skill=" + $skill.Substring(0, [Math]::Min(40, $skill.Length)) + " version=$version")

Reset-Fake
Complete-Tests
