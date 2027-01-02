# Changelog

## Unreleased

- **Clickable links to target 1Password items in approval windows, with automatic two-stage metadata resolution.**
  Approval windows now show clickable `onepassword://view-item?a=…&v=…&i=…` links for `op item` (`items`)
  `get | edit | delete | move | share` (`--current-vault` on `move`) and `op document` (`documents`)
  `get | edit | delete`, alongside `op://` references (`op read`, `op inject`, `op run --env-file`): below the command
  box on single calls (in both `op-reason.exe` and the `launcher.ps1` / `op-reason.ps1` fallback when IDs are complete)
  and directly under each step's command box in `--batch` and `--pre-approve` (both the initial approval window and the
  held window). When all three 26-character IDs (account, vault, item) are already present, links appear immediately
  with zero extra commands and a single approval. When an item or vault is given by name, `--vault` is omitted, or the
  account ID is not yet in `account.json`, `op-reason.exe` automatically runs a read-only metadata pre-stage first
  (minimal coalesced `op item list [--vault <v>] [--account <a>] --include-archive --format json`, or
  `op account get [--account <a>] --format json` when only the account ID is missing) in a dedicated teal-styled
  pre-stage window (`Internal lookup for item links` / `リンク表示のための内部取得`, with a magnifying-glass icon,
  `AUTO` / `自動前段` badge, top calm reassurance banner, and subdued `Triggered by (not run yet)` card; retreating to
  slate when `colors.normal.preset` is `teal`), records the learned account via `op whoami`, and unconditionally closes
  the CLI session with `op signout --all` (refusing to start the main phase if any query fails or `signout --all` does
  not succeed) before opening the main approval window with resolved links and item titles (`not found` on 0 matches; up
  to 8 candidate links on duplicate titles; `event: "resolve"` / `approved (metadata)` in `op-reason-log`).

## 0.15.0 — 2026-12-28

- **Follow the companion extension rename (`op-reason-cloud` → `op-reason-cred`, without legacy aliases).**
  The coding agents' hook now injects `OPREASON_CRED_REASON` / `OPREASON_CRED_REASON_SOURCE` (replacing
  `OPREASON_CLOUD_REASON` / `OPREASON_CLOUD_REASON_SOURCE`), detects `op-reason-cred` in its built-in command list,
  and reads `"cred-reason"` / `"cred-commands"` in `hook.json` (replacing `"cloud-reason"` / `"cloud-commands"`).
  `op-reason --settings` and the Windows settings window now expose the read-only `extension.cred` setting (replacing
  `extension.cloud`), look up `op-reason-cred` (`%LOCALAPPDATA%\Programs\op-reason-cred\op-reason-cred.exe` on
  Windows), and link to `https://github.com/pollenjp/op-reason-cred#readme`, matching the updated Windows MSI
  `ExitDialog` prompt.

## 0.14.0 — 2026-12-26

- **The coding agents' hook injects `OPREASON_CLOUD_REASON` for cloud commands.** `op-reason --hook claude|codex|agy`
  now detects built-in cloud commands (`aws`, `gcloud`, `terraform`, `tofu`, `terragrunt`, `op-reason-cloud`, also with
  `.exe`, `.cmd` or `.bat` suffixes, behind wrappers, inside `-c` strings and across `forward` tools) and injects
  `OPREASON_CLOUD_REASON` (percent-encoded with a `pct:` prefix) and `OPREASON_CLOUD_REASON_SOURCE`
  (`bash-description`, `powershell-description`, `agy-summary`) from the tool call's description or summary when
  `OPREASON_CLOUD_REASON` is not already mentioned. Cloud commands are never denied, keeping environments without
  `op-reason-cloud` and agents without descriptions working as before; `"cloud-reason": false` and
  `"cloud-commands": [...]` in `hook.json` configure this behavior, and `forward` tools pass the cloud reason along.
- **`op-reason --settings` and the Windows settings window detect the companion `op-reason-cloud` extension.** A new
  read-only `extension.cloud` setting (`installed` or `not-installed`) appears in `list`, `get`, `check` and `--json`:
  it searches absolute `PATH` entries for `op-reason-cloud` (`op-reason-cloud.exe` on Windows, with a fallback to
  `%LOCALAPPDATA%\Programs\op-reason-cloud\op-reason-cloud.exe`), probes `--version` quietly on Windows with a 3-second
  timeout, and refuses `set` with a pointer to the install guide. The Windows settings window adds an **Extensions**
  (「拡張機能」) group showing the detected status and version alongside an **Install guide…** (「導入ガイド…」) button
  that opens the companion guide in the default browser.
- **The Windows MSI installer offers an opt-in guide link for `op-reason-cloud`, and the docs cover the integration.**
  The interactive `ExitDialog` of `op-reason-windows.msi` adds short guidance text and an unchecked-by-default checkbox
  that opens `https://github.com/pollenjp/op-reason-cloud#readme` when checked on a fresh install; silent installs
  (`/qn`), upgrades, repairs and uninstalls never open a browser. `README.md`, `README.ja.md`,
  `docs/architecture/README.md` and the agent guide (`op-reason --skill`) document all three cloud extension
  integration points.

## 0.13.0 — 2026-12-22

