# How op-reason works

This page describes op-reason as it is now. Why it is built this way is in the design documents
([docs/superpowers/specs/2026-11-15-op-reason-design.md](../superpowers/specs/2026-11-15-op-reason-design.md),
[2026-11-15-windows-exe-design.md](../superpowers/specs/2026-11-15-windows-exe-design.md),
[2026-11-15-wsl-through-exe-design.md](../superpowers/specs/2026-11-15-wsl-through-exe-design.md), for the SSH relay,
[2026-11-17-ssh-relay-design.md](../superpowers/specs/2026-11-17-ssh-relay-design.md), for the Claude Code hook,
[2026-12-06-ssh-reason-hook-design.md](../superpowers/specs/2026-12-06-ssh-reason-hook-design.md), for a batch of
calls, [2026-12-06-batch-approval-design.md](../superpowers/specs/2026-12-06-batch-approval-design.md), and for the
companion credential extension integration,
[2026-12-26-cloud-extension-integration-design.md](../superpowers/specs/2026-12-26-cloud-extension-integration-design.md), and for
target item links and two-stage metadata resolution,
[2027-01-01-item-links-design.md](../superpowers/specs/2027-01-01-item-links-design.md)).

![op-reason components](plantuml/out/01_overview.svg)

## Parts

| Part | Where | Role |
| --- | --- | --- |
| WSL executable | `crates/op-reason/` | `op` / `op-reason`: the wrapper; `op-reason-log`: the log viewer; `op-reason-ssh`: runs `ssh.exe` with the facts of the call for the SSH relay. Linux only (`/proc`, flock, signals, `WSLENV`). Starts a runner for every call |
| Core library | `crates/op-reason-core/` | argument planning, the runner contract, log records and the log viewer, place detection, messages, the SSH relay's portable parts (`ssh`: the agent protocol, Windows command lines, the roots of calls, `OPREASON_SSH_CALL`, the decision book and the queue, the SSH records), and the Claude Code hook (`hook`: the Bash and PowerShell lexers, the commands that run ssh, the rewrite, `hook.json`); builds for Windows too |
| Windows executable | `crates/op-reason-win/` | `op-reason.exe`, three faces: the Windows entry (the whole call in one process: Direct2D window, WinRT toast, `op.exe`, sign-out, log, `--log`), the runner of calls from WSL (`--run`) and the SSH relay (`--ssh-agent`). A Cargo workspace of its own, on the core |
| Launcher | `launcher/launcher.ps1` | Windows PowerShell 5.1 script, the fallback runner: started fresh for a call from WSL when `op-reason.exe` cannot run, and for every call through the PowerShell entry: window, toast, `op.exe`, sign-out, status |
| PowerShell entry | `windows/` | `op-reason.ps1` and `op-reason.cmd` (a shim for cmd.exe and other programs): the fallback where Smart App Control blocks `op-reason.exe` |
| Windows installer | `installer/windows/` | WiX v3 per-user MSI (`op-reason.wxs`, `LICENSE.rtf`), built by `.github/scripts/windows-msi.ps1` with the same 11 files as `op-reason-windows.zip`, plus an opt-in `ExitDialog` `WixShellExec` checkbox to open the `op-reason-cred` install guide |
| Fish completion | `completions/op.fish` | template printed by `op-reason --completion fish` |
| Skill | `skill/SKILL.md` | printed by `op-reason --skill` |
| Call table | `tests/cases/calls.json` | invocations and their expected plan, shared by the Rust tests and the Windows entry's tests |
| Target table | `tests/cases/targets.json` | `op item` / `op document` target extraction cases, shared by the Rust tests and the Windows entry's tests |
| Root table | `tests/cases/roots.json` | Windows and `/proc` process chains and the root of their call, run against the core's rules (the relay and `op-reason-ssh` use them) |

## One call from WSL

1. **Plan** the arguments: the wrapper's own options, the reason (`--reason`, normalized), the mode (`desktop`, `help`,
   `service`), masking. No reason and not a help call → refused (exit 2).
2. **Collect** the caller: a `claude` ancestor in `/proc`, herdr workspace and pane, repository and branch read from the
   git files of the current directory, `CLAUDE_CODE_SESSION_ID`.
3. **Check** the tools (`op.exe`, the runner chosen by `OPREASON_RUNNER` below, `wslpath`; exit 127) and the size
   (arguments travel in a Windows environment variable; exit 2).
4. **Pipes**: if another op-reason feeds stdin, read stdin to the end first. So does a desktop `op inject` without
   `-i` when stdin is not a terminal (its template is on stdin): the runner gets the same bytes. **stdin for
   `op.exe`** ([2026-12-04-op-stdin-design.md](../superpowers/specs/2026-12-04-op-stdin-design.md)): a Windows program
   started from WSL gets a pipe in place of a terminal or `/dev/null`, and `op item create` / `op item edit` read an
   item template from a pipe. For those two, stdin is read first when it is a pipe or a file; with a terminal,
   `/dev/null`, a closed or an empty stdin the payload says `stdin: "null"` (`op.exe` gets `NUL`), and so does
   `/dev/null` for any call. The runner is then started with `/dev/null`. A UTF-8 byte order mark in front of such a
   template is taken off (`stdin::without_bom`: Windows PowerShell 5.1 pipes one), and a template that was only the
   mark counts as empty.
5. **Lock** `<state>/lock` (flock), waiting up to `OPREASON_LOCK_WAIT` seconds (exit 75). While waiting: drain stdin if
   another op-reason starts feeding it; skip the lock if the holder reads our output. `<state>/current.json` names the
   holder.
6. **Watchdog**: `op.exe whoami` straight from WSL. Success means a shared approval: `signout --all`, log, notify.
   A call that skipped the lock leaves the watchdog to the lock holder. The payload is built and its size checked
   here, after the lock (exit 2 when it is over 32000 characters), with the `op://` references the call reads
   (below).
7. **Start** record, then the runner with the payload in `OPREASON_PAYLOAD`: `op-reason.exe --run`, or the launcher
   (`powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -OutputFormat Text -File <launcher.ps1>`).
   stdin and stdout are the caller's; stderr is relayed while its tail is kept.
8. **Fallback** (`auto` only): when `op-reason.exe` left no status file (it could not be started, or it exited
   without writing one) and the call's run directory is still there, one stderr line, then the launcher with the same
   payload and stdin.
9. **Result** from the status file, `op`'s exit code and `op`'s stderr; watchdog again; **end** record (with `runner`,
   and `fallback` when step 8 ran); exit with `op`'s code.

Signals (INT, TERM, HUP) log `interrupted` (an `end` after the start, a `refused` before it) and exit 130, 143, 129.
Children start with an empty signal mask, and a TERM or HUP to the wrapper alone is forwarded to the runner's process
(on WSL, the interop process of the Windows program). Whether that ends `op-reason.exe` is a manual check; when the
exe ends, its Job Object ends `op.exe` and the prompt.

### Choosing the runner

| `OPREASON_RUNNER` | What runs |
| --- | --- |
| `auto` (default; also unset, empty or unknown) | `op-reason.exe`; the launcher when the exe left no status file. No exe at all: the launcher next to where `OPREASON_EXE` points (a fallback), else refused `no-exe` (127) |
| `exe` | `op-reason.exe` only (no exe: refused `no-exe`) |
| `launcher` | the launcher only (no `launcher.ps1`: `no-launcher`; no `powershell.exe`: `no-powershell`; both 127) |

`op-reason.exe` is `OPREASON_EXE` (a WSL path) or `op-reason.exe` in `PATH`; `launcher.ps1` is looked for in its
folder (the Windows zip keeps them together); `powershell.exe` is `OPREASON_POWERSHELL` or the one in `PATH`. The
fallback cannot run `op.exe` twice: the exe writes the status file before anything else and stops when it cannot (also
when the payload's status path is empty; the WSL executable refuses a call whose paths `wslpath -w` could not
convert).

## One call from Windows (op-reason.exe, the entry face)

`op-reason.exe` is a fresh process for every call, so the approval binds to it, and it exits after the call. It does
what the PowerShell entry and the launcher do, in one process:

1. **Plan** with the core's planning function (the WSL executable's): wrapper options, the reason, the mode, masking.
   No reason and not a help call → `refused` (exit 2).
2. **Find** `op.exe`: `OPREASON_OP_EXE`, else the first `op.exe` in an absolute `PATH` entry that is not this exe
   (exit 127). Refuse when `op.exe`'s command line would be over 32,766 characters (exit 2).
