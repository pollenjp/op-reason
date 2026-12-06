# op-reason: one approval for several op calls (a batch, and a pre-approval) — design

- Date: 2026-12-06
- Status: approved (the user asked for one approval that covers op calls known to follow each other, "I will run A, B
  and C next: approve them together?", and chose to build both shapes offered: a batch run at once, and calls approved
  ahead and run later. The details were left to the implementer; this document records them)
- Builds on: `2026-11-15-op-reason-design.md` §1 (the approval binds to the process that starts `op.exe`, the sign-out),
  `2026-11-15-windows-exe-design.md` (the window and the lock of `op-reason.exe`), `2026-11-15-wsl-through-exe-design.md`
  (the runner contract), `2026-11-17-refs-in-window-design.md` (the references a call reads),
  `2026-11-26-modern-window-design.md` (the view of the window), `2026-12-04-op-stdin-design.md` (stdin for `op.exe`)

## 1. What and why

Every op call shows op-reason's window and 1Password's prompt, and signs out at its end, so that one approval never
covers a later call or another terminal (§1.1 of the first design). An agent that knows it will read three items and
delete two others asks five times. The user wants to say once: "these calls come next; approve them together".

Two shapes, both built:

| | Batch: `op-reason --batch <file>` | Pre-approval: `op-reason --pre-approve <file>` |
| --- | --- | --- |
| What | the calls run at once, in order, under one approval, then sign-out | the first call runs at once; the others are allowed ahead and run later as ordinary `op` calls, without a window |
| For | calls that are all known (read several items, delete several) | calls where the next depends on the output of the one before (read A, then delete B or C) |
| Where the approval lives | one `op-reason.exe` for the whole batch, signed out at its end | a holder process for up to ten minutes |
| Hole | none new: the approval never leaves the process | the approval waits in the holder; §4.6 narrows who can use it |

The batch is delivered first (§3); the pre-approval builds on it (§4).

## 2. Facts this design relies on

- 1Password binds a CLI approval to the process that started `op.exe`: two `op.exe` started by the same parent showed
  one prompt; separate processes showed one each (§1.2 of the first design).
- `whoami` does not prompt and does not affect other processes; `signout --all` closes every process's approval.
- So a process that starts `op.exe` several times needs one approval, and nothing else can use it unless that process
  starts `op.exe` for it.

## 3. The batch: `op-reason --batch <file>`

### 3.1 The file

JSON, at most 1 MiB, read from `<file>` (relative to the current directory) or from stdin with `-`:

```json
{
  "reason": "clean up the duplicate API tokens left by the failed deploy",
  "calls": [
    {"args": ["item", "get", "deploy token", "--vault", "Private", "--fields", "label=notesPlain"]},
    {"args": ["item", "delete", "kv2xr7c3fy6bqpuxl5ttm4wa3e", "--vault", "Private"],
     "reason": "delete the older of the two copies"}
  ]
}
```

- `reason` (required): what the calls are for, together. Normalized like `--reason`; empty is refused.
- `calls` (required): 1 to 10 calls, run in this order. Each has `args`, op's arguments (a non-empty array of
  strings, without `op`), and may have its own `reason` (the batch's otherwise).
- Refused (exit 2, nothing runs, `refused` with why `bad-batch`): a file that cannot be read or is not such JSON, an
  unknown field (a typo would otherwise drop a reason), more than 10 calls, `--reason` among a call's arguments
  (before `--`), and `op inject` without `-i` (its template would come from stdin, which a batch does not give).
- Ten calls at most: the window lists every call it asks for, with nothing folded into "and N more", and the payload of
  a call from WSL stays under 32000 characters.
- `--batch` is a wrapper option: first argument only, followed by exactly one file (`op` works as well as
  `op-reason`). With a service account or Connect token in the environment a batch is refused (`bad-batch`): it is for
  calls the desktop app approves.

### 3.2 Running

One `op-reason.exe` runs the whole batch (the entry face on Windows, the runner face for WSL):

1. The lock (`Local\op-reason`, and the flock on WSL) once, for the whole batch; the holder file names the batch's
   reason and its first command with "(+N more)".
2. The window and the notification once, listing every call (§3.3).
3. For each call in order: a line on stdout, `==> [n/N] <command> <==` (the masked command, as the window shows it),
   then `op.exe` with `NUL` as stdin, the caller's stdout, and its stderr relayed (and scanned for a denial or a
   timeout). The first `op.exe` brings 1Password's prompt; the later ones run under the same approval.
