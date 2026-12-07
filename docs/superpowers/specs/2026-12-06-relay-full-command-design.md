# op-reason: the relay's window says how long a cut command is, and opens it in full — design

- Date: 2026-12-06
- Status: approved. The user looked at the relay's window for an ssh from WSL (through `op-reason-ssh`, with the process
  tree) and could not tell what the command did before answering: the root command's box and the ssh command's small
  line were cut. The user asked that the window keep cutting them by default (at 200 and 300 characters), always say
  how many characters there are in all, and open the whole command only when a button is pressed, so that a long one
  never slows the window down. Of a window of its own and a box that scrolls in place, the user chose the window of its
  own. This document records the design and the implementer's decisions (§11).
- Builds on: `2026-11-17-ssh-relay-design.md` §6 (the window), §7 (`OPREASON_SSH_CALL`) and §9 (the records);
  `2026-11-26-modern-window-design.md` §4.7 (the root command) and §4.13 (a window taller than the screen);
  `2026-11-27-relay-process-tree-design.md` §3 (the tree, the box at its row, the small lines, the frames).

## 1. What and why

The window cuts the commands it shows in three places:

- the root command's box shows the first 200 characters of the root's line when no wrapper comes off it
  (`Root::shown`), and the command inside a wrapper from the record's line, which holds 1000 characters (`CMD_MAX`);
- the ssh command (the client's line) is cut at 300 characters before it reaches the window, for its small line, for
  the line among the facts and for the box of a request without a root;
- a window taller than its screen cuts the box to the lines that fit (§3.6 of the process tree design).

Nothing in the window says that a command was cut or how long it is, and nothing shows the rest: the whole line (up to
1000 characters) is only in `ssh-log.jsonl`. For a WSL call it is worse: `op-reason-ssh` cuts the root's line at 1000
characters before it sends it, so the relay never has more. A command that writes a file on another host through ssh
easily runs past 1000 characters, and what it does may be in the part that is cut.

Drawing a whole command in the window does not work: the window lays itself out for its screen, so a longer box would
move the buttons (and on a short screen push them out), and a long command would be laid out and drawn at every frame.

## 2. Goal, non-goals, anti-goals

Goal:

- The window keeps what it shows by default: the box at 200 characters of the line or the command a wrapper holds, the
  ssh command at 300, the steps for a short screen.
- When it shows less than the whole of a command line, a row under it says how many characters the line has in all
  (`1,234 chars`, 「全 1,234 字」) and holds a button, **Show full text** (「全文を表示」).
- The button opens the line in full in a window of its own (§5). The text of that window is built only when the
  button is pressed.
- The relay holds each line in full for it, up to 32,000 characters (`FULL_MAX`), apart from the records' 1000; for a
  WSL call, `op-reason-ssh` sends the root's line in full as far as `OPREASON_SSH_CALL` holds it (§4).
- The masking is the same as today's in the full text: `--session` and `--secret-key` values and `name=value` values
  read `***`.

Non-goals:

- The window of an `op` call (the other face of `op-reason.exe`) and the PowerShell launcher's window.
- The command lines of the processes between the root and the client (they do not travel to the window; §1 of the
  process tree design).
- The records: `ssh-log.jsonl` keeps its form and its 1000 characters per command line.
- Showing the line breaks of a command: the masking writes control characters as spaces, in the box and the records
  alike, and the full text is the same masked line.

Anti-goals (a failure even if it works):

- The approval window moves its buttons, gets a default button or answers a key because the full-text window opened,
  closed or took the focus.
- The full-text window takes the focus by itself, or covers 1Password's prompt after a click that allows.
- A double click on the full-text window's close button answers the approval window underneath.
- A value that the masking hides shows in the full text, in a record or anywhere outside the relay's memory.
- The approval window lays out or draws a whole line of thousands of characters.

## 3. In the approval window

### 3.1 The lines

Each request has up to two command lines that the window shows in part:

| Line | Where the window shows it |
| --- | --- |
| The root's line (a call with a root, except Claude Code's PowerShell tool, whose launcher holds no command) | the box under the root's row, and under it the rest of the line (with the box's command as `…`) when a wrapper came off |
| The client's line (the ssh command) | its small line under the client's row (among the facts when the window has no tree), or the box under the client's row for Claude Code's PowerShell tool, or the box of a request without a root |