3. **Collect** the caller (the PowerShell entry's rules; the process chain from one Toolhelp snapshot) and the place
   from git files.
4. **Lock** `Local\op-reason` before the `start` record, waiting up to `OPREASON_LOCK_WAIT` seconds (a time-out is a
   `refused` record with `lock-timeout`, exit 75); write `holder.json`. A mutex that cannot be used at all is recorded
   as `lock: failed`, and the call goes on.
5. **Start** record; then, on a desktop call whose target item or non-variable `op://` references lack any of
   `(account_id, vault_id, item_id)`, the **pre-stage metadata lookup** (`win/resolve.rs`): runs the isolated read-only
   metadata lookup described under [Target items, references, and two-stage metadata
   lookup](#target-items-references-and-two-stage-metadata-lookup), writes a `resolve` record, and executes
   `op.exe signout --all` before opening the main call's window (stopping with the call's `end` record and skipping the
   main window and `op.exe` when the lookup or sign-out fails).
6. **Main window and `op.exe`** (Direct2D and DirectWrite, the launcher's texts drawn as a view: the reason first, chips,
   the command's box, the target item and references, the band; dark or light as Windows' app mode; at the top right of the work area of
   the screen of the foreground window, with that screen's DPI) and the toast (on a worker thread; tagged, and removed
   from the screen and the notification center when the window closes, unless no window could be shown);
   `op.exe` with the caller's stdin and stdout, its stderr copied through while the tail is kept for `denied` and
   `timeout`. A desktop `op inject` without `-i` reads its template from stdin before the lock (when stdin is not a
   console), and `op.exe` gets the same bytes; so do `op item create` / `op item edit` from a pipe or a file, and an
   empty one gives `op.exe` `NUL` instead (an empty template can only fail). Their template goes without a leading
   UTF-8 byte order mark (`stdin::without_bom`), which Windows PowerShell 5.1 puts in front of what it pipes when the
   console's input code page is UTF-8. The PowerShell entry does the same: `op-reason.ps1` makes `[Console]::InputEncoding`
   UTF-8 without a mark while it pipes to the launcher, and through `op-reason.cmd` it reads the template itself and
   writes it, without the mark, to the launcher's stdin (only the mark: payload `stdin: "null"`). `op.exe` runs in a kill-on-close Job Object (created suspended, put in
   the job, resumed): if the exe dies, `op.exe` ends too; when `op.exe` ends by itself the flag is cleared.
7. **Close** the session (`whoami --format json`, then `signout --all` when signed in; not for service calls; the
   account ID and host of a whoami that succeeded go to `account.json`), **end** record, remove `holder.json`, release
   the mutex and exit with `op`'s code. Ctrl+C: `interrupted`, 130; the console closed: 129.

The window and toast texts are a Rust copy of the launcher's table (`crates/op-reason-win/src/ui.rs`). A test reads
`Get-Texts` out of `launcher.ps1` and fails when the two differ: change both together. The window of `op-reason.exe`
draws a view built next to those lines (`look.rs`: the parts top to bottom, the colored words of the command, the
switch's pill), with a few words of its own (`Words` in `ui.rs`: the subtitle, the band), in the palette of Windows' app
mode (`theme.rs`; `win/theme.rs` reads `AppsUseLightTheme` and sets the frame: no caption text, the caption in the
background color, dark in the dark mode, rounded corners;
[2026-11-26-modern-window-design.md](../superpowers/specs/2026-11-26-modern-window-design.md)). The launcher's WPF
window keeps its plain look.

## One call from WSL in op-reason.exe (the runner face)

`op-reason.exe --run` follows the runner contract below, as the launcher does:

1. Read `OPREASON_PAYLOAD` and, before anything else, write the status file: `{"started":false,"error":"","runner":"exe"}`.
   When it cannot be written: one stderr line, exit 1, nothing started (the WSL executable may then start the
   launcher).
2. Check the payload (`v` 1, a known mode, base64 arguments; an error in the status and exit 1) and `op` (exit 127).
3. Take `Local\op-reason` unless `lock` is `skipped`, waiting up to `lockWait` seconds (after a second it says once on
   stderr that it waits); `holder.json` while it holds it; a time-out writes `lock-timeout` and exits 75.
4. `desktop`: the window (with the herdr line, the notes and the references of the facts) and the toast; `op.exe` in
   the Job Object with the exe's stdin (`NUL` with `stdin: null`), stdout and stderr (or a scanned stderr with
   `stderr: scan`); `whoami --format
   json` (its account goes to `account.json`) and `signout --all` unless `lock` is `skipped`. `help` and `service`:
   `op.exe` without a window. `notify`: the toast only.
5. Release the mutex, write the whole status (with `runner: "exe"` and `ui`), exit with `op`'s code. No log record:
   the WSL executable writes them.

## One call through the PowerShell entry (fallback)

1. **Arguments**: from PowerShell, PowerShell's arguments (`'--'` must be quoted); through `op-reason.cmd`, the entry
   splits the process command line itself (empty arguments and `--` survive).
2. **Plan** with the same rules as the core (the call table runs against both).
3. **Collect** the caller (Claude Code from `CLAUDECODE`/`CLAUDE_CODE_SESSION_ID`/`CLAUDE_PID`, Windows Terminal from
   `WT_SESSION`, the process chain, herdr), the place from git files, and log to `%LOCALAPPDATA%\op-reason\log.jsonl`
   (the same records; appends lock `log.lock`).
4. **Launcher**: a fresh `powershell.exe -File launcher.ps1` with the payload (`lock: held`, `lockWait` =
   `OPREASON_LOCK_WAIT`, `stderr: scan`). The launcher takes `Local\op-reason`, writes `holder.json`, relays `op.exe`'s
   stderr and reports a denial or timeout in `stderrMatch`. From PowerShell the launcher runs as a native command (output
   can be captured); through the shim it inherits the handles (binary-safe).
5. **Result** and **end** record; the entry puts its environment changes and the console encoding back, and exits with
   `op`'s code (75 and an `end` with `lock-timeout` when the mutex wait runs out).

There is no shared-approval watchdog on Windows (no shared parent process).

## A batch (op-reason --batch)

Several calls under one approval
([2026-12-06-batch-approval-design.md](../superpowers/specs/2026-12-06-batch-approval-design.md)). The file (or stdin
with `-`) is JSON: a `reason`, and `calls` (1 to 10), each with `args` and an optional `reason` of its own
(`crates/op-reason-core/src/batch.rs` reads and checks it; a file it refuses is one `refused` record with why
`bad-batch`).

1. **One process runs it.** `op-reason.exe` (the entry face for `op-reason --batch` on Windows, the runner face for a
   payload of mode `batch` from WSL) takes `Local\op-reason` once and writes `holder.json` (the batch's reason, the first
   command and "(+N)").
2. **One window** lists the calls (`look::Steps`, built by `ui::build_batch`, drawn by `win/window.rs` in the place of
   the command section; when any call needs metadata resolution first, the pre-stage window runs and signs out before
   this window opens): per call a badge with its number or state, a pill for what it does (`batch::effect`: deletes,
   changes, or nothing for a read), its own reason, its command in a box, and its target item or `op://` reference
   links directly below the box. One notification goes with it.
3. **The calls in order** (`win/batch.rs`, `run_steps`): before each, a header `==> [n/N] <command> <==` on stdout;
   then `op.exe` with `NUL` as stdin, the caller's stdout, and its stderr relayed and scanned for a denial or a time-out.
   The first `op.exe` brings 1Password's prompt; the later ones run under the approval bound to this process. The batch
   stops at the first call that fails.
4. **One sign-out**, after the last call that ran, by a guard (`crate::signout::SignOut`) that also signs out when it is
   dropped while a panic unwinds; the console's close hook signs out too.
5. **The exit code** is 0, the code of the call that failed, or 130 after Ctrl+C; a last line on stderr says what ran.

From WSL, the WSL executable reads the batch, takes the flock, runs the watchdog, and starts `op-reason.exe --run` once
(never the launcher: a batch refuses `OPREASON_RUNNER=launcher` and the fallback with `no-exe`). The runner writes the
status as each call starts and ends; the WSL executable writes the records from it, also when a signal stops it. On
Windows, the entry face writes them itself: a call's `start` when it starts, every `end` after the sign-out. Each call
has its own id, `<batch id>-<n>`, and `start` has `batch`; a call not run is `refused` with why `batch-stopped` (or
`interrupted`).

## A pre-approval (op-reason --pre-approve)

Calls approved ahead ([2026-12-06-batch-approval-design.md](../superpowers/specs/2026-12-06-batch-approval-design.md)
§4). The file is a batch's with `minutes` (1 to 10); `crates/op-reason-core/src/hold.rs` reads it (two calls or more,
data commands only, one account), says who calls, decides what counts as the same call (`Book::decide`) and frames the
wire to the holder.

1. **The declaring call** (the entry face, or `op-reason.exe --run` with a payload of mode `pre-approve`: its calls,
   `who`, and `hold` with the end and the WSL state directory) takes `Local\op-reason`, ends a living pre-approval,
   and starts `op-reason.exe --hold` with its plan in `OPREASON_HOLD` (`DETACHED_PROCESS`, `CREATE_NEW_PROCESS_GROUP`,
   `CREATE_BREAKAWAY_FROM_JOB` where the job allows it; no inherited handle; a process security descriptor that lets
   no other process start a child of it, create a thread in it, write its memory or duplicate its handles;
   `win/hold.rs`). It connects to the holder's pipe (a random name
   after `\\.\pipe\op-reason-hold-`, the first instance, a DACL for the current user, remote clients refused),
   checks the server's PID, sends `first`, and relays the frames of the first call's output.
