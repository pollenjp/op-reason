# <img src="docs/images/icon.svg" alt="" width="56" height="56" align="absmiddle"> op-reason

日本語版は [README.ja.md](README.ja.md) にあります。

> **Unofficial.** op-reason is an independent project. It is not made, endorsed or supported by 1Password
> (AgileBits Inc.). 1Password is a trademark of AgileBits Inc.

op-reason is a wrapper for the [1Password CLI](https://developer.1password.com/docs/cli/) (`op`) on WSL and Windows.
Every call

1. must give a reason: `op --reason "<why>" <op arguments…>`,
2. gets its own approval from the 1Password desktop app, confined to that one call,
3. shows a window with who calls, where, why and the command, next to 1Password's approval prompt, and
4. is recorded in a log (`op-reason-log`).

![Animation: in a WSL terminal, Claude Code runs op --reason "read the Proxmox API token to create the staging VM" read "op://Private/proxmox/token". op-reason's window opens at the top right of the screen, dark: the reason first, in large letters; the caller (Claude Code and its process id), the repository with its branch and the directory as chips; the command in a monospace box; a band that marks where 1Password's prompt usually opens; and the 1Password approval prompt (a reproduction after 1Password's published screenshots, not the real screen) opens in front, left of op-reason's window: 1Password Access Requested, the terminal's icon joined to 1Password's by a check, Allow WindowsTerminal to get CLI access, the account Example, and Cancel and Authorize. After a click on Authorize, op prints the value (hidden here), op-reason signs out and its window closes, and op-reason-log shows the call as one line: approved, by Claude, with the reason and the command.](docs/images/readme-1-call.en.svg)

It was written for AI coding agents (such as Claude Code) that run `op` on your behalf: you see what each request is
for before you approve it, one approval never covers later requests, and you can review every call afterwards. An agent
that knows the calls it will make next can list them and ask once ([A batch](#a-batch-several-calls-one-approval)),
or approve them ahead and run each later, after reading the output of the one before
([Calls approved ahead](#calls-approved-ahead---pre-approve)).

op-reason can stand in front of the 1Password SSH agent too, so that every use of an SSH key says who asks and why:
see [SSH keys: the relay](#ssh-keys-the-relay).

## Why a wrapper

- **One approval leaks to later calls.** The 1Password desktop app binds a CLI approval to the Windows parent process
  that started `op.exe`. Inside a WSL session, later calls, subshells and AI agents all start `op.exe` under the same
  `wsl.exe` (or `wslhost.exe`), and panes that share that parent (such as under `tmux` or `systemd`) inherit it too, so
  a single approval reaches later calls without another prompt (separate WSL terminals have their own `wsl.exe` and do
  not share it). For every call op-reason starts a fresh `op-reason.exe` on Windows, which starts `op.exe` and signs out
  at the end. Called from Windows, `op-reason.exe` is itself the fresh process of the call.
- **The prompt does not say who asks.** 1Password's prompt names only the terminal ("WindowsTerminal", or "wslhost"
  from WSL), whatever process asked. op-reason's window shows the caller (a person or Claude Code with its process id),
  the repository, branch and directory, the reason and the command.
- **Nothing records what agents did.** op-reason logs every call, refusal and finding as JSON Lines.

![Animation of two screens side by side. Left, op alone in one WSL session: the first op call opens the 1Password prompt in the middle of the screen and you approve it once; when a later call runs in the same WSL session, the value comes out with no prompt at all. Right, op-reason: every call opens op-reason's window at the top right with the caller and the reason, along with the prompt, so the next call in the same session is asked again and you see who asks and why.](docs/images/readme-2-approval-leak.en.svg)

## How it works

![op-reason components](docs/architecture/plantuml/out/01_overview.svg)

For every call from WSL, the WSL executable checks the reason, collects the caller and the place, and starts a fresh
`op-reason.exe --run` on Windows with the call. `op-reason.exe` takes a lock shared by WSL and Windows (one approval
prompt at a time), shows the window at the top right of the screen you work on (that of the foreground window) with a
Windows notification that goes when the window closes, starts `op.exe` with your stdin, stdout and stderr, and when
`op` exits runs `op.exe whoami` and, if a session is open, `op.exe signout --all`. Called from
Windows, `op-reason.exe` does all of this in its own process, with the same lock, window texts and log.

Where `op-reason.exe` cannot run (Smart App Control may block it: it is not signed), the PowerShell launcher
`launcher.ps1` does the same job in a fresh `powershell.exe` (its window always at the top right of the primary screen,
its notification left in the notification center): calls from WSL fall back to it by themselves, and the
PowerShell entry uses it on Windows. Details: [docs/architecture/README.md](docs/architecture/README.md).

## Requirements

- For the WSL side: WSL 2 with Windows interop (the Windows `PATH` is part of the WSL `PATH`, so `op.exe`,
  `op-reason.exe` and `wslpath` are found)
- On Windows: the 1Password desktop app with **Settings → Developer → Integrate with 1Password CLI** turned on, the
  1Password CLI (`op.exe`, for example `winget install AgileBits.1Password.CLI`), and op-reason on Windows (the MSI
  installer or the Windows zip; also for calls from WSL, which show their window through `op-reason.exe`)
- Windows PowerShell 5.1 (part of Windows), only for the fallback (`launcher.ps1` and the PowerShell entry)

## Install

### From a release

Releases start with v0.1.0. Each release has static Linux executables for x86_64 and aarch64, the Windows MSI installer
(`op-reason-windows.msi`), and the Windows zip (`op-reason-windows.zip`), each with a SHA-256 file. **On WSL, install
both**: the Linux executable below, and op-reason on Windows as described under [On Windows](#on-windows) (calls from
WSL show their window through its `op-reason.exe`; use the same release on both sides).

```sh
arch=$(uname -m)   # x86_64 or aarch64
base=https://github.com/pollenjp/op-reason/releases/latest/download
curl -fLO "${base}/op-reason-${arch}-linux"
curl -fLO "${base}/op-reason-${arch}-linux.sha256"
sha256sum -c "op-reason-${arch}-linux.sha256"
install -m 755 "op-reason-${arch}-linux" ~/.local/bin/op-reason
ln -sf op-reason ~/.local/bin/op-reason-log
ln -sf op-reason ~/.local/bin/op     # optional: make `op` the wrapper (~/.local/bin must come first in PATH)
ln -sf op-reason ~/.local/bin/op-reason-ssh   # optional: ssh through the SSH relay (below)
```

The WSL executable finds `op-reason.exe` in the `PATH` (WSL adds the Windows `PATH`) or where `OPREASON_EXE` points
(a WSL path such as `/mnt/c/Users/<you>/AppData/Local/Programs/op-reason/op-reason.exe`), and `launcher.ps1` next to
it.

### With Nix

```sh
nix profile install github:pollenjp/op-reason      # op-reason, op-reason-log, op-reason-ssh
nix profile install github:pollenjp/op-reason#op   # the same, plus `op`
```

The flake also works as an input: `packages.<system>.default` and `packages.<system>.op`.

### On Windows

Each release has two Windows packages (each with a `.sha256` file) containing the same files:

- **`op-reason-windows.msi`**: per-user Windows Installer (no administrator rights / UAC needed). Installs into
  `%LOCALAPPDATA%\Programs\op-reason` by default, adds it to your user `PATH`, lets you choose optional shortcuts and
  `powershell-entry` `PATH` priority, and removes everything it placed on uninstall.
- **`op-reason-windows.zip`**: portable archive with the same files, for automated scripts or machines where Smart App
  Control blocks the unsigned MSI installer.

Both contain:

- `op-reason.exe`: the Windows entry, one program that does the whole call itself (the reason, the lock, the window,
  `op.exe`, the sign-out and the log), and the program that shows the window of calls from WSL;
- `launcher.ps1`: the fallback of calls from WSL;
- `powershell-entry\`: the PowerShell entry, for machines where Smart App Control blocks `op-reason.exe` (below);
- `SKILL.md`, the READMEs and the licenses.

#### With the MSI installer

Download `op-reason-windows.msi` and `op-reason-windows.msi.sha256` from the latest release, check the SHA-256, and run
the installer (no administrator rights needed). In PowerShell:

```powershell
$base = 'https://github.com/pollenjp/op-reason/releases/latest/download'
$msi = "$env:TEMP\op-reason-windows.msi"
Invoke-WebRequest "$base/op-reason-windows.msi" -OutFile $msi -UseBasicParsing
Invoke-WebRequest "$base/op-reason-windows.msi.sha256" -OutFile "$msi.sha256" -UseBasicParsing
$want = (Get-Content "$msi.sha256").Split(' ')[0]
if ((Get-FileHash $msi -Algorithm SHA256).Hash -ne $want) { throw 'the SHA-256 does not match' }
Start-Process msiexec.exe -ArgumentList '/i', "`"$msi`"" -Wait
```

In the Custom Setup tree you can choose what to install (and change those choices later from **Settings → Apps →
Installed apps → op-reason → Modify**):

- **op-reason** (required): the files above in `%LOCALAPPDATA%\Programs\op-reason` (or another folder you pick).
- **Add to user PATH** (on by default): adds the install folder to your user `PATH` so new terminals can run
  `op-reason`.
  - **Use PowerShell entry first (for Smart App Control)** (off by default): adds `<install>\powershell-entry` ahead of
    the install folder in your user `PATH`.
- **Start Menu shortcut** (on by default): creates `op-reason.lnk` (`op-reason.exe --settings`), matching
  `op-reason --settings set start-menu on`.
- **Desktop shortcut** (off by default): creates `op-reason.lnk` (`op-reason.exe --settings`) on your Desktop.
- **Companion credential extension prompt**: on the interactive completion screen (`ExitDialog`), an optional checkbox
  (unchecked by default) lets you open the [`op-reason-cred`](https://github.com/pollenjp/op-reason-cred#readme)
  install guide (credential broker for AWS, GCP, and CLI tools) in your browser when you click **Finish**. Silent
  installs (`/qn`), upgrades, and uninstalls never open a browser.

For silent installation (`msiexec /qn`):

```powershell
msiexec /i "$msi" /qn                                                              # default: PATH + Start Menu
msiexec /i "$msi" /qn ADDLOCAL=Core,PathExe,PathPowerShellEntry                    # PowerShell entry first in PATH
msiexec /i "$msi" /qn ADDLOCAL=Core,PathExe,StartMenuShortcut,DesktopShortcut      # PATH + Start Menu + Desktop
```

- **Upgrading while the SSH relay runs**: stop the relay first (`op-reason --settings relay stop`, or from the tray icon
  / settings window), run the new MSI, then start it again (`op-reason --settings relay start`).
- **Uninstalling** (from **Installed apps** or `msiexec /x "$msi" /qn`) removes the installed files, the `PATH` entries
  added by the installer, and the shortcuts placed by the installer. Your logs and settings in
  `%LOCALAPPDATA%\op-reason` are preserved (stop and remove the SSH relay task first with
  `op-reason --settings set relay.autostart off` if you no longer want it).
- **Do not mix the MSI and zip extraction in the same folder**: pick one method per machine. Before switching from a
  manual zip install to the MSI, remove any manual `PATH` entry you added for the folder so the MSI manages it cleanly.

#### With the zip archive (portable / Smart App Control fallback)

`op-reason-windows.msi` is not signed, so Windows 11 Smart App Control may block the installer itself. In that case (or
for automated version-pinned deployments), unpack `op-reason-windows.zip` into one folder and add the folder to your
`PATH`. In PowerShell:

```powershell
$dir = "$env:LOCALAPPDATA\Programs\op-reason"    # any folder; it is added to your PATH below
$base = 'https://github.com/pollenjp/op-reason/releases/latest/download'
$zip = "$env:TEMP\op-reason-windows.zip"
Invoke-WebRequest "$base/op-reason-windows.zip" -OutFile $zip -UseBasicParsing
Invoke-WebRequest "$base/op-reason-windows.zip.sha256" -OutFile "$zip.sha256" -UseBasicParsing
$want = (Get-Content "$zip.sha256").Split(' ')[0]
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $want) { throw 'the SHA-256 does not match' }
Expand-Archive $zip -DestinationPath $env:TEMP -Force
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item "$env:TEMP\op-reason-windows\*" $dir -Recurse -Force
& "$dir\op-reason.exe" --version
$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
if (($userPath -split ';') -notcontains $dir) {
  [Environment]::SetEnvironmentVariable('Path', "$userPath;$dir", 'User')    # for terminals started from now on
}
```

Terminals started afterwards see the new `PATH`; WSL sees it after `wsl --shutdown` (or set `OPREASON_EXE`).

- **`op-reason.exe` and `op-reason-windows.msi` are not signed.** Windows may warn before they start (SmartScreen),
  and with Smart App Control on it may refuse to start them at all, again for each new version. Calls from WSL then fall
  back to `launcher.ps1` by themselves (one line on stderr says so); on Windows use the PowerShell entry below.
- It is called the same way from PowerShell, cmd.exe and other programs, and the arguments reach `op` as given (`--`
  needs no quotes).
- **Without a terminal** (a scheduled task, a double click, a shortcut), Windows 11 24H2 and later (and Windows Server
  2025) give `op-reason.exe` no console window: it asks for none unless it inherits one. A double click opens the
  settings window; what such a start would print goes nowhere, so run `op-reason` in a terminal. Older Windows show a
  console window for a moment.
- **Output in PowerShell**: PowerShell decodes a program's output with `[Console]::OutputEncoding`. When `op`'s output
  is not ASCII, run `[Console]::OutputEncoding = [Text.Encoding]::UTF8` before `$x = op-reason …`. For binary output
  use `op`'s `--out-file`.
- **The log** is `%LOCALAPPDATA%\op-reason\log.jsonl` (the same format as on WSL); `op-reason --log` shows it.
- Calls from WSL and from Windows run one at a time: `op-reason.exe` and the launcher hold the mutex `Local\op-reason`
  while a call runs.
- **Calls from WSL**: `OPREASON_RUNNER=launcher` makes them skip `op-reason.exe` (where Smart App Control blocks it,
  this saves the attempt and its notice on every call); `OPREASON_RUNNER=exe` never falls back.

#### If Smart App Control blocks op-reason.exe: the PowerShell entry

The zip's `powershell-entry` folder holds `op-reason.ps1` (the entry), `op-reason.cmd` (a shim for cmd.exe and other
programs) and copies of `launcher.ps1` and `SKILL.md`. These are scripts for Windows PowerShell, which comes with
Windows, and they ran on a machine with Smart App Control on. They are slower: the window appears one to one and a
half seconds after the call, against a few tens of milliseconds for `op-reason.exe` (measured on GitHub's Windows
runners). Add `<folder>\powershell-entry` to your `PATH` **in front of** `<folder>`: `op-reason` then runs the
PowerShell entry, and WSL still finds `op-reason.exe` and `launcher.ps1` in `<folder>` (calls from WSL need no change).
The entry has a folder of its own because PowerShell prefers `op-reason.ps1` to `op-reason.exe` in one folder.

- **From PowerShell**, `op-reason` runs `op-reason.ps1`. Scripts must be allowed: the default execution policy
  (Restricted) refuses them, and files from the internet carry the Mark of the Web. Either
  `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` and `Unblock-File <folder>\powershell-entry\*.ps1`, or call `op-reason.cmd`
  instead. Shells that already run with `-ExecutionPolicy Bypass` (such as Claude Code's tool shell) can call
  `op-reason.ps1` directly.
- **From cmd.exe and other programs**, call `op-reason.cmd`. cmd.exe re-parses the arguments: an argument without
  spaces that contains `&`, `|`, `<`, `>`, `^` or `%` can break (the problem known as "BatBadBut"). Quote such
  arguments, or call `op-reason.ps1` through PowerShell.
- **`--` in PowerShell**: PowerShell takes an unquoted `--` for itself. Write `'--'` for the child command of
  `op run`: `op-reason --reason "…" run '--' my-command`.
- **Output in PowerShell**: `$x = op-reason …` captures `op`'s output as text (UTF-8). For binary output use
  `op`'s `--out-file`, or `op-reason.cmd` with a redirection in cmd.exe.
- **The log** is the same file. The PowerShell entry has no log viewer:
  `Get-Content $env:LOCALAPPDATA\op-reason\log.jsonl | ConvertFrom-Json | Format-Table time, event, reason`.

### fish completion

```sh
op-reason --completion fish >~/.config/fish/completions/op.fish
op-reason --completion fish op-reason >~/.config/fish/completions/op-reason.fish
```

The completion never runs `op` (fish's own `op` completion runs `op completion fish`, which the wrapper refuses without
a reason). The Nix packages install it already.

## Usage

```sh
op --reason "read the Proxmox API token to create the staging VM" read "op://Private/proxmox/token"
```

- Write the reason as one sentence: what for, and what you read or write. It appears in the window and the log.
- `--reason "<reason>"` and `--reason=<reason>` both work, anywhere before `--` (after `--`, the arguments belong to
  `op`, such as the child command of `op run`).
- `op --version`, `op --help`, `op help <command>` and `op <command> --help` need no reason (no prompt, no window).
- `op` without arguments prints the wrapper's usage.
- **Deny any 1Password CLI approval prompt that comes without the op-reason window.**

![Animation: op read "op://Private/proxmox/token" without --reason is refused at once, before any window or approval prompt: op-reason prints its short usage and "op-reason: There is no reason (--reason). People need it too.", and echo $? shows the exit code 2.](docs/images/readme-3-no-reason.en.svg)

The examples use `op`, the symlink. Called as `op-reason`, the wrapper behaves the same, except that `--help` and
`--version` alone are the wrapper's own. On Windows, type `op-reason`.

### The window

`op-reason.exe` draws the window of a call at the top right of the screen you work on with a branded header bar
(`op-reason` badge, heading, and accordion toggle `▾` / `▸`; window caption `op-reason — <title>`): clicking the header
bar collapses or expands the window height into a compact summary card (keeping its width, non-activating focus
behavior, and the 4 px countdown bar on relay windows while hiding buttons and the language switch). The expanded view
shows the reason first, in large
letters; the caller (Claude Code with its process id, or a person), herdr's workspace and pane, the repository with its
branch, and the directory as chips; the command in a monospace box, the program and the file names in color; the
target item and the references the call reads ([below](#the-references-a-call-reads)); a band with a small picture of the screen that marks
where 1Password's prompt usually opens (the middle of the screen) and where it waits when it does not (1Password's icon
in the tray at the bottom right, under ^ when hidden); and the red line that tells you to deny prompts that come without
the window. It defaults to a 1Password-aligned blue palette (dark or light, following Windows' app mode under Settings →
Personalization → Colors, also when the mode changes while the window is open, and customizable via
[Settings](#settings)). The PowerShell launcher's window (the fallback) keeps its plain look.

Every window, toast and notification of op-reason (and `op-reason --log`) shows the characters that change the
direction of text or are not drawn as their code points, such as `<U+202E>` for the right-to-left override or `<U+200B>`
for a zero-width space, and line breaks as spaces: a command, a reason or a path cannot read as something else than it
is (`txt.exe` drawn as `exe.txt`) or hide words ([design](docs/superpowers/specs/2026-12-06-shown-text-and-ssh-facts-design.md)).

### Wrapper options (first argument only)

| Command | What it does |
| --- | --- |
| `op-reason --help`, `op-reason -h` | the wrapper's usage |
| `op-reason --version`, `op-reason -V` | op-reason's version |
| `op-reason --skill` | a guide for AI agents (a SKILL.md file); refusals point agents to it |
| `op-reason --completion fish [<command>]` | the fish completion for `op` (or `<command>`) |
| `op-reason-log`, `op-reason --log` | the log viewer (below) |
| `op-reason --settings …` | op-reason's settings: `list`, `get`, `set`, `check`, the SSH relay and its remembered answers (`answers`); without more words, the settings window ([Settings](#settings)) |
| `op-reason --hook claude\|codex\|agy` | a hook for Claude Code, Codex CLI and Antigravity CLI that gives each SSH call a reason ([Coding agents: a reason for each SSH call](#coding-agents-a-reason-for-each-ssh-call)) |
| `op-reason --batch <file>` | up to 10 op calls with one approval ([A batch](#a-batch-several-calls-one-approval)) |
| `op-reason --pre-approve <file>`, `op-reason --pre-approve end` | run the first call now and allow the others for a few minutes; end that now ([Calls approved ahead](#calls-approved-ahead---pre-approve)) |

### The log

```sh
op-reason-log              # calls that started in the last hour
op-reason-log --since 1d   # 30m, 2h, 1d, …
op-reason-log --all        # everything kept
op-reason-log --json       # one JSON object per call, reason and command not cut, every reference read
```

![Animation: op-reason-log prints one line per call: the time, the result (approved, refused (no reason), denied), the seconds, the caller (Claude or Human), the reason and the command. The Caller, Reason and Result columns light up in turn.](docs/images/readme-4-log.en.svg)

The log is `${XDG_STATE_HOME:-~/.local/state}/op-reason/log.jsonl` on WSL and `%LOCALAPPDATA%\op-reason\log.jsonl` on
Windows, where `op-reason --log` takes the same options (renamed to `log.1.jsonl` at 1 MiB). It never holds
`op`'s output or tokens; values of `--session`, `--secret-key` and `name=value` arguments are masked. The characters
that change the direction of text or are not drawn are written as JSON escapes (`\u202e`): a JSON reader gets the
value as it was, and the file never shows them; the table shows `<U+202E>`. The record format is described in
[docs/architecture/README.md](docs/architecture/README.md).

### The references a call reads

The window shows clickable links to the 1Password item a call targets (`op item get`, `edit`, `delete`, `move`, `share`
and `op document get`, `edit`, `delete`, including `items` / `documents` and `--current-vault` on `item move`) and to
the `op://` references it reads (those in the arguments, those in the template of `op inject` — its `-i` file or stdin —
and those in the `--env-file`s of `op run`), right under the command box. It shows up to eight items or references and
then "and N more"; the log keeps all references, and `op-reason-log` adds their number to the command when they came
from a file or stdin.

```text
Command: op item delete "deploy token" --vault Private
Target item:
    deploy token · Private (kv2xr7c3fy6bqpuxl5ttm4wa3e)                     ← a link

Command: op inject -i app.env.tpl -o .env
References to read (10, from app.env.tpl):
    op://abcdefghijklmnopqrstuvwxyz/0123456789abcdefghijklmnop/password    ← a link
    op://Private/proxmox/token — deploy token                              ← resolved & linked
    …
    and 2 more
```

- Press and release on a link, and the 1Password app comes to the front with that item open, while the approval prompt
  stays in front of it and can still be answered. op-reason's window never takes the focus. While 1Password is locked,
  a click changes nothing. References with variables (`$APP_ENV`, `${…}`), share links (`https://…`), stdin targets
  (`-`) and `item create` / `item list` are not linked.
- **Fast path when all IDs are present**: each link needs three IDs — the account ID (kept with its sign-in host in
  `%LOCALAPPDATA%\op-reason\account.json` from `op whoami --format json`), the 26-character vault ID and the
  26-character item ID. When all three are already known, op-reason links the item at once with **no extra command and
  one approval**, in both `op-reason.exe` and the `launcher.ps1` fallback.
- **Automatic two-stage metadata lookup (`op-reason.exe`)**: when an item or vault is given by name, `--vault` is
  omitted, or `account.json` does not yet hold the account, `op-reason.exe` automatically runs a read-only metadata
  lookup stage first — `op item list [--vault <vault>] [--account <account>] --include-archive --format json` (which
  never returns secret field values), or `op account get [--account <account>] --format json` when only the account ID
  is missing. Its dedicated teal-styled window (**Internal lookup for item links**, marked with a magnifying-glass icon
  and an **AUTO** badge, retreating to slate when `colors.normal.preset` is `teal`) puts a reassurance banner at the top
  (not returned to the caller, no secret values read, signs out immediately), highlights the internal lookup command
  running now, and tucks the main request's reason and command preview into a subdued **Triggered by (not run yet)**
  card below; right after it finishes, `op-reason.exe` learns the account via `op whoami`, **closes the CLI
  session with `op signout --all`** so that the lookup approval can never carry over to the main command, and opens the
  main approval window with the resolved link and title (`not found` when nothing matched; `N matches` and up to eight
  candidate links when a title matched more than one item; `approved (metadata)` in `op-reason-log`). If the lookup is
  denied, times out or fails, the main command does not run.
- **PowerShell fallback (`launcher.ps1`)**: the fallback does not run the two-stage lookup; it links items and
  references whose vault and item are 26-character IDs once `account.json` knows the account (and explains why before
   the first approved call). Delete `account.json` (or click **Forget** in Settings) to forget remembered accounts.
- From WSL the template on stdin is read by op-reason first (op gets the same bytes); the PowerShell entry (the Smart
  App Control fallback) does not read stdin, so there only the arguments and files are listed.

### A batch: several calls, one approval

When the calls to make next are known (read three items, delete two), list them in a file and ask once:

```sh
op-reason --batch calls.json        # or the file on stdin: op-reason --batch - <calls.json
```

```json
{
  "reason": "clean up the duplicate API tokens left by the failed deploy",
  "calls": [
    {"args": ["item", "get", "deploy token", "--vault", "Private", "--fields", "notesPlain"]},
    {"args": ["item", "delete", "kv2xr7c3fy6bqpuxl5ttm4wa3e", "--vault", "Private"],
     "reason": "delete the older of the two copies"}
  ]
}
```

- `reason` says what the calls are for, together; a call may add a `reason` of its own. `args` are op's arguments,
  without `op`. Up to 10 calls; an unknown field, `--reason` among the arguments and `op inject` without `-i` are
  refused before anything runs (exit 2).
- One `op-reason.exe` runs them in order, as one call: one window lists every call (its own reason, its command, any
  target item or `op://` reference links directly under that step's command box, and
  **deletes** or **changes** for a call that deletes or changes something), 1Password asks once, for the first call,
  and op-reason signs out once at the end, also after a failure, Ctrl+C or an error. The approval binds to that one
  process and ends with it. When any step uses item or vault names, omits `--vault`, or uses an account not yet in
  `account.json`, `op-reason.exe` resolves all steps together in one read-only metadata lookup stage first and signs
  out (`op signout --all`) before asking for the batch itself.
- The batch stops at the first call that fails, a denied prompt too: the rest are not run, so a denial never brings
  another prompt. The exit code is that call's; a last line on stderr says what ran.
- Each call's output follows a header line on stdout, `==> [n/N] <the command> <==`, such as
  `==> [1/2] op item get "deploy token" --vault Private --fields notesPlain <==`. Write binary output to a file
  (`--out-file`).
- The calls get no stdin (`NUL`): give templates in files (`op inject -i`, `--template`).
- `op-reason-log` lists every call, marked "(batch 1/2)"; a call that did not run is "refused (not run: an earlier call
  failed)".
- Batches need `op-reason.exe`: the PowerShell launcher and the PowerShell entry (the Smart App Control fallback) run
  one call at a time and refuse them, and so does a call with a service account or Connect token.

Design: [docs/superpowers/specs/2026-12-06-batch-approval-design.md](docs/superpowers/specs/2026-12-06-batch-approval-design.md).

### Calls approved ahead: `--pre-approve`

When the next call depends on what an earlier one prints (read an item, then delete it or another one), a batch cannot
hold it. Approve the calls ahead instead: the first runs now, and the others may then run as ordinary `op` calls,
without a window and without a prompt, for a few minutes.

```sh
op-reason --pre-approve ahead.json
```

```json
{
  "reason": "find which of the two deploy tokens is the old one and delete it",
  "minutes": 5,
  "calls": [
    {"args": ["item", "get", "kv2xr7c3fy6bqpuxl5ttm4wa3e", "--vault", "Private", "--fields", "notesPlain"]},
    {"args": ["item", "delete", "kv2xr7c3fy6bqpuxl5ttm4wa3e", "--vault", "Private"], "reason": "delete the first copy"},
    {"args": ["item", "delete", "h4b2d7nq3x5mzr8wt6ycpk9eau", "--vault", "Private"], "reason": "delete the second copy"}
  ]
}
```

- The first call runs at once, with a window that lists every call (including each step's target item or `op://`
  reference links under its command box; resolved ahead of time in one read-only metadata stage with `op signout --all`
  when any step lacks full IDs) and says until when the others may run; 1Password
  asks once, for it. Then `op --reason "delete the first copy" item delete kv2xr7c3fy6bqpuxl5ttm4wa3e --vault Private`
  runs without a window, once, if it is exactly as written in the file, from the same caller (the same Claude Code
  session, or the same shell) in the same directory, before the time ends. A line on stderr says it ran so.
- A process of op-reason's, the holder (`op-reason.exe --hold`), keeps the approval and starts every `op.exe` of the
  pre-approval, so the approval reaches nothing else; other programs may not start processes under it nor write into
  it. While it lasts, a window at the top right shows the calls left and the time left, with **End now**.
- It ends, and the holder signs out, when every call is used, at the time (`minutes`: 1 to 10, default 5), with **End
  now** or `op-reason --pre-approve end`, when the first call is denied, and at **any other** desktop op call (from
  anyone: that call then shows its window and asks as usual).
- Only `read`, `item`, `document`, `vault`, `user`, `group`, `account` and `whoami` can be approved ahead, all with the
  same `--account` (or none). Later calls get no stdin: one that would read data from it (an item template, a
  document) does not pass when you give it some, and asks as usual. The first call must be one that 1Password approves.
- Records: the first call and each later one have `pre-approved n/N` in `op-reason-log`, a later one `passed`; the
  start and the end of the pre-approval (why it ended, how many calls were left) are records of their own.
- What it does not stop: a program of your own account could pass as the caller and run a declared call first; it gets
  what you allowed the agent to read. A program that runs as administrator, or one that can take over threads of your
  processes as a debugger does, could use the approval itself. See the design for the reasoning.

### AI agents

Agents that have not seen op-reason before should run `op-reason --skill` once: it explains how to call `op` with a
reason and what to do when a call is denied or times out (do not retry; ask the user). To place it where Claude Code
finds it by itself: `op-reason --settings set skill.windows on` on Windows, `set skill.wsl.<distribution> on` for a WSL
distribution ([Settings](#settings)). For SSH keys, the hook `op-reason --hook claude|codex|agy` gives each SSH call of Claude Code,
Codex CLI and Antigravity CLI a reason ([Coding agents: a reason for each SSH call](#coding-agents-a-reason-for-each-ssh-call));
on Windows the same hook also refuses a command that runs the 1Password CLI (`op`, `op.exe`) directly.

### Language

English by default. Click **日本語** (or **English**) at the bottom right of the window to switch: the window changes
at once, without taking the focus from the 1Password prompt, and every later call uses that language for the window,
the notification, the messages and `op-reason-log`, on Windows and on WSL. The choice is kept in
`%LOCALAPPDATA%\op-reason\settings.json`; `op-reason --settings set lang ja` sets it too, and `set lang default` goes back
to `OPREASON_LANG` (on WSL, `op-reason --settings` updates the copy `~/.local/state/op-reason/lang.json`; otherwise the
next call does).

![Animation: op-reason's window opens in English, its default, at the top right of the screen, with the language switch, a pill of English and 日本語, at the right of its last row, and the 1Password approval prompt (a reproduction after 1Password's published screenshots, not the real screen) opens left of the window. A click on 日本語 turns the window Japanese at once: 日本語 is now bold on the lighter half of the pill, and English is the half to click. The prompt keeps the focus, and the choice is kept in %LOCALAPPDATA%\op-reason\settings.json. After the approval, the next call opens its window in Japanese.](docs/images/readme-5-language.en.svg)

### Exit codes

| Code | Meaning |
| --- | --- |
| `op`'s code | the call ran (a batch: the code of the call that failed, 0 when every call ran; a pre-approval: its first call's) |
| 2 | no reason, an empty reason, arguments too long for Windows, or a wrong wrapper option |
| 75 | another call (WSL or Windows) is still waiting for its approval (the lock wait timed out) |
| 127 | `op.exe`, `op-reason.exe` (and its fallback), `launcher.ps1`, `powershell.exe` or `wslpath` was not found, or could not be started, or `wslpath -w` could not convert a path |
| 1 | `op-reason.exe` or the launcher could not start `op.exe` |
| 129, 130, 143 | stopped by SIGHUP, SIGINT, SIGTERM (WSL); on Windows, 130 for Ctrl+C and 129 when the console of `op-reason.exe` closes |

### Environment variables

| Variable | Meaning |
| --- | --- |
| `OPREASON_LANG` | `en` or `ja`: language of messages, the window and the log viewer while none was chosen in the window ([Language](#language)). Default: English (`LANG` and the Windows display language do not count) |
| `OPREASON_SOUND` | Notification sound while `sound` is not set in `settings.json` ([Settings](#settings)): a built-in preset (`crystal-op`, `crystal-ask`, `marimba-op`, `marimba-ask`, `synth-op`, `synth-ask`, `minimal-op`, `minimal-ask`), an absolute `.wav` file path, `off`, or `default` (effective default: `crystal-op`) |
| `OPREASON_TEST_WINDOW` | Set to `1` (`true` / `yes` / `on`) to open approval and SSH relay windows in test mode: `[TEST]` caption and badge, initial collapsed accordion state, dashed border, `colors.test` palette, and Windows toast notifications suppressed (forwarded from WSL) |
| `OPREASON_LOCK_WAIT` | seconds to wait for another call's approval (default 90, below the 120-second default timeout of Claude Code's Bash tool) |
| `OPREASON_OP_EXE` | path of `op.exe` (default: `op.exe` in `PATH`) |
| `OPREASON_EXE` | WSL: path of `op-reason.exe` (default: `op-reason.exe` in `PATH`); `launcher.ps1` is looked for in its folder |
| `OPREASON_RUNNER` | WSL: `auto` (default: `op-reason.exe`, and `launcher.ps1` when the exe did not start the call), `exe` (never the launcher) or `launcher` (never the exe) |
| `OPREASON_POWERSHELL` | WSL: the `powershell.exe` command for the launcher (default `powershell.exe`) |
| `OP_SERVICE_ACCOUNT_TOKEN`, `OP_CONNECT_HOST` + `OP_CONNECT_TOKEN` | service account or Connect: `op` runs without the desktop app (no window, no prompt) and gets the token; desktop calls never get these variables |
| `HERDR_ENV`, `HERDR_WORKSPACE_ID`, `HERDR_PANE_ID` | inside [herdr](https://herdr.dev/), the window shows the workspace and pane (optional) |
| `OPREASON_SSH_REASON` | the reason of an ssh call through the [SSH relay](#ssh-keys-the-relay) (Windows clients, and `op-reason-ssh` on WSL); a value that starts with `pct:` is read as percent-encoded UTF-8 (how [the hook](#coding-agents-a-reason-for-each-ssh-call) passes a reason on) |
| `OPREASON_SSH_REASON_SOURCE` | where that reason came from: `bash-description`, `powershell-description` or `agy-summary` when [the hook](#coding-agents-a-reason-for-each-ssh-call) took it from a tool call's description; unset for a reason given as such |
| `OPREASON_HOOK_CONFIG` | the path of the hook's `hook.json` ([Coding agents: a reason for each SSH call](#coding-agents-a-reason-for-each-ssh-call)) |
| `OPREASON_SSH_EXE` | WSL: the `ssh.exe` that `op-reason-ssh` runs (default: `ssh.exe` in `PATH`) |
| `OPREASON_SSH_CALL` | the facts of a call from WSL, which `op-reason-ssh` hands to the relay first on `ssh.exe`'s command line (`-o#OPREASON_SSH_CALL=…`); the relay still reads the variable from an older `op-reason-ssh`. Not for you to set |

The prefix is `OPREASON_`, not `OP_`: the 1Password CLI reads many `OP_…` variables of its own.

## SSH keys: the relay

`op-reason.exe --ssh-agent` stands in front of the 1Password SSH agent: it runs in the background, serves the SSH agent
protocol on its own pipe, `\\.\pipe\op-reason-ssh-agent`, and passes every request on, unchanged, to the 1Password agent
(`\\.\pipe\openssh-ssh-agent`). Only signatures wait for a decision; listing the keys and everything else pass at once.
Design: [docs/superpowers/specs/2026-11-17-ssh-relay-design.md](docs/superpowers/specs/2026-11-17-ssh-relay-design.md).

Why: 1Password's SSH prompt names the application and the key, not the caller, the destination or the reason; for ssh
run in a terminal, the application is the terminal program, from Windows and WSL alike. With its setting "Ask approval
for each new" at "application and terminal session", one approval lets every later signature from that terminal
session through until 1Password locks, and at "application" every later signature from that terminal program: after
you approved once, an agent in the same terminal can use the key without a prompt. At "request" it asks for every
signature, which ansible on WSL (new connections for every task and host) turns into dozens of prompts per run.

### Two modes

| Mode | Where you decide | 1Password's setting |
| --- | --- | --- |
| `per-call` (default) | op-reason's window, once per call: **Allow this call**, **Deny**, and for `ssh`, `git`, `scp`, `sftp`, `rsync` or `ansible` typed in a terminal, **Allow this terminal for 60 minutes**; for Claude Code's PowerShell tool on Windows, once per ssh: **Allow this ssh**, **Allow this call**, **Deny**. 1Password approves the relay once, until it locks | "application and terminal session" (recommended); "application" works too, but then 1Password no longer asks about clients that connect to it directly from the terminal program the relay runs in ([What it does not stop](#what-it-does-not-stop)) |
| `show-only` | 1Password's prompt, for every signature; op-reason's window shows who and why next to it | "request" |

A **call** is its root process, the key and the reason. The root is Claude Code's tool call, the command you typed in a
terminal (`git push`, `ansible-playbook`, `ssh`), or the program that runs ssh itself; from WSL, `op-reason-ssh` finds
it on Linux. A client started straight from a launcher (Explorer's Start menu, taskbar or shortcuts, a service or a
scheduled task, systemd on Linux) is the root of its own call: an app that talks to the agent itself, such as an
Electron app, or an `ssh.exe` behind a shortcut, so that an answer ends with that app and covers no other app the
launcher started ([design](docs/superpowers/specs/2026-12-10-launcher-client-root-design.md)). Once allowed, the call's later signatures pass without a window, each shown in a toast at the top left
([Windows, toasts and notifications](#windows-toasts-and-notifications); ansible's forks wait for one answer); a denied
call fails at once. An answer lasts until the root process ends (a root on WSL only times out), until 60 minutes
have passed (`--time-limit`), until the relay stops, or until you forget it from the settings
([Remembered answers](#remembered-answers)), and it is kept in memory only. The terminal answer covers the
ssh-family commands typed later in that shell, not programs that live on (a terminal program, another AI agent's
command-line tool). Requests forwarded back from a remote host (`ssh -A`) are each a call of their own: the relay
tells them by `session-bind@openssh.com`, which OpenSSH sends from 8.9 on; with an older `ssh.exe` every signature asks.

**Claude Code's PowerShell tool asks for each ssh**
([design](docs/superpowers/specs/2026-11-27-relay-process-tree-design.md)). Its script reaches no command line, so the
window cannot show what else the call runs. **Allow this ssh** (the first button) covers that ssh process until it ends:
another ssh of the same call asks in a window of its own. **Allow this call** covers the whole call, as above, and
**Deny** refuses the call.

The window puts the reason first (or "no reason given" in its place), then who asks as chips (Claude Code, a person, a
program; for WSL calls also the distribution and herdr's workspace and pane; the repository, the branch and the
directory), then the **process tree**: the processes from the caller down to the ssh process, parent above child, each
with its PID. The tree runs from Claude Code (or your shell, or the program) through the root of the call (marked
**Root**) and the processes between (with more than four, all but the first and the last two fold into one row) to the
ssh process. The command's monospace box
sits on the row of the process whose words it shows:

- the root command under the root's row (`git push origin fix/login`: the wrappers of a shell and of Claude Code's Bash
  tool taken off when they match exactly, the rest of the root's line in small type under the box), and the ssh command
  in small type under the ssh process's row;
- for Claude Code's PowerShell tool on Windows, whose script is on no command line, the ssh command under the ssh
  process's row, the root's row saying "Claude Code's PowerShell tool";
- for a WSL call, what `op-reason-ssh` sends (the caller and the root), then "… in WSL, not seen", then `ssh.exe`.

**A command the window cuts says how long it is, and opens in full**
([design](docs/superpowers/specs/2026-12-06-relay-full-command-design.md)). The box shows at most 200 characters of the
root's line (the command a wrapper holds comes from the record's first 1000), the ssh command's line shows 300, and on a
short screen the box keeps the lines that fit. Under a line shown in part, a row gives its length (`1,234 chars`) and a
button, **Show full text**, which opens the line in a window of its own at the left of the approval window: read-only
text that wraps and scrolls, to select and copy (Ctrl+C; Ctrl+A selects all), with the command a wrapper holds first,
then the root's whole line. That window opens without taking the focus (a click into it activates it), leaves the
approval window and its buttons as they are, and closes with the answer, with the approval window, or with Esc; right
after it closes, the approval window's buttons take no press for a moment. Only the window that asks has the button;
while 1Password asks (after an answer, in show-only mode), the row gives the length alone. The relay holds each line, masked as
everywhere, up to 32,000 characters; a WSL root's line comes whole from `op-reason-ssh` as far as `ssh.exe`'s command
line has room for it (some 23,900 characters for a short ssh command; an older one sent the first 1000 characters, and
the row says "over 1,000 chars").

In the window that asks, frames on the tree show what each button covers: **this call** (the root and below) and, for a
command typed in a terminal, **this terminal** (the shell and below); for the PowerShell tool, **this ssh** and **this
call**. The filled button's frame is solid, the outlined one's dashed. Under the tree: what the signature is for
(logging in as which user, or an SSHSIG namespace such as `git`), the destination with its host key and the key's name
in 1Password. A bar shows the seconds left to answer, next to how long an answer lasts ("Allowing covers this git push
until it ends (at most 60 minutes)"; for the PowerShell tool, "Allowing covers the frame you choose (this ssh or this
call) until it ends"), and a band says that 1Password's prompt comes after Allow, usually in the middle
of the screen, otherwise from the tray. Only a click answers it (a press and a release on a button): it opens without
taking the focus and has no default button, so a key typed elsewhere never answers it. **After a click that allows, it
comes to the front** until 1Password has answered ("SSH key: 1Password is asking"), so
that 1Password shows its prompt at once ([why](#starting-it)); then the window that had the front gets it back, unless
another window took it meanwhile. It stays behind when the window in front belongs to the program the relay was started
from (a terminal program, which 1Password sees in front already), and **Deny** never takes the front. No answer within
60 seconds fails that signature without remembering anything.

After the click the window watches for 1Password's prompt
([design](docs/superpowers/specs/2026-11-26-prompt-guide-design.md)). When a window of 1Password comes (to the front,
or new), it says "Approve in 1Password's window", with a sketch of the question. When none has come within two seconds
(1Password keeps a prompt behind its icon when it takes the request for a background one: seen once while it was
locked), the window lights up, counts down the seconds until 1Password closes the request (about 60), and a small
window next to the notification area points at the tray: the 1Password icon (under ^ when hidden) → **SSH request
waiting**. The pointer lets clicks through and never takes the focus; it goes when the prompt comes or the request
ends. The record of the signature says what the relay saw (`prompt`: whether the window came to the front, and when
the prompt or the guide came).

> **The rule changes in per-call mode.** Everywhere else in op-reason the decision is made in 1Password's prompt, and
> op-reason's window only shows facts. In per-call mode op-reason's window is where you decide, because 1Password cannot
> tell calls apart and asking it for every signature is not usable. show-only keeps the old rule.

### Windows, toasts and notifications

op-reason shows four things on the screen, each in its own place
([design](docs/superpowers/specs/2026-11-18-pass-toasts-design.md)):

| What | Where | Gone |
| --- | --- | --- |
| op-reason's window: it asks (per-call), or shows who and why while 1Password asks | the top right of the screen of the foreground window | when the request is answered |
| A toast: a signature that passed without a window (per-call) | the top left of that screen | four seconds after the call's last signature |
| The pointer to the tray: 1Password's prompt did not come within two seconds of Allow | next to the notification area of the taskbar | when the prompt comes or the request ends |
| The Windows notification of a window | the bottom right (Windows' notifications) | with its window, unless the window timed out unanswered |

- **Toasts.** A signature that an earlier answer lets through (**Allow this call**, **Allow this ssh**, **Allow this
  terminal**) shows a card in the colors of op-reason's window (dark or light, as Windows' app mode) for four seconds,
  then fades: `Passed · <caller>`, the ssh command and its destination, why it passed (allowed for this call, allowed
  for this ssh, allowed for this terminal) and
  the reason. The signatures of one call share one card, which counts them (×N), shows the last destination and starts
  its four seconds again; each other call gets its own card at the top, three at most: a fourth pushes the oldest out at
  once, and `+N` under the third card counts the cards pushed out until four seconds after their last signature. A card
  is drawn at 90% opacity, so that the text behind it shows through faintly. Toasts never take the focus, let clicks
  through, make no sound and stay out of the notification center. With Windows' animation effects off they neither slide
  nor fade.
- **Windows** open on the screen you work on (that of the foreground window; the primary screen when there is none)
  and stay there. The windows of `op` calls do too, when `op-reason.exe` runs them; the PowerShell launcher's window
  stays at the top right of the primary screen, and its notifications stay. They open without taking the focus; only
  the relay's window comes to the front, after a click on Allow, until 1Password has answered.
- **Notifications** go with their window, so they do not pile up in the notification center; a per-call window that
  timed out leaves its notification as the sign of a request that went unanswered. The one-time notices (1Password
  did not ask, 1Password did not answer, the relay has no parent process) stay.

![Animation of a Windows desktop. A signature that passes without a window shows a small dark card in the colors of op-reason's window, a toast, at the top left, at 90% opacity so that the text behind shows through faintly: Passed · Human, the ssh command and its destination, allowed for this terminal · no reason given; it fades after four seconds. An ansible run signs eight times in one call: one card counts them (×2 … ×8), shows the last host and lights up at each. Three other calls each put a card on top and push the others down; a fourth and a fifth push the oldest out at once, and +N under the third card counts the cards pushed out (+1, +2) until four seconds after their last signature; four seconds after its last signature each card fades. Then a new call asks in op-reason's window at the top right (the process tree from Claude Code down to ssh.exe, the root command in a box on the root's row, a frame for this call, the seconds left to answer counting down), with its Windows notification at the bottom right, while another toast comes at the top left; a click on Allow this call closes the window and its notification together, and the call's later signatures come as one toast at the top left (×3).](docs/images/readme-6-relay-screens.en.svg)

🌐 [HTML version: the relay's windows, toasts and notifications](docs/html/relay-screens.html)

### Starting it

```powershell
op-reason.exe --ssh-agent                      # per-call; until Ctrl+C or logoff
op-reason.exe --ssh-agent --mode show-only
op-reason.exe --ssh-agent --status             # exit 0 (and its process id) when a relay answers on the pipe
```

- **Start it at logon from a scheduled task** (hidden), with a trigger that also repeats every minute: the task's
  "restart on failure" did not start a relay that had been stopped again. `op-reason --settings set relay.autostart on`
  makes such a task, op-reason's own, and starts the relay ([Settings](#settings)); the points below are its shape. Keep the task's rule "If the task is already
  running" at **Do not start a new instance** (the default; `-MultipleInstances IgnoreNew`): with "Stop the existing
  instance" the relay would be stopped and started again every minute, and a relay started while another one runs
  exits at once (exit code 1), which the task would show as its last result. On Windows 11 24H2 and later (and Windows
  Server 2025), a relay that a task starts shows no console window: `op-reason.exe` asks Windows for no console unless
  it inherits one (a terminal's). Older Windows make it one, which shows for a moment until the relay lets go of it.
- **1Password shows its prompt only while it sees the application that asks in front.** Otherwise it keeps the prompt
  behind its icon at the right of the taskbar (the icon gets a dot, and its menu has **SSH request waiting**) and
  closes the request after about 60 seconds. For a relay started in a terminal program, that application is the
  terminal program; for a relay started from a scheduled task, or whose parent process has ended, it is the relay
  itself, op-reason. So in per-call mode op-reason's window comes to the front at the click on Allow, and 1Password's
  prompt comes at once, naming op-reason (1Password approves each run of the relay once, until it locks). In show-only
  mode, and when 1Password asks about a request that an earlier answer let through (to unlock it, for example), nobody
  clicked: open the prompt from the icon, as the last line of op-reason's window "1Password is asking" says
  ([design](docs/superpowers/specs/2026-11-22-front-after-allow-design.md)). The relay says in a toast and a record
  when its parent is missing or ends.
- One relay per logon session. Options: `--mode per-call|show-only`, `--pipe <name>`, `--upstream <name>`,
  `--time-limit <n>[s|m|h]` (60m, at most 24h), `--answer-wait <n>[s|m]` (how long a window waits for a click, 60s, at
  most 60m). Without them, the relay takes these values from `settings.json` ([Settings](#settings)). op-reason's task
  adds `--task <its name>`, which the relay writes into `relay.json` so that `op-reason --settings` knows it for its own.
- While its window is open, the relay holds op-reason's lock, so that its windows and 1Password's prompts come in pairs
  with those of `op` calls.

### Pointing ssh at it

- **Windows**: `SSH_AUTH_SOCK` set to `\\.\pipe\op-reason-ssh-agent` for Windows OpenSSH, or in `~/.ssh/config`
  `IdentityAgent \\\\.\pipe\op-reason-ssh-agent` (OpenSSH reads `\\` in its configuration and in `-o` as one backslash, so
  the leading pair is written twice). The reason goes in `OPREASON_SSH_REASON`:
  `$env:OPREASON_SSH_REASON = "push the login fix"; git push`. Git for Windows runs its own ssh, which cannot reach the
  pipe: set `GIT_SSH` (or `core.sshCommand`) to Windows OpenSSH's `ssh.exe`, such as
  `C:\Windows\System32\OpenSSH\ssh.exe` or `C:\Program Files\OpenSSH\ssh.exe`.
- **WSL**: run `op-reason-ssh` (the WSL executable under that name) instead of `ssh.exe`, for example
  `GIT_SSH_COMMAND=op-reason-ssh` or ansible's `ansible_ssh_executable=op-reason-ssh`, with the reason in
  `OPREASON_SSH_REASON`. It finds the root of the call on Linux, collects the caller as `op` does (Claude Code, herdr,
  the repository), the distribution and the reason, and hands them to the relay as the first argument of `ssh.exe`,
  `-o#OPREASON_SSH_CALL=<base64>`: OpenSSH reads it as a comment, and the relay takes it off before it shows or records
  the command. Your arguments follow it, and stdin, stdout and stderr stay as they are (`ssh.exe` reads the Windows
  `~/.ssh/config`, so the `IdentityAgent` line above serves WSL too). Nothing of op-reason's goes into `ssh.exe`'s
  environment, where `SendEnv` with a pattern such as `*` would send it to the server (`WSLENV` loses its `OPREASON_…`
  items). When it cannot collect the facts, or they do not fit in the command line, it still runs `ssh.exe` (the relay
  then asks for each signature). Keep `op-reason-ssh` and `op-reason.exe` at the same release: an older relay reads the
  facts from the environment only, and shows the argument in the ssh command.

### Coding agents: a reason for each SSH call

Agents rarely set `OPREASON_SSH_REASON` by themselves, and a command that runs ssh further down (a script, `make
deploy`) gives them no cue that it is needed. `op-reason --hook <agent>` is a hook that a coding agent runs before each
shell command, and it gives each call a reason
([design](docs/superpowers/specs/2026-12-06-ssh-reason-hook-design.md)):

| `--hook` | Agent | The description as the reason | An explicit reason for a visible ssh | Commands for another machine |
| --- | --- | --- | --- | --- |
| `claude` | Claude Code (the Bash and PowerShell tools) | the tool call's description | yes | yes |
| `codex` | Codex CLI (0.131 or later) | no: its calls carry no description | yes | yes, a reason the agent wrote |
| `agy` | Antigravity CLI (`run_command`) | its summary of the command (`toolSummary`, a few words) | yes | yes |

- **The description as the reason.** A command that does not mention `OPREASON_SSH_REASON` gets the description of the
  tool call (what the agent wrote about the command) as its reason, in front of it:
  `export OPREASON_SSH_REASON='<description>' OPREASON_SSH_REASON_SOURCE=bash-description; <command>` (PowerShell:
  `$env:OPREASON_SSH_REASON = '<description>'; $env:OPREASON_SSH_REASON_SOURCE = 'powershell-description'; <command>`).
  Variables are inherited, so the reason reaches the ssh under git, ansible and scripts alike. The relay's window labels
  such a reason "Reason (from the Bash tool's description)", its record says `reason_source`, and `op-reason --log`
  starts it with "(description)". From agy the source is `agy-summary`, the label "Reason (from Antigravity's summary
  of the command)" and the mark "(summary)". A reason given as such keeps the plain label.
- **An explicit reason for a visible ssh.** A command that visibly signs (`ssh`, `scp`, `sftp`, `rsync` to a host,
  `git push`, `pull`, `fetch`, `clone`, `ls-remote`, `remote update`, `submodule update`, `ansible`,
  `ansible-playbook`, `op-reason-ssh`; also behind `env`, `sudo`, `timeout`, `xargs`, `nix develop --command`,
  `bash -c '…'` and the like) without `OPREASON_SSH_REASON` is denied, with a message that tells the agent to run it again
  with a reason (what for, and where to) and points to `op-reason --skill`. Quoted text, here-documents, comments and
  arguments (`grep ssh ~/.ssh/config`) do not count. What the hook cannot see, such as ssh inside a script, gets the
  description.
- **git that stays off SSH runs without one.** For a git command, the hook asks git itself for the configuration (the
  remotes of the repository in the call's `cwd`, after `-C` and earlier `cd`s, and `url.<base>.insteadOf` and
  `pushInsteadOf`, from the configuration files, `-c` and the `GIT_CONFIG_*` variables). When every URL the command
  may reach, once rewritten, uses no SSH (`https://` and the like), the command runs without a reason (it still gets
  the description). A command that names no remote counts every remote, and a repository with submodules their URLs
  too. When the hook cannot tell (outside a repository, a remote in a variable, behind `sudo` and other wrappers,
  inside `bash -c`, a command that changes the configuration, `GIT_CONFIG_*` or `HOME`), it asks for a reason as
  before.
- **Commands for another machine.** A tool that runs a command on another machine, such as hc's
  `hc exec --on <machine> -- <command>`, starts it there as a child of its own service: a variable set here does not
  travel with it. List such tools in `hook.json` (below), and the hook adds the reason and its source to their command
  line, in the form each takes. The reason goes percent-encoded (`pct:Deploy%20the%20site`), in characters that no
  shell reads as more than text, and `op-reason-ssh` and the relay on the other side decode it (op-reason of this
  version or later there). A reason given in the command goes on when it is a quoted string; one made of variables does
  not.
- **Credential commands (`op-reason-cred`).** When a command runs `aws`, `gcloud`, `terraform`, `tofu`, `terragrunt`,
  `op-reason-cred` (or a program listed in `cred-commands` of `hook.json`, also behind wrappers, `-c` strings and
  `forward` tools), does not already mention `OPREASON_CRED_REASON`, and the tool call carries a description or
  summary (Claude Code, agy), the hook prepends
  `export OPREASON_CRED_REASON='pct:<percent-encoded>' OPREASON_CRED_REASON_SOURCE=<source>;` (PowerShell:
  `$env:OPREASON_CRED_REASON = 'pct:<percent-encoded>'; $env:OPREASON_CRED_REASON_SOURCE = '<source>';`) and forwards
  it through configured `forward` tools. **It never denies** a credential command (environments without
  `op-reason-cred` and agents without descriptions such as Codex continue working unmodified). `"cred-reason": false`
  in `hook.json` turns it off.
- **On Windows, no direct call of the 1Password CLI.** There `op` is the 1Password CLI itself, and a call of it shows
  1Password's approval with no window and no reason. A command that runs it (`op`, `op.exe` or its full path, also
  behind the wrappers and inside `bash -c '…'` and `pwsh -Command …`) is denied, with a message that tells the agent to
  run the same call as `op-reason --reason "…" <op arguments>` and to read `op-reason --skill`. `op` alone,
  `op --version`, `op --help`, `op help …` and `op <command> --help` ask 1Password nothing and run; so do `op-reason …`,
  words that only mention op (`grep 'op item get' docs`, `Get-Command op`), a program made of variables (`& $op …`),
  `wsl.exe … op …` (in WSL `op` is op-reason) and the command of a tool of `forward` (it runs on another machine). On WSL
  and Linux, where `op` is op-reason, nothing is denied. `"deny-op": false` in `hook.json` turns it off.

Register the hook for Claude Code in its settings (`~/.claude/settings.json`), in exec form so that no shell reads the
command:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash|PowerShell",
        "hooks": [{ "type": "command", "command": "op-reason", "args": ["--hook", "claude"], "timeout": 10 }]
      }
    ]
  }
}
```

On Windows the command is `op-reason.exe` (its full path when it is not in `PATH`); add `"onFailure": "continue"`, so
that a failed hook does not block the call on a Windows without Git Bash.

For Codex, in `~/.codex/hooks.json` (`%USERPROFILE%\.codex\hooks.json`); Codex runs it only after you trust it in
`/hooks`:

```json
{
  "hooks": {
    "PreToolUse": [
      { "matcher": "Bash", "hooks": [{ "type": "command", "command": "op-reason --hook codex", "timeout": 10 }] }
    ]
  }
}
```

For agy, in `~/.gemini/config/hooks.json` (or a trusted workspace's `.agents/hooks.json`); the top-level key is the
hook's name:

```json
{
  "op-reason": {
    "PreToolUse": [
      { "matcher": "run_command", "hooks": [{ "type": "command", "command": "op-reason --hook agy", "timeout": 10 }] }
    ]
  }
}
```

Codex and agy read the command as a string. On Windows, give op-reason.exe's full path when it is not in `PATH`, in the
form their shell reads (their commands run in PowerShell there, so the words in front are the `$env:` ones):

- Codex reads it with PowerShell: `"commandWindows": "& 'C:\\path\\to\\op-reason.exe' --hook codex"`
- agy reads it with `cmd /c`: `"command": "\"C:\\path\\to\\op-reason.exe\" --hook agy"`

`hook.json` is optional: `${XDG_CONFIG_HOME:-~/.config}/op-reason/hook.json` on WSL, `%LOCALAPPDATA%\op-reason\hook.json`
on Windows, or the path in `OPREASON_HOOK_CONFIG`. op-reason reads it on each call and never writes it.

```json
{
  "describe": true,
  "require": true,
  "ssh-commands": ["deploy-ssh"],
  "forward": [
    { "command": ["hc", "exec"], "env": ["--env", "{name}={value}"] },
    { "command": ["hc", "run"], "env": ["--env", "{name}={value}"] }
  ]
}
```

| Key | Default | Meaning |
| --- | --- | --- |
| `describe` | `true` | fill the reason from the description |
| `require` | `true` | deny a command that visibly runs ssh without a reason |
| `deny-op` | `true` | on Windows, deny a command that runs the 1Password CLI (`op`, `op.exe`) directly |
| `cred-reason` | `true` | inject `OPREASON_CRED_REASON` (`pct:` percent-encoded) and `OPREASON_CRED_REASON_SOURCE` for detected credential commands (never denies) |
| `cred-commands` | `[]` | additional program names treated as credential commands (alongside `aws`, `gcloud`, `terraform`, `tofu`, `terragrunt`, `op-reason-cred`) |
| `ssh-commands` | `[]` | more programs that count as ssh (wrappers of ssh of your own) |
| `forward` | `[]` | tools that run a command elsewhere. `command`: the words their commands start with (the program, then the words that follow it exactly); `env`: the arguments to add for each variable, with `{name}` and `{value}`, made of letters, digits and `_ = : . / + - %` only. The hook adds them right after the `command` words. The words after `--` are the command run elsewhere, which counts as a visible ssh as well |

With this example, `hc exec --on m -- make deploy` with the description "Deploy the site" runs, after the words in
front, as
`hc exec --env OPREASON_SSH_REASON=pct:Deploy%20the%20site --env OPREASON_SSH_REASON_SOURCE=bash-description --on m -- make deploy`,
and `OPREASON_SSH_REASON='deploy the fix to web1' hc exec --on m -- git push` as
`OPREASON_SSH_REASON='deploy the fix to web1' hc exec --env OPREASON_SSH_REASON=pct:deploy%20the%20fix%20to%20web1 --on m -- git push`.

- **It never approves a call.** To Claude Code it returns the changed command without a permission decision; Codex
  and agy take a change only with `allow`, which approves nothing in them (agy's approval is `auto_approve`, which the
  hook never returns). The agent's permission rules and mode apply to the changed command as they would to its own
  command, the words in front included. If a changed command asks for approval where the command alone did not, turn
  the first part off (`"describe": false`).
- It does nothing in Claude Code's `plan` and `dontAsk` permission modes, where nobody could approve what it changes.
  Codex and agy send no such mode.
- A program under the call that sets its own `OPREASON_SSH_REASON` should also set or clear
  `OPREASON_SSH_REASON_SOURCE`; otherwise its reason is shown as the description.
- A Windows command that runs Linux commands through `wsl.exe` does not pass the variables into WSL (that takes
  `WSLENV`). Other agents (Gemini CLI, …) are not covered (their hooks take other input); the variables are the same for
  them. In Codex, what is typed into a running session does not pass the hook.
- Do not combine it with another hook that changes the same tool calls: none of the agents says clearly whose change
  wins.

### The records

Every signature is recorded in `%LOCALAPPDATA%\op-reason\ssh-log.jsonl` (rotated at 4 MiB, two old files), never with
the data signed or the signature. `op-reason.exe --log` shows them among the calls of `op`, one line each:

```text
Time      Result       Secs  Caller           Reason              Command
09:00:12  SSH allowed  2.5   Claude deploy …  push the login fix  ssh.exe git@github.com "git-receive-pack 'me/r.git'"
09:00:13  SSH passed   0.1   Claude deploy …  push the login fix  ssh.exe git@github.com "git-receive-pack 'me/r.git'"
```

A signature that an earlier answer let through or refused refers to that answer's record (`decision`) and names the answer
(`by`: `allow`, `allow-ssh`, `allow-terminal`, `deny`); the line says "(this ssh)" or "(terminal)" after the result
when that answer, or the click, covered one ssh or the terminal. A reason that the hook took from a tool call's
description has `reason_source` next to it, and the line starts it with "(description)". An answer forgotten from the
settings is an `ssh-forget` record ("SSH answer forgotten (deny)": the record of the click in `decision`, who forgot it
in `from`, `caller` and `by`).

The window and the records mask command lines with the rules of `op` calls (the values of `--session` and
`--secret-key`, and of `name=value`), also inside the command lines that an argument holds (`bash -c "…"`, `eval '…'`, a
remote command), word by word as a shell splits them; a line whose quote does not close is masked from the first word
that could hold a value to its end, and what the earlier rule (each piece between spaces) masked stays masked. Other
values (`--password abc`, a token as a plain argument) are shown: keep secrets off command lines.

### What it does not stop

- A program of your own account that wants to get around it: it can fake the facts that `op-reason-ssh` hands over,
  run under an allowed root, or send clicks. As for `op`, op-reason shows facts, not proofs.
- **`SendEnv` on Windows.** A Windows `ssh.exe` that you start sends the variables that your ssh configuration's
  `SendEnv` names, `OPREASON_SSH_REASON` too when a pattern such as `*` matches it. op-reason does not start that
  `ssh.exe`: name the variables one by one in `SendEnv` (from WSL, `op-reason-ssh` keeps op-reason's variables out of
  `ssh.exe`).
- A client that talks to 1Password's pipe directly. 1Password asks only when it has not approved the request's
  application since it locked (at "application and terminal session", the request's pair of application and terminal
  session), and the application it sees is not the client but the terminal program the client runs in. So at
  "application", once the relay is approved, a client that connects directly from the terminal program the relay runs
  in passes without a prompt; at "application and terminal session", a client in another terminal session is asked.
  **A 1Password SSH prompt without op-reason's window is the sign.**
- Other AI agents' command-line tools are seen as a person (typed in a terminal) or a program: only Claude Code's tool
  calls are told apart. Their requests still wait for a click, and the terminal answer does not cover them.
- WSL calls are told by the parent of `ssh.exe`: `wsl.exe`, `wslhost.exe` or `C:\Windows\System32\bash.exe`. A WSL
  started through a distribution's own launcher (such as `ubuntu.exe`) may hand its `ssh.exe` another parent; the relay
  then treats it as a Windows program (to be checked by hand, [docs/manual-verification.md](docs/manual-verification.md)).
- Where Smart App Control blocks `op-reason.exe`, there is no relay (there is no PowerShell fallback for it). Git Bash's
  `ssh` (MSYS2) does not use the Windows pipe, and git commit signing with `op-ssh-sign` talks to the 1Password app
  directly (seen with `op-ssh-sign-wsl.exe`): it stays outside the relay.

## Settings

`op-reason --settings` reads and changes op-reason's settings: the values that op-reason reads itself, kept in
`%LOCALAPPDATA%\op-reason\settings.json`, and what Windows, Task Scheduler and Claude Code read elsewhere (the relay's
scheduled task, the running relay, the skill files). Every setting has the same three operations: `get` reads the value
now, `set` makes it so (running it again changes nothing), and `check` compares a wanted value with the value now.
Without more words it opens [the settings window](#the-window-the-start-menu-and-the-icon), which does the same with
buttons. Design: [docs/superpowers/specs/2026-11-23-settings-design.md](docs/superpowers/specs/2026-11-23-settings-design.md).

| Setting | Values (default) | Kept in |
| --- | --- | --- |
| `lang` | `en`, `ja`, `default` (`default`: `OPREASON_LANG`, else English) | `settings.json` |
| `sound` | `default`, a built-in preset (`crystal-op`, `crystal-ask`, `marimba-op`, `marimba-ask`, `synth-op`, `synth-ask`, `minimal-op`, `minimal-ask`), an absolute `.wav` path, or `off` (`default`: `OPREASON_SOUND`, else `crystal-op`) | `settings.json`; applies to op and SSH relay windows at once (pass-through toasts stay silent) |
| `colors.<normal\|test>.preset` | `default`, `blue`, `amber`, `teal`, `purple`, `slate`, `test` (`default`: `blue` for normal, `test` for test windows) | `settings.json` |
| `colors.<normal\|test>.<dark\|light>.<role>` | `#RRGGBB` or `default` for any of the 11 roles (`background`, `header_bg`, `surface`, `border`, `accent`, `text`, `secondary`, `code_bg`, `band_bg`, `caution`, `critical`) | `settings.json`; overrides the chosen preset for that mode and appearance |
| `relay.mode` | `per-call`, `show-only` (`per-call`) | `settings.json`, read by the relay when it starts; its options win |
| `relay.time-limit` | `<n>[s\|m\|h]`, a bare number is minutes, at most `24h` (`60m`) | `settings.json` |
| `relay.answer-wait` | `<n>[s\|m]`, a bare number is seconds, at most `60m` (`60s`) | `settings.json` |
| `relay.autostart` | `on`, `off` (`off`) | op-reason's scheduled task `\op-reason-ssh-relay-<your SID>` |
| `relay.running` | `on`, `off` | the relay that answers on `\\.\pipe\op-reason-ssh-agent` |
| `relay.tray-icon` | `on`, `off` (`on`) | `settings.json`; the relay's icon in the notification area follows it at once |
| `start-menu` | `on`, `off` (`off`) | `op-reason.lnk` in your Start menu's Programs folder (`%APPDATA%\Microsoft\Windows\Start Menu\Programs`) |
| `extension.cred` | `installed`, `not-installed` (read-only) | companion [`op-reason-cred`](https://github.com/pollenjp/op-reason-cred#readme) binary (`PATH` or `%LOCALAPPDATA%\Programs\op-reason-cred\op-reason-cred.exe`); reports its `--version` when installed or the install guide URL when missing |
| `skill.windows` | `on`, `off` (`off`) | `%USERPROFILE%\.claude\skills\op-reason\SKILL.md` (Claude Code on Windows) |
| `skill.wsl.<distribution>` | `on`, `off` (`off`) | `~/.claude/skills/op-reason/SKILL.md` in that WSL distribution |
| `skill.folder.<folder>` | `on`, `off` (`off`) | `<folder>\op-reason\SKILL.md`, for another agent or a project |

```powershell
op-reason --settings list                          # every setting: its value now, its default, where it is kept
op-reason --settings get relay.mode                # per-call
op-reason --settings set sound marimba-op          # choose one of the 8 built-in sounds (or off, or a .wav path)
op-reason --settings set colors.normal.preset=teal colors.normal.dark.accent=#4ea1ff
op-reason --settings set relay.autostart on        # make op-reason's task and start the relay
op-reason --settings set relay.mode=show-only relay.time-limit=30m
op-reason --settings check relay.autostart=on relay.running=on --json
op-reason --settings check extension.cred=installed
op-reason --settings relay stop                    # stopped until relay start, also after a logon
op-reason --settings set skill.windows on          # place the guide where Claude Code finds it
op-reason --settings answers                       # the answers the SSH relay remembers now
op-reason --settings answers forget 20261210T072351-25568-7   # forget one: the next request of its call asks again
```

- **Exit codes**: `check` exits 0 when every value is as wanted, 1 when one differs and 2 when one could not be read
  (or the command was wrong); `set` and `relay …` exit 1 when something could not be done, each line saying why, and
  2 for a wrong command (nothing done). `list`, `get` and `check` print JSON with `--json`: `state` is a code (`ok`,
  `relay-differs`, `task-differs`, `task-off`, `other-relay`, `old`, `foreign`, `link`, …) with its facts in `detail`.
- **op-reason's scheduled task** has the shape that [Starting it](#starting-it) describes: the relay at logon and again
  within a minute when it stops, your own rights, hidden (Task Scheduler shows it with **View → Show Hidden Tasks**).
  The relay reads its mode and times from `settings.json` when it starts; `set` starts op-reason's relay again when its
  values change (1Password then asks once more, and remembered answers are forgotten). **`relay stop`** turns the task
  off and ends the relay: it stays stopped, also after the next logon, until `relay start`. A stop or a restart takes
  op-reason's lock first: while the relay's window is open or a call waits for 1Password, it is refused, and the
  requests that are with 1Password get up to 25 seconds to finish.
- A relay that another scheduled task or a terminal started is shown, never stopped. While one runs,
  `set relay.autostart on` makes op-reason's task turned off: `relay start` once the other one has stopped.
- **The skill** is a copy of `op-reason --skill` with a mark after its front matter (`<!-- placed by op-reason <version>:
  … -->`): `set … on` places it or updates an older copy, `off` removes it, and neither touches a `SKILL.md` without the
  mark nor writes through a junction or a symbolic link (home-manager may make `~/.claude/skills` one). A WSL
  distribution is reached through `wsl.exe` (naming one that does not run starts it; `list` never does).
- From WSL, `op-reason --settings` runs `op-reason.exe --settings` (a folder given as a WSL path is passed as its
  Windows path). The PowerShell entry does not change settings.
- Every change is recorded in the log with its caller (`op-reason --log` shows it). Agents are told to change settings
  only when the user asks; as for `op`, a program of your account can still change them.

### Remembered answers

A **Deny** clicked by mistake holds for the whole time limit (60 minutes) when the call's root lives on: a terminal
program, an app started from the Start menu that keeps running (its own root). The relay's remembered answers can be listed and forgotten without restarting
it (a restart forgets every answer and makes 1Password ask again)
([design](docs/superpowers/specs/2026-12-10-forget-answers-design.md)):

```powershell
op-reason --settings answers [--json]                  # the answers the relay remembers now
op-reason --settings answers forget <id>… [--json]     # forget these (the record ID of the click)
op-reason --settings answers forget --all [--json]     # forget every answer
```

- Each answer shows what it is and what it covers (this call, this ssh, this terminal), the caller (the root with its
  PID and the rule that found it, then the program that asked), the key (its name in 1Password, else its fingerprint),
  the reason, when it was given and the minutes left, and the record ID of the click (the `id` of its `ssh-sign`
  record).
- After an answer is forgotten, the next request of its call opens op-reason's window again. "Allow this terminal"
  covers the call and the terminal, and is listed and forgotten as one.
- `--pipe <name>` reads a relay started with `--pipe`. **Exit codes**: 0 done (also an empty list); 1 when the relay
  does not run, is older than this op-reason, or an ID is not remembered (the others are forgotten); 2 for a wrong
  command. `--json` prints the relay's reply, or `{"v":1,"ok":false,"error":"not-running"}` (`old-relay`, `failed`).
- The settings reach the relay through a second named pipe, `\\.\pipe\op-reason-ssh-relay-ctl-<the relay's PID>`, with
  the same protections as the agent's pipe (your user only, no client over the network). SSH never connects to it, so
  a host you forwarded the agent to (`ssh -A`) cannot list or forget answers. The settings check that its server is the
  relay that answers on the agent's pipe before they send anything.
- Every answer forgotten is an `ssh-forget` record ([The records](#the-records)). Agents are told to forget an answer
  only when the user asks, never to get past a denial.

### The window, the Start menu and the icon

`op-reason --settings` without more words, and a double click on `op-reason.exe`, open the settings window and return
at once (there is one window per logon; starting it again brings it to the front). It speaks the language of `lang`
and changes it at once:

- **Language and notification sound**: choose the language (`lang`) and the notification sound (`sound`) played when an
  approval window opens (`op` calls, batches, pre-approvals, and SSH relay windows; Windows' own toast notification is
  silenced so it does not double up). Pick `Default (crystal-op)`, any of the 8 built-in presets, `Custom WAV file…`
  (**Browse…**), or `Off (silent)`, and preview the selected sound with **Test**. Invalid or missing custom `.wav`
  files fall back to silence safely (and `op-reason --settings check` reports them).

- **Window colors**: pick the target mode (**Normal** / **Test**), appearance (**Dark** / **Light**), and base preset
  (`Default`, `Blue`, `Amber`, `Teal`, `Purple`, `Slate`, `Test`), or override any of the 11 color roles by typing a
  `#RRGGBB` hex value or using **Pick…** (Windows color picker) with a live color swatch, and reset one role or all
  overrides in that mode.
- **SSH relay**: a line that says whether the relay runs, its process, its mode and who started it. **Start**, **Stop**
  and **Restart** are greyed when op-reason may not act, for example on a relay that another task started. The check
  boxes are `relay.autostart` and `relay.tray-icon`. The mode and the times are written when they change and used when
  the relay starts again: **Apply** restarts op-reason's relay with them, after a question (1Password asks once more,
  and remembered answers are forgotten). Its last row holds the **remembered answers**: their count, a drop-down list
  with one line per answer (denials first, in red on a light red background, then the others, newest first),
  **Forget** (the chosen line) and **Forget all** (after a question).
- **Skill for AI agents**: the places and their states. **Place or update**, **Remove**, **Check** and **Add a
  folder…**. A WSL distribution that does not run is not looked at when the window opens; an action on its row starts
  it.
- **Extensions**: shows whether the companion [`op-reason-cred`](https://github.com/pollenjp/op-reason-cred#readme)
  extension is installed (and its version) with an **Install guide…** button that opens its setup guide in the default
  browser.
- **Start menu and records**: `start-menu`, the records folder (**Open**) and the accounts remembered for links
  (**Forget**).
- Every action goes through the same layer as the command line (`set`; the values kept in `settings.json` are
  written without starting the relay again), on a thread of its own, and is recorded with `from: window`.

`set start-menu on` puts **op-reason** in the Start menu, so that Windows' search finds the window: `op-reason.lnk`
starts this `op-reason.exe` with `--settings` (on Windows before 11 24H2, its console shows for a moment in the
taskbar). After the exe moves,
`set start-menu on` makes the shortcut again. A shortcut of that name that is not op-reason's is left alone.

While the relay runs, it shows a key in the notification area (Windows 11 puts a new icon behind `^`; drag it onto the
taskbar to keep it in sight). A click opens the settings window; the menu shows the relay's line and opens the
settings or the records folder, restarts or stops op-reason's relay (greyed for a relay that op-reason's task did not
start), and hides the icon (`relay.tray-icon off`). The menu's actions run `op-reason.exe --settings …` in a process
of their own and are recorded with `from: tray`.

## Things to know

- **`signout --all` closes every CLI session**, not only the one of this call: also an `op` that you typed by hand in
  another terminal tab at the same time. op-reason calls run one at a time, so they do not close each other's
  sessions (two calls connected by a pipe are handled: the sender leaves the sessions alone).
- **One call at a time.** While one call waits for its approval, the next waits up to `OPREASON_LOCK_WAIT` seconds and
  then gives up with exit 75. `op … | op …` works: the receiver reads the sender's output before waiting.
- **stdin of `op item create` and `op item edit`.** op reads an item template (JSON) from stdin when it is a pipe or
  a file. A Windows program started from WSL gets a pipe even for a terminal or `/dev/null`, so op-reason gives
  `op.exe` the `NUL` device when your stdin is a terminal, `/dev/null` or empty (and `/dev/null` stays `NUL` for every
  call); a template you pipe in reaches op. To add a note to an item:
  `op --reason "…" item edit <item ID> --vault <vault> 'notesPlain=…' </dev/null >/dev/null`. Up to 0.9.0 op got the
  pipe, and `op item edit` failed after the approval with `invalid JSON provided`
  ([design](docs/superpowers/specs/2026-12-04-op-stdin-design.md)).
- **A byte order mark from Windows PowerShell 5.1.** `powershell.exe` puts a UTF-8 byte order mark (EF BB BF) in front
  of what it pipes to a program when the console's input code page is UTF-8, whatever `$OutputEncoding` says
  (`[Console]::InputEncoding` decides; PowerShell 7 adds none unless `$OutputEncoding` is `[Text.Encoding]::UTF8`), and
  op takes a template with it for `invalid JSON in piped input`. op-reason takes the mark off the template of
  `op item create` and `op item edit` (on Windows, from WSL and through the PowerShell entry), and a template that was
  only the mark counts as empty (`NUL`); other calls get their stdin as it is. Up to 0.12.1 op got the mark: write the
  template to a UTF-8 file without one and pass `--template <file>` with stdin from `NUL` instead. Through
  `op-reason.cmd`, leave out op's last `-`: Windows PowerShell's `-File` cannot pass a bare `-` to the entry, and op
  reads a piped template without it.
- **Long-running `op run`.** The lock and the window stay until `op` exits. Avoid `op run` for servers; resolve the
  values and let `op` exit.
- **A tool that kills the call.** If a tool stops `op-reason` while the prompt is open (for example a command
  timeout), the window may disappear while the prompt stays: deny it. If you approved it, lock 1Password: the approval
  stays bound to a process that has exited until 1Password's 10-minute limit. When `op-reason.exe` itself is killed,
  `op.exe` and its prompt end with it (a Job Object); how a stop from WSL reaches `op-reason.exe` is still to be
  checked by hand ([docs/manual-verification.md](docs/manual-verification.md)).
- **Shared approvals.** Before and after each call op-reason runs `op.exe whoami` directly from WSL. If that succeeds,
  an approval reusable by later calls in the same WSL session — and any panes sharing its parent — exists (someone
  approved a prompt without the window, or a tool ran `op.exe` directly); op-reason signs it out, logs it and shows a
  notification.
- **Ctrl+C on Windows**: `op-reason.exe` stops `op`, signs out, logs `interrupted` and exits with 130. Through the
  PowerShell entry, a call stopped by Ctrl+C is logged as `interrupted` (exit 130) when PowerShell lets the entry clean
  up; the exit code of the PowerShell process itself is PowerShell's.
- **pipes on Windows**: one op-reason call piped into another (`op-reason … | op-reason …`) is not detected on Windows;
  the second call can wait for the lock until `OPREASON_LOCK_WAIT` runs out. Store the first output in a variable.
- The WSL watchdog runs `op.exe signout --all` outside the Windows lock; when it finds a shared approval it can close
  the session of a Windows call that runs at that moment (rare).
- Not verified yet: whether plain `op signout` (without `--all`) closes only one process's session.
- **A link while the approval prompt is up** opens the item in the 1Password app, which comes to the front; the
  prompt itself is the app's. How the app shows both is still to be checked by hand
  ([docs/manual-verification.md](docs/manual-verification.md)).

## Development

```sh
nix develop path:./nix                       # Rust, pwsh, fish, jq, shellcheck, shfmt
cargo test --workspace                       # unit tests and the call table
cargo build && bash tests/run-all.sh         # black-box tests with fake op-reason.exe, powershell.exe and op.exe
go tool make-readme-svgs                     # the animations of the READMEs (docs/images/*.svg, Go via mise.toml)
go tool release-notes                        # release notes from CHANGELOG.md and version agreement checks
go test ./...                                # unit tests for the Go tools (README SVGs, release notes, Windows zip)
# op-reason.exe is a Cargo workspace of its own: in crates/op-reason-win, `cargo build -p fake-op -p fake-ssh` and then
# `cargo test --workspace` on Windows (on Linux, the portable parts only)
# On Windows (Windows PowerShell 5.1): tests\windows\launcher.test.ps1, entry.test.ps1, entry-plan.test.ps1
```

- The animations of the READMEs are made by `go tool make-readme-svgs` (`cmd/make-readme-svgs`, pure Go, standard
  library only, versions pinned in `mise.toml`). To change a text or the layout, change the Go tool, not the SVGs,
  and run `go tool make-readme-svgs` again. Their texts are copies of op-reason's (the window, the refusal, the log
  table, the relay's window and toasts): `--check`, which CI runs, fails when the SVGs differ from the tool's output,
  or when a copied text or time is no longer in the Rust sources or in the HTML page of the relay's toasts
  (`docs/html/relay-screens.html`). The 1Password approval prompt in them is a reproduction drawn after the
  screenshots in 1Password's documentation, not the real screen.
- The checks with the real 1Password app are listed in [docs/manual-verification.md](docs/manual-verification.md).
- The design: [docs/superpowers/specs/2026-11-15-op-reason-design.md](docs/superpowers/specs/2026-11-15-op-reason-design.md);
  `op-reason.exe`: [docs/superpowers/specs/2026-11-15-windows-exe-design.md](docs/superpowers/specs/2026-11-15-windows-exe-design.md);
  calls from WSL through it: [docs/superpowers/specs/2026-11-15-wsl-through-exe-design.md](docs/superpowers/specs/2026-11-15-wsl-through-exe-design.md);
  the window's language: [docs/superpowers/specs/2026-11-15-language-toggle-design.md](docs/superpowers/specs/2026-11-15-language-toggle-design.md);
  the SSH relay: [docs/superpowers/specs/2026-11-17-ssh-relay-design.md](docs/superpowers/specs/2026-11-17-ssh-relay-design.md);
  its toasts, the screen of the windows and the notifications:
  [docs/superpowers/specs/2026-11-18-pass-toasts-design.md](docs/superpowers/specs/2026-11-18-pass-toasts-design.md);
  its window in front after Allow, and where a hidden prompt waits:
  [docs/superpowers/specs/2026-11-22-front-after-allow-design.md](docs/superpowers/specs/2026-11-22-front-after-allow-design.md);
  the settings: [docs/superpowers/specs/2026-11-23-settings-design.md](docs/superpowers/specs/2026-11-23-settings-design.md);
  the characters that hide text, the values inside command lines and how the facts of an ssh call reach the relay:
  [docs/superpowers/specs/2026-12-06-shown-text-and-ssh-facts-design.md](docs/superpowers/specs/2026-12-06-shown-text-and-ssh-facts-design.md);
  the Claude Code hook: [docs/superpowers/specs/2026-12-06-ssh-reason-hook-design.md](docs/superpowers/specs/2026-12-06-ssh-reason-hook-design.md);
  a batch of calls with one approval:
  [docs/superpowers/specs/2026-12-06-batch-approval-design.md](docs/superpowers/specs/2026-12-06-batch-approval-design.md);
  the Windows MSI installer:
  [docs/superpowers/specs/2026-12-07-windows-installer-design.md](docs/superpowers/specs/2026-12-07-windows-installer-design.md);
  the relay's remembered answers, listed and forgotten from the settings:
  [docs/superpowers/specs/2026-12-10-forget-answers-design.md](docs/superpowers/specs/2026-12-10-forget-answers-design.md);
  target item links and automatic two-stage metadata resolution:
  [docs/superpowers/specs/2027-01-01-item-links-design.md](docs/superpowers/specs/2027-01-01-item-links-design.md).
- What changed in each release: [CHANGELOG.md](CHANGELOG.md).
- Where to read what: [docs/README.md](docs/README.md).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this project by you,
as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
