---
name: op-reason
description: >-
  Use when running the 1Password CLI (`op`) on a machine where `op` is op-reason, a wrapper that requires a reason
  for every call (WSL or Windows), or when an `op` call was refused for a missing reason or ended with an op-reason
  exit code (2, 75, 127). Also when running ssh, git over ssh, scp or ansible where op-reason's SSH relay stands in
  front of the 1Password SSH agent (OPREASON_SSH_REASON), or when op-reason's hook (Claude Code, Codex CLI or
  Antigravity CLI) refused a command that runs ssh without a reason or, on Windows, runs op.exe directly, or when op
  item create fails with invalid JSON from Windows PowerShell 5.1. Covers how to call op with --reason, how to run
  several calls with one approval (op-reason --batch when all are known, op-reason --pre-approve when the next depends
  on an output), how to give ssh a reason, what to do when an approval is denied or times out, and how to keep secrets
  out of the conversation.
---

# op-reason

`op` on this machine is op-reason, a wrapper for the 1Password CLI. Every call:

- needs a reason: `op --reason "<one sentence>" <op arguments…>`;
- starts a fresh process for `op.exe`, so the 1Password approval prompt appears for **every** call and covers that
  call only;
- shows a window next to the prompt with the caller (you), the place (repository, branch, directory), the reason, the
  command, and clickable links to the target item (`op item` / `op document`) and the `op://` references it reads (from
  the arguments, an `op inject` template and `op run` env files; also under each step in `--batch` and `--pre-approve`);
  the person approves or denies in 1Password's own prompt;
- is logged (`op-reason-log`).

On Windows the command is `op-reason` (`op-reason.exe`, or `op-reason.ps1` / `op-reason.cmd` where Smart App Control
blocks the exe): write `op-reason --reason …` wherever this guide writes `op --reason …`, and `op-reason --log` for the
log. There, `op` is the 1Password CLI itself, which must never be called directly (below).

## Calling op

```sh
op --reason "read the staging DB password to run the migration" read "op://Private/staging-db/password"
```

- Write the reason as one sentence: what for, and what you read or write. The person reads it before approving;
  a vague reason ("needed", "test") gets denied. The window links the target item and lists the references itself, so
  the reason need not repeat them; say what they are for.
- When you already have an item's 26-character ID and its 26-character vault ID, pass both (`--vault <26-char vault ID>`):
  op-reason can then link the item immediately with a single approval. When an item or vault is given by name, `--vault`
  is omitted, or the account ID has not been learned yet, `op-reason.exe` automatically runs a read-only metadata lookup
  stage (`op item list … --include-archive --format json` or `op account get --format json`) first and signs out before
  running your command, so the person answers **two** prompts (first the metadata lookup, then your command).
- `--reason "<text>"` or `--reason=<text>`, anywhere before `--` (after `--`, the arguments belong to op).
- One approval covers one call. Put what a task needs into as few calls as possible (all references of a file in one
  `op inject`, all fields in one `op item get --format json` that you do not print). Several calls can share one
  approval: a batch, or calls approved ahead (below).
- Give the tool call a long timeout: the person may take minutes to answer (in Claude Code, a Bash timeout of
  600000 ms). If your tool stops the call while the prompt is open, the window disappears and only the prompt remains.
- No reason needed (and no prompt): `op --version`, `op --help`, `op <command> --help`.
- Never run `op.exe` (or any other copy of the 1Password CLI) directly: it bypasses the reason, the window and the
  log, and from WSL its approval would be reused by later calls and subshells in the same WSL session (and any panes
  sharing that parent, such as under `tmux`). On Windows, op-reason's hook (Claude Code, Codex CLI, Antigravity CLI)
  refuses a command that runs `op`, `op.exe` or its full path (except `op --version` and `op --help`): that is not
  a denial by the person; run the same call as `op-reason --reason "…" <op arguments…>`.
- The full usage: `op` without arguments, or `op-reason --help`.

