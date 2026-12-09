# op-reason: an app started by a launcher is the root of its own call — design

- Date: 2026-12-10
- Status: approved. The user denied, by mistake, the key request of an app that connects to the agent's pipe itself
  (Orca, an Electron app, started from the Start menu). The record said `"call":{"rule":"parent","root":{"name":
  "explorer.exe"}}`: rule 3 made Explorer the root, so the denial held for every later request of Orca (started again
  or not) and would have held for every other app started from Explorer, for 60 minutes; an allow would have covered
  them all the same way. The user chose two changes: A, to list and forget remembered answers from the settings (another
  change), and B, this one: such an app is the root of its own call. This document records B and the implementer's
  decisions (§7).
- Builds on: `2026-11-17-ssh-relay-design.md` §5.2 (finding the root), §5.4 (remembering and forgetting), §7 (WSL
  calls); `2026-11-27-relay-process-tree-design.md` §3.1 (the tree).

## 1. What and why

Rule 3 of §5.2 ("else the client's parent") was written for a program that starts `ssh.exe` itself: herdr-core, a
deploy script, `git` run by an editor. The parent is the program whose work the ssh is, and a decision for it covers
the ssh it starts while it runs.

A client that is not `ssh.exe` breaks that reading. An app that speaks to the agent's pipe itself (Orca, other Electron
apps, a Git GUI with its own SSH stack) is the client; its parent is whatever started the app. When a person starts it
from the Start menu, the taskbar or the desktop, that is `explorer.exe`, a process that started nearly every program of
the session and lives as long as the session. A decision keyed by it:

- outlives the app: the app started again is the same call (a denial cannot be undone by restarting it);
- covers unrelated apps: any other app started from Explorer that asks with the same key and reason is the same call;
- is forgotten only when the time limit passes (Explorer does not end).

## 2. Goal, non-goals

Goal:

- When rule 3 would make a **launcher** the root (§3), the client itself is the root (rule `client`).
- Programs that start ssh themselves keep their root: a client whose parent is not a launcher is unchanged.
- Rules `wsl`, `claude` and `shell` are unchanged, and so is their order: the new rule only replaces the last step.

Non-goals:

- Forgetting a remembered answer from the settings (A, another change).
- Third-party launchers (PowerToys Run, Flow Launcher, Keypirinha): they are ordinary programs to the rules; an app
  started from one has that launcher as its root, as today. They can join the list later if they turn out to matter.
- The terminal answer: it stays with rule `shell`.

## 3. Launchers

A launcher is a process that starts programs it has nothing to do with, on behalf of the session or of the system, and
lives on: deciding for it decides for everything it started.

