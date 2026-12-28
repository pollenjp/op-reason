# op-reason: companion cloud extension (`op-reason-cloud`) integration — design

> Note (2026-12-28): The companion extension was renamed to `op-reason-cred` (updating env vars, `hook.json` keys, and `extension.cred` without legacy aliases); this document is kept as the historical design record.

- Date: 2026-12-26
- Status: approved (the user requested integrating the companion cloud credential broker `op-reason-cloud` across the
  Windows MSI installer, `op-reason --settings` CLI and Windows settings window, and the coding agents' `PreToolUse`
  hook)
- Builds on: `2026-11-23-settings-design.md`, `2026-12-06-ssh-reason-hook-design.md`,
  `2026-12-07-windows-installer-design.md`

## 1. Problem and goals

`op-reason` protects 1Password CLI (`op`) calls and SSH key signing (`op-reason.exe --ssh-agent`) by showing who asks
and why before each approval. Short-lived cloud credential brokering (AWS and Google Cloud) lives in a separate
companion repository, `pollenjp/op-reason-cloud`, so `op-reason` stays focused and lightweight while still providing
first-class integration when users install or run cloud commands.

This design adds three integration points to `op-reason`:

1. **`PreToolUse` hook cloud reason injection (`crates/op-reason-core/src/hook/`)**: when a coding agent runs a cloud
   CLI command (`aws`, `gcloud`, `terraform`, `tofu`, `terragrunt`, `op-reason-cloud`, or user-configured commands),
   automatically pass the call's description or summary in `OPREASON_CLOUD_REASON` (percent-encoded with the `pct:`
   prefix) and `OPREASON_CLOUD_REASON_SOURCE` without ever denying commands.
2. **`--settings` CLI and Windows settings window (`crates/op-reason-core/src/settings/`,
   `crates/op-reason-win/src/win/settings/`)**: detect whether `op-reason-cloud` is installed (version and binary path),
   expose it in `list`, `get`, and `check` as `extension.cloud`, and show an **Extensions** section in the Windows
   settings window with a button that opens the install guide in the default browser.
3. **Windows MSI installer completion prompt (`installer/windows/op-reason.wxs`)**: on the interactive `ExitDialog` of
   `WixUI_FeatureTree`, show an opt-in checkbox (unchecked by default) and brief guidance text that opens the
   `op-reason-cloud` install guide in the default browser only when checked and **Finish** is clicked (never during
   `/qn` silent installs or maintenance/uninstall).

### Shared contract with `pollenjp/op-reason-cloud`

| Item | Value |
| --- | --- |
| Repository URL | `https://github.com/pollenjp/op-reason-cloud` |
| Install guide URL | `https://github.com/pollenjp/op-reason-cloud#readme` |
| Binary name | `op-reason-cloud` (Windows: `op-reason-cloud.exe`) |
| Default Windows install path | `%LOCALAPPDATA%\Programs\op-reason-cloud\op-reason-cloud.exe` |
| Reason environment variable | `OPREASON_CLOUD_REASON` (`pct:<percent-encoded UTF-8>`) |
| Reason source environment variable | `OPREASON_CLOUD_REASON_SOURCE` (`bash-description`, `powershell-description`, `agy-summary`) |
| Default cloud commands | `aws`, `gcloud`, `terraform`, `tofu`, `terragrunt`, `op-reason-cloud` |

## 2. `PreToolUse` hook: cloud reason auto-injection

### 2.1 Non-denying, orthogonal design

Unlike SSH calls (where `require: true` denies visible `ssh`/`git push` without `OPREASON_SSH_REASON`), cloud reason
injection **never denies a command**:

- Environments without `op-reason-cloud` installed must continue running `aws`, `gcloud`, `terraform`, `tofu`, and
  `terragrunt` unmodified or with harmless environment variables.
- Agents without a tool description (such as Codex CLI) must not be blocked from running cloud commands.
- SSH denial (`require`) remains independent: if a single command runs both an unreasoned visible SSH command and a
  cloud command (`git push && terraform apply`), the SSH rule still denies as before; once `OPREASON_SSH_REASON` is
  supplied (`OPREASON_SSH_REASON='…' git push && terraform apply`), the hook passes the SSH check and still injects
  `OPREASON_CLOUD_REASON` if absent.