## Several calls with one approval

Choose by one question: **is every call fixed now?**

- Yes, none depends on what another prints: a **batch** (`op-reason --batch`). The calls run at once, in order.
- No, you read something first and decide the next call from it: **approve them ahead** (`op-reason --pre-approve`).
  The first call runs now; you run the others later, one by one, after reading the output.
- A single call, or calls you cannot list yet: ordinary calls, one approval each.

### A batch

When you know every call you will make next, and none depends on what an earlier one prints, run them as a batch: one
window lists them all, the person approves once, they run in order, and op-reason signs out at the end.

```sh
op-reason --batch - <<'EOF'
{
  "reason": "remove the two test items left by the failed import",
  "calls": [
    {"args": ["item", "get", "<item ID>", "--vault", "<vault>", "--fields", "label=title"]},
    {"args": ["item", "delete", "<item ID>", "--vault", "<vault>"], "reason": "delete the first test item"},
    {"args": ["item", "delete", "<other item ID>", "--vault", "<vault>"], "reason": "delete the second test item"}
  ]
}
EOF
```

- `reason` (required): what the calls are for, together. `calls`: 1 to 10, each with `args` (op's arguments, without
  `op`) and, when it helps the person, a `reason` of its own. The file can also be a path: `op-reason --batch calls.json`
  (`op --batch …` works too; on Windows, `op-reason`).
- **Decide first: is every call fixed now?** If the next call depends on what an earlier one prints (read A, then
  delete B or C), do not batch them: run them one by one.
- Each call's output follows a line `==> [n/N] <command> <==` on stdout; a last line on stderr says what ran.
- The batch stops at the first call that fails, a denied prompt included, and exits with that call's code. After a
  denial or a time-out do not run it again: ask the user, as for one call. After another failure, fix the cause, then
  run the calls that were not run.
- Order the calls so that a failure stops what should not happen without it: reads first, deletions last.
- The calls get no stdin: give templates with `op inject -i <file>` or `--template <file>`.
- The same rules as for one call: never print secrets, and give the tool call a long timeout.

### Calls approved ahead

```sh
op-reason --pre-approve - <<'EOF'
{
  "reason": "find which of the two test items is the stale one and delete it",
  "minutes": 5,
  "calls": [
    {"args": ["item", "get", "<item ID>", "--vault", "<vault>", "--fields", "label=notesPlain"]},
    {"args": ["item", "delete", "<item ID>", "--vault", "<vault>"], "reason": "delete it if it is the stale one"},
    {"args": ["item", "delete", "<other item ID>", "--vault", "<vault>"], "reason": "delete the other one otherwise"}
  ]
}
EOF
# read the first call's output, decide, then run one of the declared calls as an ordinary call:
op --reason "delete the stale test item" item delete <item ID> --vault <vault>
```

- The first call runs now, with the window and 1Password's prompt; it must be one that 1Password approves (a read or a
  write, not `whoami` alone). A line on stderr says until when the others may run.