When the root is the client itself (`ssh` typed in a terminal) the two are one line: the window gives it one row.

### 3.2 The row

A row under the last part that shows the line (the box and its note, or the small line, or the facts' line):

- at its right end (inside the frames, where the boxes end), the count in the tertiary color (10 DIPs), then the
  button: a pill 18 DIPs high on the surface color, its border and its label (10 DIPs, bold) in the accent color;
- the button answers a press and a release on it, like the window's other controls, and takes no press for the first
  400 ms after the buttons appear or after the full-text window closes (§5.4);
- the hand pointer over the button;
- the button is in the window that asks only. The windows while 1Password asks (after a click that allows, show-only,
  and a request that 1Password is slow to answer) give the count alone: 1Password's prompt is up or comes, and the
  full-text window, above the approval window, could cover it; a double click on its close button could land on that
  prompt (the arming of §5.4 guards op-reason's buttons only), Esc pressed for it could reach the prompt, and a click
  into it brings op-reason to the front, where 1Password may bring a prompt that it kept behind its icon.

The row is there when the window shows less than the whole line:

| Line | When |
| --- | --- |
| The root's line, its box showing the line itself | the line is longer than 200 characters |
| The root's line, a wrapper came off (the box and the note show the record's line) | the line is longer than the record's 1000 characters, or its length is not known (§4.3) |
| The client's line | the line is longer than 300 characters |
| One line for the root and the client | the line is longer than 300 characters (its small line shows the most) |

And always for the line in the box when the window cuts the box to fit its screen (step 5 of §3.6 of the process tree
design): the row is counted in before the box is cut, so that the window still fits.

The count is the line's length in characters (Unicode scalar values), grouped by thousands with commas. A WSL root's
line sent by an older `op-reason-ssh` that cut it at 1000 characters says `over 1,000 chars` (「1,000 字より長い」).

### 3.3 What the window holds

The window holds the lines as the relay has them (§4), at most 32,000 characters each, and lays out only the count and
the button's label. No layout is made of a whole line, and nothing of it is drawn.

## 4. The lines in full

### 4.1 On Windows

The relay reads the command lines of the client and of its chain whole (Windows caps a command line at 32,767
characters) and masks them as before (`cmdline::mask`, then `display`). The line the window holds is that masked line,
cut after 32,000 characters (`FULL_MAX`, with `…` when cut). The record's line, the box's 200, the note and the 300 of
the ssh command come from the same masked line, as today.

### 4.2 From WSL: `OPREASON_SSH_CALL`

`op-reason-ssh` masks the root's line on Linux, as today, and now sends it whole:

- `root.cmd` is the masked line, as long as the JSON fits; when it would not fit, the line is cut to the longest that
  fits (with `…`), not shorter than the records' 1000 characters; then the steps of today follow (300 and 100
  characters, then none).
- `root.cmd_chars` (new) is the masked line's length in characters before any cut. It is sent with every call.
- The JSON is at most 32,000 characters (was 8000): `OPREASON_PAYLOAD` of `op` calls passes 32,000 characters through
  `WSLENV` already, and a Windows environment variable holds 32,767.
- The version stays 1: a relay that does not know `cmd_chars` reads past it, and cuts `root.cmd` at 1000 characters for
  its window and its records as before.

### 4.3 What the relay makes of it

- The record's line, the box and the note: `root.cmd` cut at 1000 characters, as before.
- The line in full: `root.cmd` (at most 32,000 characters), its length `cmd_chars`.
- An older `op-reason-ssh` sends no `cmd_chars`, and cuts the line at 1000 characters with `…`: a line without
  `cmd_chars` that ends with `…` is taken as cut, its length not known (§3.2).

## 5. The full-text window

