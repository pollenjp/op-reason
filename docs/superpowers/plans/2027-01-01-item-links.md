# Target Item Links & Automatic Two-Stage Metadata Resolution Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add clickable `onepassword://view-item?…` links for target items across single calls, batches, and pre-approvals in `op-reason`, automatically running an isolated read-only metadata lookup phase in `op-reason.exe` whenever item, vault, or account IDs are missing.

**Architecture:** `op-reason-core` extracts argument targets (`op item` / `op document`) and non-variable `op://` `(vault, item)` pairs and extends the `v: 1` contract and `log.jsonl` schema backward-compatibly. In `op-reason.exe`, a portable `resolve` planner/matcher batches incomplete targets into minimal `op item list` or `op account get` calls, runs them under a dedicated pre-stage Direct2D window, learns `(id, host)` via `op whoami`, enforces complete session isolation with mandatory `op signout --all`, and renders clickable links (with resolved titles, or not-found / ambiguous notes) under the single-call command box or each batch/pre-approval step; `launcher.ps1` and `windows/op-reason.ps1` render links for ID-complete targets.

**Tech Stack:** Rust (`op-reason-core`, `op-reason`, `op-reason-win` with Win32 / Direct2D / DirectWrite, `fake-op`), Windows PowerShell 5.1 / PowerShell 7 (`launcher/launcher.ps1`, `windows/op-reason.ps1`), Bash black-box test suites, Go check tools (`make-readme-svgs`, `release-notes`).

**Spec:** `docs/superpowers/specs/2027-01-01-item-links-design.md`

## Global Constraints

- Preserve all exact Rust/HTML substrings checked by `go tool make-readme-svgs --check` (`internal/readmesvg/check.go`).
- Keep `ui::Table` (`EN` / `JA` in `crates/op-reason-win/src/ui.rs`) and `Get-Texts` in `launcher/launcher.ps1` in exact key-for-key lockstep (`ui::tests::table_matches_the_launcher`).
- Keep UTF-8 BOM (`EF BB BF`) and Windows PowerShell 5.1 syntax in `launcher/launcher.ps1` and `windows/op-reason.ps1` (never use the `$input` identifier in `windows/op-reason.ps1`).
- Keep `.github/scripts/windows-exe-shots.ps1` ASCII-only (no BOM; write Japanese text with `\uXXXX` escapes).
- Never add a second prompt when account (`^[A-Za-z0-9]{26}$`), vault (`^[a-z0-9]{26}$`), and item (`^[a-z0-9]{26}$`) IDs are all present.
- Never start any main `op.exe` or `op-reason.exe --hold` after a pre-stage unless `op signout --all` returned `"ok"`.
- Public repository hygiene: use only generic fictional names/IDs (`example.1password.com`, `Private`, `Shared`, `deploy token`, synthetic 26-char IDs); never reference private tickets, URLs, or external `owner/repo#num` in commit messages.

## Review Focus

1. **`op item edit` with piped JSON on stdin and `field=value` positional assignments (without `-`)**: must never extract `field=value` as an item target or leak the unmasked value into `facts.target`, `start.target`, the window, or `op item list` (pinned in Task 1 and Task 6).
2. **Pre-stage `op signout --all` failing after `op item list` / `op account get` succeeded**: must abort with exit 1 and never start the main `op.exe` or `op-reason.exe --hold` so the pre-stage session cannot leak (pinned in Task 5).
3. **A pre-approved single call by name (`op --reason … item delete foo`) arriving while a holder is alive**: `hold::try_pass` must run *before* pre-stage resolution so the pre-approved call passes without opening a pre-stage window or signing out the holder (pinned in Task 5).
4. **An upstream pipe-sender call with `lock == "skipped"`**: must skip pre-stage resolution so it neither calls `op signout --all` on the downstream receiver's session nor leaves an unclosed pre-stage session (pinned in Task 4 / Task 5).
5. **Bidi / zero-width characters (`\u{202E}`, `\u{200B}`) inside an item title or vault name returned by `op item list --format json`**: must render as `<U+202E>` / `<U+200B>` in the main window and `status.ui`, never raw invisible characters and never inside a `onepassword://` URL (pinned in Task 4).