2. **The holder** runs the first call: its window (every call, the end, the other `op.exe` processes) and, only once it
   is up, `op.exe` with `NUL` as stdin and its output through pipes (in a kill-on-close job), then `whoami`: with a
   session before the end, it writes
   `%LOCALAPPDATA%\op-reason\hold.json` (PID, creation time, pipe, id, end) and shows the window that stays (the calls'
   states, the countdown, **End now** as its Deny button, no band).
3. **A later desktop call** (both faces) takes the lock and asks the holder (`win/hold.rs`, `try_pass`) with its `who`,
   directory, arguments, reason and command. The holder decides and takes the call under one lock of its state (a
   request waits while another call runs in it). A declared call runs in the holder and its output comes back framed
   (Ctrl+C stops relaying it, and the holder stops `op.exe`); its status (runner face) or its `end` (entry face) says
   `hold` with `passed`. Anything else, or a call that would read data from its caller's stdin, makes the holder sign
   out before it answers, and the call runs as before. A `hold.json` whose holder is gone: `signout --all` (the file
   stays when that fails), then as before.
4. **The end** (`finish`): once, from any of the holder's threads: `signout --all` once (with the lock taken first
   unless the asking call holds it; a call that asks while the end waits for the lock gets the sign-out first), the
   `pre-approval` record with `what: end` into the declaring side's log directory (from WSL, the state directory through
   `\\wsl.localhost\…`), `hold.json` removed when the sign-out succeeded; the holder exits when every connection has
   written its last frame.

`op-reason --pre-approve end` sends `end` (from WSL, through `op-reason.exe --pre-approve end`). The WSL executable
writes the first call's records (its `end.hold`) and the `pre-approval` start record from the status's `hold`, and a
pass's `end` (`result: passed`) from a desktop call's status.

## Target items, references, and two-stage metadata lookup

Desktop calls show clickable links to the 1Password items they target or read in the approval window
([2026-11-17-refs-in-window-design.md](../superpowers/specs/2026-11-17-refs-in-window-design.md) and
[2027-01-01-item-links-design.md](../superpowers/specs/2027-01-01-item-links-design.md)):

- **Target items (`crates/op-reason-core/src/targets.rs`, `windows/op-reason.ps1`, `tests/cases/targets.json`)**:
  extracted from `op item` (`items`) `get | edit | delete | move | share` (`--current-vault` as the source vault of
  `move`, `--vault` otherwise) and `op document` (`documents`) `get | edit | delete`. Calls that create or list items,
  read a piped template on stdin (or pass `-`), target an `http(s)://` share link, or pass extra invalid positional
  arguments produce no target.
- **`op://` references (`crates/op-reason-core/src/refs.rs`, `tests/cases/refs.json`)**: collected from arguments before
  `--` that start with `op://`, the template of `op inject` (`-i` file, else stdin in WSL and `op-reason.exe` when not a
  terminal), and the `--env-file`s of `op run` (first 8 MiB of each file). References containing `$` variables stay
  plain unlinked text and never trigger metadata lookup.
