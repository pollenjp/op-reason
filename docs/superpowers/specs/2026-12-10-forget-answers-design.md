# op-reason: list the relay's remembered answers and forget one from the settings — design

- Date: 2026-12-10
- Status: approved. The user denied by mistake a key request of a program that talks to the relay's pipe directly
  (Orca.exe, an Electron app; `call.rule` `parent`, its root `explorer.exe`). Every later request of that call failed
  at once with `"by":"deny"` for the time limit (60 minutes), and the only way out was to stop and start the relay. The
  user asked for a way to take such an answer back from the settings before the time limit. Of two approaches, the
  user chose both, in two pull requests: A (this document: list the answers and forget one) and B (a root that is a
  launcher such as `explorer.exe` gives way to the program that asks, in `ssh/roots.rs`; another pull request).
- Builds on: `2026-11-17-ssh-relay-design.md` §5 (per-call mode: the mark of a call and the answers the relay
  remembers), §8 (the relay's pipe) and §9 (the records); `2026-11-23-settings-design.md` §7 (the command line), §8.2
  (what the relay tells the settings) and §11 (the window); `2026-11-27-relay-process-tree-design.md` §4 (the answer
  for one ssh).

## 1. What and why

The relay keeps its answers in memory (`Book` in `ssh/decide.rs`): one per call (`calls`), one per ssh process
(`ssh`, Claude Code's PowerShell tool) and one per terminal (`terminals`). An answer goes when its root (or ssh
process, or shell) ends, when the time limit passes, or when the relay stops. Nothing outside the relay can see them.

A click on **Deny** by mistake is costly when the root lives on: a program started from Explorer, a terminal program.
Its requests fail for an hour. Restarting the relay forgets every answer, and 1Password asks to approve the relay
again.

This design lets the settings (the command line and the window) list what the relay remembers now and forget one
answer, or all of them. The next request of that call then asks in op-reason's window again.

## 2. Goal, non-goals, anti-goals

Goal:

- The settings list the answers the relay remembers now, each with:
  - the answer (`allow`, `allow-ssh`, `allow-terminal`, `deny`) and what it covers (the call, one ssh, the terminal);
  - the key (its comment in 1Password, else its fingerprint);
  - the root (name and PID) with the rule that found it, and the client that asked (name and PID);
  - the reason;
  - when it was given and how long it has left;
  - the ID of the `ssh-sign` record of the click.
- One answer can be forgotten by its record ID, or all of them at once: `op-reason --settings answers …` (with
  `--json`) and a group of the settings window, where denials stand out.
- After an answer is forgotten, the next request of its call opens the window again (tests on Linux and Windows).
- Each answer forgotten is an `ssh-forget` record in `ssh-log.jsonl`: which answer, and who asked (the window, the
  command line or the icon; a person or Claude Code; the process).
- The requests for the list and for forgetting go only through a way that the user's own processes on this machine
  can use (§4).
- These follow: the READMEs (English and Japanese), the guide for agents, the architecture document, the manual checks
  and the CHANGELOG.

Non-goals:

- Changing an answer (turning a denial into an allowance): forgetting it lets the next request ask.
- Forgetting from the relay's window or its toasts, and an item in the icon's menu (the menu opens the settings
  window, which has the group).
- The answers of show-only mode, which remembers none.
- The toasts' count of a call's signatures (`pass_window::Toasts`), which only counts.
- B: the roots of programs started by a launcher (another pull request).

Anti-goals (a failure even if it works):

- A request that arrives on the agent's pipe (also one forwarded from a remote host with `ssh -A`) lists or forgets
  answers.
- Another user of the machine, or a process on another machine, reaches the requests.
- An answer forgotten that the list did not show, or an answer the list showed that is still used after "forgotten".
- Forgetting an answer without a record.

## 3. Approaches

| | How the settings reach the relay | Verdict |
| --- | --- | --- |
| 1 | A new message on the agent's pipe (an agent extension, `op-reason-forget@…`) | Refused: the agent's pipe is what `ssh -A` forwards. A remote host's process could send it through the forwarded agent (anti-goal 1). The relay would also have to tell a forwarded connection from a local one before any `session-bind@openssh.com`. |
| 2 | A file that the relay watches (`forget.json` in the state folder) | Refused: no answer to the list without a second file, races between writers, and a reply (done, not found) has nowhere to go. |
| 3 | The icon window's registered messages (`WM_COPYDATA`) | Refused: any process on the desktop can send window messages to it, the reply is limited, and the relay may run without its icon. |
| **4** | **A second named pipe for the relay's control, for the current user only** | **Chosen**: the same protections as the agent's pipe (a DACL for the current user, `PIPE_REJECT_REMOTE_CLIENTS`), a name SSH never connects to, a request and a reply. |

## 4. The control pipe

- Its name is `\\.\pipe\op-reason-ssh-relay-ctl-<the relay's PID>`.
  - The PID keeps a relay of the tests apart from the user's relay, and tells the settings which relay they reach.
- The relay creates it at start, after its agent's pipe, with the same security as the agent's pipe (`pipe::Server`):
  - a DACL that gives the current user full access and nobody else (`D:P(A;;GA;;;<SID>)`);
  - `PIPE_REJECT_REMOTE_CLIENTS`: no client over the network;
  - the first instance with `FILE_FLAG_FIRST_PIPE_INSTANCE`: a process that took the name first makes the relay go on
    without the control pipe (recorded as `ssh-relay` `no-control` with the error in `detail`).
- SSH never connects to it: `ssh.exe`, `ssh -A` and the forwarded agent reach the agent's pipe only. The agent's pipe
  gets no new message.
- The settings find the relay as before, by the process that answers on the agent's pipe (`pipe::probe`, the default
  pipe or `--pipe`). They connect to the control pipe of that PID and check that its server is that process
  (`GetNamedPipeServerProcessId`) before they send anything. A pipe of that name served by another process is refused.
