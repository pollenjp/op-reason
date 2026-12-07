# The relay's cut commands: their length, and the full text in a window of its own — implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Under a command line that the relay's window shows in part, a row says how many characters the line has and
holds a button that opens the line in full, in a window of its own that the approval window owns.

**Architecture:**

- The relay masks the client's and the root's lines whole, as it reads them, and hands the window both the parts it
  shows today and the lines in full (`Facts::root_line`, `Facts::command_line`). `op-reason-ssh` sends a WSL root's
  line whole within `OPREASON_SSH_CALL`, with its length.
- The portable view (`relay_ui.rs`, `look.rs`) turns them into rows (`View::wholes`): where each goes, whether the window
  cuts the line, the count, the button and the full-text window's texts, built on press (`Whole::text`).
- `window.rs` draws the rows and opens the full-text window (`whole.rs`, a read-only edit control) on a click.

**Tech Stack:** Rust (the workspaces at the root and in `crates/op-reason-win`), the `windows` crate (Direct2D,
DirectWrite, Win32 controls), PowerShell (the screenshots), bash (the black-box test of `op-reason-ssh`).

**Spec:** `docs/superpowers/specs/2026-12-06-relay-full-command-design.md`

## Global Constraints

- No new dependency and no new `windows` feature.
- The approval window keeps its class, its rules (no focus, no default button, no key, a press and a release on a
  control) and the points the tests click.
- `OPREASON_SSH_CALL` keeps version 1; the records keep their form and their 1000 characters.
- Text 4.5:1 on its background in both palettes.
- No ticket ID, URL, personal value or reference to another repository in the repository's files, commits or pull
  request title; the examples are made up.
- Linux checks: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` in both workspaces
  (`nix develop path:./nix` at the root, `nix develop path:../../nix` in `crates/op-reason-win`), `tests/run-all.sh`,
  `docs/images/make_readme_svgs.py --check`. The Windows parts: the pull request's CI.

## Review Focus

1. The approval window after the full-text window opened, moved, took the focus or closed: the same buttons in the same
   places, no default button, no key, no answer from a click on a row.
2. A double click on the full-text window's close button over the approval window's buttons.
3. The masking: a `--session` value or a `name=value` value in the root's or the client's line, in the full text.
4. A WSL call from an older `op-reason-ssh` (a line cut at 1000 with `…` and no `cmd_chars`), and an older relay
   reading a newer `OPREASON_SSH_CALL`.
5. A short screen: the row counted in before the box is cut, the buttons inside the work area.

---

### Task 1: The lines in full (core and `op-reason-ssh`)

**Files:** `crates/op-reason-core/src/ssh/cmdline.rs`, `crates/op-reason-core/src/ssh/call.rs`,
`crates/op-reason/src/ssh.rs`, `tests/ssh.test.sh`.

- [ ] `cmdline::masked(args) -> String`; `shown(args, max)` = `clip(masked(args), max, "…")`. Tests.
- [ ] `call::FULL_MAX = 32_000`, `CALL_MAX = 32_000`, `Proc::cmd_chars: Option<usize>` (skipped when `None`).
- [ ] `encode`: the root's line whole when the JSON fits; else the longest that fits, not shorter than `CMD_MAX`; then
      today's steps. `cmd_chars` set with every call. Tests: whole, cut to fit, ASCII, at most `CALL_MAX`, `decode` of
      a call without `cmd_chars`.
- [ ] `op-reason-ssh`: `proc_of` sends `masked` cut at `FULL_MAX`, with `cmd_chars`; the shell without either.
- [ ] `tests/ssh.test.sh`: a long root line with a `name=value` word arrives whole and masked, with its length; a line
      too long for the JSON is cut to fit.

### Task 2: The view (portable)

**Files:** `crates/op-reason-win/src/relay_ui.rs`, `crates/op-reason-win/src/look.rs`, `crates/op-reason-win/src/ui.rs`,
`crates/op-reason-win/src/theme.rs`.

- [ ] `relay_ui::Line { text, chars: Option<usize> }`, `Facts::root_line`, `Facts::command_line`, `COMMAND_SHOWN`.
- [ ] `look::Whole { under, cut, count, button, title, header, line, label }`, `look::Under { Box, Small }`,
      `View::wholes`, `Whole::text()`.
- [ ] `relay_ui::view` builds the rows of spec §3.2 with the texts of §6. Tests in both languages, the masking in the
      full text, the grouping of the counts.
- [ ] `theme::TEXT_PAIRS`: the row's button, the full text, the line above it.

### Task 3: The relay hands the lines over (Windows)

**Files:** `crates/op-reason-win/src/win/relay/conn.rs`.

- [ ] `identify`: the client's and the root's lines in full (`masked`, cut at `FULL_MAX`), next to today's.
- [ ] `from_wsl`: the root's line from `root.cmd` and `root.cmd_chars` (spec §4.3); today's 1000 for the box and the
      record.
- [ ] `Conn::facts`: both lines into `Facts`.

### Task 4: The rows and the full-text window (Windows)

**Files:** `crates/op-reason-win/src/win/window.rs`, `crates/op-reason-win/src/win/whole.rs` (new),
`crates/op-reason-win/src/win/theme.rs`, `crates/op-reason-win/src/win/mod.rs`.

- [ ] `window.rs`: the rows under the box and the small line (tree and command section), counted in before the box is
      cut; `Target::Whole`; the hand pointer; arming; a click opens or retargets the full-text window; an answer
      closes it; the language switch updates it; its end arms the buttons again.
- [ ] `whole.rs`: the window (owned, opened without activation, left of its owner), the header and the read-only edit
      control, the colors and the caption of the theme, the dark scroll bar, the DPI, Ctrl+A and Esc, its size.
- [ ] In-process tests (Windows): the rows, the click, the owner, the focus, the text, the buttons' places, the other
      row, re-arming, an answer, the owner's end.

### Task 5: End to end, screenshots, documents

**Files:** `crates/op-reason-win/tests/relay.rs`, `.github/scripts/windows-exe-shots.ps1`, `README.md`, `README.ja.md`,
`docs/architecture/README.md`, `docs/manual-verification.md`, `docs/manual-verification.ja.md`, `CHANGELOG.md`.

- [ ] `relay.rs`: a long ssh command line; the row's button found by the hand pointer; the full-text window's text;
      Deny closes both.
- [ ] Screenshots: a long command's window and its full-text window, dark and light.
- [ ] The READMEs (the window), the architecture document (`OPREASON_SSH_CALL`, the window), the manual checks, the
      changelog (Unreleased).
