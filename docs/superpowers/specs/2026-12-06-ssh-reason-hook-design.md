# op-reason: a reason for every SSH call from an agent (the coding agents' hook) — design

- Date: 2026-12-06
- Status: approved (the user asked for a way that AI agents report the reason of each SSH call, and chose three parts:
  fill the reason from the description of Claude Code's tool call, ask for an explicit reason when a command visibly
  runs ssh, and pass the reason through the tools that run a command on another machine. This document records the
  design and the implementer's decisions. Codex CLI and Antigravity CLI were added before the merge, at the user's
  request: the word after `--hook` names the agent, §3)
- Builds on: `2026-11-17-ssh-relay-design.md` §7 (`op-reason-ssh` and `OPREASON_SSH_CALL`) and §9 (the records),
  `2026-11-27-relay-process-tree-design.md` (the relay's window), `2026-12-06-shown-text-and-ssh-facts-design.md` (the
  characters shown as their code points, §2; the facts on `ssh.exe`'s command line, §4)

## 1. The problem

The SSH relay shows the reason of a call, which it reads from `OPREASON_SSH_REASON`: on Windows from the environment
of the client (`ssh.exe`), from WSL through `op-reason-ssh` (`OPREASON_SSH_CALL`). Without the variable the window says
"no reason given".

- Agents rarely set it. Most of their SSH calls reach the window without a reason.
- A command that runs ssh further down (a script that wraps ssh, `make deploy`, ansible run by another tool) gives the
  agent no cue that a reason is needed.
- A command that an agent sends to another machine (`hc exec --on <machine> -- <command>`, and tools like it) starts
  there as a child of that tool's service, not of the agent: the variable the agent set on its own machine does not
  travel with it. The relay's records then show `caller: program` and no reason.

## 2. What op-reason adds

`op-reason --hook claude|codex|agy`: a hook that a coding agent runs before each shell command, with the call on stdin,
in the WSL executable (`op-reason`) and in `op-reason.exe`. The word names the agent (§3): Claude Code (its Bash and
PowerShell tools, <https://code.claude.com/docs/en/hooks>), Codex CLI and Antigravity CLI. It does three things:

1. **Fill the reason (part 1).** A command that does not mention `OPREASON_SSH_REASON` gets the tool call's
   `description` (agy: its summary of the command; Codex has none, §3.3) as its reason: the hook puts `OPREASON_SSH_REASON` (the description) and `OPREASON_SSH_REASON_SOURCE`
   (where it came from) in front of the command, as an `export` (Bash) or `$env:` assignments (PowerShell). Variables
   are inherited, so the reason reaches the ssh under git, ansible, scripts and `op-reason-ssh` alike.
2. **Ask for a reason (part 2).** A command that visibly runs ssh (§5) without mentioning `OPREASON_SSH_REASON` is
   denied, with a message that says how to write the reason and points to `op-reason --skill`. The agent runs it again
   with the reason. What the hook cannot see (ssh inside a script) is left to part 1.
3. **Pass the reason on (the tools that run a command elsewhere).** The hook reads a list of such tools from its
   configuration (§6, empty by default) and adds the reason to their command line in the form each takes
   (`hc exec --env K=V …`).

The hook only reads the call and prints an answer. It never approves a call: a rewritten command goes through the
agent's permission rules and modes as the agent wrote it would have.

## 3. The agents

### 3.1 One hook, one word per agent

Each agent sends its own JSON and takes its own answer; the rules of §4 to §6 are the same for all of them. Where an
agent cannot do a part, the hook does what it can.

| `--hook` | Agent and event | The command, and what stands for the description | Part 1 | Part 2 | Part 3 |
| --- | --- | --- | --- | --- | --- |
| `claude` | Claude Code, `PreToolUse` of the Bash and PowerShell tools | `tool_input.command`, `tool_input.description` | yes | yes | yes |
| `codex` | Codex CLI, `PreToolUse` with `tool_name` `Bash` (every shell command, on Windows too) | `tool_input.command`; no description | no | yes | yes |
| `agy` | Antigravity CLI, `PreToolUse` of `run_command` | `toolCall.args.CommandLine`, `toolCall.args.toolSummary` | yes | yes | yes |

- **Codex, part 1**: the input of `PreToolUse` has no description. The only "why" Codex keeps is `justification` of an
  escalated command, which reaches only the `PermissionRequest` hook, and that hook cannot rewrite. Reading the
  transcript was not taken: whether the call is written to it before the hook runs is not documented, and it is the
  agent's whole conversation. So Codex gets parts 2 and 3: a command that visibly runs ssh is denied, and a reason the
  agent wrote in front of `hc exec` is passed on.
- **The shell**: Claude Code names it (`Bash`, `PowerShell`); Codex and agy run PowerShell on Windows and a POSIX shell
  elsewhere, so the hook reads their commands by the platform it runs on (`op-reason.exe` is the Windows one).

### 3.2 Claude Code

| The call | stdout | exit |
| --- | --- | --- |
| left as it is (§4.1) | nothing | 0 |
| rewritten (part 1, part 3) | `{"hookSpecificOutput":{"hookEventName":"PreToolUse","updatedInput":{…}}}` | 0 |
| denied (part 2) | `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"…"}}` | 0 |

- `updatedInput` replaces the whole input, so it carries every field of the call's `tool_input` as Claude sent it
  (`description`, `timeout`, `run_in_background`, fields added later), with only `command` changed.
- No `permissionDecision` with `updatedInput`: Claude Code evaluates its permission rules against the input the hook
  returns, and the call goes through the normal permission flow. `"allow"` would skip the permission prompt, which a
  hook that only adds a reason must not do.
- The hook never exits 2 (which blocks a call). It refuses through JSON only, and on any trouble (input that is not a
  call, no `command`, input over 4 MiB, a wrong option) it prints nothing and exits 0 (a wrong option: exit 1 with the
  usage on stderr, which Claude Code reports as a failed hook and lets the call go on). The release build aborts on a
  panic, so nothing in the hook may panic.
- **The `plan` and `dontAsk` permission modes**: the hook prints nothing. The rewritten command (and, after a denial,
  the command with a reason) is what Claude Code's permission rules see, the words in front included; in these two
  modes nobody could approve a command that those words would make ask (`plan` runs read-only commands, `dontAsk`
  denies what the rules do not allow), so a call that would have run could fail. Whether `export NAME=…;` in front
  changes how Claude Code reads a command could not be checked against Claude Code itself while this was written (a
  manual check, S52, asks it); in the other modes the worst it can do is ask, and `describe` turns part 1 off.

### 3.3 Codex CLI

Codex 0.131 or later (`updatedInput`), `hooks.json` (<https://developers.openai.com/codex/hooks>):

| The call | stdout | exit |
| --- | --- | --- |
| left as it is | nothing | 0 |
| rewritten (part 3) | `{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"allow","updatedInput":{"command":"…"}}}` | 0 |
| denied (part 2) | the same denial as Claude Code's | 0 |

- Codex takes a new command only with `permissionDecision` `allow`, and refuses an `updatedInput` without it (the hook
  "fails" and the original command runs). In Codex this `allow` approves nothing: the new command still goes through
  Codex's rules, approval and sandbox. `updatedInput` holds `command` alone: Codex refuses keys it does not know.
- Codex sends `permission_mode` `default` or `bypassPermissions` only, so the quiet modes of §3.2 never match; with no
  part 1 there is no words in front to make a call ask.
- On Windows Codex runs the command in PowerShell unless the model picks another shell, which the hook cannot see.
  What part 3 adds is inert in any shell (§6.1).

### 3.4 Antigravity CLI

agy's `PreToolUse` with the matcher `run_command` (<https://antigravity.google/docs/hooks>). `decision` is required in
every answer:

| The call | stdout | exit |
| --- | --- | --- |
| left as it is | `{"decision":"allow"}` | 0 |
| rewritten (part 1, part 3) | `{"decision":"allow","overwrite":{"CommandLine":"…"}}` | 0 |
| denied (part 2) | `{"decision":"deny","reason":"…"}` | 0 |

- `allow` "proceeds, delegating to the next hook or default policy"; approving is `auto_approve`, which the hook never
  returns. `overwrite` is merged into the arguments; agy tells the model which keys a hook changed.
- The summary (`toolSummary`) is a few words ("Git status check"), shorter than Claude's description, and it is marked
  `agy-summary` (§4.3, §7).
- agy's input has no mode, so there are no quiet modes. On Linux and macOS `run_command` runs `bash -c` (not the
  user's login shell), on Windows PowerShell `-Command` (pwsh 7, else 5.1).
- agy lets a user's hook fail open (a non-zero exit, no JSON, a timeout: the call goes on).

## 4. Part 1: the reason from the description

### 4.1 When

The hook rewrites the command when all of these hold:

- the event is `PreToolUse` and the tool is `Bash` or `PowerShell` (other tools: nothing), and the permission mode is not
  `plan` or `dontAsk` (§3.2);
- the command does not mention `OPREASON_SSH_REASON` as a word (not followed by a letter, digit or `_`; any case in
  PowerShell): the agent gave a reason, or does something with the variable, and the hook leaves it to the agent;
- the description is not empty after the reason's normalization (control characters to spaces, runs of spaces folded,
  trimmed; the characters that change the direction of text or are not drawn as their code points, `<U+202E>`), cut
  to 500 characters as the relay keeps reasons;
- the command is not denied by part 2;
- `describe` is not turned off in the configuration (§6);
- for PowerShell, the script does not start with `using` or `param` (they must be its first statements).

### 4.2 The words put in front

Bash (also Git Bash's Bash tool on Windows, and zsh, which Claude Code may use for the tool):

```sh
export OPREASON_SSH_REASON='<description>' OPREASON_SSH_REASON_SOURCE=bash-description; <command>
```

PowerShell:

```powershell
$env:OPREASON_SSH_REASON = '<description>'; $env:OPREASON_SSH_REASON_SOURCE = 'powershell-description'; <command>
```

- `export` sets the variables for every simple command of the call (`cd x && git push`, loops, pipelines). A prefix
  assignment (`VAR=… cmd`) would reach the first simple command only.
- Each tool call runs in a fresh shell, so the variables never outlive the call.
- **Quoting.** The description goes into one single-quoted word. Bash: every `'` becomes `'\''`; nothing else is special
  between single quotes. PowerShell: every single-quote character becomes two of itself, and PowerShell counts four of
  them as quotes: `'` and the typographic `‘` `’` `‚` `‛` (U+2018–U+201B), so `Claude’s` must not end the string. The
  normalization has already turned newlines, NUL and other control characters into spaces. Tests run the rewritten
  command in bash and pwsh with descriptions full of quotes, `$`, backquotes, `\`, `;` and newlines, and compare the
  variable with the normalized description.
- PowerShell reads the typographic quotes as quotes only when they reach it as characters. Claude Code's PowerShell tool
  hands the script to PowerShell through an environment variable (UTF-16), so no code page stands between: the
  characters are those of the call. (Windows PowerShell 5.1 reading a BOM-less file in the ANSI code page would turn
  the bytes of some UTF-8 characters into `‘`; the hook never writes a file.)
- The words in front come first in the command, outside anything the lexer could misjudge: only their quoting keeps
  the description a string.

### 4.3 `OPREASON_SSH_REASON_SOURCE`

| Value | Meaning |
| --- | --- |
| unset or empty | the reason was given as such (by the agent, a person, or a program) |
| `bash-description` | the description of a call of Claude Code's Bash tool, put there by the hook |
| `powershell-description` | the same for Claude Code's PowerShell tool |

- `op-reason-ssh` reads it next to the reason and puts it into the facts of the call as `reason_source` (only with a
  reason; normalized, at most 50 characters), which go first on `ssh.exe`'s command line
  (`-o#OPREASON_SSH_CALL=<base64>`); like the reason, it is left out of `ssh.exe`'s environment. The facts stay
  version 1: older relays ignore the field, and a newer relay reads facts without it as a reason given as such.
- The relay reads it from the client's environment (Windows) or from the facts of a WSL call (on `ssh.exe`'s command
  line, or `OPREASON_SSH_CALL` in the environment of an older `op-reason-ssh`), makes it visible like the other facts
  (code points for the characters that hide text), records it in the `ssh-sign` record as `reason_source` (omitted
  when unset), and shows it above the reason (§7).
- A program under the call that sets its own `OPREASON_SSH_REASON` should also set (or clear)
  `OPREASON_SSH_REASON_SOURCE`; otherwise its reason is shown as the description.

## 5. Part 2: commands that visibly run ssh

### 5.1 What counts

The hook parses the command (§5.3) into simple commands, and looks at the program each runs (its file name, without a
directory, `.exe` and case):

| Program | Counts when |
| --- | --- |
| `ssh`, `scp`, `sftp`, `ssh-copy-id`, `sshfs`, `autossh`, `mosh`, `op-reason-ssh` | always, except `-V`, `-G`, `-Q` (`ssh`), `-h`, `--help`, `--version` |
| `rsync` | an argument names a remote path (`host:path`, `user@host:path`; not `rsync://`), or `-e`/`--rsh` is given |
| `git` | after its global options (`-C <dir>`, `-c <name=value>`, `--git-dir`, …) comes `push`, `pull`, `fetch`, `clone`, `ls-remote`, `remote update` or `submodule update`, without `-h`/`--help` |
| `ansible`, `ansible-playbook`, `ansible-console`, `ansible-pull` | without `--syntax-check`, `--list-hosts`, `--list-tasks`, `--list-tags`, `--version`, `-h`/`--help`, and without a local connection (`-c local`, `--connection local`, `--connection=local`) |
| names in `ssh-commands` of the configuration (§6) | always |

- A git remote over HTTPS uses no SSH key. The command line alone does not tell the remote, so the hook asks git for
  the configuration and leaves out a git command that stays off SSH (§5.5).
- The words that run a command look past wrappers and environment runners: leading assignments (`GIT_SSH_COMMAND=… git
  push`), `env`, `sudo`, `doas`, `nohup`, `time`, `command`, `builtin`, `exec`, `nice`, `ionice`, `stdbuf`, `timeout`,
  `setsid`, `xargs`, `watch`, `flock`, `unbuffer`, `chronic`, `nix develop|shell … --command|-c`, `uv|poetry|pipenv run`,
  `bundle exec`, `mise exec|x … --`, `direnv exec <dir>`, and the command of a shell's `-c` or of `eval` when it is a
  literal string (`bash -c 'git push'`), and the command after `--` of a tool of `forward` (§6).
- Commands inside `$( … )`, backquotes, `<( … )` and `>( … )` count; so do those in unquoted here-documents' `$( … )`.

### 5.2 What does not count

Words that are not run: quoted strings (`echo "ssh host"`, `git commit -m 'fix ssh'`), comments (`# then ssh`),
here-document bodies (`cat <<'EOF' … ssh … EOF`, the delimiter taken as written: `<<$EOF` ends at `$EOF`), arguments
(`grep ssh ~/.ssh/config`, `which ssh`, `man ssh`, `command -pv ssh`), a program name made of expansions (`$SSH host`),
case patterns, function names, the words of `[[ … ]]` (`[[ $c =~ ^(ssh|scp)$ ]]`), redirection targets, arithmetic,
array assignments and extended globs. PowerShell: strings (`'…'`, `"…"`, here-strings, also with the typographic
quotes), comments (`#`, `<# … #>`), variables and expressions at the start of a statement, keywords (`if`, `foreach`,
`function`, …), hash literals (also typed: `[pscustomobject]@{ ssh = 1 }`) and the labels of a `switch`
(`switch ($p) { ssh { … } }`).

### 5.3 The parsers

Two small lexers in the core, written for this purpose, not full shells:

- **Bash** (`hook/sh.rs`): words with their byte spans and whether they are literal (no expansion), operators (`;`,
  `&`, `&&`, `|`, `||`, `|&`, `;;`, `;&`, `;;&`, `(`, `)`, newline), redirections with their targets, comments,
  single, double and `$'…'` quotes, backslashes and line continuations, `$( … )` and process substitutions parsed in
  place (their words keep spans in the command; a subshell's `)` inside them does not end them), backquotes and
  literal `-c` strings parsed as text of their own, here-documents (several on one line, `<<-`, quoted delimiters, the
  delimiter as written) and here-strings, `${ … }`, `$(( … ))` and `(( … ))`, `[[ … ]]` (its `(`, `)`, `|`, `&`, `<`
  and `>` belong to its words), reserved words, `for`/`select` lists, `case` patterns, function definitions, array
  assignments and extended globs.
- **PowerShell** (`hook/ps.rs`): statements split at `;`, `|`, `&&`, `||`, newlines, braces and parentheses; the call
  operator `&` and dot-sourcing; strings and here-strings with their escapes (backquote, doubled quotes, the typographic
  quotes), `$( … )` and `@( … )` parsed in place, comments, line continuations, `@{ … }` skipped (also after a type),
  assignments (`$out = git push` runs `git push`; `$env:NAME = '…'` is kept for §6.1), keywords, `switch` labels,
  redirections.
- Anything they cannot follow (an unterminated quote, more nesting than 64) makes the hook skip parts 2 and 3: the
  call is not denied and no `forward` argument is added. Part 1 needs no parsing (the words go in front), so it still
  applies. Each run is linear in the command's length; a test feeds random text to both and expects no panic.

### 5.4 The message

`permissionDecisionReason`, in op-reason's language (as its other messages): what was seen (`git push`), how to give a
reason in that shell (`export OPREASON_SSH_REASON='…'; git push …`, or `$env:OPREASON_SSH_REASON = '…'; git push …`: the
form that part 1 uses, so that the reason reaches every command of the call and the references of §6.1), what a good
reason says (what for, and where to: the host or the repository), that the reason is shown in the window where the
user approves the SSH key, and `op-reason --skill`. With tools in `forward`, it adds that a command for another
machine takes the reason the same way.

The message also says that the refusal is not the user's, and that over HTTPS no window opens: the hook could not tell
that the command stays off SSH (§5.5), and the agent gives the reason all the same. Agents that read only "the user
approves it in a window" held back from running the command again.

### 5.5 git that stays off SSH

A git command of §5.1 does not count when the hook can show that it reaches no URL over SSH (`hook/git.rs`). Where git
reaches its remotes over HTTPS (a remote `https://…`, or `url.https://github.com/.insteadOf git@github.com:` with a
credential helper, as an agent's environment may set in `GIT_CONFIG_*`), the refusal and the second run bought
nothing: no SSH key, no window.

- **What it reads.**
  - It asks git itself: `git -C <cwd> -C <dir>… <-c and --git-dir of the command> config -z --show-scope --get-regexp`
    for `remote.*.url`, `remote.*.pushurl`, `url.*.insteadOf` and `url.*.pushInsteadOf`.
  - So the configuration files, `include`s, the command's `-c` and the `GIT_CONFIG_*` variables of the agent's
    environment (which the command inherits) count as they do for the command.
  - `<cwd>` is the call's `cwd` (Claude Code, Codex and agy send it); without it nothing is left out.
  - `<dir>`s are git's own `-C` and the `cd`, `pushd`, `Set-Location` and `Push-Location` before the command in the
    same tool call, in the order the lexer ends its commands; Git Bash's `/c/…` is read as `C:/…` on Windows.
- **The URLs it checks.**
  - An explicit repository (the first argument, or `push --repo`): a remote's URLs (for a push, its `pushurl`s, or its
    URLs rewritten by `pushInsteadOf` first), or the URL itself, rewritten as git does (the longest prefix wins).
  - No repository, `--all`, `--multiple`, `remote update`, or a word that is neither a remote nor a URL (a group of
    remotes): every URL of every remote.
  - `fetch`, `pull` and `push` may go on into submodules (unless `--no-recurse-submodules`), and `submodule update`
    reaches them: with a `.gitmodules`, the submodules' URLs (the superproject's `submodule.<name>.url` first; a
    relative URL against each remote of the superproject) and the remotes of those checked out.
  - `clone`: every argument (the directory too, which is a path), rewritten by the configuration that is not the
    current repository's (`local` and `worktree` scopes are left out), with the clone's `-c`/`--config`.
- **A URL without SSH**: `http://`, `https://`, `git://`, `file://`, `ftp://`, `ftps://` and paths (a drive letter
  on Windows). Every other scheme, `<transport>::<address>` (a remote helper may run ssh) and `[user@]host:path` count
  as SSH.
- **When it cannot tell, the command counts as before.**
  - Not git itself: a wrapper (`sudo`, `env -i`, `nix develop`, `xargs`, `timeout`, …), a shell's `-c` string, the
    command of a `forward` tool (it runs elsewhere).
  - A word it needs is not literal (`git push "$REMOTE"`, `git -C "$d"`); a refspec may be (`git push origin
    "$(git branch --show-current)"`).
  - A `cd` it cannot follow (`cd`, `cd -`, `cd ~`, `cd "$D"`, `popd`, `Pop-Location`, `Set-Location` with other
    parameters).
  - An earlier git command of the call changes the configuration (`config`, `remote` but `update`/`show`/`get-url`,
    `submodule` but `update`/`status`/`foreach`/`summary`, `init`, `clone`, `worktree`).
  - The command mentions `GIT_CONFIG`, `GIT_DIR`, `GIT_COMMON_DIR`, `XDG_CONFIG_HOME`, `HOME=` or `$env:HOME`
    (any case): it may change what git reads. `--config-env` likewise.
  - git fails, is missing, or takes more than 2 seconds; no remote at all; a `clone` with `--recurse-submodules`; a
    checked-out submodule with submodules of its own, or `submodule update --recursive` with one not checked out.
- The command is not changed otherwise: part 1 still fills the reason from the description, which the window shows if
  something under the command does use ssh after all.

## 6. The configuration

`hook.json`, read on each call (a missing file means the defaults; a file that cannot be read or parsed means the
defaults too, with a line on stderr, which Claude Code shows only in its debug log):

| Where | Path |
| --- | --- |
| any | `OPREASON_HOOK_CONFIG` (a path), when set |
| WSL, Linux | `${XDG_CONFIG_HOME:-~/.config}/op-reason/hook.json` |
| Windows | `%LOCALAPPDATA%\op-reason\hook.json` (next to `settings.json`) |

```json
{
  "describe": true,
  "require": true,
  "ssh-commands": [],
  "forward": [
    { "command": ["hc", "exec"], "env": ["--env", "{name}={value}"] },
    { "command": ["hc", "run"], "env": ["--env", "{name}={value}"] }
  ]
}
```

- `describe` (default `true`): part 1. `require` (default `true`): part 2. `ssh-commands` (default empty): more program
  names that part 2 counts (wrappers of ssh of your own). `forward` (default empty): part 3.
- A `forward` entry: `command`, the words a command starts with (the program by its file name without `.exe`, then the
  words that must follow it exactly); `env`, the arguments to add for each variable, where `{name}` and `{value}` are
  replaced. The hook adds them right after the `command` words, so before `--` and before the tool's own arguments.
  The words after the first `--` are the command run elsewhere (part 2 looks at them). Entries that are not of this
  shape are skipped.
- `hook.json` is not a setting of `op-reason --settings`: it is written by hand or by a configuration manager, and
  `op-reason.exe` never writes it.

### 6.1 Part 3: what is added

For each command of a `forward` tool that does not already mention `OPREASON_SSH_REASON`, the hook writes the `env`
arguments of each variable right after the `command` words, with the value as a literal:

| The reason | The values (same in Bash and PowerShell) |
| --- | --- |
| filled by part 1 | `OPREASON_SSH_REASON=pct:<the description, percent-encoded>`, `OPREASON_SSH_REASON_SOURCE=bash-description` (or `powershell-description`) |
| a literal string assigned in the command: in front of the tool's command (`OPREASON_SSH_REASON='…' hc exec …`, `env OPREASON_SSH_REASON=… hc …`), or before it (`export OPREASON_SSH_REASON='…';`, an assignment alone, `$env:OPREASON_SSH_REASON = '…';`) | `OPREASON_SSH_REASON=pct:<that string, percent-encoded>` (no source: a reason given as such) |
| anything else: an expansion (`OPREASON_SSH_REASON="$R"`), an append, `unset`, a mention without an assignment | nothing |

With the README's example, `hc exec --on m -- make deploy` with the description "Deploy the site" becomes, after the
words in front, `hc exec --env OPREASON_SSH_REASON=pct:Deploy%20the%20site --env
OPREASON_SSH_REASON_SOURCE=bash-description --on m -- make deploy`.

- **Only inert text is written into the command.** `pct:` and percent-encoded UTF-8 keep letters, digits, `_`, `.` and
  `-` and write every other byte as `%XX`; the `env` arguments of `hook.json` may hold only letters, digits and
  `_ = : . / + - %` (not starting with `=`, not `--%`), and an entry that holds anything else is skipped. None of these
  characters means anything to bash, zsh or PowerShell, inside quotes, here-documents or out. So when the lexer
  misjudges a place (a review found two such shapes before this was written: a subshell inside `$( … )`, a
  here-document ended by `$EOF`; both are fixed and tested), what lands there is text, never code: the description
  cannot run. References to the variables (`"${OPREASON_SSH_REASON}"`) would expand there.
- References would also be wrong in another way: a prefix assignment applies to the command's environment, not to the
  expansion of its own arguments, so `OPREASON_SSH_REASON='…' hc exec --env OPREASON_SSH_REASON="$OPREASON_SSH_REASON"`
  passes an empty value. A reason that is not a literal is not passed on (the other machine shows "no reason given",
  as before), rather than passed on empty.
- The other machine decodes it: `op-reason-ssh` and the relay take a value of `OPREASON_SSH_REASON` that starts with
  `pct:` as percent-encoded UTF-8 (a value that does not decode stays as it is). That needs op-reason of this version
  or later on the other machine.
- Only words that the shell parses as words of the command get arguments: not words inside a `-c` string, `eval` or
  backquotes.
- Percent-encoding also keeps Windows PowerShell 5.1 from splitting the argument: it passes an argument with `"` or a
  trailing `\` to a program without escaping them.

## 7. The window, the records, `op-reason-log`

- **The window** (relay): the label above the reason says where a description came from: "Reason (from the Bash tool's
  description)" / 「理由 (Bash の説明から)」, the same with PowerShell, and "Reason (from Antigravity's summary of the
  command)" / 「理由 (Antigravity のコマンドの要約から)」. A reason given as such keeps the label "Reason" / 「理由」.
  The toast keeps its text.
- **`ssh-sign`**: `reason_source` next to `reason`, when the call carried one.
- **`op-reason-log`**: a reason from a description starts with "(description)" / 「(説明から)」, one from agy's summary
  with "(summary)" / 「(要約から)」; `--json` prints the record with `reason_source`.

## 8. What it does not do

- It does not make the reason true. The description is what the agent wrote about the command, and the agent can write
  any reason. As elsewhere in op-reason, the window shows facts and claims, not proofs.
- It does not see ssh hidden in a script, an alias or a function (part 1 fills those), nor a command built at run time.
- §5.5 reads the configuration as the hook's process sees it. A shell profile that sets `GIT_CONFIG_*` for the tool's
  shell, or a `cd` inside a subshell (`(cd a); git push`), can make it read another configuration or directory than the
  command's. Such a git command over SSH then runs with the description as its reason; the window still asks.
- A reason passed on to another machine reads well there only with op-reason of this version or later (§6.1); an
  older one shows the encoded text.
- A Windows command that runs Linux commands through `wsl.exe` does not pass the variables into WSL (that takes
  `WSLENV`); `hc exec` and tools like it are the way part 3 covers.
- Another hook that also rewrites the same call: Claude Code does not say which one wins; Codex runs its hooks side by
  side on the original input and keeps the rewrite of the one that ends last; agy keeps the most restrictive decision
  and does not say how two `overwrite`s combine. Use one hook that rewrites a call.
- In auto mode, Claude Code documents that a command hook in settings may change Bash and PowerShell calls without a
  denial; where a denial "a hook changed this call's input after auto mode reviewed it" comes, Claude repeats the
  changed command, which already mentions `OPREASON_SSH_REASON`, and the hook leaves it as it is.
- Gemini CLI and other agents: not covered (their hooks take other input). The variables are the same for them.
- Codex: what the model types into a running session (`write_stdin`) and what the person types (`!cmd`) do not pass the
  hook.

## 9. Registering it (outside this repository)

The hook is registered in Claude Code's settings (`~/.claude/settings.json`), in exec form so that no shell parses the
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

On Windows the command is `op-reason.exe` (with its path when it is not in `PATH`), and `"onFailure": "continue"` keeps
a failed hook from blocking the call on a Windows without Git Bash.

Codex reads `~/.codex/hooks.json` (`%USERPROFILE%\.codex\hooks.json`), and runs a hook only after the person trusts it
in `/hooks`; the command is a string, run by bash (PowerShell on Windows, where `commandWindows` replaces it):

```json
{
  "hooks": {
    "PreToolUse": [
      { "matcher": "Bash", "hooks": [{ "type": "command", "command": "op-reason --hook codex", "timeout": 10 }] }
    ]
  }
}
```

agy reads `~/.gemini/config/hooks.json` and a trusted workspace's `.agents/hooks.json`; the top-level key names the hook,
and the command is a string, run by `sh -c` (`cmd /c` on Windows):

```json
{
  "op-reason": {
    "PreToolUse": [
      { "matcher": "run_command", "hooks": [{ "type": "command", "command": "op-reason --hook agy", "timeout": 10 }] }
    ]
  }
}
```

## 10. Tests

- Core unit tests: each agent's JSON in and out (Codex's `allow` with the command alone, agy's decision in every answer,
  the shell by platform); the Bash and PowerShell lexers (spans, literals, nesting, here-documents, every false positive of
  §5.2), the detection of §5.1, git that stays off SSH (§5.5: the URLs, the rewrites and the plans in memory; remotes,
  `insteadOf`, `GIT_CONFIG_*` and submodules with git itself in temporary repositories, skipped without git), quoting, the rewrite, `forward` (inert values, literals only, and what is added after
  the words in front is inert for the shapes the review found), a description or summary with characters that hide
  text (their code points in the reason), the configuration, the JSON in and out, random input; `reason_source` in the
  facts on `ssh.exe`'s command line, made visible when they are decoded.
- Black-box tests (`tests/hook.test.sh`): the WSL executable on JSON calls; the rewritten commands run in bash and in
  pwsh, and the variables they see compared with the descriptions; a fake `hc` gets the encoded reason; a description
  full of command substitutions, with the shapes the review found, runs nothing in bash. `op-reason-ssh`
  (`tests/ssh.test.sh`) carries `reason_source` in the facts on `ssh.exe`'s command line, not in its environment, and
  decodes `pct:` before it shows the reason (a U+202E as `<U+202E>`).
- The relay (Windows CI): a WSL call with `reason_source` (in the facts on `ssh.exe`'s command line, and in
  `OPREASON_SSH_CALL` of an older `op-reason-ssh`) and a Windows client with `OPREASON_SSH_REASON_SOURCE` are recorded
  with it; the window's label in both languages (portable test).
- By hand: [manual-verification.md](../../manual-verification.md), S47–S52 (the labels, a denial and the second run,
  PowerShell, `hc exec`, Manual mode with an allow rule), S53 (Codex), S54 (agy) and S55 (git over HTTPS).