4. The batch stops at the first call that fails (exit code other than 0): a denied prompt, a time-out, or op's own
   failure. The rest are not run, so a denial never brings a second prompt.
5. Sign-out once, after the last call that ran: `whoami`, then `signout --all` when signed in, as for one call. It runs
   on every way out of the loop: the end, a failure, Ctrl+C, and a panic (a guard signs out when it is dropped). When
   the console closes, the close hook signs out too, within the few seconds Windows gives.
6. One line on stderr: "the batch ran all N calls", or "call n of N failed (exit X); calls … were not run".
7. The exit code: 0 when every call ran and succeeded, else the code of the call that failed (130 after Ctrl+C, the
   signal's code on WSL).

stdout carries the headers so that the output of each call stays apart, in order, whatever reads it (a terminal, a
file, an agent's tool that keeps stdout and stderr apart). Binary output belongs in a file (`--out-file`).

### 3.3 The window

The window of one call, with the call's parts replaced:

- The subtitle: "op-reason · N calls with one approval".
- The reason: the batch's, as large as a call's reason.
- The chips: the caller, herdr, the repository and branch, the directory (once).
- The list, labeled "Calls, run in this order (stops at the first that fails)": per call a number, a pill for what it
  does (`deletes` in the critical color for `delete` and `remove`; `changes` in the caution color for `create`, `edit`,
  `move`, `share`, `grant`, `revoke` and the like; nothing for reads), its own reason when it has one, and its command
  in a box with colored words.
- While the batch runs, each number turns into its state: running (the accent color), done (a check), failed (a
  cross), not run (a dash, the text in the tertiary color).
- The references block: the references every call reads, together (the arguments, `op inject -i` files, `op run`
  env files), at most eight and "and N more", the links as for one call.
- The band, the footer, the language switch: as for one call.
- On a short screen: the reasons smaller, then no band, then each command's box cut to two lines (the commands never
  vanish).

The PowerShell launcher's window has no list: batches need `op-reason.exe` (§3.6).

### 3.4 From WSL: the payload and the status

A new payload mode, `batch`, with:

- `calls`: per call, `args64` (as for one call), `reason` (its own or the batch's, at most 200 characters) and
  `command` (masked, at most 300), and `own` (whether the call gave its own reason);
- `facts`: the batch's facts (the reason is the batch's, the command is the first call's), with `refs` from every call;
- `stdin`: `null`; `stderr`: `scan` (the runner tells a denial or a time-out per call).

The status gains `calls`: per call `started`, `exit`, `start` and `end` (epoch seconds) and `stderrMatch`. The runner
writes the status after every call, so that a wrapper stopped by a signal still finds what ran. A runner of an older
release does not know the mode and refuses the payload (`unknown mode: batch`, exit 1, no `op.exe`).

The WSL executable starts only `op-reason.exe` for a batch: the launcher runs one call at a time, so `OPREASON_RUNNER=
launcher`, or `auto` without the exe, refuses the batch (`no-exe`, exit 127), and an exe that left no status is not
followed by the launcher.

### 3.5 Records

- Each call that ran: `start` and `end`, as for one call, with a call id of its own (`<batch id>-<n>`) and in `start`
  a new field `batch`: `{"id": <batch id>, "n": n, "of": N, "reason": <batch reason>}`. `end.signout` is set on the last
  call that ran (null on the others: the sign-out came later).
- Each call not run: `refused` with why `batch-stopped` and `batch`.
- A batch refused before anything ran: a `refused` per call with the why (`lock-timeout`, `no-op-exe`, `no-exe`, …) and
  `batch`; a file that cannot be read: one `refused` with why `bad-batch` and `args` `["--batch", <file>]`.
- On WSL the records come after the runner returns, from the status (the calls' own times); a signal writes what the
  status holds.
- `op-reason-log` adds "(batch n/N)" to the result and says "not run: an earlier call failed" for `batch-stopped`.

### 3.6 What a batch does not do

- No PowerShell fallback: the launcher and the PowerShell entry refuse `--batch` with a line that says it needs
  `op-reason.exe`.
- No stdin for the calls: they get `NUL`. Templates come from files (`op inject -i`, `--template`).
- No branching: every call is fixed before the approval. The pre-approval (§4) is for calls that depend on output.

## 4. The pre-approval: `op-reason --pre-approve <file>`

### 4.1 What it does

The file is a batch file with an optional `minutes` (1 to 10, default 5) and at least two calls:

1. The first call runs at once, with a window that lists every call and the conditions: "After you approve, calls 2–N
   may run without this window until HH:MM: each once, exactly as listed, from this caller in this directory. Any other
   op call ends this." The first call's prompt is the approval, so it must be a call that 1Password approves (a read or
   a write; `whoami` alone would start nothing).
2. Until then, an ordinary `op --reason "…" <args>` whose arguments equal those of a call not yet used, from the same
   caller in the same directory, runs without a window and without a prompt: a pass. It prints one line on stderr ("ran
   without a window: call 2 of 3 of the pre-approval").
3. The pre-approval ends at the first of: every call used (`used-up`), the time (`expired`), **End now** or the window
   closed or `op-reason --pre-approve end` (`ended`), any other desktop op call from anyone, which would sign out anyway
   (`not-declared`, `other-caller`, `other-place`), the session gone when a pass comes (`no-session`), the first call
   denied, timed out or failed without a session (`denied`, `timeout`, `no-session`), the caller of a call going away
   mid-call (`caller-gone`). A new pre-approval and a batch end a living one first. Then the holder signs out and exits.

`op-reason --pre-approve end` ends the one that runs now (on WSL it runs `op-reason.exe --pre-approve end`).

### 4.2 The holder

The declaring call (the entry face, or `op-reason.exe --run` with a payload of mode `pre-approve` from WSL) takes the
lock, starts a fourth face, `op-reason.exe --hold` (its plan in `OPREASON_HOLD`), with `DETACHED_PROCESS` and
`CREATE_NEW_PROCESS_GROUP`, and with `CREATE_BREAKAWAY_FROM_JOB` where the parent's job allows it (otherwise the holder
ends with that job). The holder inherits no handle of the call (it would keep the caller's pipes open until it ends),
and its process is created with a security descriptor of its own (§4.6). The call connects to the holder's pipe,
checks that the holder serves it, and sends the first request: the holder shows the first call's window, and starts
`op.exe` only once that window is up (no window within ten seconds, no call: the pre-approval does not start); the
approval binds to the holder, which starts every `op.exe` of the pre-approval. The pre-approval goes on when the holder
has a session after the first call (`whoami` succeeds) before its end: the person approved. As for one call, the window
says when other `op.exe` processes run (a prompt may be theirs), and the record counts them.

The holder serves a named pipe for the current user only (a DACL, remote clients refused, the first instance, a random
name) and writes `%LOCALAPPDATA%\op-reason\hold.json` (its process ID and creation time, the pipe, the id, the end). Only
the declaring process (its PID, which the holder knows) may send the first request. A request is one JSON line; the
answer one JSON line, then frames (stdout, stderr, the end: a kind byte, a 32-bit length, the data).

A later desktop call takes the lock as usual, then asks the holder named in `hold.json` whether its call is a declared
one (§4.3). Whether it passes and taking the call happen under one lock of the holder's state, so that a call never
passes twice and nothing passes once the pre-approval ended; a request that comes while another call runs in the
holder waits for it. On a pass the holder starts `op.exe` (stdin `NUL`, stdout and stderr through pipes, in a
kill-on-close job) and sends the output back; the call relays it and records `passed` (Ctrl+C stops it: the holder sees
the call go away, stops `op.exe` and ends the pre-approval). Otherwise the holder signs out at once, before it answers
(the asking call holds the lock), and the call then runs as before (window, prompt, sign-out). A call that finds
`hold.json` with no holder alive (its PID names no process created then) runs `signout --all` before it runs: the
holder died without signing out (`hold.json` stays when that fails, for the next call). A call that skipped the lock (a
pipe's sender), or that gives op data on stdin (§4.4), never passes.

The holder's own end (the time, **End now**, `--pre-approve end`) takes the lock first, so that its `signout --all`
never closes the session of another call in the middle; while a pass runs, the end waits for it, and a call that asks
the holder while its end waits for the lock gets the sign-out first. The holder always runs `signout --all` (not only
when `whoami` says it is signed in) and keeps `hold.json` when it fails, or when the lock stays taken for ten minutes:
then the next call signs out what it left. `--pre-approve end` answers when the pre-approval has really ended, and says
when the sign-out did not succeed.

### 4.3 What counts as the same call

All of:

- the arguments equal a declared call's, element by element (after the wrapper's `--reason` is taken out), and that
  call is not used yet;
- the caller is the same (`who`): Claude Code with the same process ID, start time and `CLAUDE_CODE_SESSION_ID`
  (`claude:<pid>:<start>:<session>`); a person or another program with the same parent process, ID and start time
  (`parent:<pid>:<start>`: the same shell or script). The entries compute it: the WSL executable from `/proc`, the entry
  face from the Windows process chain. The holder compares what they send, as the SSH relay takes `OPREASON_SSH_CALL`;
- the current directory is the same, as the records show it (files named by relative paths are the same files);
- the time is not over.

The reason of a pass may differ from the declared one: it is recorded.

### 4.4 What can be pre-approved

- Only data commands: `read`, `item`, `document`, `vault`, `user`, `group`, `account`, `whoami` (and op's plural
  aliases). Refused: `run`, `inject`, `plugin` (they read templates or start programs, whose effect the window could
  not show ahead), `signin`, `signout` and everything else.
- The same `--account` (or none) for every call: another account would bring 1Password's prompt without a window.
- No stdin: passes get `NUL`. A declared call that would read data from its caller's stdin (an item template, a
  document's content: `item create`/`edit`, `document create`/`edit`) does not pass when its caller gives it some (a
  pipe, a file, a terminal); it ends the pre-approval and asks as usual.

### 4.5 What the person sees

- The first call's window: every call (the first running), the line about the time and the conditions, the band about
  1Password's prompt.
- While it lasts, at the top right: the window that stays, titled "Calls approved ahead": the calls with their state
  (done, waiting, running, failed), how many are left, the time left as a bar, and **End now** (closing it ends too). No
  band: 1Password is not expected to ask. A notification goes with it and leaves with it.
- Records: the first call's `start` and `end` (`end.hold`: the pre-approval's id, `n` 1, `of`, its reason; `signout`
  `held` while the holder keeps the session), a `pre-approval` record with `what: start` (the calls, the end), each pass
  (`end.result` `passed`, `end.hold` with its place), and `what: end` (why, the calls left, the sign-out), written by
  the holder into the declaring side's log (from WSL, through `\\wsl.localhost\…`).

### 4.6 The hole, and how small it is

The pre-approval keeps an approval alive between calls, where one call closes it at once. Who can use it:

- **Other processes, directly: no.** The approval binds to the holder; only `op.exe` started by the holder is covered.
  The holder's process is created with a security descriptor that gives the user (and `OWNER RIGHTS`, so that the owner
  cannot grant itself more) only the rights to end it, query it, read its memory, wait for it and read its security:
  no other process may start a process with the holder as its parent (`PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`, whose
  `op.exe` 1Password would take for the holder's), create a thread in it, write its memory or duplicate its handles.
  Not covered: a program that runs elevated or with `SeDebugPrivilege` (it may open any process); the holder's threads
  and the `op.exe` it runs, which keep the usual rights (a program able to take over a thread of another process of the
  user, as a debugger does, could use the approval through them, as it could take over the agent itself); and
  1Password's own view of which process asked, which op-reason cannot check without the real app (manual check H1).
- **Through the holder: only the declared calls.** Exactly the declared arguments, each once, in the declared
  directory, from the declaring caller, within ten minutes at most, for data commands only.
- **Another agent or terminal by accident:** it would need the same arguments, directory and caller; and its first
  other call ends the pre-approval.
- **A program of the same user on purpose:** it can fake `who` and run a declared call before the agent does. It gets
  what the person allowed the agent to get; such a program can already read the agent's output (its terminal, its
  transcript). As for the SSH relay, op-reason shows facts, not proofs.