- **An item template piped from Windows PowerShell 5.1 loses its byte order mark.** `powershell.exe` puts a UTF-8
  byte order mark (EF BB BF) in front of what it pipes to a program when the console's input code page is UTF-8,
  whatever `$OutputEncoding` says (`[Console]::InputEncoding` adds it), and `$json | op-reason --reason … item create
  … -` failed after the approval with op's `invalid JSON in piped input`. op-reason now takes a leading mark off the
  template that `op item create` and `op item edit` read from stdin, before `op.exe` gets it: in `op-reason.exe`, in
  `op-reason` on WSL, and in the PowerShell entry (`op-reason.ps1` sets the input encoding to UTF-8 without a mark while
  it pipes to the launcher, and through `op-reason.cmd` it reads the template itself). A template that was only the
  mark counts as empty, so `op.exe` gets `NUL`; other calls get their stdin as it is. The guide
  (`op-reason --skill`) and the READMEs say where the mark comes from and, for op-reason 0.12.1 and earlier, to pass a
  UTF-8 file without one with `--template` and stdin from `NUL`; through `op-reason.cmd`, op's last `-` is left out
  (Windows PowerShell's `-File` cannot pass a bare `-`).
- **On Windows the coding agents' hook refuses a direct call of the 1Password CLI.** There `op` is the 1Password CLI
  itself, and an agent that ran it (`op …`, `op.exe …`, its full path) got 1Password's approval with no window and no
  reason. `op-reason --hook claude|codex|agy` on Windows now denies such a command (also behind wrappers and inside
  `bash -c` and `pwsh -Command`), with a message that tells the agent to run the same call as
  `op-reason --reason "…" <op arguments>` and to read `op-reason --skill`. `op` alone, `op --version`, `op --help`,
  `op help …` and `op <command> --help` run, as do `op-reason`, words that only mention op, `wsl.exe … op …` and the
  command of a `forward` tool; on WSL and Linux, where `op` is op-reason, nothing changes. `"deny-op": false` in
  `hook.json` turns it off.
- **Maintenance.** The release notes and the Windows zip of a release are made by pure Go standard-library tools
  (`go tool release-notes`, `go tool windows-dist`) in place of the shell and PowerShell scripts.

## 0.12.1 — 2026-12-22

- **Application icon across the Windows executable, windows, tray, MSI installer, and READMEs.** Added an original
  application icon (`docs/images/icon.svg` and a multi-size PNG-in-ICO `crates/op-reason-win/assets/icon.ico` with
  16–256 px frames). `op-reason.exe` now embeds it as `RT_GROUP_ICON` resource ID `1`, applies it as the window icon
  (`hIcon` / `hIconSm`) on all approval, full-text, settings, pass-through, and tray-hint windows, and loads the SSH
  relay's notification-area tray icon from the embedded resource instead of procedural pixel drawing. The Windows MSI
  installer (`op-reason-windows.msi`) sets `ARPPRODUCTICON` so the icon appears in Windows Installed Apps (and Start
  Menu / Desktop shortcuts pick up the embedded exe icon), and `README.md` / `README.ja.md` display it next to the top
  heading.
- **Maintenance and CI.** Replaced the Python README SVG generator with a pure Go standard-library tool
  (`go tool make-readme-svgs`), removing `python3` from the Nix devShell, and simplified Windows CI to keep test
  screenshots as workflow artifacts instead of pushing screenshot branches and posting PR comments.

## 0.12.0 — 2026-12-16

- **Collapsible approval windows, app-branded header, fine-grained color settings, and test-window mode.**
  `op-reason.exe` now titles its windows `op-reason — <title>` (`[TEST] op-reason — <title>` in test mode) and draws a
  header bar with the app icon, an `op-reason` badge (plus a `TEST` badge in test mode), the heading, and an accordion
  toggle (`▾` / `▸`) across `op` and SSH relay windows. Clicking the header bar collapses or expands the window height
  into a compact summary card (~64–76 DIP, keeping width, non-activating focus behavior, and the 4 px countdown bar on
  relay windows while hiding action buttons and the language switch). Default colors shift to a 1Password-aligned blue
  palette (`blue`, dark and light) for normal calls and a distinct magenta/purple palette (`test`) for test windows,
  alongside selectable presets (`default`, `blue`, `amber`, `teal`, `purple`, `slate`, `test`) and 11 per-role `#RRGGBB`
  overrides (`background`, `header_bg`, `surface`, `border`, `accent`, `text`, `secondary`, `code_bg`, `band_bg`,
  `caution`, `critical`) configurable via `settings.json`, `op-reason --settings` (`colors.<normal|test>.preset`,
  `colors.<normal|test>.<dark|light>.<role>`), and the **Window colors** group in the settings window (with a swatch,
  hex input, Win32 color picker, and reset buttons). Setting `OPREASON_TEST_WINDOW=1` (forwarded from WSL via `WSLENV`)
  opens windows in test mode (initially collapsed, `[TEST]` badge, `colors.test` palette, dashed border) and suppresses
  Windows toast notifications (`toast: "skipped"`); test harnesses
  default to `OPREASON_TEST_WINDOW=1` and `OPREASON_SOUND=off`.
- **Custom notification sounds for approval windows.** `op-reason.exe` embeds 8 built-in 44.1 kHz / 16-bit PCM mono WAV
  presets (`crystal-op` as the effective default, `crystal-ask`, `marimba-op`, `marimba-ask`, `synth-op`, `synth-ask`,
  `minimal-op`, `minimal-ask`) and plays the selected sound asynchronously via Win32 `PlaySoundW` when an approval window
  opens (`op` calls, batches, pre-approvals, and SSH relay windows; pass-through toasts stay silent). Window toast
  notifications now carry `<audio silent="true"/>` so Windows' default sound does not double up. Configure with
  `op-reason --settings set sound <default|preset|path.wav|off>`, `OPREASON_SOUND`, or the settings window (**Language
  and notification sound**, with **Test** and **Browse…**); `op-reason --settings check` also verifies custom `.wav`
  existence and RIFF/WAVE headers, and missing or malformed custom files fall back to silence safely. The PowerShell
  fallback (`launcher/launcher.ps1`) honors `off` and custom `.wav` paths with a silent toast and falls back to the
  standard toast sound for built-in presets.
- **The coding agents' hook lets git over HTTPS run without a reason.** `op-reason --hook` denied every `git push`,
  `pull`, `fetch`, `clone`, `ls-remote`, `remote update` and `submodule update` that gave no `OPREASON_SSH_REASON`,
  also where git reaches its remotes over HTTPS (an `https://` remote, or `url.https://github.com/.insteadOf
  git@github.com:` in the agent's `GIT_CONFIG_*`), which uses no SSH key and opens no window. Now the hook asks git for
  the configuration in the call's `cwd` (after `-C` and earlier `cd`s, with the command's `-c`): the remotes (every
  remote when the command names none), `insteadOf` and `pushInsteadOf`, and the submodules' URLs. When every URL the
  command may reach uses no SSH, it runs with the description as its reason. When the hook cannot tell (outside a
  repository, a remote in a variable, behind `sudo` and other wrappers, inside `bash -c`, a command that changes the
  configuration or mentions `GIT_CONFIG_*` or `HOME`), it denies as before. The denial now says that it is not the
  user's and that over HTTPS no window opens, so that the agent gives the reason and runs the command again.
- **An app started from a launcher is the root of its own SSH call.** The relay made the client's parent the root of a
  call that no Claude Code and no interactive shell is above, for a program that starts `ssh.exe` itself. For an app
  that talks to the agent's pipe itself (an Electron app such as Orca, started from the Start menu), that parent was
  `explorer.exe`: an answer outlived the app (starting it again did not undo a denial) and covered every other app
  started from Explorer for 60 minutes. Now, when the client's parent is a launcher (`explorer.exe`, `sihost.exe`,
  `StartMenuExperienceHost.exe`, `userinit.exe`, `winlogon.exe`, `wininit.exe`, `services.exe`, `svchost.exe`,
  `taskhostw.exe`; on Linux `systemd` and `init` for `op-reason-ssh`), the client itself is the root, and the records
  say `"rule":"client"`. An `ssh.exe` started from a shortcut or as a scheduled task's action is likewise one call per
  ssh. Programs that start ssh themselves (`git`, herdr-core, an editor) keep their root. An older relay reads a WSL
  call's `client` as `parent`, with the same root.
