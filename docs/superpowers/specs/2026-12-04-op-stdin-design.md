# op-reason: what op.exe gets on stdin — design

- Date: 2026-12-04
- Status: approved (the user asked to reproduce and fix `op item edit` failing from WSL with `invalid JSON provided`;
  the way to fix it was left to the implementer. This document records the cause, the design and the implementer's
  decisions)
- Builds on: `2026-11-15-op-reason-design.md` §5 (the payload), `2026-11-15-wsl-through-exe-design.md` (the runner
  face), `2026-11-17-refs-in-window-design.md` §2 (the `op inject` template read from stdin)

## 1. What happened

From WSL, an agent ran, with stdin not a terminal (Claude Code's Bash tool gives `/dev/null`):

```sh
op --reason "<reason>" item edit <item ID> --vault <vault> "notesPlain=<lines>" >/dev/null
```

The approval prompt came and was approved, then op failed with `[ERROR] … invalid JSON provided` (exit 1). The same
call with a terminal on the WSL side (`script -qec …`) failed the same way. The same arguments typed into
`op-reason.exe` in a new PowerShell console on Windows passed.

Reproduced with op-reason 0.9.0 and op 2.41.1: the failure comes after the approval, every time.

## 2. Cause

- `op item edit` (and `op item create`, with or without `-`) reads an item template, JSON, from stdin when stdin is not
  a character device: `op item edit --help` says "You can also edit an item using piped input: cat updatedLogin.json |
  op item edit oldLogin". On Linux, a terminal and `/dev/null` are character devices, so `op` reads no template there.
- A Windows program started from WSL gets pipes from the interop in place of the Linux side's terminal or `/dev/null`.
  Checked with `GetFileType` on the standard input of a Windows program started from WSL: `FILE_TYPE_PIPE` with
  `</dev/null`, with a terminal (`script -qec`), and with stdout or stderr redirected.
- op-reason passes its stdin down: the WSL executable gives the runner its own stdin, and `op-reason.exe --run` gives
  `op.exe` its own. So `op.exe` read an empty pipe as the template, and failed on it.
- In a Windows console, `op.exe`'s stdin is the console (`FILE_TYPE_CHAR`): no template, so the call passed.

What was reported as well: a second call right after the failure showed no 1Password prompt and was stopped by hand.
Not reproduced: two failing calls in a row each got the prompt and failed the same way. A call of the build with the
fix ended in `authorization timeout` after 64 seconds with op-reason's window and toast shown; whether 1Password's
prompt appeared is not known. Nothing found ties a missing prompt to stdin.

## 3. Design

The entries look at their own stdin and decide what `op.exe` gets (`crates/op-reason-core/src/stdin.rs`):

| The call | The caller's stdin | `op.exe` gets |
| --- | --- | --- |
| `op item create`, `op item edit` (`items` too) | a terminal, `/dev/null` (another character device), closed | `NUL` |
| the same | a pipe or a file | it is read to the end first: those bytes, or `NUL` when there are none |
| any other call | `/dev/null` (a character device that is not a terminal) | `NUL` |
| any other call | a terminal, a pipe, a file, closed | the caller's stdin, as before |

- `NUL` is a character device on Windows, as a terminal or `/dev/null` is on Linux: `op.exe` behaves as `op` would on
  Linux.
- An empty template can only fail (`invalid JSON provided`), so an empty pipe gives `NUL` too: the call does what its
  assignments say. Some tools give a command an empty pipe instead of `/dev/null`.
- A terminal stays for the other calls: `op run`'s command may read it, and `op` may ask something.
- `op inject` keeps its own rule (its template is read when stdin is not a terminal, §2 of the refs design).

### 3.1 The payload: `stdin`

A new field, `stdin`: `inherit` (`op.exe` gets the runner's stdin; also when the field is missing) or `null` (`op.exe`
gets `NUL`). The WSL executable always writes it. A runner of an older release ignores it (the payload's unknown fields
are ignored), and calls go on as before.

- **WSL executable**: decides as in the table (`fstat` on fd 0, `isatty`); for `null`, the runner is started with
  `/dev/null` (nothing of the caller's stdin goes to Windows), and the payload says `stdin: "null"`.
- **`op-reason.exe --run`**: `stdin: "null"` starts `op.exe` with `Stdio::null()` (`NUL`).
- **`launcher.ps1`** (the fallback): `stdin: "null"` makes its standard input an inheritable handle of `NUL` while
  `op.exe` starts (`SetStdHandle`, then back), so that `op.exe` gets it whether .NET passes the standard handles (stderr
  `scan`) or `op.exe` inherits them. Checked on Windows PowerShell 5.1 and PowerShell 7, with stderr `inherit` and
  `scan`. Off Windows (the tests on Linux) it redirects stdin and closes it at once.
- **`op-reason.exe`, the entry face** (called on Windows): the same table, from its own stdin (`GetConsoleMode`,
  `GetFileType`). A console or `NUL` already reads as a character device, so what changes is the empty pipe of an
  `op item create` / `op item edit`.
- **The PowerShell entry** (the Smart App Control fallback on Windows) is left as it is: it reads no stdin and passes
  its own to the launcher.

## 4. Decisions of the implementer

- The table above, instead of "`NUL` whenever stdin is not something to read" for every call: a terminal stays for
  `op run` and for what op asks.
- `/dev/null` gives `NUL` for every call, not only for the item calls: it is what `op` on Linux sees, and no call can
  read anything from it.
- An empty pipe gives `NUL` only for the item calls (their whole stdin is read first anyway). For other calls a pipe is
  not read ahead: `op run`'s command reads it while it runs.
- One field in the payload, with the decision made by the entry. The runner cannot tell: from WSL, all it sees is a
  pipe.
- The contract version stays 1: the field is optional, and an older runner only keeps the old behavior.

## 5. Tests

- Core: `reads_item_template` (the subcommand read past op's global flags, nothing after `--`), the plan for each kind
  of stdin, an empty template.
- `tests/wrapper.test.sh`: the payload's `stdin` for `item edit` / `item create` with `/dev/null`, an empty file, a
  template on stdin (op gets it), service mode; for `item get` with `/dev/null`, a file, an empty file; with a terminal
  (`script`).
- `crates/op-reason-win/tests/exe.rs`: the fake `op.exe` records its stdin's `GetFileType`: the entry face gives
  `item edit` `NUL` for an empty pipe, a template for `item create -`, and keeps the pipe for `item get`; the runner face
  gives `NUL` for `stdin: "null"` (desktop and service) and its stdin without the field.
- `tests/launcher.test.sh` (Linux) and `tests/windows/launcher.test.ps1` (Windows PowerShell 5.1): `stdin: "null"` with
  stderr `inherit` and `scan`.
- By hand, with the real 1Password app: `docs/manual-verification.md` R8.