- **A holder killed before it signs out** (Task Manager, logoff): the next op-reason call signs out (`hold.json` without
  a holder); 1Password's own CLI session ends after ten idle minutes.
- **1Password locking between the check and a pass** shows 1Password's prompt with the window that stays, not a call
  window: the person can tell it from that window, or deny it.

## 5. Decisions of the implementer

- Both shapes share the file format, the list in the window and the records' marks; the batch comes first as a pull
  request of its own, the pre-approval second.
- The file is JSON with a batch `reason` and optional per-call reasons: every call still has a reason, and a batch of
  similar calls needs one sentence.
- Ten calls at most, no "and N more" in the window: the person sees everything that one approval covers.
- Stop at the first failure: a denial must not be followed by more prompts, and later calls may depend on earlier ones.
- Headers on stdout (`==> [n/N] … <==`, as `head` does for several files) rather than stderr: one stream keeps the order.
- No launcher fallback and no PowerShell entry for either shape: they are scripts for one call; Smart App Control
  users keep one approval per call.
- The pre-approval runs its first call at once: the first call's prompt is the approval, and 1Password's prompt always
  comes with op-reason's window (the holder shows it before it starts `op.exe`). A separate "approve now" step would
  need an `op` command that prompts without reading anything, which could not be checked here without the real app.