| OS | Launchers (by image name, without case on Windows; by `comm` on Linux) | Why each |
| --- | --- | --- |
| Windows | `explorer.exe` | the desktop shell: Start menu, taskbar, desktop and folder shortcuts, Win+R, the Run key and the Startup folder |
| | `sihost.exe`, `StartMenuExperienceHost.exe` | parts of the shell that start apps on some builds |
| | `userinit.exe`, `winlogon.exe`, `wininit.exe` | the logon chain (`userinit.exe` starts the shell and logon scripts) |
| | `services.exe`, `svchost.exe` | the service manager and the service hosts: services, Task Scheduler (`-s Schedule`), COM and packaged-app activation (`DcomLaunch`) |
| | `taskhostw.exe` | the host of scheduled tasks that run in-process |
| Linux | `systemd`, `init` | PID 1 (systemd, sysvinit, WSL's `/init`) and the user's service manager (`systemd --user`): units and desktop sessions start programs through them |

What is not a launcher: shells (rule 2 reads them), terminal programs (`WindowsTerminal.exe`, `herdr-core.exe`), editors
(`Code.exe`), `cron` (a scheduled job is its own program, as in today's case "no shell at all"), WSL's per-session
processes (`SessionLeader`, `Relay(N)`: one per terminal or command, not shared).

## 4. The rule

`roots::find`, after rules `wsl`, `claude` and `shell` found nothing:

```text
chain[1] is a launcher  →  rule client, root 0 (the client)
else                    →  rule parent, root 1 (as today)
```

A chain of the client alone stays rule `parent`, root 0 (as today: the parent is unknown, often because it was started
after the client, so a restarted Explorer gives the same root as this rule).

What follows from root 0:

- **Remembering** (§5.4 of the relay design): the mark is the client's PID and start time, the key and the reason. An
  answer ends with the app (checked on lookup and once a minute), so starting the app again asks again.
- **The window**: the caller is a program, the client's image (`Orca.exe`); the tree is the root alone (no head, nothing
  between, no client row), as for a chain of one process.
- **Records**: `call.rule` is `client`; `call.root` is the client's process; `caller.type` stays `program`.
- **`ssh.exe` started directly by a launcher** (a shortcut to `ssh.exe host`, a scheduled task whose action is
  `ssh.exe`): its root is that ssh, one call per ssh. Before, Explorer or the service host covered all of them.

### 4.1 Linux and WSL

`op-reason-ssh` uses the same rules (§7 of the relay design): its client is itself (it becomes `ssh.exe`), so the case
is an ssh started directly by systemd (a unit's `ExecStart=ssh -N …`) or by `init`. Before, PID 1 or the user's manager
was the root of every such ssh; now each ssh is its own call. The facts carry `"rule":"client"`; the relay reads it as
`client`. An older relay reads a word it does not know as `parent`, with the root the facts name, so the two work
together in either order.

Linux GUI apps that speak to an agent themselves are outside op-reason (it has no relay on Linux).

## 5. Tests

`tests/cases/roots.json` (run by the core's tests):

- Orca from the Start menu: `Orca.exe` ← `explorer.exe` → `client`, root 0.
- An Electron app's helper process: `Orca.exe --type=utility` ← `Orca.exe` ← `explorer.exe` → `parent`, root 1 (the app's
  main process is the program, unchanged).
- `ssh.exe` from a desktop shortcut: `ssh.exe` ← `explorer.exe` → `client`, root 0.
- A scheduled task's `ssh.exe`: `ssh.exe` ← `svchost.exe -k netsvcs -p -s Schedule` → `client`; the task's script
  (`powershell.exe` ← `svchost.exe`) stays `parent` (today's case).
- Names without case: `ORCA.EXE` ← `EXPLORER.EXE`.
- A launcher further up is not the client's parent: `ssh.exe` ← `Code.exe` ← `explorer.exe` stays `parent`, root 1.
- An app started from an interactive shell (`Start-Process`): `Orca.exe` ← `pwsh.exe` stays `shell`, root 0.
- Linux: `op-reason-ssh` ← `systemd` and `op-reason-ssh` ← `init` → `client`; a Windows name on Linux (`explorer.exe`)
  is not a launcher; `op-reason-ssh` ← `cron` ← `systemd` stays `parent` (today's case).

Besides the table:

- The core's unit tests check `Rule::Client.as_str()` and the launcher lists.
- `tests/ssh.test.sh` runs `op-reason-ssh` on a fake `/proc` whose parent is `systemd --user`: the facts say `client`
  with `op-reason-ssh` as the root.
- The relay's tests on Windows (`crates/op-reason-win/tests/relay.rs`) start the fake client from a copy named
  `explorer.exe` (the record says `client`, the root is the client's PID), and send the facts of a WSL call with
  `"rule":"client"` (the record keeps the word).

## 6. Documents

- `README.md`, `README.ja.md`: what a call's root is (the app that connects itself, when a launcher started it).
- `docs/architecture/README.md`: the rules of the relay and of `op-reason-ssh`, and `call.rule` in the records.
- `2026-11-17-ssh-relay-design.md` §5.2: a pointer to this document.
- `CHANGELOG.md`: an entry under Unreleased.

## 7. Decisions of the implementer

| Question | Decision | Why |
| --- | --- | --- |
| The rule's word | `client` (`Rule::Client`) | the record then says what the root is, as `parent` does; `alone` and `unbound` already name other cases |
| Where in the order | last, in place of rule 3's step | rules 1 and 2 already find a more telling root when they apply; a launcher above them changes nothing |
| Which parent is checked | the client's parent only | a launcher further up is the normal top of every chain (Explorer above a terminal); only a launcher as the immediate parent means "the client is the program" |
| `svchost.exe` as a launcher | yes | it hosts the Task Scheduler and app activation; a service host as the root would join unrelated tasks and apps for an hour |
| Linux too | yes, `systemd` and `init` only | the same reading holds (PID 1 is never the program whose work an ssh is), the change is narrow, and it keeps one set of rules |
| Third-party launchers | not listed | names vary and change; listed later if a record shows one |
| The chain of one process | stays `parent`, root 0 | changing an existing word in the records for no change in behavior would break readers of the log |
