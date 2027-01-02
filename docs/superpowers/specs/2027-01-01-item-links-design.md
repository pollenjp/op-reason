# op-reason: clickable links to target items, with automatic two-stage metadata resolution — design

- Date: 2027-01-01
- Status: approved (the user requested clickable `onepassword://view-item?…` links for the target item of `op` calls in
  op-reason's approval window, and selected Plan A: when all three IDs are already present, link immediately with one
  approval; when any ID is missing, `op-reason.exe` automatically runs a read-only metadata resolution step ahead of
  the main call and signs out completely before asking for the main approval. Details left to the implementer are
  recorded in §11)
- Builds on: `2026-11-15-op-reason-design.md` §1 and §5 (process-bound CLI sessions, `signout --all`, payload/status/log
  contract), `2026-11-17-refs-in-window-design.md` (`op://` reference scanning, `account.json`, non-activating
  `onepassword://view-item?` links), `2026-11-26-modern-window-design.md` (the Direct2D window),
  `2026-12-06-batch-approval-design.md` (`--batch` and `--pre-approve`) and
  `2026-12-06-shown-text-and-ssh-facts-design.md` (`<U+XXXX>` rendering of invisible and direction-changing characters)

## 1. Goal, non-goals, and anti-goals

Today op-reason only builds clickable `onepassword://view-item?a=<account_id>&v=<vault_id>&i=<item_id>` links for
`op://` references (`op read`, `op inject`, `op run --env-file`) whose vault and item segments are already 26-character
IDs and whose account is already remembered in `%LOCALAPPDATA%\op-reason\account.json`. Argument-targeted calls such as
`op item delete <item> --vault <vault>`, `op item edit`, `op item get`, `op item move`, `op item share`, and
`op document get / edit / delete` show no link even when IDs are supplied, and calls that name an item or vault by
title, omit `--vault`, or run before `account.json` knows the account cannot build a link either. When a destructive or
sensitive call appears in the approval window, the person approving cannot click through to inspect which item in
1Password will actually be touched.

### Goals

- Extract the target item (and optional vault and account) of `op item get / edit / delete / move / share` and
  `op document get / edit / delete` (including `items` and `documents` plural aliases; `--current-vault` as the target
  vault of `item move`), alongside existing `op://` references (`op read`, `op inject`, `op run --env-file`, including
  name-based `op://` references without `$` variables).
- **Fast path (all three IDs already known)**: when every target of the call (or batch / pre-approval) already has a
  26-character lowercase alphanumeric vault ID and item ID, and `account.json` already holds a matching 26-character
  account ID, show the clickable `onepassword://view-item?a=…&v=…&i=…` link immediately with **zero extra commands and
  a single 1Password approval**.
- **Automatic two-stage resolution (`op-reason.exe`)**: when any target is missing an item ID, vault ID, or remembered
  account ID, `op-reason.exe` automatically runs a read-only metadata pre-stage before the main call:
  - fetches item/vault IDs and titles with secret-free `op item list [--vault <vault>] [--account <acct>]
    --include-archive --format json` (minimized per account and vault across a single call, batch, or pre-approval), or
    `op account get [--account <acct>] --format json` when every target already has vault and item IDs and only the
    account ID is unknown;
  - shows a dedicated pre-stage window explaining that this step reads item names and IDs only, listing the metadata
    command(s) running now and previewing the main command(s) that will ask for their own approval next;
  - learns and remembers `(id, host)` via `op whoami [--account <acct>] --format json` (and `op account get` output when
    used), then **unconditionally closes every CLI session with `op signout --all`** (verifying `ok`, plus a `SignOut`
    drop guard and console-close hook) before opening the main approval window or starting any main `op.exe`;
  - stops immediately without running any main command when the pre-stage is denied, times out, is interrupted, or
    exits non-zero (or when `op signout --all` fails);
  - handles `0` matches ("not found" note, no link, proceeds to main approval) and multiple matches ("N matches" note +
    up to 8 candidate links, proceeds to main approval);
  - records the pre-stage in `log.jsonl` (`event: "resolve"`) and `op-reason-log` with no secret values.
- **Placement in the approval window**:
  - **Batch (`--batch`) and pre-approval (`--pre-approve`, both Ask and Held windows)**: show each step's target item
    or `op://` reference link(s) directly below that step's command box, including the item title when obtained in the
    pre-stage.
  - **Single call**: show the target item block directly below the command box in both `op-reason.exe` and the
    PowerShell fallback (`launcher/launcher.ps1` + `windows/op-reason.ps1`, where `launcher.ps1` links ID-complete
    targets and leaves name-based targets plain without two-stage resolution), and enrich the `References to read`
    block in `op-reason.exe` with resolved links, titles, and not-found / multiple-match notes.
- Preserve non-activating link clicks (`WS_EX_NOACTIVATE` / `MA_NOACTIVATE`, `AllowSetForegroundWindow` +
  `ShellExecuteW`, strict `onepassword://view-item?` validation, and `<U+XXXX>` rendering of invisible / Bidi
  characters) and backward compatibility of payload version 1 across WSL and Windows.

### Non-goals

- `op item create`, `op document create` (the item does not exist yet), `op item list`, `op document list`,
  `op item template …`, `op vault …`, `op user …`, `op group …`, `op account …`, `op connect …`, `op plugin …`,
  `op signin`, `op signout`, `op whoami`.
- Targets read from stdin (`-`, or piped item JSON on `op item edit` without a target argument), share links
  (`https://…`, `http://…`), `op://` references containing `$NAME` or `${…}` variables, service-account / Connect
  calls, and help / version calls.
- Automatic two-stage resolution in the Smart App Control PowerShell fallback (`launcher.ps1` / `op-reason.ps1`), or in
  upstream pipe-sender calls that skipped the global lock (`lock: "skipped"`).