- One request per connection: a line of JSON (at most 64 KiB), a line of JSON back, then the relay closes it. Each
  connection has a thread of its own, so a client that never writes holds only its own thread. The settings wait at
  most ten seconds for the reply.

### 4.1 The requests

```json
{"v":1,"op":"list"}
{"v":1,"op":"forget","ids":["20261210T072351-25568-7"],"from":"cli","caller":"human"}
{"v":1,"op":"forget","all":true,"from":"window","caller":"human"}
```

- `from` is `cli`, `window` or `tray`, as the settings record it (`OPREASON_SETTINGS_FROM`).
- `caller` is `human` or `claude`, from the settings' own signs of Claude Code (`user::caller()`).

### 4.2 The replies

```json
{"v":1,"ok":true,"pid":4242,"now":1765351500,"limit":3600,"answers":[{"id":"20261210T072351-25568-7","answer":"deny","covers":["call"],"at":1765351431,"left":3531,"key":{"fp":"SHA256:…","comment":"GitHub"},"rule":"parent","root":{"pid":4321,"name":"explorer.exe"},"client":{"pid":25568,"name":"C:\\…\\Orca.exe"},"reason":"","distro":null}]}
{"v":1,"ok":true,"pid":4242,"forgot":[{"id":"20261210T072351-25568-7","answer":"deny",…}],"missing":[]}
{"v":1,"ok":false,"error":"…"}
```

- The answers come newest first.
- `covers` lists `call`, `ssh` and `terminal`: an "allow this terminal" covers its call and its terminal.
- `left` is in seconds: the time limit less the answer's age.
- An answer whose root (or ssh process, or shell) has ended, or that ran out, is forgotten before the list is made
  (the sweep of every minute, done at once).

## 5. What the relay remembers about an answer

- The book keeps, next to each answer, what the settings show of it (`decide::About`): the key's fingerprint and
  comment, the rule, the root and the client (PID and name), the reason and the WSL distribution.
  - The relay fills it from the request whose window got the click (the same facts as the `ssh-sign` record).
- An answer is known by the ID of its record. "Allow this terminal" keeps one answer in two places (the call and the
  terminal): the list shows it once, and forgetting it removes both.
- `Book::answers(now, alive)` sweeps and returns the answers; `Book::forget(id)` removes every place that holds that ID
  and returns what it removed; `Book::forget_all()` empties the book.