- **Forget an SSH answer from the settings, before the time limit.** The relay keeps its answers in memory only, so a
  **Deny** clicked by mistake held for the whole time limit (60 minutes) when the call's root lived on (a terminal
  program, an app that keeps running), unless the relay was restarted, which forgets every answer and makes 1Password
  ask again. `op-reason --settings answers` now lists what the relay remembers (the answer and what it covers, the
  caller with its root, PID and rule, the key, the reason, when it was given and the minutes left, the record ID of the
  click), and `answers forget <id>…` or `answers forget --all` forgets answers (`--json` for both, `--pipe` for a relay
  started with `--pipe`). The next request of that call opens op-reason's window again. The settings window's **SSH
  relay** group ends with the remembered answers (「覚えている答え」): their count, a drop-down list with the denials
  first and in red, and **Forget** and **Forget all**. Each answer forgotten is an `ssh-forget` record in
  `ssh-log.jsonl` (the record of the click, who forgot it and from where), shown by `op-reason --log` as "SSH answer
  forgotten".
- **The relay's control pipe.** The settings reach the relay through a second named pipe,
  `\\.\pipe\op-reason-ssh-relay-ctl-<pid>`, with the agent pipe's protections (the current user only, no remote
  client); SSH never connects to it, so a host the agent is forwarded to cannot list or forget answers. The settings
  check that its server is the relay that answers on the agent's pipe. A relay older than this one has no such pipe:
  `answers` says to restart it. A relay that cannot make the pipe goes on without it (`ssh-relay` `no-control`).
- **PE `VS_VERSION_INFO` metadata embedded in `op-reason.exe`.** `op-reason.exe` now embeds Windows `RT_VERSION`
  (`FileVersion`, `ProductVersion`, `ProductName`, `FileDescription`, `OriginalFilename`, `InternalName`, and
  `CompanyName`) alongside its application manifest (`RT_MANIFEST`), tracking `CARGO_PKG_VERSION` as
  `MAJOR.MINOR.PATCH.0` so PowerShell `Get-Command op-reason`, `(Get-Item op-reason.exe).VersionInfo`, and Explorer
  file properties report the actual version instead of `0.0.0.0`.

## 0.11.0 — 2026-12-07