### 5.1 What it shows

- Its caption: 「起点のコマンドの全文 · bash (pid 4200)」 / "Root command in full · bash (pid 4200)" for the root's
  line, 「ssh のコマンドの全文」 / "ssh command in full" for the client's line.
- A line above the text, in the secondary color: 「全 1,234 字」 / "1,234 chars", or 「全 45,678 字のうち先頭 32,000 字」
  / "The first 32,000 of 45,678 chars" when the relay holds the line cut, or 「先頭 1,000 字 (WSL の op-reason-ssh は
  これより先を送っていません)」 / "The first 1,000 chars (op-reason-ssh in WSL sent no more)" when its length is not
  known.
- The text, in the box's monospace font (12 DIPs) and colors:
  - the root's line: when a wrapper comes off it (the rules of §4.7 of the modern-window design, read on the line in
    full), the command it holds first, then a blank line, 「起点のコマンド行の全体:」 / "The root's whole command
    line:" and the whole line; otherwise the line;
  - the client's line: the line;
  - a line the relay holds cut ends with `…`.
- The text is built when the button is pressed, and put into the window then.

### 5.2 How it behaves

- A window of its own, owned by the approval window: Windows keeps it above its owner and closes it with its owner. The
  approval window keeps its size, its layout, its buttons where they were, and its rules: no focus, no default button,
  no key.
- A read-only edit control of Windows: the text wraps, scrolls (a vertical scroll bar), can be selected with the mouse
  and the keyboard and copied (Ctrl+C, the context menu); Ctrl+A selects all of it; Esc closes the window. Its frame can
  be resized (at least 320 × 200 DIPs).
- It opens without taking the focus, like the approval window. A click into it activates it, as any window, so that
  the keyboard can select and copy; no key there reaches the approval window.
- It opens to the left of the approval window, its top at the approval window's top, 8 DIPs apart, on the approval
  window's screen: as wide as the room there allows, 640 DIPs at most; as tall as the approval window, 360 DIPs at
  least, the work area at most. With less than 320 DIPs of room to the left, it opens in the middle of the work area.
- The other button of the approval window shows the other line in the same window (its text and caption replaced). The
  language switch of the approval window puts it in the other language.
- It follows Windows' app mode, dark or light, as the approval window does: the caption, the colors, the scroll bar.
- The countdown of the approval window goes on while it is open.

### 5.3 When it closes

- With its close button, or Esc.
- When the approval window gets its answer (a click on a button): after a click that allows, 1Password's prompt comes,
  and nothing of op-reason may stand in front of it.
- With the approval window (answered, timed out, closed, its client gone): Windows closes an owned window with its
  owner.

### 5.4 Clicks after it closes

When it closes, the approval window's buttons (and its full-text buttons) take no press for 400 ms, as when they
appear (`BUTTON_ARMING`): a double click on its close button above the approval window's buttons must not answer.

## 6. Texts

| Key | English | Japanese |
| --- | --- | --- |
| the count | {0} chars | 全 {0} 字 |
| the count, length not known | over {0} chars | {0} 字より長い |
| the button | Show full text | 全文を表示 |
| the caption, the root's line | Root command in full · {0} | 起点のコマンドの全文 · {0} |
| the caption, the client's line | ssh command in full | ssh のコマンドの全文 |
| the line above the text | {0} chars | 全 {0} 字 |
| … held cut | The first {1} of {0} chars | 全 {0} 字のうち先頭 {1} 字 |
| … length not known | The first {1} chars (op-reason-ssh in WSL sent no more) | 先頭 {1} 字 (WSL の op-reason-ssh はこれより先を送っていません) |
| the label of the whole line | The root's whole command line: | 起点のコマンド行の全体: |

`{0}` of the root's caption is the root process (`bash (pid 4200)`).

## 7. Approaches