### 2.2 Detection (`hook/detect.rs`)

`detect::find_cloud(simples, cfg)` reuses the existing shell lexers (`sh::parse`, `ps::parse`), wrapper traversal
(`resolve`: leading assignments, `env`, `sudo`, `doas`, `timeout`, `xargs`, `nix develop --command`, `mise exec --`,
`uv run`, `direnv exec`, etc.), nested shell strings (`bash -c '…'`, `eval …`, `pwsh -Command …`, `flock -c …`), and
`forward` tool commands (the command after `--`).

A resolved program matches if its normalized file name (directory stripped, lowercased, `.exe` stripped, and `.cmd` /
`.bat` stripped so Windows `gcloud.cmd` matches) is in:

- built-in `DEFAULT_CLOUD_COMMANDS`: `aws`, `gcloud`, `terraform`, `tofu`, `terragrunt`, `op-reason-cloud`
- user-configured `cfg.cloud_commands` (`"cloud-commands"` in `hook.json`)

False positives such as quoted text (`echo aws`), comments (`# terraform apply`), here-documents, arguments
(`grep aws README.md`, `which terraform`, `command -v gcloud`), and variable program names (`$AWS s3 ls`) are excluded
by the existing lexers and `resolve`.

### 2.3 Rewriting (`hook/rewrite.rs`)

Cloud reason injection triggers when all of the following hold:

- `cfg.cloud_reason` is `true` (independent of `cfg.describe`, so users who disable global SSH description injection
  with `"describe": false` can still auto-inject cloud reasons on cloud commands alone);
- the command is not denied by `deny-op` or SSH `require`, and is not in a quiet permission mode (`plan`, `dontAsk`);
- the command does not already mention `OPREASON_CLOUD_REASON` as a whole word (case-insensitive in PowerShell);
- the tool call provides a non-empty normalized description (`tool_input.description` in Claude Code,
  `toolCall.args.toolSummary` in Antigravity CLI);
- for PowerShell, the script does not start with `using` or `param`;
- `dialect.parse(command)` succeeds and `detect::find_cloud` finds a cloud command.

The normalized reason (`reason_of(description)`, clipped to 500 characters with hidden/bidi characters shown as
`<U+XXXX>`) is encoded with `crate::ssh::call::encode_reason` (`pct:` + percent-encoded UTF-8). The injected prefix
is:

- **Bash / POSIX shells**:
  ```sh
  export OPREASON_CLOUD_REASON='pct:<encoded>' OPREASON_CLOUD_REASON_SOURCE=<source>; <command>
  ```
- **PowerShell**:
  ```powershell
  $env:OPREASON_CLOUD_REASON = 'pct:<encoded>'; $env:OPREASON_CLOUD_REASON_SOURCE = '<source>'; <command>
  ```

When both SSH description injection (`fill_ssh`) and cloud reason injection (`fill_cloud`) apply to the same command,
both prefixes are prepended in order (SSH prefix followed by cloud prefix).

### 2.4 Forwarding through `forward` tools

When a `forward` tool (such as `hc exec --on m -- aws s3 ls`) runs a cloud command, and the tool's own flags before
`--` do not already mention `OPREASON_CLOUD_REASON`:

- if `fill_cloud` is active, the hook appends the `forward` tool's `env` arguments for `OPREASON_CLOUD_REASON=pct:<encoded>`
  and `OPREASON_CLOUD_REASON_SOURCE=<source>` (using the same inert-word check as SSH);
- if `OPREASON_CLOUD_REASON` was explicitly assigned as a literal in the command (prefix assignment or earlier `export`
  / `$env:`), the hook forwards its normalized `pct:`-encoded value (decoding a leading `pct:` first so it is never
  double-encoded) without adding a source variable.

### 2.5 Configuration (`hook.json`)

Two optional keys are added to `hook.json`:

```json
{
  "describe": true,
  "require": true,
  "deny-op": true,
  "cloud-reason": true,
  "cloud-commands": ["my-aws-wrapper"],
  "ssh-commands": [],
  "forward": []
}
```