- **Per-user Windows MSI installer (`op-reason-windows.msi`, with `.sha256`).** Each release now ships an x64 WiX
  installer alongside the zip, with no administrator rights or UAC prompt (`InstallScope="perUser"`, unsigned). It
  installs the exact same 11 files into `%LOCALAPPDATA%\Programs\op-reason` by default (or a custom `INSTALLFOLDER`,
  remembered across modify, upgrade and uninstall), supports major upgrades and silent installs (`msiexec /i ... /qn`),
  and uses `WixUI_FeatureTree` so you can choose what to install during setup or later from **Installed apps → Modify**:
  - **Add to user `PATH`** (`PathExe`, on by default) appends the install folder to the user `PATH`; its opt-in child
    **Use PowerShell entry first (for Smart App Control)** (`PathPowerShellEntry`, off by default) prepends
    `powershell-entry` ahead of the install folder so `op-reason` runs through PowerShell where Smart App Control blocks
    `op-reason.exe`.
  - **Start Menu shortcut** (`StartMenuShortcut`, on by default) and **Desktop shortcut** (`DesktopShortcut`, off by
    default) create `op-reason.lnk` (`op-reason.exe --settings`), matching `op-reason --settings set start-menu on`.
  - Uninstalling removes the installed files, the `PATH` entries and shortcuts placed by the installer, and its `HKCU`
    registry keys, while leaving unrelated `PATH` entries and user data/logs in `%LOCALAPPDATA%\op-reason` intact.
- **`op-reason-windows.zip` (with `.sha256`) stays in each release** as the portable archive and the fallback for
  machines where Smart App Control blocks the unsigned MSI installer. The READMEs (`README.md`, `README.ja.md`), the
  manual checks (`docs/manual-verification.md`, `docs/manual-verification.ja.md`) and the release notes' Assets section
  cover both packages.

## 0.10.0 — 2026-12-07

- **The SSH relay's window says how long a command line it cuts is, and opens it in full.** It still shows at most 200
  characters of the root's line in its box (the command a wrapper holds, from the record's first 1000) and 300 of the
  ssh command, and cuts the box on a short screen. Under a line it shows in part, a row now gives the line's length
  (`1,234 chars`, 「全 1,234 字」) and a button, **Show full text** (「全文を表示」), which opens the line in a window of its
  own at the left of the approval window: read-only text that wraps and scrolls, to select and copy (Ctrl+A selects
  all, Esc closes it), the command a wrapper holds first, then the root's whole line. It opens without taking the focus,
  leaves the approval window and its buttons as they are, and closes with the answer or with the approval window; right
  after it closes, the approval window's buttons take no press for 400 ms. Only the window that asks has the button:
  while 1Password asks (after an answer, in show-only mode), the row gives the length alone. The relay holds each line, masked as before,
  up to 32,000 characters; the records keep their 1000.
- **`op-reason-ssh` sends a WSL root's command line whole** (masked) with the facts of the call, with its length
  (`cmd_chars`), so that the relay's window can count it and open it in full; it cut the line at 1000 characters before.
  The facts may now hold 24,000 characters (was 8000), as far as `ssh.exe`'s command line has room for them (some
  23,900 for a short command: the line is cut to fit, its length still whole; see below), and stay at version 1. For a
  call of an older `op-reason-ssh` the window says "over 1,000 chars".