| Where the whole command goes | Trade-off |
| --- | --- |
| **A window of its own, opened by a button (the user's choice)** | the approval window stays as it is, with its buttons where they were; the person can read, scroll and copy a long command at any size |
| The box grows in place, with a scroll bar | the window lays itself out for its screen: the buttons move under the pointer, on a short screen out of reach |
| The whole command in the box always | a long command pushes the buttons out, and is laid out and drawn at every frame |

Within the chosen approach:

| Decision | Chosen | Not chosen, and why |
| --- | --- | --- |
| The text | an edit control of Windows, read-only | Direct2D in a window of its own: selection, copy, scrolling and the keys would have to be made again |
| Its focus | opens without it; a click activates it | Taking the focus at once: keys typed in the terminal would go to it, and the relay in front can bring a waiting 1Password prompt forward |
| One button per line | the root's line and the client's line | One button for the request: the person would not know which part is whole |
| How long a line the relay holds | 32,000 characters | 1000: commands that write files through ssh run past it; no bound: one window could hold megabytes |
| A WSL root's line | sent whole within 32,000 characters of `OPREASON_SSH_CALL` | Kept at 1000: the full text of a WSL call, the call that showed the problem, would still be cut |
| The root's text | the command a wrapper holds, then the whole line | The whole line only: the command inside Claude Code's `eval '…'` reads with `'\''` for every quote |
| After an answer | it closes, and the windows while 1Password asks give the count without the button | It stays, or opens again: above the approval window, it could cover 1Password's prompt, which comes after a click that allows |

## 8. Code

- `crates/op-reason-core/src/ssh/cmdline.rs`: `masked` (the display of the masked line, uncut); `shown` cuts it.
- `crates/op-reason-core/src/ssh/call.rs`: `FULL_MAX`, `CALL_MAX` 32,000, `Proc::cmd_chars`, `encode` (§4.2).
- `crates/op-reason/src/ssh.rs`: the root's line in full, with its length.
- `crates/op-reason-win/src/relay_ui.rs`: `Line` (a line in full and its length), `Facts::root_line` and
  `Facts::command_line`, the texts of §6, the rows of §3.2 in the view.
- `crates/op-reason-win/src/look.rs`: `Whole` (a row and its window's texts), `Under`, `View::wholes`,
  `Whole::text` (§5.1).
- `crates/op-reason-win/src/win/relay/conn.rs`: the lines in full from the chain and from `OPREASON_SSH_CALL`.
- `crates/op-reason-win/src/win/window.rs`: the rows, their buttons (a target of their own), the full-text window's
  life (§5.2 to §5.4).
- `crates/op-reason-win/src/win/whole.rs` (new): the full-text window.
- `crates/op-reason-win/src/win/theme.rs`: the caption of a window that draws its title.
- `crates/op-reason-win/src/theme.rs`: the new pairs of text and background.

## 9. Tests

- Linux (`cargo test`):
  - `masked` and `shown`; `encode`: a long line whole when it fits, cut to fit with `cmd_chars` and never shorter than
    1000 before today's steps, the JSON at most 32,000 characters and ASCII; `decode` of a call without `cmd_chars`.
  - The view in both languages: the rows of §3.2 (a long line, a short one, a wrapper, the PowerShell tool, no root,
    one line for the root and the client, a line of unknown length); the counts; the full texts of §5.1, with a
    `--session` value and a `name=value` value masked in both lines.
  - `tests/ssh.test.sh`: a long root line travels whole with its length, a longer one is cut to fit.
- Windows CI (`cargo test`):
  - In-process (the window and the full-text window): the rows of a window with cut commands; a click on a row opens
    the full-text window, owned by the approval window, not active, its text the line in full; the approval window's
    buttons in the same places and no answer; the other row replaces the text; closing it arms the buttons again; an
    answer closes it; the approval window's end closes it; Ctrl+A and Esc; the language switch; no button while
    1Password asks (after an answer, show-only); a box cut to fit a short screen gets its row, and the window fits.
  - End to end (the real mouse): a long ssh command line; the row's button found by clicking down the column of the
    rows' buttons (the runner has no mouse, so the pointer's shape cannot be read); the full-text window's text, masked;
    Deny closes both.
- Screenshots: the window of a long command with its rows, and the full-text window, dark and light.

## 10. What changes for other programs

- `OPREASON_SSH_CALL` keeps version 1, with a longer `root.cmd` and a new `root.cmd_chars`; it is at most 32,000
  characters. A relay of an older version reads it as before.
- Unchanged: the records (`ssh-sign`, `ssh-relay`), the status, the payload of `op` calls, the guide for agents.

## 11. The implementer's decisions

| Question | Decision | Why |
| --- | --- | --- |
| How long a line does the relay hold for the window? | 32,000 characters | The order of Windows' own limit of a command line, and of `OPREASON_PAYLOAD`; an edit control shows that at once |
| How does a WSL root's line reach the relay whole? | `op-reason-ssh` sends it within an `OPREASON_SSH_CALL` of at most 32,000 characters, with `cmd_chars` | The relay had at most 1000 characters of it; the length makes the count right when the line is cut |
| Where do the count and the button go? | Under the last part that shows the line, at the right end, inside the frames | Next to what they are about; the frames already leave that room for the boxes |
| What does the root's full text show? | The command a wrapper holds, then the whole line | Readable first, then the line as it runs |
| Does the full-text window take the focus? | No; a click into it does | As the approval window: keys typed elsewhere stay there, and the relay does not come to the front uninvited |
| Where does it open? | Left of the approval window; in the middle on a narrow screen | Never over the approval window's buttons where there is room; §5.4 when there is not |
| What closes it? | Its close button, Esc, an answer, the approval window's end | §5.3 |
| The button in the windows without buttons (after an answer, show-only, a slow answer) | None: the count alone | 1Password's prompt is up or comes in those windows: the full-text window could cover it, a double click on its close button could land on it, Esc meant for it could reach it, and a click into it brings op-reason to the front, where 1Password may bring a hidden prompt (found in the review before the pull request); show-only loses the full text, which needs checks with the real app before it comes back |
| How is a double click on its close button kept from answering? | The approval window's buttons arm again for 400 ms | The rule of a window that just appeared |
| Its font and colors? | The box's monospace font at 12 DIPs, the box's colors, the system's message font for the line above | It is the box's text, in full |
| One or two windows for the two lines? | One, its text replaced | Two would cover each other and the screen |
| What does the count count? | Characters (Unicode scalar values) of the masked line | The unit of the cuts at 200, 300 and 1000 |

## 12. The review before the pull request

A fresh reviewer read the branch against this document. It found no way for a row, the full-text window, its focus or
its closing to answer the approval window. What it found, and what changed:

| Finding | Change |
| --- | --- |
| show-only's window offered the button while 1Password's prompt for the same request was up: the full-text window, above the approval window, could cover the prompt, a double click on its close button could land on it, Esc meant for it could reach it, and a click into it brings op-reason to the front, where 1Password may bring a prompt it kept behind its icon | Only the window that asks has the button; the windows while 1Password asks give the count alone (§3.2) |
| The end-to-end test stopped its search 190 DIPs above the window's bottom, above the ssh command's row when a short screen drops the band | It searches down to 60 DIPs above the bottom (the answer buttons start 41 DIPs above it); the screenshots too |
| A click on a row in the same batch of messages as the answer's could open the full-text window after the answer | Nothing opens once the question has its answer |
| The line above the text was 18 DIPs high, cut when Windows' text size makes the system's font taller | Its height is its font's |
| The language switch put the reader back at the start of the same line | The line that was at the top stays at the top |
| The edit control's own procedure was kept once for the process | Each edit control keeps its own in its user data |
| A test placed between another function's comment and that function; the documents said the button was found by the hand pointer after the test stopped doing so; the test of a short screen used a height the window cannot reach; no test of the language switch or of the windows while 1Password asks | Moved; the documents say how the test finds it; the test takes a reachable height and checks that the window fits; the two tests |
| On the shortest screens the row comes on top of the box's two lines, and the window, too tall already, grows by 22 DIPs | Kept: the box is cut the most then, and the row is what shows the rest |