- Updating the README animated SVGs (`docs/images/*.svg`), bumping the package version, or cutting a release.

### Anti-goals

- **Never** add a second 1Password prompt merely to fetch an item's title when account, vault, and item IDs are already
  known.
- **Never** let a pre-stage approval survive into the main command: if `op signout --all` after the pre-stage does not
  succeed (`"ok"`), the main command must not start.
- **Never** run `op item get`, `op read`, or any command that returns secret field values during the pre-stage.
- **Never** extract a `field=value` assignment of `op item edit` as an item target (which would expose an unmasked
  value).

## 2. Approaches considered

| Approach | How it works | Trade-offs | Verdict |
| --- | --- | --- | --- |
| **Plan A: Automatic two-stage metadata resolution in `op-reason.exe`** | Fast-path 1-prompt link when all 3 IDs are present; otherwise `op-reason.exe` runs a read-only `op item list` / `op account get` pre-stage with its own window, records the account via `whoami`, runs `op signout --all`, and opens the main window with resolved links and titles. `launcher.ps1` links ID-complete targets. | Requires two prompts when IDs are omitted, and careful `signout --all` isolation; works transparently for existing CLI calls, templates, batches, and pre-approvals without breaking callers. | **Chosen by user** |
| **Plan B: Refuse calls without 26-char IDs** | Require callers to pass 26-char item and vault IDs on every item/document/`op://` call, refusing name-based calls with exit 2. | One prompt per call after the caller looks up IDs itself, but breaks existing human commands, `.env` files, and `op inject` templates. | Rejected |
| **Plan C: Always run a pre-stage, even when IDs are complete** | Run `op item list` before every item/reference call so the window always shows the human-readable item title alongside IDs. | Doubles the approval count even for callers that already pass 26-char IDs. | Rejected |
| **Plan D: Link ID-complete calls only (no pre-stage)** | Extend `onepassword://view-item?` links from `op://` IDs to `op item` / `op document` IDs, leaving name-based calls and `--vault`-less calls unlinked. | Simplest code, but gives no link whenever `--vault` is omitted, an item or vault is named, or `account.json` is empty. | Rejected |

## 3. Target extraction (`op-reason-core::targets` and `windows/op-reason.ps1`)

Only desktop calls extract targets. Extraction shares a test table (`tests/cases/targets.json`) between Rust
(`crates/op-reason-core`) and PowerShell (`windows/op-reason.ps1`, checked by `tests/windows/entry-plan.test.ps1`).

### 3.1 ID shapes

- **Account ID**: 26 ASCII letters or digits (`^[A-Za-z0-9]{26}$`).
- **Vault ID** and **Item ID**: 26 ASCII lowercase letters or digits (`^[a-z0-9]{26}$`), matching `refs::link_ids` and
  `account::item_url`.

### 3.2 Argument-targeted commands (`op item` and `op document`)

Arguments are scanned left-to-right before `--` using pflag's rules:

1. **Global value-taking flags** (valid anywhere before `--`; both `--flag value` and `--flag=value`):
   - `--account` (the last value before `--` is kept as `account`), `--config`, `--encoding`, `--format`, `--session`.
2. **Command-specific value-taking flags** (both `--flag value` and `--flag=value`, plus short flags on `document`):
   - Vault flags:
     - `--vault`: kept as `vault` for `item get / edit / delete / share` and `document get / edit / delete`.
     - `--current-vault`: kept as `vault` for `item move`.
     - `--destination-vault`: value skipped (not the current vault of the item before the move).
   - Other value-taking long flags whose argument must not be mistaken for a positional word:
     `--fields`, `--title`, `--url`, `--tags`, `--template`, `--emails`, `--expires-in`, `--out-file`, `--file-mode`,
     `--file-name`.
   - Short flags (`-…`, single `-` followed by one or more non-`-` characters): `-o` takes a value (either the rest of
     the short-flag group, with an optional leading `=`, or the next argument, as `-fo out.bin` does on
     `op document get`). Boolean / optional-`=` flags (`--archive`, `--favorite`, `--force`, `--generate-password`,
     `--include-archive`, `--otp`, `--reveal`, `--share-link`, `--view-once`, `--dry-run`) take no separate argument.
   - Any other `--flag=value` token is skipped as one flag; any other `--flag` token is skipped without consuming the
     next word.
3. **Positional words**:
   - Every token before `--` that is either a bare `"-"` or does not start with `'-'` (and was not consumed as a flag's
     value) is collected in order: `pos[0]` (noun), `pos[1]` (verb), `pos[2]` (target).
   - Lowercased `(pos[0], pos[1])` must be one of:
     - `("item" | "items", "get" | "edit" | "delete" | "move" | "share")` → `kind = "item"`
     - `("document" | "documents", "get" | "edit" | "delete")` → `kind = "document"`
     (Note: `op item template get …` has `pos[1] == "template"`, so it is excluded automatically.)
4. **Exclusions on `pos[2]` (`target`)**:
   - Missing or empty `pos[2]`.
   - `pos[2] == "-"` (stdin target).
   - `pos[2]` starting with `"https://"` or `"http://"` (ASCII case-insensitive: a share link).
   - On `item edit`: `pos[2].contains('=')` (a `field=value` assignment when the item JSON is piped on stdin without
     `-`), or when the entry detected non-empty piped template bytes on stdin for `op item edit` (the target item lives
     in the piped JSON, which op-reason never parses).
5. **Sanitization and clipping**:
   - `item`, `vault`, and `account` are passed through `refs::shown` (`invisible::line` + `trim_matches(' ')`). Empty
     `vault` or `account` after trimming becomes `None`; empty `item` yields `None` overall.
   - In payload `facts.target` / `BatchCall.target`: `item` and `vault` are clipped to 200 characters (`SHOWN_CHARS`),
     `account` to 100 characters (`ACCOUNT_CHARS`). In `start.target`: `item` and `vault` are clipped to 300 characters
     (`LOGGED_CHARS`), `account` omitted (as in `start.refs`).