- Later, run a declared call as usual (`op --reason "…" <args>`): with exactly the declared arguments, from the same
  session (Claude Code's, or the same shell) and the same directory, it runs once without a window; a line on stderr
  says so. You need not run them all.
- **Any other op call ends the pre-approval** (it then asks as usual), and so does a declared call run a second time.
  When you are done early, end it: `op-reason --pre-approve end`.
- Only `read`, `item`, `document`, `vault`, `user`, `group`, `account` and `whoami`; the same `--account` (or none) for
  every call; no stdin (a declared call that you give data on stdin, such as an item template or a document, does not
  pass). `minutes` is 1 to 10 (default 5); after it, the calls ask again.
- Declare only calls you may really run: the person approves all of them at once.

## When a call fails

| What you see | What happened | What to do |
| --- | --- | --- |
| exit 2, "There is no reason (--reason)" or "The reason (--reason) is empty" | no reason | add one and call again |
| the hook refused the command: "op-reason: this command runs the 1Password CLI itself (op …)" (Windows) | the command called `op` / `op.exe` directly, not through op-reason (nothing ran) | run the same call as `op-reason --reason "…" <op arguments…>`; not a denial by the person |
| exit 2, "The batch file … is not a batch", "The batch has …" or "Call N …" | the batch file is wrong (nothing ran) | fix it as the line says and run it again |
| exit 127, "A batch needs op-reason.exe" | op-reason.exe cannot run here (the PowerShell fallback runs one call at a time) | run the calls one by one |
| exit 2, "A pre-approval needs two calls…", "Call N runs op …, which cannot be approved ahead", "different accounts" | the pre-approval's file is wrong (nothing ran) | fix it as the line says, or use a batch or ordinary calls |
| "the pre-approval did not start (…)" after the first call | the first call was denied or timed out, or 1Password gave no session | as for a denied call: ask the user; the other calls would ask one by one |
| a declared call shows the window instead of passing | the pre-approval had ended (the time, another call, End now) or the call differs from the declared one | answer as for any call; do not declare again without asking |
| op's `[ERROR] … authorization prompt dismissed` | the person denied the prompt | do **not** call again; ask the user with options (retry now, skip, they run it themselves) |
| op's `[ERROR] … authorization timeout` | nobody answered the prompt | the same: ask, do not call again |
| exit 75, "Another op call is still waiting for its approval" | another call holds the lock while its prompt is open | tell the user; call again after that prompt is answered |
| exit 127 | `op.exe`, `op-reason.exe`, `launcher.ps1`, `powershell.exe` or `wslpath` was not found, or could not be started (the message says which) | tell the user; do not work around it with another op |
| exit 1 with an `op-reason:` line (`could not start op.exe`, `op-reason: launcher: …`, or `op-reason.exe ended without starting the call`) | op could not be started | report the line |
| op's `[ERROR] … invalid JSON provided` or `invalid JSON in piped input` from `op item create` / `op item edit`, after the approval | op read your stdin as an item template (below); from Windows PowerShell 5.1, a template piped to op-reason 0.12.1 or earlier starts with a byte order mark | do not call again as it is; without a template, give stdin `/dev/null` (`</dev/null`; `< NUL` in `cmd`); with one, pipe the whole template with `-`, or, with op-reason 0.12.1 or earlier on Windows PowerShell 5.1, write it to a UTF-8 file without a byte order mark and pass `--template <file>` with stdin from `NUL` (below); then call once |
| an `op-reason:` line that says the call runs through `launcher.ps1` instead | op-reason.exe did not start (Smart App Control, for example); the call went on through the fallback | nothing to do for this call; mention it to the user once |

Do not retry denied or timed-out calls: every retry shows another prompt, and people who see many prompts start
approving them out of habit, which defeats the rule "deny any prompt that comes without the window".

## Creating and editing items

`op item create` and `op item edit` read an item template (JSON) from stdin whenever stdin is a pipe or a file, with
or without `-`. op-reason gives op nothing to read when your stdin is a terminal, `/dev/null` or empty; anything else on
stdin is taken for the template.

- Add or change a field of an existing item with an assignment, stdin from `/dev/null`:

  ```sh
  op --reason "add how the token is used to the note of the item" \
    item edit <item ID> --vault <vault> 'notesPlain=Used by the deploy job.
  Scope: read-only.' </dev/null >/dev/null
  ```

  - Name the item by its ID and give `--vault`: a title can match more than one item.
  - An assignment replaces the field's whole value: to add to a note, write the old text and the new one together
    (you know the old text if you wrote it; reading it is another call).
  - A value may span lines: a newline inside the quotes is kept.
  - `>/dev/null`: op prints the whole item (with its values) after an edit.
  - Values in assignments are visible to other processes on the machine: never put a secret in one. Give a secret in a
    template on stdin (`op item create … -`) or let the user type it into 1Password.
- Create an item from a template: pipe the whole JSON and end the arguments with `-`
  (`printf '%s' "$json" | op --reason "…" item create --vault <vault> -`). Without a template, give `</dev/null`.
- On Windows, Windows PowerShell 5.1 (`powershell.exe`) puts a UTF-8 byte order mark (EF BB BF) in front of what it
  pipes to a program (`$json | op-reason --reason "…" item create --vault <vault> -`) when the console's input code
  page is UTF-8, whatever `$OutputEncoding` says: `[Console]::InputEncoding` adds it (PowerShell 7 adds none, unless
  `$OutputEncoding` is `[Text.Encoding]::UTF8`). op-reason takes the mark off an item template; op-reason 0.12.1 and
  earlier do not, and op fails with `invalid JSON in piped input`. With those, or to avoid the pipe, write the
  template to a file as UTF-8 without a mark and pass the file, with stdin from `NUL`; remove the file afterwards if
  it holds a secret:

  ```powershell
  [IO.File]::WriteAllText("$PWD\item.json", $json, (New-Object Text.UTF8Encoding $false))
  cmd /c 'op-reason --reason "create the login item for the staging admin" item create --vault <vault> --template=item.json < NUL'
  ```

  Through `op-reason.cmd` (where Smart App Control blocks op-reason.exe), leave out the last `-`: Windows PowerShell
  cannot pass a bare `-` to the script, and op reads a piped template without it.
- op-reason 0.9.0 and earlier passed a pipe to `op.exe` even for a terminal or `/dev/null` (from WSL, every call):
  `op item edit` then fails after the approval with `invalid JSON provided`. Tell the user to update op-reason instead
  of calling again.

## Secrets

- Never print secret values (to the terminal, files, logs or the conversation). `op read` prints the secret: pass it to
  the program that needs it (an environment variable, `op inject` into a file that is not committed) instead of
  showing it.
- Never ask the user to paste a secret. Ask for an `op://` reference (1Password: "Copy Secret Reference").
- Avoid `op run` for long-running programs (servers, watchers): op-reason keeps its lock and window until op exits, and
  every other op call waits (and gives up with exit 75 after 90 seconds). Resolve the values, start the program, and
  let op exit.

## SSH keys (op-reason's SSH relay)

Where op-reason's SSH relay runs (`op-reason.exe --ssh-agent`, in front of the 1Password SSH agent), every call that
signs with a key, such as `ssh`, `git push` or `git fetch` over ssh, `scp` or an ansible run, waits for the person to
allow it in op-reason's window, which shows you as the caller, the command, the destination and the reason.

- Give the reason in `OPREASON_SSH_REASON`, one sentence on what for and where to (the host or the repository), for
  every such command:
  - WSL or another POSIX shell: `export OPREASON_SSH_REASON='push the login fix to the review branch (github.com)'; git push`
    (`OPREASON_SSH_REASON='…' git push` works too, for that one command)
  - PowerShell: `$env:OPREASON_SSH_REASON = 'push the login fix to the review branch (github.com)'; git push`
- Where op-reason's hook runs (`op-reason --hook claude`, `codex` or `agy`: Claude Code, Codex CLI, Antigravity CLI):
  - A command that visibly signs (`ssh`, `scp`, `sftp`, `rsync` to a host, `git push`, `pull`, `fetch`, `clone`,
    `ls-remote`, `ansible`, `ansible-playbook`, `op-reason-ssh`) without `OPREASON_SSH_REASON` is refused with a message
    that names it. Run it again with the reason; that is not a denial by the person. A git command whose remotes
    (after `insteadOf`) the hook reads as HTTPS runs without one; when it is refused all the same, the hook could not
    tell, and over HTTPS no window opens: give the reason and run it again.
  - Any other command gets the description of your Bash or PowerShell call as its reason (Antigravity: your summary of
    the command), so that ssh run by a script still says what it is for; the window labels it "from the Bash tool's
    description". Write descriptions that say what a command is for, and give `OPREASON_SSH_REASON` yourself when you
    know that a command signs. Codex's calls have no description: there, give it for every command that may sign.
  - A command for another machine (`hc exec … -- git push` and other tools the user configured) takes the reason the
    same way, before the tool's command and as a quoted string (not a variable): the hook passes it on.
  - A command that mentions `OPREASON_SSH_REASON` is left as you wrote it. Do not set `OPREASON_SSH_REASON_SOURCE`:
    it tells the window that the reason came from a description.
- One answer covers one call: everything one command does (all connections of one `git push`, all hosts of one
  `ansible-playbook` run). A later command asks again. Put the work into as few commands as possible.
- Through Claude Code's PowerShell tool on Windows, the window cannot see the script, so it asks for each ssh process
  (each `ssh`, each `git push`) unless the person allows the whole call. Run one command that signs per tool call, with
  its reason, so that each window says what it is for.
- Give the tool call a long timeout (the person may take a minute); the window gives up after 60 seconds, and ssh then
  fails as if the key were refused.
- If ssh fails with `Permission denied (publickey)` or an agent error right after the window, the person denied it or
  did not answer: do **not** run it again; ask the user, as for a denied `op` call.
- Never point ssh at the 1Password agent directly (`\\.\pipe\openssh-ssh-agent`) or change `IdentityAgent` or
  `SSH_AUTH_SOCK` to get around the relay.

## Credential extension (`op-reason-cred`)

When the companion [`op-reason-cred`](https://github.com/pollenjp/op-reason-cred) extension is used for AWS, Google
Cloud, or other CLI credentials, op-reason's `PreToolUse` hook automatically injects `OPREASON_CRED_REASON`
(`pct:`-prefixed percent-encoded UTF-8) and `OPREASON_CRED_REASON_SOURCE` from the tool call's description or summary
for commands that run `aws`, `gcloud`, `terraform`, `tofu`, `terragrunt`, or `op-reason-cred` (plus any
`cred-commands` configured in `hook.json`).

- The hook **never denies** credential commands: environments without `op-reason-cred` or agents without descriptions
  (Codex) run unmodified.
- If you write `OPREASON_CRED_REASON` explicitly in the command, the hook leaves it alone; do not set
  `OPREASON_CRED_REASON_SOURCE` manually.
- Check whether `op-reason-cred` is installed with `op-reason --settings check extension.cred=installed` (read-only).

## op-reason's settings

`op-reason --settings` (`list`, `get`, `set`, `check`, `relay start|stop|restart`, `answers`) reads and changes
op-reason's own settings: the relay's mode and times, its scheduled task, the language, the notification sound, window
colors (normal and test presets plus per-role `#RRGGBB` overrides), where
this guide is placed, the read-only `extension.cred` status, and the answers the relay remembers.

- Reading is fine: `op-reason --settings list`, `get`, `check`, `answers`. `op-reason --settings` without a word opens the settings
  window on the user's desktop; for its words, `op-reason --settings help`.
- Change a setting (`set`, `relay stop`, `relay restart`, `forget-accounts`, `answers forget`) only when the user asks
  for that change. Never change one to get past a window, a refusal or a prompt (for example, never switch the relay to
  `show-only`, stop it, or forget its answer because a call was denied). Every change is recorded in the log with you as its caller.

## The log

```sh
op-reason-log              # the last hour
op-reason-log --since 1d   # the last day
op-reason-log --json       # one JSON object per call
```

Results: approved, approved (metadata) (the automatic read-only lookup of item or account IDs for links), ok (help and service account calls), passed (a call approved ahead that ran without a window),
denied, timed out, failed, refused (no reason, lock wait timed out, not run in a batch, not run: metadata lookup failed, …). On Windows, `op-reason --log` also lists the SSH relay's signatures (SSH allowed, passed, denied, timed out, …).