| Key | Default | Meaning |
| --- | --- | --- |
| `cloud-reason` | `true` | Inject `OPREASON_CLOUD_REASON` / `OPREASON_CLOUD_REASON_SOURCE` for detected cloud commands |
| `cloud-commands` | `[]` | Additional program names treated as cloud commands (normalized by file name, lowercase, without `.exe`/`.cmd`/`.bat`) |

## 3. `--settings` CLI and Windows settings window

### 3.1 Detection (`crates/op-reason-core/src/settings/extension.rs`)

`System::cloud_extension(&self) -> CloudExtNow` reports whether `op-reason-cloud` is installed:

```rust
pub enum CloudExtState {
    Installed { version: Option<String> },
    NotInstalled,
}

pub struct CloudExtNow {
    pub state: CloudExtState,
    pub path: String,
}
```

Binary discovery (`find_cloud_binary`) checks:

1. Each **absolute** directory in `PATH` (skipping relative entries for the same safety reason as `opexe::find`):
   `op-reason-cloud.exe` on Windows, `op-reason-cloud` on Unix.
2. On Windows, if not found in `PATH`, the default per-user install location:
   `%LOCALAPPDATA%\Programs\op-reason-cloud\op-reason-cloud.exe`.

When a file is found, `WinSystem::cloud_extension` executes `<path> --version` with `CREATE_NO_WINDOW`, `Stdio::null()`
stdin/stderr, piped stdout capped at 4 KiB, and a 3-second timeout (killing the child on timeout so a broken binary
cannot hang settings). The first non-empty line is normalized and clipped to 100 characters as the version string.

### 3.2 CLI (`extension.cloud`)

`Name::ExtensionCloud` (`extension.cloud`) is added to `catalog::fixed()` as a read-only system item (no default):

| Command | Installed | Not installed |
| --- | --- | --- |
| `op-reason --settings list` | `extension.cloud  installed  -  <path> · <version>` | `extension.cloud  not-installed  -  not installed — see https://github.com/pollenjp/op-reason-cloud#readme` |
| `op-reason --settings get extension.cloud` | `installed` (exit 0) | `not-installed` (exit 0) |
| `op-reason --settings check extension.cloud=installed` | `extension.cloud: same (installed): <version>` (exit 0) | `extension.cloud: different: now not-installed, wanted installed: not installed — see https://github.com/pollenjp/op-reason-cloud#readme` (exit 1) |
| `op-reason --settings check extension.cloud=not-installed` | exit 1 | exit 0 |
| `op-reason --settings list --json` / `get --json` / `check --json` | `value: "installed"`, `state: "installed"`, `where: "<path>"`, `detail: {"version": ..., "url": "..."}` | `value: "not-installed"`, `state: "not-installed"`, `where: ""`, `detail: {"url": "..."}` |
| `op-reason --settings set extension.cloud …` | exit 1 (`Why::ExternalExtension`: explains it is a separate extension and points to the install URL) | exit 1 (same message) |

### 3.3 Windows settings window (`crates/op-reason-win/src/win/settings/`)

An **Extensions** (`拡張機能`) group box is added between **Skill for AI agents** and **Start menu and records**:

- Control IDs: `ids::CLOUD_EXT_STATUS = 170` (static label with `SS_ENDELLIPSIS`) and `ids::CLOUD_EXT_OPEN = 171`
  (pushbutton).
- Status text (`settings_ui::cloud_extension_line`):
  - Installed with version: `op-reason-cloud: installed (<version>)` / `op-reason-cloud: 導入済み (<version>)`
  - Installed without readable version: `op-reason-cloud: installed` / `op-reason-cloud: 導入済み`
  - Not installed: `op-reason-cloud: not installed (AWS / GCP credential broker)` /
    `op-reason-cloud: 未導入 (AWS・GCP 短命トークンブローカー)`
- Button text: `Install guide…` / `導入ガイド…`. Clicking it opens
  `https://github.com/pollenjp/op-reason-cloud#readme` in the default browser via `win::shell::open_https` (strictly
  limited to `https://` URLs with no whitespace or control characters, launched on a background thread via
  `ShellExecuteW` after `AllowSetForegroundWindow(ASFW_ANY)`).