---

### Task 1: Target extraction & `op://` decomposition in `op-reason-core`

**Files:**
- Create: `tests/cases/targets.json`
- Create: `crates/op-reason-core/src/targets.rs`
- Create: `crates/op-reason-core/tests/targets.rs`
- Modify: `crates/op-reason-core/src/contract.rs`
- Modify: `crates/op-reason-core/src/refs.rs`
- Modify: `crates/op-reason-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `contract::ItemTarget { pub kind: String, pub item: String, pub vault: Option<String>, pub account: Option<String> }`
  - `targets::is_item_id(s: &str) -> bool` (`^[a-z0-9]{26}$`)
  - `targets::Collected { pub kind: &'static str, pub item: String, pub vault: Option<String>, pub account: Option<String> }` with `.facts(&self) -> ItemTarget` (200/100 clips) and `.log(&self) -> ItemTarget` (300 clip, `account: None`)
  - `targets::collect(args: &[String], piped_item_template: bool) -> Option<targets::Collected>`
  - `refs::has_variable(r: &str) -> bool` and `refs::vault_item(r: &str) -> Option<(&str, &str)>`

- [ ] **Step 1: Write `tests/cases/targets.json` and failing integration test `crates/op-reason-core/tests/targets.rs`**

Include cases in `tests/cases/targets.json` for:
- `item` / `items` (`get`, `edit`, `delete`, `move` with `--current-vault` + `--destination-vault`, `share`)
- `document` / `documents` (`get` with `-fo out.bin`, `edit`, `delete`)
- flags before noun (`--account work --format json item get my-item --vault Private`), between noun and verb (`item --vault Private delete my-item`), and between verb and target (`item edit --title "New" my-item url=https://example.com`)
- exclusions: `item create`, `item list`, `item template get Login`, `document create`, `document list`, bare `-` (`item edit - password=secret`, `document delete -`), share links (`https://share.1password.com/s#…`, `HTTP://…`), `item edit password=secret` (assignment in `pos[2]`), `pipedTemplate: true` on `item edit`, arguments after `--`
- invisible characters (`\u{202E}` in item/vault/account → `<U+202E>`)
- `refs` table in `targets.json` for `refs::vault_item`: ID ref, name ref (`op://Private/deploy token/password?attribute=otp`), variable refs (`op://$VAULT/item/f`, `op://Private/${ITEM}/f` → `null`), malformed `op://onlyvault` → `null`.

- [ ] **Step 2: Run `cargo test --locked -p op-reason-core --test targets` to verify it fails**

Run: `nix develop path:./nix --command cargo test --locked -p op-reason-core --test targets`
Expected: FAIL to compile (`op_reason_core::targets` and `refs::vault_item` do not exist).

- [ ] **Step 3: Implement `ItemTarget` in `contract.rs`, `vault_item` / `has_variable` in `refs.rs`, and `crates/op-reason-core/src/targets.rs`**

Follow Spec §3.1–§3.3 exactly (`Facts.target: Option<ItemTarget>` and `BatchCall.target: Option<ItemTarget>`, `BatchCall.refs: Option<Refs>` added and covered in `Facts::shown()`).

- [ ] **Step 4: Run `op-reason-core` tests to verify they pass**

Run: `nix develop path:./nix --command cargo test --locked -p op-reason-core`
Expected: PASS (all `targets` table cases and existing `op-reason-core` tests pass).

- [ ] **Step 5: Commit**

```bash
git add tests/cases/targets.json crates/op-reason-core/
git commit -m "feat(core): extract target items and non-variable op:// lookup pairs"
```

---

### Task 2: Pre-stage contract, log records, result classification, and `op-reason-log` in `op-reason-core`

**Files:**
- Modify: `crates/op-reason-core/src/contract.rs`
- Modify: `crates/op-reason-core/src/hold.rs`
- Modify: `crates/op-reason-core/src/result.rs`
- Modify: `crates/op-reason-core/src/log.rs`
- Modify: `crates/op-reason-core/src/logview.rs`
- Modify: `crates/op-reason-core/src/messages.rs`

**Interfaces:**
- Consumes: `contract::{ItemTarget, Refs}` from Task 1.
- Produces:
  - `contract::ResolveStatus { pub start: i64, pub end: i64, pub commands: Vec<Vec<String>>, pub result: String, pub exit: i32, pub window: String, pub toast: String, pub others: i64, pub signout: String, pub matched: usize, pub missing: usize, pub ambiguous: usize }`
  - `contract::Status.resolve: Option<ResolveStatus>`
  - `hold::HoldStepLink { pub text: String, pub url: Option<String> }`, `hold::HoldStepLinks { pub en: Vec<HoldStepLink>, pub en_more: Option<String>, pub ja: Vec<HoldStepLink>, pub ja_more: Option<String> }`, `hold::HoldPlan.steps: Vec<HoldStepLinks>`
  - `log::Start.target: Option<&'a ItemTarget>`
  - `log::Resolve<'a>` (`event: "resolve"`, `for_id` serialized as `"for"`, `commands`, `result`, `exit`, `seconds`, `window`, `toast`, `others`, `signout`, `matched`, `missing`, `ambiguous`)
  - `messages::resolve_signout_failed(lang: Lang, signout: &str) -> String`
  - `result::classify`: when `!status.started` and `status.resolve` has `exit != 0`, returns `"denied"`, `"timeout"`, `"interrupted"`, or `"failed"`.
  - `logview`: formats `"resolve"` records (`"<result> (metadata)"` / `"<結果> (項目 ID)"`) and `refused` why `"resolve-stopped"` (`"not run: metadata lookup failed"` / `"打たず (項目 ID の取得が失敗)"`).

- [ ] **Step 1: Write failing unit tests in `contract.rs`, `result.rs`, `log.rs`, and `logview.rs`**

Test round-trip of `Status.resolve` and `HoldPlan.steps`; `result::classify` returning `"denied"` / `"timeout"` / `"failed"` when `!status.started` and `status.resolve` failed; `log::Start` omitting `target` when `None` and writing `"target"` when `Some`; `log::Resolve` JSON shape; `logview::run` rendering `"approved (metadata)"` / `"許可 (項目 ID)"` and `"not run: metadata lookup failed"` / `"打たず (項目 ID の取得が失敗)"` in table and `--json` output.

- [ ] **Step 2: Run `cargo test --locked -p op-reason-core` to verify failure**

Run: `nix develop path:./nix --command cargo test --locked -p op-reason-core`
Expected: FAIL on missing types/fields.

- [ ] **Step 3: Implement the schema, classification, messages, and log viewer support**

Keep every needle in `internal/readmesvg/check.go` (`messages.rs` and `logview.rs`) intact.

- [ ] **Step 4: Run `cargo test --locked -p op-reason-core` and `go tool make-readme-svgs --check`**

Run: `nix develop path:./nix --command cargo test --locked -p op-reason-core && go tool make-readme-svgs --check`
Expected: PASS with zero issues.

- [ ] **Step 5: Commit**

```bash
git add crates/op-reason-core/
git commit -m "feat(core): add resolve status, log records, and logview formatting"
```

---

### Task 3: WSL executable (`crates/op-reason`) target collection & pre-stage log handling

**Files:**
- Modify: `crates/op-reason/src/wrapper.rs`
- Modify: `crates/op-reason/src/batch.rs`
- Modify: `crates/op-reason/src/hold.rs`
- Modify: `tests/wrapper.test.sh`
- Modify: `tests/batch.test.sh`
- Modify: `tests/hold.test.sh`
- Modify: `tests/log.test.sh`

**Interfaces:**
- Consumes: `targets::collect`, `contract::{ItemTarget, ResolveStatus}`, `log::{Start.target, Resolve}`, `result::classify` from Tasks 1–2.
- Produces: WSL single, `--batch`, and `--pre-approve` payloads carrying `facts.target` and per-call `BatchCall.target` / `BatchCall.refs`, `start.target` in `log.jsonl`, and `event: "resolve"` records written from `Status.resolve` (plus `"resolve-stopped"` refusals in `batch.rs` when pre-stage fails before any main batch call starts).

- [ ] **Step 1: Add failing black-box tests in `tests/wrapper.test.sh`, `tests/batch.test.sh`, `tests/hold.test.sh`, and `tests/log.test.sh`**

Test:
- `op --reason "…" item delete kv2xr7c3fy6bqpuxl5ttm4wa3e --vault Private` sends `facts.target` in `OPREASON_PAYLOAD` and writes `start.target` in `log.jsonl`; `op item edit` with piped stdin template omits `target`.
- Fake runner returning `status.resolve` causes `wrapper`, `batch`, and `hold` to append `event: "resolve"` to `log.jsonl`; when `status.resolve.exit != 0` and `status.started == false`, `wrapper` logs `end.result == "denied"` and `batch` logs `refused` with `why == "resolve-stopped"`.
- `op-reason-log` displays `"approved (metadata)"` / `"許可 (項目 ID)"` and `"not run: metadata lookup failed"`.

- [ ] **Step 2: Build `op-reason` and run those four test scripts to verify they fail**

Run: `nix develop path:./nix --command cargo build --locked -p op-reason && nix develop path:./nix --command bash tests/wrapper.test.sh target/debug/op-reason`
Expected: FAIL on missing `facts.target` / `resolve` log record.

- [ ] **Step 3: Implement target collection and `Status.resolve` record writing in `crates/op-reason/src/{wrapper.rs,batch.rs,hold.rs}`**

In `wrapper.rs`, pass `piped_item_template = stdin_plan == stdin::Plan::Drain && drained.as_ref().is_some_and(|b| !b.is_empty())` to `targets::collect`. In `batch.rs` and `hold.rs` (where calls get `NUL` stdin), pass `false`, populate `BatchCall.target` and `BatchCall.refs = o.refs.facts()`, and write `log::Resolve` whenever `status.resolve` is `Some`.

- [ ] **Step 4: Rebuild and run WSL tests + `shellcheck` / `shfmt`**

Run: `nix develop path:./nix --command cargo build --locked -p op-reason && nix develop path:./nix --command bash tests/wrapper.test.sh target/debug/op-reason && nix develop path:./nix --command bash tests/batch.test.sh target/debug/op-reason && nix develop path:./nix --command bash tests/hold.test.sh target/debug/op-reason && nix develop path:./nix --command bash tests/log.test.sh target/debug/op-reason && nix develop path:./nix --command shellcheck -x tests/wrapper.test.sh tests/batch.test.sh tests/hold.test.sh tests/log.test.sh && nix develop path:./nix --command shfmt -d tests/wrapper.test.sh tests/batch.test.sh tests/hold.test.sh tests/log.test.sh`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/op-reason/ tests/wrapper.test.sh tests/batch.test.sh tests/hold.test.sh tests/log.test.sh
git commit -m "feat(wsl): send item targets in payloads and record pre-stage resolution"
```

---

### Task 4: Portable resolution engine & UI texts in `crates/op-reason-win` (with `launcher.ps1` table sync)

**Files:**
- Create: `crates/op-reason-win/src/resolve.rs`
- Modify: `crates/op-reason-win/src/lib.rs`
- Modify: `crates/op-reason-win/src/account.rs`
- Modify: `crates/op-reason-win/src/look.rs`
- Modify: `crates/op-reason-win/src/ui.rs`
- Modify: `crates/op-reason-win/src/payload.rs`
- Modify: `launcher/launcher.ps1` (add synced `Get-Texts` keys `target` and `targetVault`, keeping UTF-8 BOM!)

**Interfaces:**
- Consumes: `op_reason_core::{targets, refs, contract, hold}` from Tasks 1–2.
- Produces:
  - `account::from_account_get(json: &str) -> Option<Account>` (reads `id` or `account_uuid` matching `^[A-Za-z0-9]{26}$`, and `host_of(url)` or `host_of(domain)`)
  - `resolve::QueryKind` (`AccountGet`, `ItemList { vault: Option<String> }`), `resolve::Query { pub account: Option<String>, pub kind: QueryKind }` with `.op_args(&self) -> Vec<String>`
  - `resolve::Candidate { pub vault_id: String, pub vault_name: String, pub item_id: String, pub title: String }`
  - `resolve::Outcome` (`Complete { account_id: String, vault_id: String, item_id: String }`, `Unlinked`, `Resolved { account_id: Option<String>, candidate: Candidate }`, `AccountLearned { account_id: Option<String>, vault_id: String, item_id: String }`, `NotFound`, `Ambiguous { account_id: Option<String>, total: usize, shown: Vec<Candidate> }`)
  - `resolve::CallInput` / `resolve::Plan` (`plan(calls: &[CallInput], accounts: &[Account]) -> Plan`, where `Plan.queries: Vec<Query>` is empty iff all targets across all calls are already complete!)
  - `resolve::ResolvedCall` (`resolve(plan: &Plan, outputs: &[String], accounts: &[Account]) -> (Vec<ResolvedCall>, Counts)`)
  - `look::StepLink { pub text: String, pub url: Option<String> }`, `look::Step { ..., pub links: Vec<StepLink>, pub more: Option<String> }`
  - `ui::Texts.target: Option<RefLines>` (`status.ui.target`), `ui::ResolveWords`, `ui::Both::build_with(...)`, `ui::Both::build_batch_with(...)`, `ui::Both::build_hold_with(...)`, `ui::Both::build_resolve(...)`
  - `payload::Status.resolve: Option<contract::ResolveStatus>`

- [ ] **Step 1: Write failing portable unit tests in `account.rs`, `resolve.rs`, `ui.rs`, and `payload.rs`**

Cover:
- `account::from_account_get` on `{"id":"…","domain":"example.1password.com","name":"Team"}` and `{"id":"…","url":"https://my.1password.eu/"}`, rejecting non-26-char IDs and never keeping `name` or email.
- `resolve::plan`:
  - 0 queries when all 3 IDs are present (single call, `op://` IDs, and multi-call batch);
  - 1 `AccountGet` query when vault & item IDs are 26-char IDs and only `account_id` is unknown;
  - 1 `ItemList { vault: Some("Private") }` query covering three steps in the same vault (`op read op://Private/a/f`, `op item get b --vault Private`, `op item delete c --vault Private`);
  - 1 vault-less `ItemList { vault: None }` query covering both a vault-less step and a `--vault Private` step in the same account;
  - separate queries for distinct `--account` selectors.
- `resolve::resolve`:
  - exact ID match, case-insensitive title match, 0 matches (`NotFound`), duplicate titles (`Ambiguous` capped at 8 + `total`), and invisible Bidi/zero-width characters in `title` / `vault.name` sanitized to `<U+202E>` / `<U+200B>` and excluded from `onepassword://` URLs.
- `ui.rs`:
  - `table_matches_the_launcher` passes with new `target` and `target_vault` keys;
  - single-call `Texts.target` linked when 3 IDs + account present, hint when 2 IDs + no account, resolved title + link, not-found, and 2-matches;
  - `Texts.refs` with resolved name reference (`op://Private/deploy/token — deploy token`), not-found, and 2-matches;
  - `build_batch_with` / `build_hold_with` placing per-step links in `Step.links` (`ui["steps"]["items"][i]["links"]`) and clearing `t.refs`;
  - `build_resolve` pre-stage window texts in EN and JA (single and batch preview).

- [ ] **Step 2: Run `cargo test --locked --manifest-path crates/op-reason-win/Cargo.toml` on Linux to verify failure**

Run: `nix develop path:./nix --command cargo test --locked --manifest-path crates/op-reason-win/Cargo.toml`
Expected: FAIL to compile (`resolve` module and new `ui` / `account` items missing).

- [ ] **Step 3: Implement `account::from_account_get`, `resolve.rs`, `look.rs`, `ui.rs`, `payload.rs`, and the two keys in `launcher/launcher.ps1` (preserving UTF-8 BOM on `launcher/launcher.ps1`)**

Check `launcher/launcher.ps1` starts with `EF BB BF` after editing, and verify `go tool make-readme-svgs --check` still passes.

- [ ] **Step 4: Run `op-reason-win` portable tests + clippy + `go tool make-readme-svgs --check`**

Run: `nix develop path:./nix --command cargo test --locked --manifest-path crates/op-reason-win/Cargo.toml && nix develop path:./nix --command cargo clippy --locked --manifest-path crates/op-reason-win/Cargo.toml --workspace --all-targets -- -D warnings && go tool make-readme-svgs --check`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/op-reason-win/ launcher/launcher.ps1
git commit -m "feat(win): add portable metadata resolution planner and target link UI texts"
```

---

### Task 5: Windows Direct2D layout, two-stage runner with session isolation, `fake-op`, `exe.rs`, and screenshots

**Files:**
- Create: `crates/op-reason-win/src/win/resolve.rs`
- Modify: `crates/op-reason-win/src/win/mod.rs`
- Modify: `crates/op-reason-win/src/win/window.rs`
- Modify: `crates/op-reason-win/src/win/opexe.rs`
- Modify: `crates/op-reason-win/src/win/app.rs`
- Modify: `crates/op-reason-win/src/win/batch.rs`
- Modify: `crates/op-reason-win/src/win/hold.rs`
- Modify: `crates/op-reason-win/src/win/run.rs`
- Modify: `crates/op-reason-win/fake-op/src/main.rs`
- Modify: `crates/op-reason-win/tests/exe.rs`
- Modify: `.github/scripts/windows-exe-shots.ps1` (ASCII-only, no BOM!)

**Interfaces:**
- Consumes: `crate::resolve`, `crate::ui`, `crate::look::StepLink`, `crate::payload::Status.resolve`, `op_reason_core::{targets, contract::ResolveStatus, hold::HoldStepLinks, log::Resolve}` from Tasks 1–4.
- Produces:
  - `window.rs`: draws `Texts.target` above `Texts.refs` on single calls, and draws `step.links` + `step.more` directly under each step's `code_box_with` in `Builder::steps` (registered on `Label.link` for `State::link_at` hit-testing, hand cursor, and non-activating `ShellExecuteW`).
  - `opexe.rs`: `start_metadata` (or `run_metadata` with `stdin: NUL`, `stdout` piped up to 16 MiB, `stderr: Tee`, Job Object), `whoami_account(op: &Path, account: Option<&str>) -> Option<Account>`, `close_session_for(op: &Path, account: Option<&str>) -> (String, Option<Account>)`.
  - `win/resolve.rs`: `run_pre_stage(...)` — checks `!close` (`lock == "skipped"` skips pre-stage), runs planned queries under `SignOut` drop guard + pre-stage window/toast, learns accounts via `from_account_get` + `whoami_account`, unconditionally executes `opexe::signout_all(op)`, and refuses to proceed unless every query exited `0` and `signout_all == "ok"`.
  - Wired into `app.rs` (single entry, *after* `hold::try_pass` and *before* main window), `batch.rs` (batch entry), `hold.rs` (pre-approve declaring entry, *before* `declare`, passing `HoldPlan.steps` into `op-reason.exe --hold`), and `run.rs` (`--run` single, `batch`, `pre-approve`, populating `Status.resolve`).
  - `fake-op`: supports `FAKE_ITEM_LIST_OUT` (for `item list`), `FAKE_ACCOUNT_GET_OUT` (for `account get`), `FAKE_RESOLVE_RC` / `FAKE_RESOLVE_STDERR`, and `FAKE_SIGNOUT_RC` (to test hard-failure when `signout --all` fails!).

- [ ] **Step 1: Update `fake-op/src/main.rs` and write end-to-end tests in `crates/op-reason-win/tests/exe.rs`**

Add tests in `exe.rs` for:
1. Fast-path ID-complete `op item delete <26-id> --vault <26-vid>` with `account.json`: 0 pre-stage calls (`calls() == 3`: main + `whoami` + `signout`), `ui.target` linked, CI mouse click opens URL without activating window.
2. First-ever ID-complete call without `account.json`: `account get --format json` → `whoami` → `signout --all` → main `op.exe` → `whoami` → `signout --all`, `ui.target` linked on first call.
3. Name-based single call (`op item delete "deploy token" --vault Private` and vault-less `op item get "deploy token"`): `item list … --include-archive --format json` → `whoami` → `signout --all` → main `op.exe`, resolved title + link in `ui.target`, `event: "resolve"` in `log.jsonl`.
4. Pre-stage denial (`FAKE_RESOLVE_RC=1`, `authorization prompt dismissed`) and pre-stage `signout --all` failure (`FAKE_SIGNOUT_RC=1`): main `op.exe` never runs!
5. `0` matches (`not found`) and `2` matches (`2 matches` + 2 linked candidates): main `op.exe` runs after `signout --all`.
6. `--batch` and `--pre-approve` with name-based steps: minimal 1 `item list` pre-stage call, `signout --all` before main batch / holder, per-step links in `ui.steps`, and subsequent `try_pass` call by name passing in holder with 0 pre-stage calls!
7. Update existing `exe.rs` tests whose name-based refs / batch fixtures now intentionally trigger pre-stage when `account.json` is absent or names are used.

- [ ] **Step 2: Implement `window.rs`, `opexe.rs`, `win/resolve.rs`, `app.rs`, `batch.rs`, `hold.rs`, `run.rs`, and `.github/scripts/windows-exe-shots.ps1`**

Verify `.github/scripts/windows-exe-shots.ps1` remains 100% ASCII-only, and `internal/readmesvg/check.go` needles in `window.rs` are untouched.

- [ ] **Step 3: Check formatting, Linux portable tests, Windows cross-target `cargo check` (if target stdlib is in Nix, else portable tests + `go tool make-readme-svgs --check`), and `fake-op` tests**

Run: `nix develop path:./nix --command cargo fmt --manifest-path crates/op-reason-win/Cargo.toml --check && nix develop path:./nix --command cargo clippy --locked --manifest-path crates/op-reason-win/Cargo.toml --workspace --all-targets -- -D warnings && nix develop path:./nix --command cargo test --locked --manifest-path crates/op-reason-win/Cargo.toml --workspace && go tool make-readme-svgs --check`
Expected: PASS (full Windows `exe.rs` execution and screenshot rendering verified on GitHub Actions Windows runners in Task 7).

- [ ] **Step 4: Commit**

```bash
git add crates/op-reason-win/ .github/scripts/windows-exe-shots.ps1
git commit -m "feat(win): render item links and run isolated two-stage metadata resolution"
```

---

### Task 6: PowerShell fallback (`windows/op-reason.ps1`, `launcher/launcher.ps1`) and PowerShell tests

**Files:**
- Modify: `windows/op-reason.ps1` (keep UTF-8 BOM, PS 5.1 syntax, NEVER use `$input`!)
- Modify: `launcher/launcher.ps1` (keep UTF-8 BOM, PS 5.1 syntax!)
- Modify: `tests/windows/entry-plan.test.ps1`
- Modify: `tests/launcher.test.sh`
- Modify: `tests/windows/launcher.test.ps1`
- Modify: `tests/windows/entry.test.ps1`

**Interfaces:**
- Consumes: `tests/cases/targets.json` from Task 1, `ui::Table` keys (`target`, `targetVault`) from Task 4, `facts.target` / `start.target` / `ui.target` from Spec §3.2, §5.2, §6.

- [ ] **Step 1: Add failing tests in `tests/windows/entry-plan.test.ps1`, `tests/launcher.test.sh`, `tests/windows/launcher.test.ps1`, and `tests/windows/entry.test.ps1`**

- `entry-plan.test.ps1`: run every case in `tests/cases/targets.json` (skipping `pipedTemplate: true` in plan-only mode, plus testing `Get-Target` directly with `$pipedItemTemplate = $true`) against `windows/op-reason.ps1`.
- `launcher.test.sh`: verify `status.ui.target` is linked when `facts.target` has 26-char `item` + `vault` IDs and `account.json` matches, shows `refsHint` when `account.json` is missing, and shows plain text when `item` or `vault` is a name.
- `tests/windows/launcher.test.ps1` & `entry.test.ps1`: verify WPF `ui.target` block and `start.target` / `facts.target` on Windows.

- [ ] **Step 2: Run `entry-plan.test.ps1` and `tests/launcher.test.sh` on Linux to verify they fail**

Run: `nix develop path:./nix --command pwsh -NoProfile -File tests/windows/entry-plan.test.ps1`
Expected: FAIL (`target` missing from entry plan output).

- [ ] **Step 3: Implement `Get-Target` / `Get-TargetPart` in `windows/op-reason.ps1` and `Build-TargetLines` / WPF rendering in `launcher/launcher.ps1`**

Ensure both files retain their leading UTF-8 BOM (`EF BB BF`) and `windows/op-reason.ps1` contains zero occurrences of `$input`.

- [ ] **Step 4: Run `entry-plan.test.ps1`, `tests/launcher.test.sh`, `ui::tests::table_matches_the_launcher`, and `shellcheck`/`shfmt`**

Run: `nix develop path:./nix --command pwsh -NoProfile -File tests/windows/entry-plan.test.ps1 && nix develop path:./nix --command bash tests/launcher.test.sh && nix develop path:./nix --command cargo test --locked --manifest-path crates/op-reason-win/Cargo.toml table_matches_the_launcher && nix develop path:./nix --command shellcheck -x tests/launcher.test.sh && nix develop path:./nix --command shfmt -d tests/launcher.test.sh`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add windows/op-reason.ps1 launcher/launcher.ps1 tests/windows/ tests/launcher.test.sh
git commit -m "feat(powershell): extract target items and link ID-complete targets in launcher"
```

---

### Task 7: Documentation updates & local verification suite

**Files:**
- Modify: `docs/architecture/README.md`
- Modify: `docs/manual-verification.md`
- Modify: `docs/manual-verification.ja.md`
- Modify: `README.md`
- Modify: `README.ja.md`
- Modify: `skill/SKILL.md`
- Modify: `CHANGELOG.md`

**Interfaces:**
- Consumes: behavior and record/contract shapes from Tasks 1–6 and Spec §5–§10.

- [ ] **Step 1: Update architecture, manual verification (EN/JA), README (EN/JA), agent skill, and `CHANGELOG.md` (`## Unreleased`)**

- `docs/architecture/README.md`: document `targets`, `facts.target`, `BatchCall.target`/`refs`, `Status.resolve`, `start.target`, `event: "resolve"`, and two-stage metadata resolution + mandatory `op signout --all` isolation gate.
- `docs/manual-verification.md` and `.ja.md`: add checks `L1`–`L5` (Spec §10).
- `README.md` and `README.ja.md`: update item link coverage (`op item` / `op document` + `op://` name references, per-step links in batches and pre-approvals, automatic two-stage metadata lookup in `op-reason.exe`, ID-complete fast path in both `op-reason.exe` and `launcher.ps1`).
- `skill/SKILL.md`: note that the window links target items and that passing 26-char item and vault IDs when already known avoids the extra read-only metadata prompt.
- `CHANGELOG.md`: add `## Unreleased` section at top summarizing target item links and automatic two-stage metadata resolution.

- [ ] **Step 2: Run full local verification (Rust workspaces, Go tools, shell lint, targeted black-box tests)**

Run:
- `nix develop path:./nix --command cargo fmt --all --check`
- `nix develop path:./nix --command cargo clippy --locked --all-targets -- -D warnings`
- `nix develop path:./nix --command cargo test --locked --workspace`
- `nix develop path:./nix --command cargo fmt --manifest-path crates/op-reason-win/Cargo.toml --check`
- `nix develop path:./nix --command cargo clippy --locked --manifest-path crates/op-reason-win/Cargo.toml --workspace --all-targets -- -D warnings`
- `nix develop path:./nix --command cargo test --locked --manifest-path crates/op-reason-win/Cargo.toml --workspace`
- `nix develop path:./nix --command pwsh -NoProfile -File tests/windows/entry-plan.test.ps1`
- `nix develop path:./nix --command shellcheck -x tests/*.sh`
- `nix develop path:./nix --command shfmt -d tests/*.sh`
- `test -z "$(gofmt -l .)" && go vet ./... && go test ./... && go tool make-readme-svgs --check && go tool release-notes >/dev/null`
Expected: PASS across every command.

- [ ] **Step 3: Commit documentation**

```bash
git add docs/architecture/README.md docs/manual-verification.md docs/manual-verification.ja.md README.md README.ja.md skill/SKILL.md CHANGELOG.md
git commit -m "docs: document target item links and two-stage metadata resolution"
```