- The end of a pre-approval on any other desktop call: that call would close the holder's session with its own
  `signout --all`; ending it first keeps the record and the window honest.
- `who` is computed by the entries and compared as text: one rule for both sides. The holder does not read the
  client's process chain (from WSL the client is the runner, which says nothing about the caller).
- The mark of a pre-approval is in `end`, not `start`: on WSL, a later call's `start` is written before the runner
  learns from the holder that the call passes.
- The window that stays reuses the relay's window: its countdown bar, and one button, Deny, labeled **End now**.
- `OPREASON_HOLD_SECONDS` (tests only) gives the length in seconds, at most ten minutes. The holder and the runner cut
  any end to ten minutes from now, whatever the plan or the payload says (the windows show only the time of day).
- The holder's process rights are set when it is created (`CreateProcessW`'s process attributes), so that there is no
  moment with the usual rights. They keep `PROCESS_VM_READ` and `PROCESS_QUERY_INFORMATION`: 1Password may look at the
  process that started `op.exe`, and a program of the user can read the agent's output anyway. Threads are not
  restricted: Windows' own libraries start threads with the usual rights, so restricting ours would not close it.
- The holder's end waits for the lock up to ten minutes; after that it leaves the session to the next call
  (`hold.json`) rather than sign out in the middle of a call that holds the lock.