### 3.3 `op://` reference targets

`refs::collect` continues to scan arguments before `--`, `op inject` templates (`-i` or stdin), and `op run --env-file`
files unchanged. A collected reference `r` (already passed through `refs::shown`) is decomposable into a lookup target
`refs::vault_item(r) -> Option<(&str, &str)>` when:

1. `r` starts with `"op://"`.
2. `r` contains no variable (`$` followed by `{` or an ASCII letter or `_`).
3. Splitting the remainder at the first `'/'` gives `(vault, after_vault)`, and taking `after_vault` up to the next
   `'/'`, `'?'`, or end of string gives `item`, with both `!vault.is_empty()` and `!item.is_empty()`.

When both `vault` and `item` match `^[a-z0-9]{26}$`, `refs::link_ids(r)` already returns `Some((vault, item))`. When at
least one does not, `vault_item(r)` identifies the `(vault, item)` pair for two-stage metadata resolution in
`op-reason.exe`.

## 4. Two-stage metadata resolution and session isolation (`op-reason-win`)

### 4.1 When the pre-stage runs (and when it does not)

Pre-stage resolution runs **only** in `op-reason.exe` (both the direct Windows entry face and `--run` from WSL), for
desktop single calls, `--batch`, and `--pre-approve`, **after**:

1. Taking the global `Local\op-reason` mutex (calls with `lock == "skipped"` — an upstream pipe sender whose receiver
   holds the lock — **never** run the pre-stage, because `op signout --all` would close the receiver's session and
   skipping `signout --all` would leak the pre-stage session).
2. Checking `hold::try_pass` for single desktop calls: a call that matches a living pre-approval passes immediately in
   the holder without opening any window and **never** runs a pre-stage.
3. Ending any living pre-approval (`hold::end_living`) when the call did not pass (or is a batch or new pre-approval).

Given the call's (or batch's / pre-approval's) targets — each `ItemTarget` plus the shown `op://` references (the first
`refs::SHOWN` = 8 per single call or per batch step) for which `refs::vault_item` returns `Some((vault, item))` — and
the current contents of `%LOCALAPPDATA%\op-reason\account.json`:

- A target with account selector `acct` (`target.account` or `refs.account`) is **complete** when:
  - `vault` is `Some(v)` with `is_item_id(v)` (`[a-z0-9]{26}`),
  - `item` satisfies `is_item_id(item)` (`[a-z0-9]{26}`), and
  - `account::pick(&accounts, acct)` returns `Some(_)` (a remembered 26-character account ID).
- **If there are zero targets, or every target is complete**: **no pre-stage runs**. `op-reason.exe` proceeds directly
  to the main window and runs `op.exe` once (1 approval total).
- **If at least one target is incomplete**: `op-reason.exe` plans and runs the pre-stage before opening the main window.

### 4.2 Minimal query planning

Incomplete targets across the single call (or across all steps of the batch / pre-approval) are grouped by account
selector (`None` for the default account, or `Some(acct)` compared case-insensitively after trimming `https://` and
trailing `/`, preserving the first-seen raw `<acct>` flag value for `--account <acct>`):

For each account group in first-seen order:

1. **Account-only lookup**: if every target in this account group already has 26-character `[a-z0-9]{26}` `vault` and
   `item` IDs (so only `account_id` is missing from `account.json`), plan one lightweight command:
   - `op account get [--account <acct>] --format json`
2. **All-vaults item metadata lookup**: otherwise, if at least one incomplete target in this account group has
   `vault == None` (`--vault` / `--current-vault` omitted), plan **one** command for the entire account group:
   - `op item list [--account <acct>] --include-archive --format json`
   Because every entry returned by `op item list --format json` includes `"vault": {"id": "…", "name": "…"}`, this
   single command resolves both the vault-less target(s) and any vault-specified target(s) in the same account group.
3. **Per-vault item metadata lookup**: otherwise (every incomplete target in this account group names a `vault`), plan
   one command per distinct `vault` in first-seen order (deduplicated exact for 26-char IDs, ASCII case-insensitively
   for vault names):
   - `op item list --vault <vault> [--account <acct>] --include-archive --format json`

Neither `op item list --format json` nor `op account get --format json` ever returns secret field values or notes.

### 4.3 Running the pre-stage and enforcing session isolation

1. **Guard setup**: before starting the first pre-stage `op.exe`, arm a `SignOut` drop guard (`signout.rs`) and wrap the
   console-close hook so that any exit path (normal completion, non-zero exit, Ctrl+C, console close, or panic) runs
   `op signout --all`.
2. **Pre-stage window and toast**: open the Direct2D window built with `ui::Both::build_resolve(...)` (§5.1) and its
   window-tied notification. As in `batch::run_steps`, when there are multiple pre-stage commands, update each step's
   badge (`Running` → `Done` / `Failed`).
3. **Process execution**: run each planned pre-stage `op.exe` command in a kill-on-close Job Object with:
   - `stdin`: `NUL` (`Stdio::null()`),
   - `stdout`: piped and captured in memory up to `16 MiB` (draining any remainder to `io::sink()` so `op.exe` never
     blocks, and **never** writing pre-stage JSON to the caller's stdout),
   - `stderr`: piped, relayed to the caller's stderr, and kept (last 64 KiB) for `result::scan_stderr` (`denied` /
     `timeout`),
   - environment: `Env::Kind(Kind::Desktop)` on the entry face, `Env::AsIs` on `--run` (`OPREASON_PAYLOAD` and
     `OPREASON_OP_EXE` stripped).
   Stop at the first command that fails (exit != 0) or on Ctrl+C.