- Compact vertical spacing adjustments (`margin`, `gap`, `pad`, and ListView row padding) keep both the minimum and
  preferred outer heights within the 728 px budget enforced by
  `controls::tests::preferred_and_minimum_heights_fit_within_768px_work_area`.

## 4. Windows MSI installer (`installer/windows/op-reason.wxs`)

Windows Installer prohibits nested MSI executions during an active install transaction. Instead, `op-reason.wxs` uses
the built-in `ExitDialog` of `WixUI_FeatureTree` with WiX v3's `WixUtilExtension` (`WixShellExec`):

- `WIXUI_EXITDIALOGOPTIONALTEXT`: short 1–2 line prompt introducing `op-reason-cloud` for AWS/GCP credential approval
  (kept concise so it never overlaps `OptionalCheckBox` at `Y="190"` in stock `ExitDialog`).
- `WIXUI_EXITDIALOGOPTIONALCHECKBOXTEXT`: `"Open the op-reason-cloud install guide in your browser"`.
- `WIXUI_EXITDIALOGOPTIONALCHECKBOX` is intentionally **not** defined as a `<Property>`, so the checkbox defaults to
  **unchecked (OFF)**.
- `WixShellExecTarget` property: `https://github.com/pollenjp/op-reason-cloud#readme`.
- `<CustomAction Id="OpenCloudExtensionGuide" BinaryKey="WixCA" DllEntry="WixShellExec" Return="ignore" Impersonate="yes" />`
  (`Return="ignore"` ensures Finish closes cleanly even if no browser handler is registered).
- `<UI>` publishes `DoAction` → `OpenCloudExtensionGuide` on `ExitDialog` / `Finish` with `Order="1"` and condition
  `WIXUI_EXITDIALOGOPTIONALCHECKBOX = 1 AND NOT Installed`.
- The custom action is **not** scheduled in `InstallExecuteSequence` or `InstallUISequence`, guaranteeing that silent
  installs (`/qn`), upgrades/repairs/uninstalls (`Installed` is true), and default interactive finishes (checkbox
  unchecked) never launch a browser.
- `.github/scripts/windows-msi.ps1` adds `-ext WixUtilExtension` to `light.exe` so `WixCA` resolves with `-wx` and all
  existing ICE checks intact.

## 5. Verification plan

- **Rust unit & integration tests (Linux)**:
  - `cargo fmt --all --check`
  - `cargo clippy --locked --all-targets -- -D warnings`
  - `cargo test --locked --workspace` (hook config, cloud detection, Bash/PowerShell rewrite, SSH+cloud mixed,
    already-set `OPREASON_CLOUD_REASON`, Codex/agy, `forward`, `extension.cloud` discovery, engine fake `System`, CLI
    `list`/`get`/`check`/`set` text & JSON)
  - `crates/op-reason-win`: `cargo fmt --check -p op-reason-win -p fake-op`,
    `cargo clippy --locked --workspace --all-targets -- -D warnings`, `cargo test --locked --workspace` (portable
    `settings_ui` tests)
- **Black-box tests (Linux)**:
  - `bash tests/hook.test.sh` (real `bash` and `pwsh` execution verifying `OPREASON_CLOUD_REASON` and
    `OPREASON_CLOUD_REASON_SOURCE` values, non-denial, `cloud-reason: false`, `cloud-commands`, `hc exec` forwarding)
  - `bash tests/run-all.sh target/debug/op-reason`
  - `shellcheck -x tests/*.sh` and `shfmt -d tests/*.sh`
- **WiX XML static test**:
  - `pwsh -File tests/windows/msi-source.test.ps1` (verifies `ExitDialog` properties, default-OFF checkbox,
    `WixShellExec` custom action, `Finish` publish condition, absence from execute/UI sequences, and `-ext WixUtilExtension`
    in `windows-msi.ps1`)
- **Windows CI (`windows-exe.yml`)**:
  - Real MSVC compile, `controls::tests::preferred_and_minimum_heights_fit_within_768px_work_area`,
    `crates/op-reason-win/tests/settings.rs` window & CLI tests, WiX `candle.exe`/`light.exe` MSI build with `-wx`, and
    `tests/windows/msi-install.test.ps1` silent `/qn` install/uninstall verification.