- No window, no first call: the window is what tells the person that one approval covers every call.

## 6. Tests

- Core (`cargo test`): the file (fields, limits, refusals, normalization), what a call does (read, changes, deletes),
  the headers and the summary, the payload and the status (round trip, older payloads), the records' marks, the log
  viewer's rows; a pre-approval's file (two calls, minutes, commands, one account), what counts as the same call (used,
  another argument, a reused PID, another session, another directory, the time), the wire (lines and frames), the
  calls that read stdin, the end cut to ten minutes.
- WSL (`tests/batch.test.sh`, `tests/hold.test.sh`, fake `op-reason.exe` and `op.exe`): the payload of a batch, the
  records from the status (ran, failed, not run), the exit code, the refusals (file, launcher, service token), stdin
  for `-`, a signal; a pre-approval's payload (who from a fake `/proc`, the end, the state directory), the first call's
  records and the start record, a denied first call, a call that passed or failed in the holder, `--pre-approve end`.
- Windows (`crates/op-reason-win/tests/exe.rs`, fake `op.exe`): a batch in both faces runs in order with headers, one
  sign-out after a failure, the records; a pre-approval: its first call and the holder that outlives it, the holder's
  process rights (no child process, thread, memory write or handle duplication by another process), a pass of the same
  caller, the same call again (used) that ends it, a declared call with data on stdin that ends it, another caller
  (through `cmd.exe`) that ends it, `--pre-approve end` with one sign-out, the time, a denied first call, refusals, and
  the runner face (a pass through `--run`, every call used, the end record in the declaring side's log). The windows'
  texts and the sign-out guard (also after a panic) are portable tests of `ui.rs` and `signout.rs`.