4. **Learning the account**: when all pre-stage commands exited `0` (and were not interrupted), for each account group
   `<acct>`:
   - parse `account::from_account_get(&stdout)` if `op account get` ran (`id` or `account_uuid` matching
     `^[A-Za-z0-9]{26}$`, plus `host_of(url)` or `host_of(domain)`),
   - run quiet `op whoami [--account <acct>] --format json` (`QUIET_TIMEOUT` = 30 s) and parse `account::from_whoami`,
     preferring `whoami`'s `(id, host)` (falling back to `from_account_get` if `whoami` gave no host/id), and persist
     each learned `Account` via `account::remember` to `%LOCALAPPDATA%\op-reason\account.json`.
5. **Mandatory `op signout --all`**: close the pre-stage window and toast, then run **`op signout --all`**
   unconditionally via `opexe::signout_all(&op)` (disarming the `SignOut` guard with its result):
   - **Hard isolation gate**: if pre-stage failed, was denied, timed out, or was interrupted — OR if `signout_all` did
     not return `"ok"` — write the `resolve` log record (and status on `--run`), write the main call's failure/stopped
     records, and **return immediately without starting any main `op.exe` or spawning `op-reason.exe --hold`**. If a
     pre-stage command succeeded (`exit == 0`) but `signout_all` failed, report an error on stderr (`op-reason: could
     not close the metadata session (…); the call was not run`) and exit `1`.

Also, for normal end-of-call cleanup (`opexe::close_session_for(op, account)`), when a single call or batch used a
single explicit `--account <acct>`, pass `--account <acct>` to `op whoami --format json` before `op signout --all` so
non-default accounts are remembered after normal calls too (`op whoami` without a session never prompts, with or without
`--account`).

### 4.4 Matching items and handling 0 or multiple matches

Each JSON object in `op item list --format json` is parsed for `id` (`^[a-z0-9]{26}$`), `title` (string, default `""`),
and `vault.id` (`^[a-z0-9]{26}$`) + `vault.name` (string, default `""`). All other fields are ignored; `title` and
`vault.name` are sanitized with `refs::shown` and clipped to 120 characters.

For each incomplete target `(acct, want_vault, want_item)`:

1. Resolve `account_id`: look up `acct` in the updated `accounts` list (or the `Account` learned for this group in step
   4). If still unknown (for example, `fake-op` in a test without `FAKE_WHOAMI_OUT` / `FAKE_ACCOUNT_GET_OUT`), links
   cannot be built; any single/multiple item match still shows its resolved title/vault as plain text, and `0` matches
   still shows "not found".
2. Select candidate items from the group's `op item list` result:
   - If the query ran with `--vault <want_vault>`, all entries from that query belong to `<want_vault>`.
   - If the query ran without `--vault` and `want_vault` is `Some(v)`, keep entries where `entry.vault.id == v` (when
     `is_item_id(v)`) or `entry.vault.id.eq_ignore_ascii_case(v) || entry.vault.name.eq_ignore_ascii_case(v)`.
   - Match `want_item`:
     - If `is_item_id(want_item)`: keep entries with `entry.id == want_item`; if none match by ID, fall back to
       `entry.title.eq_ignore_ascii_case(want_item)`.
     - Otherwise: keep entries with `entry.title.eq_ignore_ascii_case(want_item)` (1Password CLI matches item titles
       case-insensitively and treats case-variant duplicates in the same scope as ambiguous).
   - Deduplicate candidates by `(vault_id, item_id)` in order seen.
3. Classify the target's outcome:
   - **`1` candidate**: `Outcome::Resolved(Candidate)` — build clickable URL
     `account::item_url(account_id, &c.vault_id, &c.item_id)` and attach `title` and `vault_name`.
   - **`0` candidates**: `Outcome::NotFound` — no URL; display a "not found" note on the target/reference in the main
     window, and let the person decide in the main approval prompt (`op` itself will report its error if approved).
   - **`>= 2` candidates**: `Outcome::Ambiguous { total, shown }` — keep the first `8` (`refs::SHOWN`) candidates, each
     with its own clickable `onepassword://view-item?` URL, title, vault name, and item ID, plus `"and M more"` when
     `total > 8`, so the person can inspect every candidate before approving or denying the main call.

## 5. The windows

### 5.1 Pre-stage resolution window (`op-reason.exe` only)

To make it unmistakable in 0.2 seconds that an auto-inserted metadata lookup is **not** executing the caller's main
command (nor returning anything to the caller), the pre-stage window uses a dedicated teal visual style and an inverted
information hierarchy:

```text
┌ [🔍] [op-reason] [AUTO]                                             HH:MM:SS ▾ ┐
│      Internal lookup for item links                                YYYY-MM-DD   │
│      Auto-inserted by op-reason · not returned to caller                        │
├─────────────────────────────────────────────────────────────────────────────────┤
│ ╭─ [🛡✓] ─────────────────────────────────────────────────────────────────────╮ │
│ │  ✓ Not returned to the caller (used only by op-reason to build item links)  │ │
│ │  ✓ No secret values are read (item names and IDs only, read-only)           │ │
│ │  ✓ Signs out immediately (op signout --all); the main command asks for its  │ │
│ │    own approval                                                             │ │
│ ╰─────────────────────────────────────────────────────────────────────────────╯ │
│                                                                                 │
│ Internal command running now                                                    │
│ ┏━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┓ │
│ ┃ op item list --vault Private --include-archive --format json                ┃ │
│ ┗━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━┛ │
│                                                                                 │
│ ╭╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╮ │
│ ╎ Triggered by (not run yet)                                                  ╎ │
│ ╎ Reason: Clean up the duplicate deploy token                                 ╎ │
│ ╎ ● Claude Code (pid 42) · owner/repo · main · ~/work                         ╎ │
│ ╎ ─────────────────────────────────────────────────────────────────────────── ╎ │
│ ╎ ▪ op item delete "deploy token" --vault Private                             ╎ │
│ ╰╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╯ │
│                                                                                 │
│ [ screen sketch: 1Password's prompt usually opens in the middle of screen ]     │
│ [shield] Deny any 1Password approval prompt without this window    [EN | 日本語] │
└─────────────────────────────────────────────────────────────────────────────────┘
```

