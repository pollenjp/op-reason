# op-reason: characters that hide text, values inside command lines, and the facts of an ssh call — design

- Date: 2026-12-06
- Status: approved (while the SSH relay's window was given the full text of its command lines, three holes that were
  there before came up; the user decided to close all three. How to close them was left to the implementer: this
  document records the design and the implementer's decisions)
- Builds on: `2026-11-17-ssh-relay-design.md` §7 (`op-reason-ssh`) and §9 (masking),
  `2026-11-17-refs-in-window-design.md` §2.3 (how a reference is shown), `2026-11-26-modern-window-design.md` (the
  views). It changes how the facts of §7 of
  the relay design travel (§4 here)

## 1. What was found

1. **Characters that reverse or hide text.** The characters that change the direction of text (U+202E RIGHT-TO-LEFT
   OVERRIDE and the other Bidi_Control marks) and those that are not drawn (zero-width spaces and joiners, the byte
   order mark, variation selectors, tags) reached the windows, the toasts, the notifications and the log table as they
   were. A command, a reason, a directory, a branch or a process name could read as something else than it is
   (`fix`, U+202E and `gnp.exe` drawn as `fixexe.png`), or carry words nobody sees. Control characters were spaces
   already, and references turned the Bidi marks into spaces.
2. **Values inside command lines.** The relay masked the value of `--session` and `--secret-key` only when it was an
   argument of its own. Inside an argument that holds a command line, such as `bash -c "op read --session X"`,
   `eval 'op read --session X'` or ssh's remote command, each word between spaces went through the `name=value` rule
   alone: `X` stayed, and `API="a b"` came out as `API=*** b"`.
3. **The facts in `ssh.exe`'s environment.** `op-reason-ssh` put the facts of a call (the root's masked command line,
   the directory, the repository and branch, Claude Code's session, the reason) into `OPREASON_SSH_CALL`, added to
   `WSLENV`. An ssh configuration with `SendEnv` and a pattern that matches it (such as `*`) sends it to the server.

## 2. Characters that reverse or hide text

### 2.1 Which

- **Invisible**: the union of General_Category Cf and Default_Ignorable_Code_Point in Unicode 18.0: the twelve
  Bidi_Control marks (U+061C, U+200E, U+200F, U+202A–U+202E, U+2066–U+2069), ZERO WIDTH SPACE, NON-JOINER and JOINER,
  WORD JOINER and the invisible operators, SOFT HYPHEN, COMBINING GRAPHEME JOINER, the byte order mark, the Hangul
  fillers, the Khmer inherent vowels, the Mongolian variation selectors, the variation selectors (VS16 too), the
  interlinear annotation characters, the tags, the musical and shorthand format controls, and the reserved code points
  in those ranges. The table is `INVISIBLE` in `crates/op-reason-core/src/invisible.rs`; the PowerShell entry and the
  launcher copy it (`$script:Invisible`), and a test of `crates/op-reason-win` compares the copies with it.
- **Breaks**: the control characters (C0, DEL, C1) and U+2028, U+2029.

### 2.2 How they are shown

- An invisible character becomes its code point, `<U+202E>` (at least four hexadecimal digits); a break becomes a space.
  `invisible::line` does it; the PowerShell scripts have `Get-Shown`.
- The texts built for showing use it: the words of a command (`args::word`, `ssh::cmdline::word`), the reason
  (`args::normalize`, which now also folds C1 controls, U+2028 and U+2029 into spaces), the references (`refs::shown`),
  herdr's label, the line that names the holder of the lock, and the relay's values from other processes (`tidy`).
- Before any text of a window, a toast or a notification is built, the facts are made visible, whoever built them (an
  entry or an `op-reason-ssh` of an older release too): `contract::Facts::shown` in `ui::build` (op-reason.exe's window
  and toast, for calls from Windows and from WSL), `relay_ui::Facts::shown` in `relay_ui::build` and `pass_texts`,
  `WslCall::shown` when the relay decodes the facts of a WSL call, and `Get-Shown` in the launcher's `Build-Ui`.
- The log table (`op-reason --log`): control characters stay escapes (`\x1b`), U+2028 and U+2029 become `\u{2028}`,
  invisible characters `<U+202E>`.

### 2.3 How they are recorded

- Every record line (`log::line` for `log.jsonl`, `ssh-log.jsonl` and the settings' records; `ConvertTo-JsonLine` in
  the PowerShell entry) writes DEL, C1 controls, U+2028, U+2029 and the invisible characters as JSON escapes (`\u202e`;
  a surrogate pair above U+FFFF). A JSON reader gets the value as it was; the file, shown as it is, shows none of them.
  `op-reason --log --json` writes them the same way.
- The reason and the command are stored as they are shown (normalized, masked), so their invisible characters are
  stored as `<U+202E>`. The other values (the directory, the repository and branch, labels, process names, the masked
  arguments) keep their characters, escaped.

## 3. Values inside command lines

### 3.1 Words

`ssh::shell` splits a command line as a POSIX shell does: blanks (space, tab, newline) between words; single quotes take
everything up to the next single quote; double quotes take everything up to the next unescaped double quote, a
backslash escaping `\`, `"`, `$` and backquote in them; outside quotes a backslash takes the next character, and a
backslash before a newline joins the lines. An operator outside quotes is a word of its own (a run of `;`, `&` and `|`,
or one parenthesis). `$(…)`, backquotes and redirections are characters of a word.

### 3.2 Rules, word by word

- `--session` or `--secret-key`: the next word is masked, also when it comes after the end of an inner command line
  (`sh -c 'op read --session' X`).
- `--session=…` or `--secret-key=…`: what follows `=`.
- A word that starts with `-` or `op://` stays, unless it holds blanks: then the words inside it
  (`--command=op read --session X`).
- `name=value` (no blank before the first `=`): what follows `=` to the end of the word, closing the quote the `=` was
  in (`'a=***'`). A `name=value` word that holds blanks is masked whole, unless it stands where a command line stands
  (§3.3): there it is an assignment in front of a command (`GIT_SSH_COMMAND=*** git push`).
- Any other word that holds blanks: the words inside it, recursively, at most 8 levels deep (a deeper word that holds
  blanks is masked whole).

### 3.3 Where a command line stands

The words after a shell's `-c` (alone or in a group such as `-lc`; `sh`, `bash`, `zsh`, `dash`, `ksh`, `mksh`, `ash`,
`yash`, `fish` with `--command` too, `su`, `script`; also when another command runs them, as `sudo bash -c` or
`env A=1 sh -c`), after `eval`, after ssh's destination (its options read as `cmdline::destination` reads them), after
`cmd /c` or `/k`, and after `-Command` or `-c` of `pwsh` and `powershell`. An operator starts over. Only how a
`name=value` word that holds blanks is read depends on it, so a place it does not know only masks more.