- **Characters that reverse or hide text show as their code points.** The command lines, reasons, paths and labels
  that op-reason shows passed the characters that change the direction of text (U+202E and the other Bidi_Control
  marks) and those that are not drawn (zero-width spaces and joiners, the byte order mark, variation selectors, tags)
  as they were, so a window, a toast or `op-reason --log` could show a line that reads as another one (`txt.exe` drawn
  as `exe.txt`). Now they show as `<U+202E>` in every window (`op-reason.exe`'s, the relay's and its full text, the
  PowerShell launcher's), toast, notification and in `op-reason --log`, whichever entry or release sent them. The
  records keep the value: they write these characters (and C1 controls, U+2028, U+2029) as JSON escapes
  (`\u202e`), and the reason and command as shown. The reason also folds C1 controls and U+2028, U+2029 into spaces.
  References show these characters as code points instead of spaces.
- **The SSH relay masks `--session` inside a shell's string too.** Its window and records masked the value of
  `--session` and `--secret-key` only as an argument of its own: in `bash -c "op read --session …"`, in `eval '…'` or in a
  remote command the value stayed, and a quoted `name="a b"` came out half. They are now read word by word as a shell
  splits them (in the window, its full text and the records), however deep the lines are wrapped; a line whose quote
  does not close is masked from the first word that could hold a value, and an assignment that holds blanks is masked
  whole unless it stands in a command line. What the earlier masking hid stays masked.
- **`op-reason-ssh` no longer puts the facts of a call in `ssh.exe`'s environment.** With `SendEnv` and a pattern such
  as `*` in the ssh configuration, `ssh.exe` sent `OPREASON_SSH_CALL` (the root's masked command line, the directory,
  the repository and branch, the reason) to the server, and `SendEnv -<pattern>` cannot take a name out of a pattern.
  The facts are now the first argument of `ssh.exe`, `-o#OPREASON_SSH_CALL=<base64>`, which OpenSSH reads as a comment;
  the relay takes it off before it shows or records the command. `ssh.exe` gets no `OPREASON_…` variable, and `WSLENV`
  loses its `OPREASON_…` items. Update `op-reason.exe` with it: an older relay finds no facts (the call is asked as a WSL
  ssh without `op-reason-ssh`) and shows the argument in the ssh command; the relay still reads `OPREASON_SSH_CALL`
  from an older `op-reason-ssh`.
- **`op-reason --hook claude|codex|agy`: a reason for each SSH call from Claude Code, Codex CLI and Antigravity CLI.**
  A hook that the agent runs before each shell command (Claude Code's Bash and PowerShell tools, Codex's shell tool,
  agy's `run_command`), in the WSL executable and in `op-reason.exe`. A command that does not mention
  `OPREASON_SSH_REASON` gets the tool call's description (agy: its summary of the command; Codex's calls carry none) as
  its reason, put in front of it with `OPREASON_SSH_REASON_SOURCE` (`bash-description`, `powershell-description`,
  `agy-summary`), so that ssh run by scripts, git and
  ansible says what it is for. A command that visibly runs ssh (`ssh`, `scp`, `sftp`, `rsync` to a host, git `push`,
  `pull`, `fetch`, `clone`, `ls-remote`, ansible, `op-reason-ssh`, also behind wrappers and `bash -c`) without a reason
  is denied, with a message that tells the agent how to give one; quoted text, here-documents, comments and arguments
  do not count. `hook.json` (`forward`, empty by default) names the tools that run a command on another machine and
  how they take a variable, such as `hc exec --env K=V`, and the hook passes the reason on to them, percent-encoded
  (`pct:…`) so that only characters no shell reads as more than text go into the command. The hook never approves a
  call, and does nothing in the `plan` and `dontAsk` permission modes.
- **The SSH relay says where a reason came from**: "Reason (from the Bash tool's description)" (or the PowerShell
  tool's) above a reason that the hook took from a description. `op-reason-ssh` carries `OPREASON_SSH_REASON_SOURCE`
  in the facts of the call on `ssh.exe`'s command line (`reason_source`, optional: the facts stay version 1; not in
  `ssh.exe`'s environment), `ssh-sign` records have `reason_source`, and `op-reason --log` starts such a reason with
  "(description)". `op-reason-ssh` and the relay read a value of `OPREASON_SSH_REASON` that starts with `pct:` as
  percent-encoded UTF-8.
- The guide for agents (`op-reason --skill`) says how to give ssh a reason (what for, and where to) and what the hook
  does.
- **Several op calls with one approval: `op-reason --batch <file>`.** The file (or stdin with `-`) lists up to ten calls
  with a reason for them together (and, when it helps, one of each call's own). One `op-reason.exe` runs them in order,
  as one call: one window lists every call, with **deletes** or **changes** for a call that deletes or changes
  something, 1Password asks once, and op-reason signs out once at the end, also after a failure, Ctrl+C or a panic. The
  batch stops at the first call that fails (a denied prompt brings no second one); each call's output follows a header
  `==> [n/N] <command> <==` on stdout, and a last line on stderr says what ran. From WSL the batch goes to
  `op-reason.exe --run` with a payload of mode `batch`; it never falls back to the launcher, and the PowerShell entry
  refuses it. Each call keeps its own `start` and `end` records, with `batch` (`id`, `n`, `of`, the batch's reason);
  a call not run is `refused` with why `batch-stopped`, and `op-reason-log` says "(batch n/N)". The guide for agents
  (`op-reason --skill`) says when a batch fits: every call fixed before the approval.
- **Calls approved ahead: `op-reason --pre-approve <file>`**, for calls where the next depends on the output of the one
  before. The first call runs at once, with a window that lists every call; then, for up to `minutes` (1 to 10,
  default 5), an ordinary `op` call that is exactly a declared one, from the same caller in the same directory, runs
  once without a window or a prompt. A holder process (`op-reason.exe --hold`) keeps the approval and starts every
  `op.exe` of the pre-approval (other processes may not start processes under it, create threads in it or write into
  it), and shows a window with the calls left, the time left and **End now**. It ends, and signs out, when every call
  is used, at the time, with **End now** or `op-reason --pre-approve end`, and at any other desktop op call. Only data
  commands (`read`, `item`, `document`, `vault`, `user`, `group`, `account`, `whoami`) with one account can be approved
  ahead, and a declared call given data on stdin does not pass. Records: `end.hold` and the result `passed`, and `pre-approval` records of the
  start and the end; desktop payloads from WSL now say who calls (`who`). The guide for agents tells a batch from a
  pre-approval.
- The texts about an approval left behind say that later calls in the same WSL session can reuse it, not every WSL
  pane: the notes of `op-reason.exe`'s and the PowerShell launcher's windows, the notifications, the READMEs and the
  guide for agents (`op-reason --skill`). 1Password ties an approval to the Windows process that starts `op.exe`;
  another WSL terminal has its own, while panes under one parent (such as in `tmux`) share it.
- The READMEs' animations draw 1Password's approval prompt as a reproduction after the screenshots in 1Password's
  documentation, and the animation of a leaked approval compares two calls in one WSL session instead of two
  terminals.

## 0.9.1 — 2026-12-04

- **`op item edit` from WSL no longer fails after the approval with `invalid JSON provided`.** op reads an item
  template (JSON) from stdin when stdin is a pipe or a file (`op item create` too, with or without `-`), and a Windows
  program started from WSL gets a pipe even for a terminal or `/dev/null`. op-reason now gives `op.exe` the `NUL` device
  when the caller's stdin is a terminal, `/dev/null`, closed or empty, and for any call when it is `/dev/null`; a
  template piped in still reaches op. The payload has a new field `stdin` (`inherit` or `null`), which
  `op-reason.exe --run` and `launcher.ps1` follow; `op-reason.exe` called on Windows gives `NUL` for an empty pipe of
  these two calls. The guide for agents (`op-reason --skill`) shows how to add a note to an item, and what
  `invalid JSON provided` means.
- The Japanese texts say ウィンドウ for a window, not 窓: the messages and the help, `op-reason --log`, the settings,
  the windows of `op-reason.exe` and the PowerShell launcher, `README.ja.md` and the manual checks.
- The READMEs' desktop animations and the HTML page of the relay's screens are laid out in 16:9.

## 0.9.0 — 2026-11-27

- **The SSH relay's window shows the call's processes as a tree**, parent above child, from the caller (Claude Code,
  the person's shell, or the program) down to the ssh process, each with its PID. The command's box sits on the row of
  the process whose words it shows: the root command under the root's row (marked "Root"), with the rest of the root's
  line and the ssh command in small type; for Claude Code's PowerShell tool, the ssh command under the ssh process's
  row. Frames on the tree show what each button covers. A WSL call shows what `op-reason-ssh` sends, then "… in WSL,
  not seen"; with more than four processes between, all but the first and the last two fold into one row.
- **A call of Claude Code's PowerShell tool asks for each ssh.** Its script reaches no command line, so the second ssh
  of such a call passed without a window, seen only in a toast. Now **Allow this ssh** (the first button) covers that ssh
  process until it ends, and another ssh of the call asks in a window of its own; **Allow this call** covers the call as
  before, and **Deny** refuses it.
- `ssh-sign` records: the answer `allow-ssh`, and `by`, the answer that covered a request that passed or was refused
  without a window; `op-reason --log` says "(this ssh)". The guide for agents (`op-reason --skill`) says that the
  PowerShell tool asks for each ssh.

## 0.8.1 — 2026-11-27

- **The SSH relay's window for a call of Claude Code's PowerShell tool** on Windows shows the ssh command in its box,
  with the root process and "Claude Code's PowerShell tool" under it, and says "Allowing covers this call until it
  ends". The tool runs its script through a launcher that carries no command (`cmd.exe /d /s /c` running
  `chcp.com 65001`, then PowerShell with a fixed `-Command` that runs the script from an environment variable): the
  window showed the launcher's line as the root command and named "pwsh.exe -NoProfile -NonInteractive …" in the line
  about how long an answer lasts. Only a call of Claude Code is shown so, when the launcher's own arguments (not the
  record's masked line) match word for word.

## 0.8.0 — 2026-11-26

- **A modern look for `op-reason.exe`'s windows**, in Windows' dark or light app mode (it follows a change while a
  window is open): the reason first, in large letters (or "no reason given" in its place); the caller, herdr, the WSL
  distribution, the repository with its branch and the directory as chips; the command in a monospace box with the
  program and the file names in color; a band with a small picture of the screen that marks where 1Password's prompt
  usually opens and the tray where it waits otherwise; the language switch as a pill. The caption keeps its close
  button but no title. A window taller than its screen draws its reason smaller, then leaves the band out, then cuts the
  command's box, so that its buttons stay on the screen. The launcher's window keeps its look.
- **The SSH relay's window** shows the root command first (`git push origin fix/login`: the wrappers of a shell and of
  Claude Code's Bash tool are taken off when they match exactly, and the root process with the rest of its line stays
  under the box), the ssh command in small type, and a bar of the seconds left to answer. Its line about how long an
  answer lasts names the root command: "Allowing covers this git push until it ends (at most 60 minutes)" (it said "an
  answer covers this call for 60 minutes", which read like a permission for 60 minutes). **Allow this terminal for 60
  minutes** is unchanged.
- The relay's toasts take the windows' colors, and show the command and its destination in a monospace font.
- **After a click on Allow, the relay's window watches for 1Password's prompt**: when a window of 1Password comes (to
  the front, or new), it says "Approve in 1Password's window" with a sketch of the question; when none has come within
  two seconds (1Password kept its prompt behind its icon once, for a request while it was locked), the window lights
  up, counts down the seconds until 1Password closes the request, and a small click-through window next to the
  notification area points at the 1Password icon in the tray (SSH request waiting). The `ssh-sign` record of such a
  request says what the relay saw (`prompt`: `front`, `seen`, `hint`).

## 0.7.0 — 2026-11-24

- **`op-reason --settings`**: one list of op-reason's settings with the same three operations, `get` (the value now),
  `set` (make it so; running it again changes nothing) and `check` (compare a wanted value with the value now: exit 0
  the same, 1 different, 2 failed), with `--json`, and `list`, `relay start|stop|restart`, `forget-accounts` and
  `open-records`. The settings: `lang`, `relay.mode`, `relay.time-limit`, `relay.answer-wait`, `relay.tray-icon` (in
  `settings.json`), `relay.autostart`, `relay.running`, `start-menu`, `skill.windows`, `skill.wsl.<distribution>` and
  `skill.folder.<folder>`. On WSL, `op-reason --settings` runs `op-reason.exe --settings`; the PowerShell entry says that
  the settings come from `op-reason.exe`.
- **op-reason's own scheduled task for the SSH relay** (`relay.autostart`): `\op-reason-ssh-relay-<SID>` in the root
  folder, with the shape the README recommends (at logon and again every minute, "Do not start a new instance", hidden,
  priority 5), which starts `op-reason.exe --ssh-agent --task <its name>`: the relay writes the name into `relay.json`, and
  only a relay that does so is op-reason's to stop. `relay stop` turns the task off and ends the relay until
  `relay start`. Stops and restarts take op-reason's lock
  first, and a relay that another task or a terminal started is shown, never stopped; while one runs, op-reason's task is
  made turned off.
- **The relay reads its mode and times from `settings.json`**; its options still win. `--time-limit` takes at most a
  day and `--answer-wait` at most an hour (a longer value made the relay fail at its first window). It writes `relay.json` (its
  process ID and the values it runs with), and on its stop event it fails new requests, lets those with 1Password finish
  (25 seconds at most) and exits; `op-reason --log` shows the stop.
- **The skill placed where agents read it**: `skill.windows` (`%USERPROFILE%\.claude\skills`), `skill.wsl.<distribution>`
  (through `wsl.exe`) and `skill.folder.<folder>`. The copy carries op-reason's version after its front matter, is updated
  when older and removed only where it carries the mark; nothing is written through a junction or a symbolic link.
- Every settings change is recorded in `log.jsonl` with its caller, and `op-reason --log` shows it. The skill tells agents
  to change op-reason's settings only when the user asks.
- **The settings window**: `op-reason --settings` without more words, and a double click on `op-reason.exe`, open a
  window of Windows' standard controls (one per logon) that does what the command line does, recorded with
  `from: window`: the language, the SSH relay (Start, Stop and Restart as op-reason may act, the task, the icon, the
  mode and the times with Apply), the skill places (with a folder picker), the Start menu entry and the records.
- **`start-menu`**: `op-reason.lnk` in the Start menu, so that Windows' search finds the settings window.
- **The relay's icon in the notification area** (`relay.tray-icon`, on by default, applied at once): a click opens the
  settings window; its menu opens the records folder, restarts or stops op-reason's relay and hides the icon (the
  changes are recorded with `from: tray`). It comes back when Explorer starts again.
- **No console window when Task Scheduler starts the SSH relay** (at logon, within a minute, after **Apply** in the
  settings window and **Restart the relay** in the icon's menu, and the relay of another task), on Windows 11 24H2 and
  later and Windows Server 2025: `op-reason.exe`'s manifest asks Windows for no console unless it inherits one
  (`consoleAllocationPolicy` `detached`). Until now Windows made the relay a console of its own and showed it, or
  handed it to Windows Terminal, whose window came to the front, until the relay let go of it. A double click on
  `op-reason.exe`, a start of it pinned to the taskbar and the Start menu's **op-reason** open the settings window
  without a console window too. Older
  Windows keep the console for a moment. Terminals and calls from WSL see no change. A call that a program without a
  console starts with pipes shows no console window for `op.exe` either: when `op-reason.exe` has no console, `op.exe`
  gets one that is never shown. The relay's `start` record names the console it had (`detail`: `console: none`,
  `console: own` or `console: shared`).

## 0.6.0 — 2026-11-22

- **After Allow, the SSH relay's window comes to the front until 1Password has answered**, so that 1Password's prompt
  comes at once. 1Password keeps the prompt of an application that it does not see in front behind its icon in the
  taskbar (**SSH request waiting**), and for a relay started from a scheduled task that application is op-reason
  itself: until now its prompt waited there unseen, and the request went unanswered after about 60 seconds. The window
  still opens without taking the focus, **Deny** never takes it, and the window stays behind when the window in front
  belongs to the program the relay was started from (a terminal program). When the request is through, the window that
  had the front gets it back, unless another window took it meanwhile; the relay lets the 1Password app come in front of
  op-reason's window.
- While 1Password asks (after Allow, in show-only mode, or when 1Password is slow to answer), op-reason's window ends
  with where 1Password keeps a prompt it did not show: the 1Password icon at the right of the taskbar → **SSH request
  waiting**.
- The notices "1Password did not answer" and "the relay has no parent process" no longer say that 1Password leaves a
  relay without a parent unanswered and that a scheduled task helps: they say where 1Password keeps its prompt.
- **The relay's windows draw without the GPU** (Direct2D's software renderer, into the window's device context). In a
  check with the real app, the first window of a relay started from a scheduled task stopped answering before it drew
  itself; the windows of `op` calls are unchanged.
- **The relay records a window that does not appear**: when a window's thread has waited five seconds in one step
  (making the window, showing it, drawing it, and so on), a `ssh-relay` record `window-stuck` names the step, and
  `window-unstuck` says when it went on. `op-reason.exe --log` shows them. The `ssh-relay` records get a `detail`.
- The READMEs: why the window comes to the front, and a scheduled task that also repeats every minute, keeping its
  rule "Do not start a new instance" while the relay runs.

## 0.5.0 — 2026-11-20

- **The SSH relay shows a toast for a signature that passes without a window.** In per-call mode, a later signature of
  an allowed call, or a command typed in a terminal that was allowed, shows a small card at the top left of the screen
  for four seconds: `Passed · <caller>`, the ssh command and its destination, why it passed (allowed for this call,
  allowed for this terminal) and the reason. The signatures of one call share one card that counts them (×N) and shows
  the last destination; other calls get a card each, three at most: a fourth pushes the oldest out, and `+N` under the
  third card counts the cards pushed out until four seconds after their last signature. A card is drawn at 90%
  opacity, so that the text behind it shows through faintly. Toasts never take the focus, let clicks through, make no
  sound and stay out of the notification center; with Windows' animation effects off they neither slide nor fade.
- **op-reason's windows open on the screen you work on**: the screen of the foreground window (the primary screen when
  there is none), for the relay's windows and those of `op` calls that `op-reason.exe` runs. Before, they always opened
  on the primary screen.
- **A window's notification goes with its window**, from the screen and from the notification center, so they no
  longer pile up there. A per-call window that timed out unanswered leaves its notification; the one-time notices
  (1Password did not ask, 1Password did not answer, the relay has no parent process) stay. The PowerShell launcher's
  window and notifications are unchanged.
- The READMEs show where the windows, the toasts and the notifications appear, in an animation and in an HTML page
  (`docs/html/relay-screens.html`).

## 0.4.0 — 2026-11-18

- **The SSH relay: who and why for every use of an SSH key.** `op-reason.exe --ssh-agent` stands in front of the
  1Password SSH agent: it serves the agent protocol on its own pipe (`\\.\pipe\op-reason-ssh-agent`) and passes every
  request on, unchanged, to 1Password's (`\\.\pipe\openssh-ssh-agent`). Point ssh at it with `SSH_AUTH_SOCK` (or
  `IdentityAgent`, with the leading pair of backslashes doubled; Git for Windows through Windows OpenSSH, with
  `GIT_SSH`), and give the reason in `OPREASON_SSH_REASON`.
  - `per-call` (the default) asks once per call in op-reason's window (Allow this call, Deny, and for `ssh`, `git`,
    `scp`, `sftp`, `rsync` or `ansible` typed in a terminal, Allow this terminal for 60 minutes) and remembers the
    answer for the call, for 60 minutes at most: ansible's connections wait for one answer, and a denied call fails at
    once. A call is its root process (Claude Code's tool call, the command typed in a terminal, or the program that
    runs ssh), the key and the reason; requests forwarded back from a remote host (`ssh -A`) ask one by one. 1Password
    approves the relay once, until it locks. Keep 1Password at "application and terminal session": at "application",
    that approval also lets a client that talks to 1Password directly from the terminal program the relay runs in
    through without a prompt. **Here op-reason's window is where you decide**, unlike for `op`.
  - `show-only` decides nothing: for people whose 1Password asks for every request, it shows who and why next to each
    prompt, and says once when a signature passed too fast for a prompt.
  - The window shows the caller, the root process, the place, the reason, the ssh command, the destination with its
    host key (both host keys for a forwarded connection), what the signature is for and the key's name.
  - Records go to `%LOCALAPPDATA%\op-reason\ssh-log.jsonl` (never the data signed or a signature);
    `op-reason.exe --log` lists them among the calls of `op`.
  - Start it from a scheduled task: 1Password leaves a relay whose parent process has ended unanswered, and the relay
    says so when that happens. `--status` tells whether a relay answers.
  - Outside the relay: git commit signing with `op-ssh-sign`, which talks to the 1Password app directly, and Git
    Bash's own ssh.