- **Dedicated palette and outer accent frame**:
  - Uses `TEAL_DARK` / `TEAL_LIGHT` (`theme::resolve_for_window`), plus a 2 DIP solid `Accent` outer client border and
    Windows 11 DWM `DWMWA_BORDER_COLOR` in `palette.accent`.
  - If the user set `colors.normal.preset` to `"teal"`, the pre-stage window automatically retreats to `SLATE_DARK` /
    `SLATE_LIGHT` so it remains visually distinct from normal approval windows.
  - When `OPREASON_TEST_WINDOW=1` is active, `TEST` mode's magenta palette, `[TEST]` badge, and dashed border keep
    priority for test safety.
- **Distinct header**:
  - `look::Icon::Lookup` draws a magnifying glass on the `accent` tile (`on_accent` stroke).
  - An outlined teal pill badge **`AUTO`** (EN) / **`自動前段`** (JA) sits next to `op-reason` (WCAG-AA >= 4.5:1 in both
    dark and light).
  - Title / caption: `Internal lookup for item links` / `リンク表示のための内部取得`; subtitle:
    `Auto-inserted by op-reason · not returned to caller` / `op-reason が自動で実行 · 呼び出し元には返りません`.
- **Top calm reassurance banner (no bottom yellow `!` warning)**:
  - Placed at the very top of the body in emerald/teal calm colors (`calm_bg`, `calm_border`, `calm_title`,
    `calm_text`, `calm_icon`, all WCAG-AA >= 4.5:1) with a shield-check icon and three check-marked points: not
    returned to caller, no secret values read, and immediate `op signout --all` before the main approval.
- **Inverted information hierarchy**:
  - The caller's main `Reason` is **never** shown in 17pt bold at the top of the pre-stage window.
  - Below the calm banner sits the primary focus: **Internal command running now** / **今実行する内部コマンド**, with
    the `op item list …` or `op account get …` box framed in `Accent` (full-width 12pt monospace when a single query
    runs; numbered state badges when multiple queries run across vaults/accounts).
  - Below that sits a recessed, dashed-border secondary card (**Triggered by (not run yet)** /
    **きっかけになった本命リクエスト (まだ実行されません)**) holding the main reason (`Reason: …` / `理由: …`), a
    compact caller/place summary line, and the upcoming main command preview (`[1/N] <masked command>` for batches and
    pre-approvals, gracefully clipped on short screens).
  - The 1Password prompt guide band, anti-spoofing red footer, and live language switch (`ResolveWords` in `ui.rs`)
    remain at the bottom.

### 5.2 Single-call main window (`op-reason.exe` and `launcher/launcher.ps1`)

- **Target item block** (`Texts.target: Option<RefLines>`, serialized in `status.ui.target`, rendered directly below the
  command box before `Texts.refs`):
  - Shared `Table` / `Get-Texts` keys (enforced equal by `table_matches_the_launcher`):
    - `target`: `"Target item"` / `"対象の項目"`
    - `target_vault`: `"{0} (vault {1})"` / `"{0} (保管庫 {1})"`
  - When all 3 IDs were already on the command line (no pre-stage ran; works identically in `op-reason.exe` and
    `launcher.ps1`):
    - Head: `"Target item"` / `"対象の項目"`
    - Line: `"<item_id> (vault <vault_id>)"` / `"<item_id> (保管庫 <vault_id>)"`, linked to
      `onepassword://view-item?a=<account_id>&v=<vault_id>&i=<item_id>`.
    - When `vault` and `item` are 26-char IDs but no account is known (in `launcher.ps1`, or when `lock == "skipped"`):
      plain text plus `refs_hint` (`"Links to the items appear once an approved call has finished…"`).
  - When `op-reason.exe` ran pre-stage resolution:
    - **1 match**:
      - From `op item list`: `"<title> · <vault_name> (<item_id>)"` (falling back to `<vault_id>` if `vault_name` is
        empty, and `<item_id>` alone if `title` is empty), linked.
      - From `op account get` (IDs were already on the command line): `"<item_id> (vault <vault_id>)"`, linked.
    - **0 matches**: `"<item> (vault <vault>) — not found"` (or `"<item> — not found"` when `--vault` was omitted;
      Japanese `"… — 見つかりません"`), no link: the item/vault prefix stays normal text (`Ink::Text`, normal weight),
      while the trailing `"— not found"` / `"— 見つかりません"` suffix is styled bold in `palette.caution` (yellow in
      dark mode, deep amber in light mode, WCAG-AA >= 4.5:1) alongside a `palette.caution` 6×6 square marker so missing
      items stand out from ordinary unlinked rows such as `op://$VAR`.
    - **Multiple (`N`) matches**: head `"Target item (N matches)"` / `"対象の項目 (N 件一致)"`, listing up to 8 linked
      candidate lines `"<title> · <vault_name> (<item_id>)"` (and `refs_more` `"and M more"` / `"ほか M 件"` if `N > 8`).
- **`References to read` block** (`Texts.refs` for `op://` calls):
  - Unchanged in `launcher.ps1` and for ID-complete references without a pre-stage.
  - When `op-reason.exe` resolved name-based `op://` references in the pre-stage:
    - **1 match**: `"<op://…> — <title>"` (linked; if the reference already had an item ID rather than a name and was
      resolved via `op item list`, include `— <title>` when non-empty; via `op account get`, keep `"<op://…>"` linked).
    - **0 matches**: `"<op://…> — not found"` / `"<op://…> — 見つかりません"`, no link: `<op://…>` stays normal text
      while `"— not found"` / `"— 見つかりません"` is styled bold in `palette.caution` with a `palette.caution` square
      marker.
    - **Multiple (`N`) matches**: `"<op://…> — N matches"` / `"<op://…> — N 件一致"` (plain text), followed immediately
      by candidate link lines `"  ↳ <title> · <vault_name> (<item_id>)"` (capped so the block stays bounded, with
      `"and M more"` for any remaining candidates/references).