- **Window placement**: on a single call, "Target item" / 「対象の項目」 sits under the command box, above "References
  to read (N, from …)" / 「読む参照 (N 件・… から)」 (at most 8 items/candidates, then "and N more"). In `--batch` and
  `--pre-approve` (both the first-call window and the holder's remaining-calls window), each step's target item or
  reference links sit directly below that step's command box (`look::Step.links`). Every link uses
  `onepassword://view-item?a=<account>&v=<vault>&i=<item>` after strict ID validation (`account`: 26 ASCII alphanumeric
  chars; `vault` and `item`: 26 lowercase `[a-z0-9]` chars) and opens without activating op-reason's window.
- **Fast path vs. two-stage metadata lookup (`crates/op-reason-win/src/resolve.rs`, `win/resolve.rs`)**:
  - When all targets and non-variable `op://` references already carry 26-char vault and item IDs and `account.json`
    resolves the account, **zero extra commands run** (one approval total, in both `op-reason.exe` and `launcher.ps1`).
  - Otherwise, `op-reason.exe` (single desktop calls that did not pass in a holder and do not have `lock: skipped`,
    batches, and declaring `--pre-approve` calls) runs a read-only pre-stage before the main phase: minimal coalesced
    `op item list [--vault <v>] [--account <a>] --include-archive --format json` calls (or
    `op account get [--account <a>] --format json` when only the account ID is missing), shown in a dedicated
    teal-styled pre-stage window (`Icon::Lookup`, `AUTO` / `自動前段` badge, top calm banner, and subdued
    `Triggered by (not run yet)` card; retreating to `SLATE_*` when `colors.normal.preset` is `teal`).
  - **Session isolation gate**: right after the lookup queries, `op-reason.exe` records learned `(id, host)` pairs via
    `op whoami [--account <a>] --format json` into `account.json`, then **unconditionally runs `op signout --all`**
    (also covered by `SignOut` drop guard) and refuses to start the main `op.exe` or `op-reason.exe --hold` unless
    every query exited 0 and `signout --all` returned `"ok"`. `0` matches annotate the target as `not found` (no link),
    and duplicate titles annotate `N matches` with up to 8 candidate links; the main call still asks for its own
    approval. The PowerShell fallback (`launcher.ps1`) does not run the pre-stage; it links ID-complete targets when
    `account.json` matches and shows the hint line before `account.json` exists.
- **Account copy**: `%LOCALAPPDATA%\op-reason\account.json` (`{"v":1,"accounts":[{"id":…,"host":…}]}`, the last one seen
  first, at most 5), written after `whoami --format json` (and `account get --format json` in the pre-stage): its
  `account_uuid` and the host of its `url`, nothing else. The call's `--account` chooses among them (ID, host, or the
  host's first label); without it, the first.

## The SSH relay (op-reason.exe --ssh-agent)

A resident process in front of the 1Password SSH agent
([2026-11-17-ssh-relay-design.md](../superpowers/specs/2026-11-17-ssh-relay-design.md)). It serves the agent protocol on
its own pipe (default `\\.\pipe\op-reason-ssh-agent`: created with `FILE_FLAG_FIRST_PIPE_INSTANCE`, a DACL for the
current user only, `PIPE_REJECT_REMOTE_CLIENTS`, unlimited instances) and passes every message on unchanged to the
1Password agent (`--upstream`, default `\\.\pipe\openssh-ssh-agent`), over one upstream connection per client
connection, opened at the first message. Messages are framed by a 32-bit length up to 256 KiB (a longer one closes the
connection). One relay per logon session (the mutex `Local\op-reason-ssh-relay`); `--status` connects to the pipe and
names the server's process.

Threads: the main thread accepts connections; one thread per connection reads its requests in turn; the thread whose
turn it is shows the window; one forgets decisions once a minute; one watches the relay's parent process (when it has
ended, 1Password most likely takes the relay itself for the application that asks; a toast and a `ssh-relay` record say
so); one waits for Ctrl+C while a console is attached (a console that Windows made for the relay alone, on Windows
before 11 24H2, it lets go of with `FreeConsole`; its `start` record names the console it had: `console: none`, `own` or
`shared`); one
looks once a second at the step a window's thread waits in (making the window, showing it, drawing it, `holder.json`,
the notification: process-wide atomics of `src/win/window.rs`) and records `window-stuck` with the step when one has
lasted five seconds, and `window-unstuck` when it ends (`src/relay_watch.rs` decides); one serves the control pipe
(`win/relay/ctl.rs`, below), with a thread per request; and, from the first signature
that passes without a window, one owns the toasts' window
([2026-11-18-pass-toasts-design.md](../superpowers/specs/2026-11-18-pass-toasts-design.md)). At start the relay also
reads its ancestors (PID, creation time, name), to tell whether the window in front belongs to the program that
started it. The relay's windows draw into their device context with Direct2D's software renderer (a DC render target:
no GPU, no swap chain, no wait for the display's refresh); the windows of `op` calls keep Direct2D's default
([2026-11-22-front-after-allow-design.md](../superpowers/specs/2026-11-22-front-after-allow-design.md) §12).

### One request

1. **Read** the message. `session-bind@openssh.com` is read (the host key's fingerprint; with the forwarding flag set,
   the connection carries forwarded requests: the first such bind is the remote host, a later bind without the flag the
   remote client's destination). The answers to the key list are read for the keys' comments. Anything but a sign
   request is passed on; when 1Password takes more than a second, the window without buttons comes (1Password may be
   asking to unlock).
2. **Who asks** (once per connection): the client's PID (`GetNamedPipeClientProcessId`), its chain from one Toolhelp
   snapshot (a parent created after its child ends the chain), each process's command line
   (`ProcessCommandLineInformation`), and the client's environment and directory (from its PEB). The root by the rules
   of `tests/cases/roots.json`: a `claude.exe` ancestor's child; else an interactive shell's child (a shell whose
   arguments run no command and no script; this rule also gives the shell, for the terminal answer); else, when the
   client's parent is a launcher (`explorer.exe`, `sihost.exe`, `StartMenuExperienceHost.exe`, `userinit.exe`,
   `winlogon.exe`, `wininit.exe`, `services.exe`, `svchost.exe`, `taskhostw.exe`), the client itself (rule `client`: an
   app that speaks to the agent itself, started from the Start menu); else the client's parent. The facts that `op-reason-ssh` puts first on `ssh.exe`'s command line (`-o#OPREASON_SSH_CALL=<base64>`,
   which OpenSSH skips as a comment) are taken off the arguments of the client and of the processes above it before
   anything reads or shows them. A client
   whose parent is `wsl.exe`, `wslhost.exe` or `C:\Windows\System32\bash.exe` is a WSL call: its root, caller, place and
   reason come from those facts, else from `OPREASON_SSH_CALL` in its environment (an older `op-reason-ssh`), or it has
   none (each signature a call of its own). Windows clients give their reason in `OPREASON_SSH_REASON`. A root or shell
   whose start time cannot be read is not remembered. The terminal answer is offered only for a root among `ssh`, `scp`,
   `sftp`, `rsync`, `git`, `ssh-keygen`, `ssh-add`, `sshfs`, `mosh`, `ansible*` and `op-reason-ssh`, under a shell whose
   command line could be read. No 1Password agent: the request fails at once (`no-upstream`).
3. **per-call**: the mark is the root (scope, PID, start time), the key's fingerprint and the reason (a forwarded
   request, one without a root, and one from an `ssh.exe` connection that signs before any `session-bind@openssh.com`
   (OpenSSH before 8.9: rule `unbound`) are each a call of their own). A request of a call whose request is in its
   window or with 1Password follows it; an answer in the book passes or fails the request at once: the call's, else
   the one for its client process (Allow this ssh, for a call of Claude Code's PowerShell tool: the client's PID and
   start time, until it ends), else, for a person's command, the terminal's
   ([2026-11-27-relay-process-tree-design.md](../superpowers/specs/2026-11-27-relay-process-tree-design.md)). One that passes and that 1Password signs (without the window without buttons on the way)
   gets a toast at the top left of the screen of the foreground window: a layered, click-through window that never takes
   the focus, one card per call (×N, the last destination) at 90% opacity, three at most and `+N` under them for the
   cards pushed out, each gone four seconds after its call's last signature (`crates/op-reason-win/src/pass_toast.rs`
   decides the cards, `src/win/pass_window.rs` draws them, each card in a Direct2D layer at its opacity). Otherwise the
   request joins the queue, first come first asked. On its turn the thread takes `Local\op-reason` (up to
   `OPREASON_LOCK_WAIT` seconds; `lock-timeout`), writes `holder.json`, shows the window with its buttons, the bar of
   the seconds left to answer and the toast, and keeps the count of waiting calls current. The window shows the call's
   process tree from the chain (`win/relay/conn.rs` hands the caller above the root, the processes between and the
   client; for a WSL call what `op-reason-ssh`'s facts carry, then a row for the unseen processes on Linux;
   `relay_ui::tree_view` makes the rows and `look::between` folds more than four between), with the box on the row of
   the process whose words it shows: the root's command under the root's row, with the wrappers of a shell and of
   Claude Code's Bash tool taken off when they match exactly (from the record's line of up to 1000 characters;
   `look::root_command`), or, for the launcher of Claude Code's PowerShell tool, which carries no command, the ssh
   command under the client's row (told in `win/relay/conn.rs` from the root's own arguments, for a call of Claude Code:
   `look::claude_powershell`). Frames on the tree show what each button covers, and the window says how long an answer
   lasts with its name; on a screen too short for the tree, the window shows the command section as before it. For the PowerShell tool the window asks for this ssh: Allow this ssh, Allow this call, Deny.
   The relay also hands the window the root's and the client's command lines in full, masked as the box's line
   (`cmdline::masked`) and made visible with the other facts (`relay_ui::Facts::shown`), up to 32,000 characters
   (`relay_ui::Line`: from the chain, or from the facts of a WSL call with its `cmd_chars`); under a line it shows in part
   (the box at 200 characters of the line or the record's 1000 that a wrapper is read from, the ssh command at 300, a box
   cut to fit the screen) a row gives the line's length and a button that opens the line in the full-text window
   (`look::Whole` builds its text when the button is pressed; `win/whole.rs`: a read-only edit control in a window that
   the approval window owns, opened without activation at its left; an answer and the approval window's end close it,
   and the approval window's buttons arm again for 400 ms after it closes; only the window that asks has the button,
   the windows while 1Password asks give the length alone;
   [2026-12-06-relay-full-command-design.md](../superpowers/specs/2026-12-06-relay-full-command-design.md)). The toast (the Windows notification) is removed when the window closes, except after a time-out
   (`timeout`), which leaves it. A click (press and release on a button) is remembered for the call (Allow this
   terminal: also for the shell and the key; Allow this ssh: for the client process only); after Allow the window drops its buttons ("1Password is asking", with a
   band that says where 1Password keeps a prompt it did not show) until 1Password answers, then closes, and the lock and
   the turn pass on. Right after a click that allows, the window comes to the front (`SetForegroundWindow`: the click
   was the last input, so Windows lets the relay set the foreground window), unless the window in front belongs to one
   of the relay's ancestors other than `explorer.exe` (the terminal program a relay started in one runs under, which
   1Password takes for the application); then the relay lets the process that serves 1Password's pipe
   (`GetNamedPipeServerProcessId`) set the foreground window (`AllowSetForegroundWindow`), and sends the request. From
   that moment the window watches for 1Password's prompt every 100 ms (`win/prompt.rs` looks at the window in front and
   the windows of 1Password's processes that a person can see, `relay_prompt.rs` decides;
   [2026-11-26-prompt-guide-design.md](../superpowers/specs/2026-11-26-prompt-guide-design.md)): a window of 1Password
   (the pipe's server or `1Password.exe`) or of Windows Hello in front, or a new window of 1Password, is the prompt
   ("Approve in 1Password's window"); none within two seconds lights the window up (a border and, on Windows 11, the
   frame's border in the caution color), counts down about 60 seconds, and shows a click-through pointer next to the
   notification area at the 1Password icon (`win/tray_hint.rs`), until the prompt comes or the request ends. When the
   window closes, it gives the front back to the window that had it, if it still has the front or no window has it
   ([2026-11-22-front-after-allow-design.md](../superpowers/specs/2026-11-22-front-after-allow-design.md);
   `src/relay_front.rs` decides, `src/win/window.rs` comes forward and gives back). No click within `--answer-wait`
   (`timeout`) and the close button (`dismissed`) fail the request and the requests that followed it, without
   remembering; a client gone with no request of its call waiting (`gone`) closes the window. Buttons take a press only
   400 ms after they appear, and the window captures the mouse from a press on a button until its release.
4. **show-only**: every signature waits for its turn and the lock, shows the window without buttons, goes to 1Password
   and closes the window with the answer. A signature that passes in under half a second gets a toast once per run, and
   a `no-prompt` record (1Password most likely did not ask).
5. **Answer** the client with 1Password's reply (or `SSH_AGENT_FAILURE`), and **record** the signature. A request that
   1Password closes without an answer, or does not answer within 300 seconds, is `no-answer` (a toast once per run says
   where 1Password keeps a prompt it did not show). A connection to 1Password that has closed since is opened again
   once before a request is sent; it identifies the relay's user to 1Password's pipe but does not let the server act as
   it (`SECURITY_IDENTIFICATION`). Four instances of the relay's pipe wait for clients at once.

Decisions live in memory only: forgotten when a Windows root ends (checked on lookup and once a minute), after the time
limit (`--time-limit`, default 60 minutes; WSL roots only time out), or when the relay exits.

### Records

`%LOCALAPPDATA%\op-reason\ssh-log.jsonl`, one JSON object per line, rotated at 4 MiB (`ssh-log.1.jsonl`,
`ssh-log.2.jsonl`), appends taking `ssh-log.lock`. Never the data to sign or a signature. `op-reason.exe --log` merges
them with `log.jsonl` by time, one line each; a request that an earlier answer covered shows the caller and reason of
the record with that answer.

| `event` | Fields |
| --- | --- |
| `ssh-sign` | `v`, `id`, `time`, `epoch`, `mode` (`per-call`, `show-only`), `result` (`allowed`, `passed`, `denied`, `timeout`, `dismissed`, `gone`, `signed`, `failed` (1Password refused), `no-answer`, `no-upstream`, `lock-timeout`, `no-window`, `malformed`), `seconds` (to a tenth), `answer` (`allow`, `allow-ssh`, `allow-terminal`, `deny`), `decision` (the `id` of the record whose answer covered it; then the call's facts are there), `by` (with `decision`: that record's answer), `call` (`rule`: `claude`, `shell`, `client`, `parent`, `alone`, `unbound`; `root` and `shell`: `pid`, `start`, `name`, `cmd`; `distro`), `caller` (as in `start`; `type` also `program`), `session`, `reason` (≤ 500), `reason_source` (where the reason came from, `OPREASON_SSH_REASON_SOURCE`: `bash-description`, `powershell-description`; only with a reason that carried one), `client` (`pid`, `exe`, `cmd` masked, ≤ 1000), `key` (`fp`, `comment`, `type`), `purpose` (`kind`: `userauth` with `user`, `sshsig` with `namespace`, `other`), `host` (`name` from the command line, `fp`, and `onward` for a forwarded connection), `forwarded`, `prompt` (after a click that allows: `front`, whether the window came to the front; `seen`, the seconds to 1Password's prompt or null; `hint`, the seconds to the guide (the window lit up, and the pointer at the tray) or null) |
| `ssh-relay` | `v`, `id`, `time`, `epoch`, `what` (`start`, `exit`, `no-prompt`, `no-parent`, `parent-ended`, `window-stuck`, `window-unstuck`), `mode`, `pipe`, `upstream`, `limit` (seconds), `pid`, `parent`, `detail` (`start`: the console it had, `console: none`, `console: own` or `console: shared`; `window-stuck`: the step its thread waits in, one of `factories`, `layout`, `create`, `show`, `target`, `draw`, `holder`, `toast`; `window-unstuck`: `after <seconds> s`) |

Command lines are masked with the rules of `op` calls, without the rule for what follows `--`, and inside every argument
that holds blanks (a shell's `-c` string, `eval`'s words, a remote command, `cmd /c`, `pwsh -Command`) word by word as a
POSIX shell splits it, however deep the lines are wrapped (`ssh::shell`); text that is not known to be a command line is
split at spaces only. Only the values change, and a value covers the words glued to it; a value whose characters the
quoting splits puts its word in single quotes again; a line whose quote does not close is masked from the first word
that could hold a value to its end; an assignment that holds blanks is masked whole unless it stands in a command line
(after a shell's `-c`, `eval`, ssh's destination, `cmd /c`, `pwsh -Command`). What the earlier masking (each piece
between spaces) hid is masked as well
([design](../superpowers/specs/2026-12-06-shown-text-and-ssh-facts-design.md) §3).

The window, its toasts and notifications, and the records show the characters that change the direction of text or are
not drawn as their code points (`<U+202E>`): the facts are made visible before any text is built
(`relay_ui::Facts::shown`, and the facts of a WSL call when they are decoded), and the command lines and reasons are
built that way (§2 of the same design).

### op-reason-ssh (WSL)

The WSL executable under the name `op-reason-ssh` walks `/proc` from itself (stat and cmdline; a parent that started
after its child ends the chain), applies the same rules to find the root (`claude`, an interactive shell, itself when
its parent is `systemd` or `init`, the parent), collects the caller as the wrapper does (Claude Code,
`CLAUDE_CODE_SESSION_ID`, herdr's workspace with its label within a second, the place), `WSL_DISTRO_NAME`, `OPREASON_SSH_REASON` (a `pct:` value decoded, then normalized) and, with a
reason, `OPREASON_SSH_REASON_SOURCE` (as `reason_source`, at most 50 characters), and puts them first on `ssh.exe`'s
command line as `-o#OPREASON_SSH_CALL=<base64 of the ASCII JSON>`, an option that every OpenSSH skips as a comment
(the JSON is at most 24,000 characters, and short enough that the command line stays within 32,000: the root's masked
command line whole as far as it fits, with its length `cmd_chars`; then the command lines, the reason and the directory
are cut shorter until it fits; with no room at all it is left out; version 1). Then it `exec`s `ssh.exe`
(`OPREASON_SSH_EXE`, else `ssh.exe` in `PATH`) with the arguments after it and the streams unchanged, without
`OPREASON_SSH_CALL`, `OPREASON_SSH_REASON` and `OPREASON_SSH_REASON_SOURCE` in its environment and with `WSLENV`
without its `OPREASON_…` items: an ssh configuration's `SendEnv` sends the environment's variables that it names to the
server, and nothing on the command line can take a name out of a pattern such as `*`
([design](../superpowers/specs/2026-12-06-shown-text-and-ssh-facts-design.md) §4). When `/proc` cannot be read it runs
`ssh.exe` without the facts; no `ssh.exe`: 127.

### The coding agents' hook (op-reason --hook claude|codex|agy)

A hook that a coding agent runs before each shell command, in the WSL executable and in `op-reason.exe` (the same core
function, `hook::run`; [2026-12-06-ssh-reason-hook-design.md](../superpowers/specs/2026-12-06-ssh-reason-hook-design.md)):
`PreToolUse` of Claude Code's Bash and PowerShell tools (`claude`), of Codex CLI's shell tool (`codex`, `tool_name`
`Bash`) and of Antigravity CLI's `run_command` (`agy`). `hook::answer` reads each agent's JSON and writes its answer in
that agent's form; the rules are the same for all (`hook::rewrite`). Codex's calls have no description, so step 3 only
passes a reason on there; for Codex and agy the dialect follows the platform (PowerShell on Windows).
It reads the call (JSON, at most 4 MiB) on stdin and `hook.json` (`OPREASON_HOOK_CONFIG`, else
`${XDG_CONFIG_HOME:-~/.config}/op-reason/hook.json` or `%LOCALAPPDATA%\op-reason\hook.json`; missing: the defaults), and:

1. leaves the call as it is (prints nothing; agy: `{"decision":"allow"}`, which approves nothing there) for another
   event or tool, Claude Code's `plan` and `dontAsk` permission modes, and input it cannot read;
   on Windows (`op-reason.exe`), where `op` is the 1Password CLI itself, it denies a command that runs it directly
   (`detect::find_op`: `op`, `op.exe` or its full path through the same wrappers and `-c` strings, not into a `forward`
   tool's command; not `op` alone nor the help and version calls of `args::is_help`), unless `hook.json` says
   `"deny-op": false`;
2. parses the command with its dialect's lexer (`hook/sh.rs`, `hook/ps.rs`: simple commands, each word with its value,
   whether it is literal and its byte span) and looks through leading assignments, wrappers, environment runners,
   literal `-c` strings and the command after `--` of a `forward` tool for a program that visibly signs
   (`hook/detect.rs`); without `OPREASON_SSH_REASON` in the command, that denies the call (`permissionDecision: deny`,
   with how to give a reason in that shell). A git command that runs as git itself is left out when `hook/git.rs`
   shows it stays off SSH: `git config --get-regexp` in the call's `cwd` (after `-C` and earlier `cd`s, with the
   command's `-c`) gives the remotes, `insteadOf` and `pushInsteadOf`, and every URL the command may reach, rewritten,
   uses no SSH (design §5.5);
3. otherwise writes the changed command (Claude Code: `updatedInput` with every field of the call, without a permission
   decision; Codex: `permissionDecision: allow` with `updatedInput.command` alone; agy: `overwrite.CommandLine` with
   `decision: allow`; in Codex and agy that `allow` approves nothing) when
   it fills the reason from the description (`export OPREASON_SSH_REASON='…' OPREASON_SSH_REASON_SOURCE=bash-description;`
   or `$env:` assignments in front; quoted for that shell) or adds the reason to the command of a `forward` tool (its
   `env` arguments right after its `command` words). That reason is the description, or a literal string the command
   assigns (in front of the tool, or earlier), written as `pct:` and percent-encoded UTF-8: only characters that no
   shell reads as more than text go into the command, so that a place the lexer misjudged gets text, never code. A
   reason that is not a literal is not passed on.
4. for detected credential commands (`detect::find_cred`: `aws`, `gcloud`, `terraform`, `tofu`, `terragrunt`,
   `op-reason-cred`, plus `cred-commands` in `hook.json`, through the same wrappers, `-c` strings and `forward`
   tools), when `cred-reason` is enabled (default `true`), `OPREASON_CRED_REASON` is not already mentioned, and a
   description or summary is available, it also prepends `OPREASON_CRED_REASON` (`pct:` percent-encoded UTF-8) and
   `OPREASON_CRED_REASON_SOURCE` (and forwards them through `forward` tools). Credential reason injection never denies
   a command.

A command that the lexer cannot follow is not denied and gets no `forward` arguments; the reason in front still
applies. The hook exits 0, or 1 for a wrong option (never 2). The relay shows `reason_source` in the label above the
reason (`relay_ui.rs`) and records it; `op-reason-log` starts such a reason with "(description)".

## Language

English by default. The language chosen in the window of `op-reason.exe` comes first, then `OPREASON_LANG`; `LANG`
and the Windows display language do not count
([2026-11-15-language-toggle-design.md](../superpowers/specs/2026-11-15-language-toggle-design.md)).

- The window's switch (`English | 日本語`, at the right of the footer) lays the window out again in the other language
  and writes `%LOCALAPPDATA%\op-reason\settings.json` (`{"v":1,"lang":"en"|"ja"}`, through a temporary file). The
  window stays inactive: the 1Password prompt keeps the focus.
- `op-reason.exe` (both faces), the launcher and the PowerShell entry read it; a missing or broken file means nothing
  is chosen. The runners prefer it over the payload's `lang`, and write what it holds into the status as `chosenLang`.
- The WSL executable cannot read `%LOCALAPPDATA%`: it keeps a copy, `<state>/lang.json`, from each status's
  `chosenLang` (written for `en`/`ja`, removed for null, untouched when missing), and uses it before `OPREASON_LANG`
  for its messages, the payload's `lang` and `op-reason-log`.
- A call keeps the language it started with for its own messages; a click takes effect in the window at once and in
  every later call.

## Settings

`op-reason --settings` ([2026-11-23-settings-design.md](../superpowers/specs/2026-11-23-settings-design.md)) reads and
changes op-reason's settings through one layer:

- `op_reason_core::settings` holds the list of settings, their values, `settings.json` (edited with other fields kept),
  op-reason's task (its XML and the shape a task read back must have), the skill's mark, local places and the shell
  script for WSL distributions, the command line's words, texts and JSON, the `settings` record, and the decisions
  (`engine`: `list`, `get`, `check`, `set`, the relay's words) and companion credential extension discovery (`extension`:
  `extension.cred`, looking up `op-reason-cred` in absolute `PATH` entries or Windows' default install directory)
  over a `System` trait. Tests run the engine on a fake system.
- `op-reason.exe` implements `System` (`crates/op-reason-win/src/win/settings/`): Task Scheduler's COM API for
  `\op-reason-ssh-relay-<SID>`, the relay's pipe, `relay.json` and its stop event `Local\op-reason-ssh-relay-stop-<pid>`,
  op-reason's lock `Local\op-reason` for stops and restarts, `wsl.exe` for the distributions, and `Local\op-reason-settings`
  around writes of `settings.json`.
- The relay reads `relay.*` of `settings.json` before its options, writes `relay.json` at start, and on its stop event
  fails new requests, waits up to 25 seconds for the ones in progress, records `stop` and exits.
- The WSL executable passes `--settings` on to `op-reason.exe --settings`; the PowerShell entry refuses it.
- Without more words (and on a double click of `op-reason.exe`), `op-reason.exe --settings` starts
  `op-reason.exe --settings window` without a console window (`CREATE_NO_WINDOW`; `wsl.exe` is started with
  `CREATE_NO_WINDOW` too) and returns. That process holds `Local\op-reason-settings-window`
  and shows the window of class `op-reason-settings` (`win/settings/window.rs`, its standard controls in `controls.rs`):
  a worker thread runs the engine for every control (`from: window`) and reads every setting again after each job; its
  texts and lines are portable (`settings_ui.rs`). The mode and the times go through `engine::write`, which leaves the
  relay alone; Apply restarts it. An **Extensions** section shows the `op-reason-cred` status and opens its install
  guide via `win::shell::open_https`.
- The relay shows an icon in the notification area (`win/relay/tray.rs`, loading the embedded application icon from
  `assets/icon.ico` via `win/icon.rs`; its texts and menu in `tray_ui.rs`): a hidden window of class `op-reason-ssh-relay-tray` that writers of `settings.json` tell with the
  registered message `op-reason-settings-changed`; its menu runs `op-reason.exe --settings …` with
  `OPREASON_SETTINGS_FROM=tray` (`from: tray`), for the relay of op-reason's task with Explorer as the parent process
  (out of Task Scheduler's job). `start-menu` makes `op-reason.lnk` through `IShellLinkW`.
- The remembered answers ([2026-12-10-forget-answers-design.md](../superpowers/specs/2026-12-10-forget-answers-design.md)):
  the relay's `Book` (`op_reason_core::ssh::decide`) keeps, next to each answer, what the settings show of it (`About`:
  the key, the rule, the root, the client, the reason) and lists, forgets one by record ID or forgets all. The relay
  serves `\\.\pipe\op-reason-ssh-relay-ctl-<pid>` (`win/relay/ctl.rs`, the agent pipe's security; SSH never connects to
  it): one line of JSON each way per connection (`op_reason_core::ssh::ctl`: the requests `list` and `forget`, the
  replies, `serve` on a book), and an `ssh-forget` record per answer forgotten. The settings find the relay by the
  process that answers on the agent's pipe and check that the control pipe's server is that process
  (`win/settings/relayctl.rs::ctl`); `settings::answers` makes the request (`System::relay_ctl`) and the texts of
  `answers` and of the window's row of remembered answers, an owner-drawn combo box whose denials are drawn in red
  (`WM_DRAWITEM`).

## The runner contract

The entries that start a runner (the WSL executable and the PowerShell entry) and the runners (`op-reason.exe --run`
and the launcher) agree on the following. Changing any of it is a contract change: update every side,
`tests/e2e.test.sh`, `crates/op-reason-win/tests/exe.rs` and this page. The entry face of `op-reason.exe` starts no
runner, but it shares the lock and `holder.json`, the log and the window texts.

### Environment

| Variable | Content |
| --- | --- |
| `OPREASON_PAYLOAD` | the payload JSON, ASCII only (`\u` escapes); `op.exe` never gets it |
| `WSLENV` | WSL only: the caller's value plus `OPREASON_PAYLOAD`; service calls add `OP_SERVICE_ACCOUNT_TOKEN/w` or `OP_CONNECT_HOST/w:OP_CONNECT_TOKEN/w`, and `OP_BIOMETRIC_UNLOCK_ENABLED/w` (set to `false`) |

The runner's command line: `op-reason.exe --run` (one fixed argument), or `powershell.exe -NoProfile
-NonInteractive -ExecutionPolicy Bypass -OutputFormat Text -File <launcher.ps1>`.

### Payload

| Field | Values |
| --- | --- |
| `v` | `1` |
| `mode` | `desktop`, `help`, `service`, `notify`, `batch`, `pre-approve` |
| `op` | Windows path of `op.exe` |
| `args64` | `op`'s arguments, each UTF-8 then base64 |
| `status` | path for the status JSON |
| `lang` | `en`, `ja`: what the entry decided (the runner prefers the language chosen in the window) |
| `lock` | `held` (take the Windows mutex) or `skipped` (do not, and do not sign out) |
| `lockWait` | seconds to wait for the mutex |
| `stderr` | `inherit`, or `scan` (the runner relays `op.exe`'s stderr and reports `stderrMatch`; used by the Windows entry) |
| `facts` | desktop only: `time`, `caller` (`type`, `pid`, `session`, `detail`), `herdr` (`workspace`, `label`, `pane`) or null, `place` (`repo`, `branch`, `cwd`), `reason` (≤ 200 characters), `command` (masked, ≤ 300), `notes` (`shared-cleared`; `lock-skipped` with `holderReason`), `target` when the call targets an item or document (`kind` `item` or `document`, `item`, optional `vault` and `account`), `refs` when the call reads `op://` references (`total`; `from`: `kind` `args`, `file`, `stdin` or `env-file`, and `name` for files; `list`: the first 8, ≤ 200 characters each; `account`: the call's `--account`) |
| `notify` | notify only: `kind` (`shared-approval`), `when` (`start`, `end`), `cleared`, `time` |
| `who` | WSL desktop calls and pre-approvals: who calls (`claude:<pid>:<start>:<session>` or `parent:<pid>:<start>`), so that the runner can ask a holder |
| `hold` | pre-approve only: `until` (UNIX seconds), `logDir` (the WSL state directory as a Windows path), `caller`, `session` |
| `calls` | batch and pre-approve: per call `args64`, `reason` (its own or the batch's, ≤ 200), `own` (whether it gave its own), `command` (masked, ≤ 300), and optional `target` and `refs`; the batch's `facts` hold its reason, its first command and the references of every call; `stdin` is `null`, `stderr` `scan` |

The runner builds every text of the window and the toast from `facts` and `notify`, in the language chosen in the
window (`settings.json`) or else in `lang`.

### Status (written by the runner)

`started`, `exit`, `error` (`lock-timeout` when the mutex wait ran out), `window` and `toast` (`shown`, `skipped`,
`failed: …`), `others` (other `op.exe` seen), `signout` (`ok`, `not-signed-in`, `skipped`, `failed: …`), `lock` (`held`,
`skipped`, `timeout`; `failed` from `op-reason.exe` when the mutex cannot be used), `holder` (one line, on a timeout),
`stderrMatch` (`denied`, `timeout`; scan mode), `runner` (`exe` from `op-reason.exe`; the launcher writes none), `ui`
(the texts it built; `target` and `refs` with `head`, `items` (`text`, `linked`), `more` and `hint` when the window
shows a target item or lists references; `steps` for a batch, with per-step `links`), `calls` (a batch: per call `started`, `exit`, `start`, `end` (epoch seconds) and
`stderrMatch`, written as each call starts and ends), `hold` (a pre-approval's first call, or a call that a holder ran:
`id`, `n`, `of`, `reason`, `passed`, `held`, `until`, `left`, `why`), `resolve` (when the pre-stage metadata lookup
ran: `start`, `end`, `commands`, `result`, `exit`, `window`, `toast`, `others`, `signout`, `matched`, `missing`,
`ambiguous`), `chosenLang` (`en`, `ja`, or null: what `settings.json` holds when the status is written; missing
when the runner cannot tell). `op-reason.exe` writes the status twice: at once, and at the end. The runner exits with `op`'s
code, 127 when `op.exe` is missing, 75 when the mutex wait runs out, 1 for other failures before `op.exe` starts, 0 for
`notify`.

### Lock

- WSL: flock on `<state>/lock`.
- Windows: the named mutex `Local\op-reason`, taken by the runner (desktop, help and service calls) unless `lock` is
  `skipped`, waiting up to `lockWait` seconds; `%LOCALAPPDATA%\op-reason\holder.json` names the holder (`time`,
  `caller`, `reason`, `command`, `pid`). A WSL call holds the flock and then the mutex; it passes what is left of its own
  wait as `lockWait`.
- `op-reason.exe` takes the same mutex around its whole call, before its `start` record, and writes `holder.json` the
  same way.

## Log

`${XDG_STATE_HOME:-~/.local/state}/op-reason/log.jsonl` on WSL (`%LOCALAPPDATA%\op-reason\log.jsonl` on Windows), one
JSON object per line, renamed to `log.1.jsonl` at 1 MiB. Appends take `log.lock`. Every record (`ssh-log.jsonl` and the
settings' too) writes C1 controls, U+2028, U+2029 and the characters that change the direction of text or are not drawn
as JSON escapes (`\u202e`, `log::line`, `ConvertTo-JsonLine` in the PowerShell entry): the value stays, the file shows
none of them. The reason and the command are stored as the window shows them, those characters as `<U+202E>`;
`op-reason --log` shows the others so too, and `--json` escapes them.

| `event` | Fields |
| --- | --- |
| `start` | `v`, `id`, `time`, `epoch`, `session`, `mode`, `kind` (`desktop`, `help`, `service-account`, `connect`), `lock` (`held`, `skipped`; `failed` from `op-reason.exe` when the mutex cannot be used), `caller` (`type`, `claude_pid`, `herdr`, `cwd`, `repo`, `branch`), `reason` (≤ 500), `args` (masked), `target` when the call targets a specific item or document (`kind`, `item`, optional `vault`), `refs` when the call reads `op://` references (`total`, `from`, `list`: all of them, up to 1000, ≤ 300 characters each), `batch` for a call of a batch (`id` of the batch, `n`, `of`, `reason` of the batch) |
| `end` | `v`, `id`, `time`, `epoch`, `session`, `result` (`approved`, `ok`, `denied`, `timeout`, `failed`, `launcher-failed` (the runner did not start `op.exe`), `interrupted`, `lock-timeout`), `exit`, `seconds`, `window`, `toast`, `others`, `signout`, `watch` (`start`, `end`: `none`, `cleared`, `error` or null); WSL calls add `runner` (`exe`, `launcher`) and, when `auto` fell back, `fallback` (`why`: `not-found`, `not-started`, `no-status`; `exit`: the exe's code or null) |
| `resolve` | `v`, `id`, `for` (the main call's or batch's `id`), `time`, `epoch`, `session`, `caller`, `reason`, `commands` (each masked metadata query), `result` (`approved`, `denied`, `timeout`, `failed`, `interrupted`), `exit`, `seconds`, `window`, `toast`, `others`, `signout`, `matched`, `missing`, `ambiguous`; shown in `op-reason-log` as `approved (metadata)` / `許可 (項目 ID)` |
| `refused` | `v`, `id`, `time`, `epoch`, `session`, `why` (`no-reason`, `too-long`, `lock-timeout`, `no-op-exe`, `no-exe`, `no-launcher`, `no-powershell`, `no-wslpath`, `interrupted`, `bad-batch`, `batch-stopped`, `bad-pre-approval`, `resolve-stopped`), `caller`, `reason`, `args`, `batch` for a call of a batch |
| `shared-approval` | `v`, `id`, `time`, `epoch`, `when` (`start`, `end`), `cleared` |
| `pre-approval` | `v`, `id`, `time`, `epoch`, `what` (`start`, `end`), `session`, `until`; `start`: `caller`, `reason`, `calls` (each masked), `left`; `end`: `why` (`used-up`, `expired`, `ended`, `not-declared`, `other-caller`, `other-place`, `no-session`, `denied`, `timeout`, `caller-gone`), `left`, `signout` |

A call's `start` and `end` share `id`. In a batch, `end.signout` is set on the last call that ran. A call of a
pre-approval has `end.hold` (`id`, `n`, `of`, `reason`), `end.result` `passed` for a later call that ran in the holder,
and `end.signout` `held` while the holder keeps the session. Denied and timed-out approvals are recognized from `op`'s own `[ERROR]` lines
(`authorization prompt dismissed`, `authoriz… timeout` / `timed out`).

## State directory

`<state>` = `${XDG_STATE_HOME:-~/.local/state}/op-reason/` (mode 0700): `log.jsonl`, `log.1.jsonl`, `log.lock`, `lock`,
`current.json` (while a call holds the lock), `run/<id>/status.json` and `run/<id>/notify-<when>.json` (during a call;
the runner writes them through the `\\wsl.localhost\…` path; leftovers older than an hour are removed unless the
process of their call still runs), `lang.json` (the copy of the language chosen in the window). Drained stdin and the
stderr tail stay in memory.

On Windows, `%LOCALAPPDATA%\op-reason\` holds the log (`log.jsonl`, `log.1.jsonl`, `log.lock`), `holder.json` (while a
call holds the mutex, or the SSH relay's window is open), `settings.json` (the language chosen in the window, the relay's
values and the chosen skill folders), `relay.json` (the running relay's process ID and values),
`account.json` (the account IDs and hosts that link references to the 1Password app), the SSH relay's records
(`ssh-log.jsonl`, `ssh-log.1.jsonl`, `ssh-log.2.jsonl`, `ssh-log.lock`) and, for calls through the PowerShell entry,
`run/<id>/status.json`.

## Consoles

`op-reason.exe` is a console program, so that terminals wait for it and give it their console. Its manifest asks Windows
for no console that it does not inherit (`consoleAllocationPolicy` `detached`;
[2026-11-24-relay-no-console-window-design.md](../superpowers/specs/2026-11-24-relay-no-console-window-design.md)):
on Windows 11 24H2 and later and Windows Server 2025, a start without a console to inherit (a scheduled task, a
program without a console that passes no flags, Explorer's `CREATE_NEW_CONSOLE`) has no console at all, where Windows
before made one and showed it. `CREATE_NO_WINDOW` (WSL's start of a call without a terminal) still gets a console that
is never shown. Older Windows ignore the element. So:

- a terminal's console, WSL's pseudoconsole and the console of `CREATE_NO_WINDOW` are as before (`op.exe` shares
  them);
- without a console, `op.exe` starts with `CREATE_NO_WINDOW` (`win/opexe.rs`), and so do `whoami`, `signout` and
  `wsl.exe` always;
- without a console and without a standard output that goes anywhere (none, or the monitor that a start from the
  taskbar puts there), `op-reason.exe` without arguments is a double click: it opens the settings window
  (`win/console.rs`, `started_alone`);
- the relay of a task has no console from its start; on older Windows it lets go of the one Windows made
  (`FreeConsole`).

## Tests

| Test | What it covers |
| --- | --- |
| `cargo test --workspace` | the core (including the call table, the reference table and the root table; the invisible characters and how they are shown and recorded; the agent protocol, command lines and the masking inside the command lines they hold, `OPREASON_SSH_CALL` and its argument, the decision book and the queue, the SSH records and their lines in the viewer) and the WSL helpers (the `/proc` chain) |
| `tests/wrapper.test.sh` | the executable with fake `op-reason.exe`, `powershell.exe`, `op.exe`, `wslpath` and `herdr`, including the runner choice and every fallback case (`op.exe` counted: never twice) |
| `tests/hold.test.sh` | a pre-approval from WSL with a fake `op-reason.exe` and a fake `/proc`: refusals, the payload (`who`, the end, the state directory), the first call's records and the start record, a denied first call, the launcher refused, calls that passed or failed in the holder, `--pre-approve end` |
| `tests/batch.test.sh` | a batch from WSL with a fake `op-reason.exe` that follows the runner contract of a batch: the payload, stdout's headers in order, the records from the status (ran, failed, denied, not run), the refusals (file, launcher, service token, an older exe), stdin with `-`, TERM during a call |
| `tests/launcher.test.sh` | the launcher on PowerShell 7 for Linux with a fake `op` |
| `tests/e2e.test.sh` | the executable and the real launcher together (`-File`), and a fallback from an exe that writes nothing |
| `tests/log.test.sh` | the log viewer |
| `tests/ssh.test.sh` | `op-reason-ssh` with a fake `ssh.exe`, a fake `herdr` and a fake `/proc`: the facts first (rule, root, shell, caller, herdr, place, distribution, reason; the root's long line whole and masked with its length, a line too long cut to fit the command line; the root's line masked inside `bash -c`, a U+202E in it and in the reason shown as `<U+202E>`), then the arguments, stdin, stderr and the exit code unchanged; nothing of op-reason's in `ssh.exe`'s environment (`WSLENV` without `OPREASON_…`); no room for the facts, a `/proc` it cannot read, `OPREASON_SSH_EXE`, no `ssh.exe` |
| `tests/completion.test.sh` | the fish completion with the real fish |
| `tests/settings.test.sh` | `op-reason --settings` on WSL with a fake `op-reason.exe` and `wslpath`: arguments, exit code, the caller in `WSLENV`, folders as Windows paths, the copy of the language |
| `tests/windows/entry-plan.test.ps1` | the call table, the reference table and the target table against the Windows entry (Windows PowerShell 5.1 in CI, PowerShell 7 on Linux) |
| `tests/windows/launcher.test.ps1` | the launcher on Windows PowerShell 5.1 with a fake `op.exe` (arguments, binary stdin, the mutex, stderr scan, the references and the account copy, the window and its screenshots; on CI, a real click on a link with a temporary `onepassword:` handler) |
| `tests/windows/entry.test.ps1` | `op-reason.ps1` and `op-reason.cmd` end to end on Windows PowerShell 5.1 |
| `cargo test` in `crates/op-reason-win` (Linux) | the exe's window and toast texts against `launcher.ps1` (the block of references too), the view of a call's window, the palettes (every text color at 4.5:1 on its background in both modes), the colored words of a command, the rows of chips and the switch's pill, its usage, the payload and status of `--run`, the command-line length, the account copy and the item URL |
| `cargo test` in `crates/op-reason-win` (Linux): the relay | its options, the view of its window (both phases, both languages, the root command with the wrappers taken off, the process tree and its frames, the window for one ssh, how long an answer lasts, the band while 1Password asks) and toasts, its usage, the toasts of signatures that pass (their texts, one card per call, the fourth card and `+N`, the opacity, the times, the counts, no motion), when the window stays behind (the program that started the relay in front), when the watchdog records a window stuck and going on, the watch for 1Password's prompt after Allow (seen, the pointer after two seconds, a prompt that comes later; a menu or a tooltip never counts), the taskbar's edge from its rectangle and where the pointer goes for a taskbar at each edge, the texts of the window after Allow and of the pointer; the rows of the commands it shows in part (their counts in both languages, a wrapper read from the record's 1000 characters, one row when the root is the client, a line of unknown length or held cut), the full texts, masked (inside a shell's string too) and with code points (the counts of a line that came in with the characters as they were), and where the full-text window opens |
| `cargo test` in `crates/op-reason-win` (Windows): the full-text window | in this process on the desktop: the rows of a window with cut commands; a click on a row opens the full-text window, owned by the approval window, not active, at its left, its text the line in full; the buttons in their places and no answer; the other row puts its line there; closing it arms the buttons again; an answer and the approval window's end close it; Ctrl+A and Esc; a short command's row only on a short screen |
| `crates/op-reason-win/tests/relay.rs` (Windows) | `op-reason.exe --ssh-agent` with the fake agent, client and `wsl.exe` of `fake-ssh`: messages unchanged, a signature waiting for the window, an unanswered one not remembered, Allow and Deny (real clicks on CI) covering the call, two requests of a call and one answer, the time limit, no agent, the pipe's DACL and a name taken first, one relay per session, `--status`, op-reason's lock, a WSL call with its facts on `ssh.exe`'s command line (not in the command recorded; their invisible characters recorded as `<U+202E>`), with `OPREASON_SSH_CALL` and without either, a call of Claude Code's PowerShell tool told by its launcher (and, on CI, a window for each of its two ssh with Allow this ssh, each covering only its own ssh's later signature, and Allow this call covering both), show-only and its toast, a forwarded connection, a slow answer, no answer, a parent that ends; on CI, a long ssh command line opened in full (the row's button found by clicking down the column of the rows' buttons, the full-text window owned by the approval window and not in front, its text masked inside the remote command's shell string too and its U+202E shown as `<U+202E>`, Deny closing both), the toast of signatures that pass (one card, layered, click-through, at the top left of the work area, gone after four seconds; four calls: three cards and `+1`), the window's notification in the notification center (removed with its window, left after a time-out; nothing is checked where the runner keeps no notification history), the icon in the notification area (added, hidden and shown again at once by `relay.tray-icon`, Hide this icon recorded `from: tray`, none when the setting is off), and the front (with a plain window of `fake-ssh front` in front: the window opens behind, Deny leaves the front, after Allow the window is in front while the agent answers and then gives the front back; with that window's process as the relay's parent, the window stays behind; no record of the watchdog of the windows), and after Allow the pointer to the tray (it comes after two seconds without a prompt, click-through and never active, and goes with the request; with a window of the fake agent in front, standing for 1Password's prompt, none comes; the records' `prompt`) |
| `crates/op-reason-win/tests/settings.rs` (Windows) | `op-reason.exe --settings`: the skill on Windows and in a chosen folder with a temporary profile (a foreign `SKILL.md` and a junction refused), a WSL distribution through the fake `wsl.exe` of `fake-ssh`, the Start menu shortcut in a temporary `APPDATA`; on CI, the settings window (`op-reason --settings` returns at once and one window opens, a double click opens it, its controls place the skill and write `lang`, no console window for the programs it starts), op-reason's task under a test name (made, its relay answering, a stop refused while the lock is held, a stop that outlasts the trigger of every minute, a start, a mode change that starts the relay again, removal; no console window and a relay without a console at the task's start, a restart and the icon's restart) and a relay started outside the task, never stopped |
| `crates/op-reason-win/tests/exe.rs` (Windows) | `op-reason.exe` end to end with a fake `op.exe`: arguments, stdin, stderr, exit codes, the mutex and the holder, refusals and records, the window, `--` from PowerShell, the log viewer; `--run` in every mode (the first write, the lock time-out, `lock: skipped`, bad payloads, an unwritable status file); a batch in both faces (the calls in order with their headers, `NUL` as stdin, one window, one sign-out also after a failure, a denial that asks once, the records or the status of each call, bad files); a pre-approval (the holder that outlives its first call, a pass, a used call and another caller that end it, `--pre-approve end`, the time, a denied first call, refusals, a pass through `--run`); killing the exe ends `op.exe` (Job Object); the manifest's console allocation policy, a call started as WSL starts one without a terminal (`CREATE_NO_WINDOW` and pipes) and as a program without a console starts one (`DETACHED_PROCESS` and pipes): no console window for `op.exe`; a call under a pseudoconsole (as from a terminal); the chosen language in both faces and `chosenLang`; the references (`ui.refs`, a template on stdin, files), the account copy from whoami; a desktop call's notification removed when its window closes (where the runner keeps notification history); on CI, a real click on the language switch (the caption switches, `settings.json` is written, the focus stays) and on a link (a temporary `onepassword:` handler gets the item's URL, the window stays inactive) |
| `.github/scripts/windows-exe-shots.ps1` | screenshots and timings of `op-reason.exe` (both faces) and the PowerShell entry on the Windows runner, and the SSH relay's window (per-call and show-only; for a call of Claude Code's PowerShell tool, asking for this ssh; after Allow, lit with the pointer to the tray and the whole screen, and with a stand-in for 1Password's prompt in front) and toasts, in Windows' dark app mode and, for a call's window with references, the relay's windows (the lit one after Allow too) and the toasts, in the light mode too |
| `go tool windows-dist` (`cmd/windows-dist`, `internal/windist`) | the Windows zip of the release, its `op-reason.exe --version` check, its entries, its `.sha256` file, and 1:1 file parity with `windows-msi.ps1` and `op-reason.wxs` (`go test ./...`) |
| `go tool release-notes` (`cmd/release-notes`, `internal/releasenotes`) | the notes of a release: the version's section of `CHANGELOG.md`; the versions of `Cargo.toml`, `crates/op-reason-win` and the PowerShell entry agree, also with the tag (`go test ./...` tests made-up repositories and this one) |
| [manual-verification.md](../manual-verification.md) | checks with the real 1Password app (by hand) |