### 3.4 Editing the line

Only the masked values change; the rest of the line stays as it was written, its spaces and quotes too. An edit inside
a word goes to the place in the text where its characters were, when they stood side by side there (no quote or escape
between them) and `***` means the same in their quotes; otherwise the whole word is written again in single quotes,
with its values masked (`eval 'op read --session '\''a b'\'''` becomes `eval 'op read --session ***'`).

### 3.5 A quote that does not close

The words before it are read as above. From the word whose quote does not close, the rest of the line is read in words
between blanks, quotes as plain characters: from the first word that could hold a value (after `--session`, or the
value of a `name=value`) to the end of the line becomes `***`. A line where nothing could hold a value stays as written
(`git commit -m it's done`).

### 3.6 Where it is used

`cmdline::shown`, which knows the program: the relay's window (the root's line and the ssh command), its records, and
the root's line that `op-reason-ssh` sends. `cmdline::mask` does the same without the program. `args::mask`, for `op`'s
own arguments, is unchanged: after `--` it already masks all but the command's name and the flags without a value.

## 4. The facts of an ssh call: on the command line

### 4.1 Why not the environment

- `SendEnv` names the variables of the environment that ssh sends to the server. With a pattern such as `*`,
  `OPREASON_SSH_CALL` goes too.
- Nothing on ssh's command line takes it out again. OpenSSH reads `-o` before its configuration files, so a
  `-o SendEnv=-…` finds an empty list; and `SendEnv -<pattern>` removes the patterns that match it, not a name out of a
  pattern: after `SendEnv *`, `SendEnv -OPREASON_SSH_CALL` leaves `*`. Seen with `ssh -G` of OpenSSH 10.5, and the
  same code is in `readconf.c`, `ssh.c` and `clientloop.c` of Windows OpenSSH 8.1, 9.5 and 10.4 (the versions Windows
  ships, and the newest).

### 4.2 The argument

- `op-reason-ssh` puts `-o#OPREASON_SSH_CALL=<base64 of the ASCII JSON>` first, before the caller's arguments (scp and
  sftp put `--` in front of theirs). `-o` takes a configuration line, and a line whose keyword starts with `#` is a
  comment to every OpenSSH (`process_config_line` in `readconf.c`). Base64 needs no quotes on a Windows command line.