### 5.3 Batch (`--batch`) and pre-approval (`--pre-approve`) main windows

- Each `look::Step` gains `links: Vec<StepLink>` (`text: String`, `url: Option<String>`,
  `caution_suffix: Option<String>`) and `more: Option<String>` (`RefLines.items` shares `StepLink`).
- In `window.rs::steps` and single-call `target` / `refs`, `Builder::link_row` draws each `StepLink` with the 6×6
  square and `&fonts.m11` layout: accent + underline + `Label.link` when `url` is `Some` (hit-tested by
  `State::link_at`), normal `Ink::Text` for plain lines, and bold `Ink::Caution` on the trailing `caution_suffix` UTF-16
  range (re-measuring layout height after `SetFontWeight` so wrapped lines never overlap) with an `Ink::Caution` square
  marker (dimmed to `Ink::Tertiary` on `StepState::NotRun` steps), followed by `step.more` in `Ink::Secondary` when set.
- What goes into step `k`'s `links`:
  - If step `k` has an `ItemTarget`: its formatted target line(s) (1 link, not-found line, or `"N matches:"` + up to 8
    candidate links + `more`), using the exact same formatting as §5.2.
  - If step `k` has `op://` references: up to 8 reference lines for step `k` (linked with resolved title when available,
    or not-found / ambiguous lines), plus `more` when step `k` has more than 8 references/lines.
- When every reference in the batch/pre-approval already appears under its own step, the bottom summary `Texts.refs`
  is omitted on batch and pre-approval windows (`t.refs = None`) so references are not duplicated twice in the same
  window, while `status.ui.steps.items[k].links` reports `[{"text": "…", "linked": true/false}, …]` for tests.

## 6. Contract (`contract.rs`, `hold.rs`) and records (`log.rs`, `logview.rs`)

### 6.1 Payload (`v: 1`) and `HoldPlan`

All additions are `#[serde(default, skip_serializing_if = …)]`, keeping contract version `1` backward- and
forward-compatible:

- `contract::ItemTarget`: `{ "kind": "item" | "document", "item": "…", "vault": "…", "account": "…" }`.
- `Facts.target: Option<ItemTarget>` (sanitized in `Facts::shown()`).
- `BatchCall.target: Option<ItemTarget>` and `BatchCall.refs: Option<Refs>` (per-step target and `op://` references sent
  from WSL to `op-reason.exe --run`; when missing from an older WSL executable, `op-reason.exe --run` falls back to
  extracting `ItemTarget` and `Args` references from `BatchCall.args64`).
- `HoldPlan.steps: Vec<HoldStepLinks>` (optional serialized resolved per-step links + `more` in both `en` and `ja`,
  handed from the declaring `op-reason.exe` to `op-reason.exe --hold` after the declaring process ran the pre-stage and
  `op signout --all`).

### 6.2 Status (`Status.resolve` and `ui`)

- `Status.resolve: Option<ResolveStatus>`: written by `op-reason.exe --run` whenever the pre-stage ran (whether it
  succeeded or failed), carrying `start`, `end`, `commands` (masked argv per pre-stage call), `result` (`approved`,
  `denied`, `timeout`, `failed`, `interrupted`), `exit`, `window`, `toast`, `others`, `signout`, `matched`, `missing`,
  and `ambiguous`.
- When `status.started == false` and `status.resolve` has `exit != 0`, `result::classify` returns the pre-stage failure
  class (`denied`, `timeout`, `interrupted`, or `failed`) instead of `launcher-failed`.
- `ui.target`: same shape as `ui.refs` (`head`, `items: [{"text", "linked"}]`, `more`, `hint`), present on single calls
  that have `Texts.target`.
- `ui.steps.items[i].links`: `[{"text": "…", "linked": bool}, …]` (omitted or empty when the step has no target/refs).

### 6.3 Log records (`log.jsonl`) and `op-reason-log`

- `Start.target: Option<&'a ItemTarget>` (omitted when `None`, keeping existing records byte-identical when a call has
  no `ItemTarget`; wait — existing tests check exact JSON string equality on `Start` for `["item", "get"]` in
  `log::tests::records_keep_the_bash_shape` where `target` is `None`, and for calls with `pos[2]`, `target` is logged
  only when `Some`, just like `Start.refs`!).
  - Wait: check existing tests (`tests/wrapper.test.sh`, `tests/batch.test.sh`, `tests/windows/entry.test.ps1`) to see
    whether any test compares whole `Start` JSON objects or only specific fields: all of them query specific fields with
    `jq` (`select(.event == "start") | …`), and in `log.rs` unit test `args` is `["item", "get"]` (no `pos[2]`, so
    `target` is `None`!). Recording `start.target` when `Some` gives `--json` audit visibility into target items just as
    `start.refs` does for `op://` references.
- New `event: "resolve"` record (`log::Resolve`):
  ```json
  {
    "v": 1,
    "id": "20270101T120000-42-9001-resolve",
    "for": "20270101T120000-42-9001",
    "event": "resolve",
    "time": "2027-01-01T12:00:00+09:00",
    "epoch": 1798772400,
    "session": null,
    "caller": { "...": "..." },
    "reason": "delete the older deploy token",
    "commands": [["item", "list", "--vault", "Private", "--include-archive", "--format", "json"]],
    "result": "approved",
    "exit": 0,
    "seconds": 2,
    "window": "shown",
    "toast": "shown",
    "others": 0,
    "signout": "ok",
    "matched": 1,
    "missing": 0,
    "ambiguous": 0
  }
  ```
  Written by `op-reason.exe` on the Windows entry face and by `op-reason` on WSL (from `Status.resolve`).