- **`op-reason-ssh` on WSL**: the WSL executable under that name runs `ssh.exe` with the facts of the call (the root on
  Linux, the caller, herdr, the place, the distribution and the reason) for the relay, with the arguments and streams
  unchanged. The Nix packages link it.
- The skill tells agents to give ssh a reason.

## 0.3.0 — 2026-11-17

- **The window lists the references a call reads.** Under the command line: the `op://` references of the arguments,
  of the template of `op inject` (its `-i` file, or the template on stdin) and of the `--env-file`s of `op run`; eight
  of them, then "and N more". The log's `start` record keeps them all (`refs`), and `op-reason-log` adds their number
  to the command when they came from a file or stdin. The PowerShell entry lists those of the arguments and files (it
  never reads stdin).
- **A reference whose vault and item are IDs opens the item in the 1Password app.** Press and release on it; the
  window does not take the focus from the approval prompt (also the launcher's window now). The link needs the account
  ID: the end-of-call `op whoami` now runs with `--format json`, and op-reason keeps the account ID and the sign-in
  address (nothing else) in `%LOCALAPPDATA%\op-reason\account.json`. So the first call has no links, and its window
  says why.
- From WSL, `op inject` without `-i` now has its stdin read by op-reason first (when it is not a terminal), which hands
  the same bytes to op. The payload gets an optional `facts.refs` (version 1 still: an older runner shows no list).

## 0.2.0 — 2026-11-16

- **The window chooses the language.** The window of `op-reason.exe` has a switch, `English | 日本語`, at its bottom
  right. A click switches the window at once, without taking the focus from the 1Password prompt, and remembers the
  choice in `%LOCALAPPDATA%\op-reason\settings.json`. Every later call uses it for the window, the notification, the
  messages and `op-reason-log`, on Windows and on WSL (the WSL executable keeps a copy in
  `~/.local/state/op-reason/lang.json`, taken from each call). The launcher's window follows the choice too.
- **English is the default.** `LANG`, `LC_ALL`, `LC_MESSAGES` and the Windows display language no longer choose
  Japanese. `OPREASON_LANG` still works while nothing has been chosen in the window. If you relied on a Japanese
  locale, click 日本語 once, or set `OPREASON_LANG=ja`.
- The status that the runners write gets `chosenLang`. The payload is unchanged (version 1), so a WSL executable and a
  Windows zip of different versions still work together.

## 0.1.0 — 2026-11-15

The first release: the WSL executable (x86_64 and aarch64) and the Windows zip (`op-reason.exe`, the launcher and the
PowerShell entry).