- Size: the command line of `ssh.exe` (the program, the facts and the caller's arguments, quoted as Windows quotes them)
  stays within 32,000 UTF-16 units of the 32,767 that `CreateProcessW` takes. The JSON is cut as `encode` cuts it, to
  at most 8000 characters and to three quarters of the room left; when even its shortest form does not fit, the facts
  are left out, and `ssh.exe` runs without them (the relay asks for each signature, as when the facts cannot be
  collected).
- The environment: `ssh.exe` gets no `OPREASON_SSH_CALL` or `OPREASON_SSH_REASON`, and `WSLENV` loses its `OPREASON_…`
  items, so that nothing of op-reason's reaches `ssh.exe` through it.

### 4.3 The relay

- It takes the argument off the client's arguments when it comes right after the program (anywhere else such a text is
  the caller's word), before the command is shown, recorded, or read by the rules of roots and destinations.
- The facts of a WSL call come from the argument; without one, from `OPREASON_SSH_CALL` in the client's environment
  (an older `op-reason-ssh`). They are taken on trust as before (§10 of the relay design): a program of the user's can
  forge either.

## 5. Compatibility

- A new `op-reason-ssh` with an older relay: the relay finds no facts, treats the call as a WSL `ssh.exe` without
  `op-reason-ssh` (each signature asks) and shows the argument in the ssh command. They come in the same release, and
  the CHANGELOG says to update both.
- An older `op-reason-ssh` with a new relay: the facts come from the environment as before, made visible when decoded.
- Older entries (the WSL executable, the PowerShell entry) with a new runner: the window shows their facts made
  visible.
- `OPREASON_SSH_CALL` stays version 1; the payload and the records keep their fields.

## 6. Decisions of the implementer

| Question | Decision | Why |
| --- | --- | --- |
| Which characters | Cf and Default_Ignorable_Code_Point, without exceptions (VS16 and the zero-width joiner of emoji too) | An approval prompt is no place for a difference nobody sees. The Bidi marks alone would leave zero-width characters and tags (which hide whole ASCII texts); an emoji with VS16 shows `<U+FE0F>`, which is rare in commands and reasons |
| How they are shown | The code point, `<U+202E>` | A space or nothing would hide that something was there |
| How the records keep them | JSON escapes for every record line; the reason and the command as shown | A JSON reader keeps the value, the clue of a forgery stays, and the file shows nothing that reorders it |
| References | Code points instead of spaces | One rule everywhere; the PowerShell entry follows (the reference table) |
| The reason's breaks | C1 controls, U+2028 and U+2029 fold into spaces too | They broke lines in the window |
| A `name=value` that holds blanks | Masked whole, unless it stands in a command line | Always reading it as words shows half a value (`docker -e "PASSWORD=a b"`); always masking it whole hides the root command of `GIT_SSH_COMMAND=op-reason-ssh git push` |
| A quote that does not close | From the first word that could hold a value to the end of the line | Masking the whole line hides commit messages with an apostrophe; masking only the open word could leave a value |
| Depth | 8 levels | Real command lines go two or three deep (Claude Code's `bash -c` and `eval`) |
| How the facts travel | The argument (§4.2) | `SendEnv -…` cannot work (§4.1); `ssh -G` first would start another `ssh.exe` for every call and run `Match exec` twice; a file named in the environment needs cleaning up and a read over WSL's file server; another Windows process between would change the chain the relay reads |
| What the argument shows locally | Accepted: other users of the same Linux system can read a process's arguments (`ps`), not its environment | The facts hold no secrets (command lines are masked); a local user is a narrower audience than every server |
| One pull request | One, with a commit for each hole | The three touch the same files (`cmdline.rs`, `call.rs`, the relay's `conn.rs`) |

## 7. Tests

- Core: the table and how characters are shown and escaped (`invisible`), the reason and the command, the references,
  the log table, the facts made visible, the decoded facts of a WSL call; the shell's words, the rules inside command
  lines, wrapped lines, quotes that do not close, assignments with blanks, random lines that never panic; the argument
  of the facts (both ways, only right after the program, the room left).
- The call table and the reference table (Rust and the PowerShell entry), new cases for the reason, the command and
  references with invisible characters.
- `crates/op-reason-win`: the window and the toast of an `op` call, the relay's windows and toasts in every phase and
  language, the PowerShell tables against the core's; on Windows, a WSL call whose facts come on `ssh.exe`'s command
  line (the command recorded without them, the code points in the records, nothing raw in the file).
- `tests/wrapper.test.sh`, `tests/log.test.sh`, `tests/ssh.test.sh`, `tests/launcher.test.sh` and
  `tests/windows/launcher.test.ps1`: the payload, the log, the log table, the facts as the first argument and the
  environment of `ssh.exe`, the launcher's texts.
- By hand: `docs/manual-verification.md` H1–H6.