- `op-reason-log`:
  - Includes `"resolve"` rows in table and `--json` output.
  - Result column: `"approved (metadata)"` / `"許可 (項目 ID)"` (or `"denied (metadata)"` / `"拒否 (項目 ID)"`, etc. via
    `result_label(lang, result)` + suffix `" (metadata)"` / `" (項目 ID)"`).
  - Command column: the first pre-stage command (`op item list …` or `op account get …`, with `(+K)` when more than one
    ran).
  - New `refused` why `"resolve-stopped"` for unstarted batch calls when the pre-stage of a batch fails:
    `"not run: metadata lookup failed"` / `"打たず (項目 ID の取得が失敗)"`.

## 7. Mixed versions

| WSL executable | Windows zip / MSI | What happens |
| --- | --- | --- |
| new | new | full support: single, batch, and pre-approve item links + automatic two-stage resolution |
| new | old | old `op-reason.exe` and `launcher.ps1` ignore `facts.target` and `BatchCall.target`/`refs`; `op://` ID links work as before |
| old | new | for WSL calls, `op-reason.exe --run` still extracts `ItemTarget` from decoded `args64` / `BatchCall.args64` and resolves `facts.refs` + argument targets; WSL `op-reason` ignores `Status.resolve` (so pre-stage runs and isolates sessions, without the `resolve` line in WSL's `log.jsonl`) |
| old | old | as before |

## 8. Safety

- **Zero secret values in pre-stage**: only `op item list [--vault <v>] [--account <a>] --include-archive --format json`
  and `op account get [--account <a>] --format json` are ever run by the pre-stage. Their stdout is parsed in memory for
  `id`, `title`, `vault.id`, `vault.name`, and account `(id, host)` only, bounded to 16 MiB, and never printed or
  logged.
- **Complete session isolation**: `op signout --all` runs unconditionally after every pre-stage (and via a `SignOut`
  drop guard + console-close hook on panic/Ctrl+C/close), and the main phase refuses to start unless `signout --all`
  succeeded (`"ok"`).
- **No secret leakage from `op item edit` assignments**: `pos[2]` containing `'='` on `item edit`, `-`, and piped stdin
  templates on `item edit` are excluded from target extraction, so `password=secret` never enters `ItemTarget`, the
  window, `op item list`, or `log.jsonl`.
- **Strict URL construction**: `onepassword://view-item?a=<account>&v=<vault>&i=<item>` is built exclusively by
  `account::item_url` / `Get-ItemUrl` after checking `^[A-Za-z0-9]{26}$` on `account` and `^[a-z0-9]{26}$` on `vault`
  and `item`. Titles and names never enter a URL.
- **Invisible character defense**: every extracted `item`, `vault`, `account`, and every resolved `title` and
  `vault_name` passes through `invisible::line` (`<U+XXXX>` for Bidi / format / default-ignorable characters, spaces for
  control / line-break characters).

## 9. Tests

- **Shared table (`tests/cases/targets.json`)**: exercises `op item` / `items` (`get`, `edit`, `delete`, `move`,
  `share`), `op document` / `documents` (`get`, `edit`, `delete`), global and per-verb flags before/between/after
  positional words, `-fo` short flag groups, `--current-vault` vs `--destination-vault`, exclusions (`create`, `list`,
  `template`, `-`, `https://…`, `item edit` `field=value`, arguments after `--`), `op://` name vs ID vs `$VAR`
  decomposition, and invisible characters. Verified by `crates/op-reason-core/tests/targets.rs` and
  `tests/windows/entry-plan.test.ps1`.
- **Portable Rust unit tests**:
  - `op-reason-core`: `targets.rs`, `refs::vault_item`, `contract.rs` round-trips and `Facts::shown`, `result::classify`
    with `Status.resolve`, `log.rs` (`Start.target`, `Resolve`), `logview.rs` (`resolve` row and `resolve-stopped`).
  - `op-reason-win` (runs on Linux too): `account::from_account_get`, `resolve.rs` (minimal query planner across single
    and multi-call batches/accounts/vaults, JSON parser, case-insensitive title matching, ID matching, 0/1/many
    outcomes, 8-candidate cap, invisible-character sanitization), `ui.rs` (`table_matches_the_launcher`, single-call
    target block, resolved `refs`, batch/hold per-step links, pre-stage resolution window texts in EN and JA).
- **Linux / WSL black-box tests**:
  - `tests/wrapper.test.sh`, `tests/batch.test.sh`, `tests/hold.test.sh`, `tests/log.test.sh`: `facts.target`,
    `BatchCall.target`/`refs`, `start.target`, `Status.resolve` → `event: "resolve"` record, pre-stage denial
    classification, `op-reason-log` formatting.
  - `tests/launcher.test.sh` (`pwsh` on Linux): `ui.target` linked when 3 IDs + `account.json` are present, hint when
    `account.json` is missing, plain text when name-based, `ui.refs` unchanged.
- **Windows tests & screenshots (CI)**:
  - `fake-op` + `crates/op-reason-win/tests/exe.rs`:
    1. ID-complete `op item delete <id> --vault <vid>` with `account.json`: 1 `op.exe` command + `whoami` + `signout`
       (no pre-stage), `ui.target` linked, real mouse click opens `onepassword://view-item?…` without activating the
       window (on CI).
    2. ID-complete first call without `account.json`: runs `op account get --format json` → `whoami` → `signout --all` →
       main `op.exe` → `whoami` → `signout --all`, `ui.target` linked on the very first call.
    3. Name-based single call (`op item delete "deploy token" --vault Private`, and `--vault` omitted): runs
       `op item list … --include-archive --format json` → `whoami` → `signout --all` → main `op.exe`, shows title + link,
       writes `event: "resolve"` + `start`/`end`.
    4. Pre-stage denial / non-zero exit: `signout --all` runs, main `op.exe` never starts, exit code is non-zero, log
       records `denied`.
    5. `0` matches ("not found") and multiple matches ("2 matches" + candidate links): main `op.exe` still runs.
    6. `--batch` and `--pre-approve` with mixed name/ID calls: 1 minimal `op item list` pre-stage call, `signout --all`
       before main batch / holder, per-step links + titles in `ui.steps`, and later `try_pass` runs with 0 pre-stage
       calls.
  - `tests/windows/launcher.test.ps1` and `tests/windows/entry.test.ps1`: PowerShell entry + launcher `ui.target` and
    link click.
  - `.github/scripts/windows-exe-shots.ps1`: screenshots of single-call item link, missing-item caution emphasis
    (single-call JA and batch EN, dark and light), batch with per-step resolved item links and titles, and the
    dedicated teal pre-stage lookup window in dark (JA and EN) and light (JA).
  - `go tool make-readme-svgs --check` and `go tool release-notes`: verify zero drift on checked needles and changelog.

## 10. Manual verification (`docs/manual-verification.md` / `.ja.md`)

Add a section `L1`–`L5` for real 1Password desktop app verification on Windows:

- **L1 (ID-complete fast path)**: `op-reason --reason "…" item get <26-char-item-id> --vault <26-char-vault-id>` when
  `account.json` exists — verify **1** prompt only, clickable link opens the item without stealing focus.
- **L2 (Two-stage resolution by name + session isolation)**: `op-reason --reason "…" item get "<title>"` (no `--vault`)
  — verify pre-stage window appears first, approving it resolves the link and closes the session (`signout --all`), and
  the main window then brings a **fresh** second 1Password prompt with the resolved title + clickable link.
- **L3 (Pre-stage denial)**: deny 1Password's prompt on the pre-stage window — verify op-reason exits immediately and
  the main command never runs or prompts.
- **L4 (Zero matches and duplicate titles)**: verify `"not found"` when the title does not exist, and `"2 matches"` with
  two clickable candidate links when two items share a title.
- **L5 (Batch / pre-approval per-step links)**: run `--batch` with two item calls — verify 1 pre-stage prompt, session
  sign-out, then 1 main batch prompt with each step's link directly below its command box.

## 11. Implementer's decisions

| Decision | Why |
| --- | --- |
| Use `op account get [--account <acct>] --format json` when vault and item IDs are already 26-char IDs and only `account_id` is missing | Avoids listing every item in a vault on a first-ever ID-complete call while staying read-only and secret-free |
| One vault-less `op item list [--account <acct>] --include-archive --format json` satisfies all targets in that account whenever at least one target omits `--vault` | `op item list` JSON includes `vault.id` and `vault.name` on every entry, avoiding redundant per-vault calls in the same account |
| Pass `--account <acct>` to `op whoami --format json` after pre-stage (and after single-account calls) | Learns non-default `--account` UUIDs without extra prompts because that account was just signed in |
| Hard-fail before the main phase if `op signout --all` after pre-stage does not return `"ok"` | Guarantees a pre-stage metadata approval can never leak into a main read, edit, or delete call |
| Run `hold::try_pass` before pre-stage resolution on single desktop calls | A pre-approved call runs without a window in the holder; running pre-stage first would open a window and `signout --all` the holder's session |
| Skip pre-stage resolution when `lock == "skipped"` | An upstream pipe sender must not run `signout --all` while the downstream pipe receiver holds the lock |
| Treat bare `"-"` as a positional token during scan, then exclude `target == "-"`, `http(s)://…`, and `item edit` with `'='` in `pos[2]` or piped stdin bytes | Prevents `op item edit - k=secret` or piped `op item edit k=secret` from mistaking `k=secret` for an item name and leaking an unmasked secret |
| Case-insensitive title matching (`eq_ignore_ascii_case`) with exact-ID priority for `[a-z0-9]{26}` | Matches 1Password CLI's own title lookup, where case-variant duplicates in the same vault/account collide as ambiguous |
| Cap ambiguous candidates shown per target at 8 (`refs::SHOWN`) with `"and M more"` | Keeps the approval window compact on screen even if dozens of archived items share a title |
| Run pre-stage in the declaring `op-reason.exe` before spawning `op-reason.exe --hold`, passing resolved step links in `HoldPlan` | Keeps the holder process focused on holding only the main pre-approval session, and displays links in both Ask and Held windows |
| Separate `Texts.target` (`ui.target`) from `Texts.refs` (`ui.refs`) on single calls, and move batch/pre-approve links onto `Step.links` (`ui.steps.items[i].links`) | Preserves full backward compatibility of `ui.refs` on single `op://` calls while placing batch/pre-approve links directly under each step's command box as requested |
| Record pre-stage as `event: "resolve"` in `log.jsonl` (relayed from `--run` via `Status.resolve`) and classify pre-stage failures in `result::classify` | Records metadata lookups transparently on both Windows and WSL without secret values, while hooks watching `end.result` still see `denied` / `timeout` |
| Style the pre-stage window with `TEAL_DARK` / `TEAL_LIGHT` (retreating to `SLATE_DARK` / `SLATE_LIGHT` when `colors.normal.preset` is `"teal"`, while keeping `TEST` priority under `OPREASON_TEST_WINDOW=1`), `Icon::Lookup`, `AUTO` / `自動前段` badge, top calm banner, and a recessed dashed-border `Triggered by (not run yet)` card | Prevents confusing an auto-inserted read-only internal lookup with a destructive main command, while preserving preset contrast and test-mode safety |
