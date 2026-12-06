# A reason for every SSH call from an agent (the Claude Code hook) — implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or
> superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `op-reason --hook claude` fills `OPREASON_SSH_REASON` from the description of Claude Code's Bash and
PowerShell calls, denies commands that visibly run ssh without a reason, and passes the reason through the tools of
`hook.json`'s `forward`. The relay shows and records where a reason came from.

**Architecture:**

- The core gets a module `hook`: the two lexers (`sh.rs`, `ps.rs`), the detection of ssh-family commands
  (`detect.rs`), the rewrite (`rewrite.rs`: quoting, the words in front, `forward`), the configuration (`config.rs`) and
  the entry that reads the call and prints the answer (`mod.rs`).
- `args::plan` gets `Plan::Hook`; both executables answer it by calling the core's entry with their configuration path
  and language. The PowerShell entry says that the hook comes from `op-reason.exe` or the WSL executable.
- `OPREASON_SSH_REASON_SOURCE` travels as `reason_source`: in `OPREASON_SSH_CALL` (still v1), in the relay's facts and
  `ssh-sign` records, in the window's reason label and in `op-reason-log`.

**Tech Stack:** Rust (both workspaces), bash and pwsh for the black-box tests.

**Spec:** `docs/superpowers/specs/2026-12-06-ssh-reason-hook-design.md`

## Global Constraints

- No new dependency. The lexers are hand-written and never panic (the release build aborts on a panic).
- The hook never returns `permissionDecision: "allow"` and never exits 2.
- `OPREASON_SSH_CALL` stays v1 (`reason_source` optional); `ssh-sign` keeps `v` 1.
- Keep the changes to the relay's window (`relay_ui.rs`) and connection (`win/relay/conn.rs`) small: other work touches
  them at the same time.
- No ticket ID, URL, personal value or reference to another repository in the repository's files, commits or pull
  request title.
- Linux checks: `nix develop path:./nix --command cargo test` / `clippy` / `fmt` at the root and in `crates/op-reason-win`,
  `bash tests/run-all.sh target/debug/op-reason`, `python3 docs/images/make_readme_svgs.py --check`. The Windows-only
  code is checked by the pull request's CI.

## Tasks

- [ ] **1. The Bash lexer** (`hook/sh.rs`): simple commands with words (value, literal, span, insertable), every case of
  spec §5.2 as a test, random input.
- [ ] **2. The PowerShell lexer** (`hook/ps.rs`): the same shape, PowerShell's quotes, comments, call operator,
  assignments, keywords.
- [ ] **3. Detection** (`hook/detect.rs`): the programs of spec §5.1, wrappers and runners, `-c` strings, `forward`'s
  inner command.
- [ ] **4. The configuration** (`hook/config.rs`): paths, defaults, `forward` entries, bad files.
- [ ] **5. The rewrite and the entry** (`hook/rewrite.rs`, `hook/mod.rs`): quoting, the words in front, `forward`
  arguments, the deny message (English and Japanese), the JSON in and out.
- [ ] **6. Both executables**: `Plan::Hook`, the usage, the call table (`tests/cases/calls.json`), the PowerShell entry,
  the fish completion.
- [ ] **7. The source of a reason**: `op-reason-ssh` (`reason_source`), the relay (facts, record, label), `op-reason-log`.
- [ ] **8. Black-box tests** (`tests/hook.test.sh`): rewritten commands run in bash and pwsh; `op-reason-ssh`.
- [ ] **9. Documents**: `op-reason --skill`, README.md and README.ja.md, `docs/architecture/README.md`, the manual checks,
  CHANGELOG.md.