- A forgotten denial no longer covers the call: the next request of the call finds no answer, takes a ticket in the
  queue and shows the window (§5.5 of the relay's design).
- A request that waits for a window of its call when the answer is forgotten is not touched: it follows that window as
  before.

## 6. The command line

```text
op-reason --settings answers [--json] [--pipe <name>]              the answers the relay remembers now
op-reason --settings answers forget <id>… [--json] [--pipe <name>] forget these answers (record IDs)
op-reason --settings answers forget --all [--json] [--pipe <name>] forget every answer
```

- `--pipe` names the relay's agent pipe, for a relay started with `--pipe` (default `\\.\pipe\op-reason-ssh-agent`).
- The text follows the language: one line per answer (answer, what it covers, key, root with its rule, client,
  answered at, minutes left, record ID), "no answers are remembered" when there are none, and for `forget` one line per
  answer forgotten and one per ID not remembered.
- `--json` prints the relay's reply (§4.2) with `"v":1`; a relay that does not answer prints
  `{"v":1,"ok":false,"error":"not-running"}` (or `old-relay`, `failed`, with `detail`).
- From WSL, `op-reason --settings answers …` runs `op-reason.exe --settings answers …` as every word does.

| Command | 0 | 1 | 2 |
| --- | --- | --- | --- |
| `answers` | listed (also when none) | the relay does not run, is older than this op-reason (no control pipe), or failed | a usage mistake |
| `answers forget` | every ID forgotten (`--all`: also when none) | an ID not remembered (the others were forgotten), or the relay as above | a usage mistake |

## 7. The window

- A row at the bottom of the group **SSH relay**:
  - a label with the count (`Remembered answers: 2 (1 denied)`, 「覚えている答え: 2 件 (拒否 1)」), left out when the
    window is too narrow for it;
  - a drop-down list with one line per answer: answer (with what it covers), caller (root with its PID and rule, then
    the client), key, answered at and minutes left, record ID;
  - denials first (newest first among them), then the others, newest first;
  - denials drawn in red on a light red background (an owner-drawn combo box), so that the mistake stands out;
  - **Forget** (the chosen line) and **Forget all** (after a question); when the relay does not run or does not tell
    its answers, the list holds one greyed line that says so.
- The list is read with everything else: when the window opens, after every action and at **Refresh**.
- One row, not a list view: the window must still fit a 768-pixel screen (§21 of the settings design).
- Forgetting goes through the worker like every other action, with `from: window`.

## 8. The record

The relay writes one `ssh-forget` record per answer it forgot, to `ssh-log.jsonl`:

```json
{"v":1,"id":"…","event":"ssh-forget","time":"…","epoch":1765351500,"decision":"20261210T072351-25568-7","answer":"deny","covers":["call"],"answered":1765351431,"all":false,"from":"window","caller":"human","by":{"pid":9000,"exe":"C:\\…\\op-reason.exe","cmd":""},"key":{"fp":"SHA256:…","comment":"GitHub"},"rule":"parent","root":{"pid":4321,"start":0,"name":"explorer.exe","cmd":""},"client":{"pid":25568,"exe":"C:\\…\\Orca.exe","cmd":""},"reason":""}
```

- `decision` is the record of the click, as in `ssh-sign`.
- `by` is the process that connected to the control pipe.
- `op-reason --log` shows it as "SSH answer forgotten" with the answer and the record it came from.

## 9. Safety

- The control pipe accepts the current user's processes on this machine only (DACL, `PIPE_REJECT_REMOTE_CLIENTS`), and
  SSH never reaches it. A request forwarded from a remote host stays on the agent's pipe, which only passes agent
  messages.
- A program of the user's own account can forget answers, as it can stop the relay or click its window today (the
  README's "What it does not stop"). Each forget is recorded.
- The list shows what the `ssh-sign` records hold already (masked as there); it shows no command line.
- The settings send nothing until the control pipe's server is the relay that answers on the agent's pipe.

## 10. Tests

- Linux (`op-reason-core`):
  - `decide`: the list (one entry for "allow this terminal", newest first, swept first), forgetting by ID and all, and
    after forgetting a denial the call's next lookup finds nothing (the window asks again).
  - the control protocol: requests, replies, a bad line, unknown IDs.
  - the command line: the words, the text and JSON output and the exit codes, on the fake system whose relay holds a
    real book.
  - the log viewer: the `ssh-forget` line.
- Windows (`crates/op-reason-win/tests/relay.rs`, where `CI` is set, since it clicks):
  - Deny a call, list it with `op-reason.exe --settings answers --json --pipe …`, forget it, and the same call's next
    request opens the window again; the `ssh-forget` record names the answer and `from: cli`.
  - the control pipe's DACL is the current user's only, and an unknown ID exits 1.
- The settings window's screenshot on CI shows the new group.

## 11. Implementer's decisions

| Decision | Why |
| --- | --- |
| A second pipe named by the relay's PID, with the agent's pipe's security; the settings check its server's PID | approach 4 of §3; the PID ties the control pipe to the relay that answers on the agent's pipe, and a relay of the tests never meets the user's |
| The word is `answers` with `forget <id>…` and `forget --all` under it | the settings' words are nouns with their actions under them (`relay start`), and `forget-accounts` is about another thing |
| `--pipe` on `answers` only | the other words act on op-reason's relay, the one of its task; the answers of a relay started with `--pipe` are worth reading too, and the tests need it |
| One `ssh-forget` record per answer forgotten, with `all` | one line per answer reads like the `ssh-sign` records, and `op-reason --log` can name each |
| The relay writes the record, not the settings | the relay knows the answer it removed; a settings record without the answer's facts would say less |
| An answer forgotten while its window's call is still asking changes nothing for the requests that follow that window | they follow the window, not the book (§5.5 of the relay's design) |
| A relay that cannot create its control pipe goes on without it, with an `ssh-relay` `no-control` record | the agent's pipe matters more; the settings then say the relay does not tell its answers |
| The window shows the answers in one owner-drawn drop-down list in the relay's group, denials first and in red | a list view of four rows made the window too high for the runner's 768-pixel screen (CI); the mistake to take back is a denial, so it comes first |
