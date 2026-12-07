# op-reason: Windows MSI installer — design

- Date: 2026-12-07
- Status: approved (the user chose an MSI installer that integrates PATH registration, PowerShell-entry selection for Smart App Control, Start Menu and Desktop shortcuts, and clean uninstall, while keeping `op-reason-windows.zip`)
- Builds on: `2026-11-15-windows-exe-design.md`, `2026-11-23-settings-design.md` §13 (`start-menu`), `2026-11-24-relay-no-console-window-design.md`

## 1. Problem

Today, Windows releases ship only `op-reason-windows.zip`. Users unpack it by hand into `%LOCALAPPDATA%\Programs\op-reason` and edit their user `PATH` manually in PowerShell (or use an automated deployment script). That leaves two gaps:

1. **Missing `PATH` entry on Windows.** When `op-reason` is deployed only for WSL (`OPREASON_EXE`) or unpacked without updating `PATH`, new Windows terminals — and AI coding agents running natively on Windows — cannot find `op-reason` on `PATH` and fall back to calling `op.exe` directly without a reason.
2. **No standard install/uninstall experience.** Users have to manage the install folder, user `PATH` (including ordering `powershell-entry` before the install folder on Smart App Control machines), Start Menu shortcut (`op-reason --settings set start-menu on`), Desktop shortcut, upgrades, and cleanup by hand.

## 2. Goals and non-goals

### Goals

- Attach `op-reason-windows.msi` (and `op-reason-windows.msi.sha256`) to every GitHub Release alongside `op-reason-windows.zip` (which stays unchanged).
- Per-user installation to `%LOCALAPPDATA%\Programs\op-reason` by default, with **no UAC elevation prompt** (`asInvoker` / `InstallScope="perUser"`).
- After running the installer, `op-reason` is callable from `PATH` in any new Windows terminal (PowerShell, cmd.exe, Windows Terminal, and WSL after `wsl --shutdown`).
- Selectable options during installation (and changeable afterwards via **Modify** in Windows Installed Apps, or via silent `msiexec` `ADDLOCAL=`):
  - **Add to user `PATH`** (default: on): appends the install folder (`op-reason.exe`).
  - **Use PowerShell entry first in `PATH` (Smart App Control)** (default: off): prepends `<install>\powershell-entry` ahead of the install folder so `op-reason` runs via the PowerShell entry while WSL still finds `op-reason.exe` and `launcher.ps1`.
  - **Start Menu shortcut** (default: on): creates `%APPDATA%\Microsoft\Windows\Start Menu\Programs\op-reason.lnk` targeting `op-reason.exe --settings`, matching `op-reason --settings set start-menu on` without conflict.
  - **Desktop shortcut** (default: off): creates `%USERPROFILE%\Desktop\op-reason.lnk` targeting `op-reason.exe --settings`.
- Clean uninstallation: removes the installed files, user `PATH` entries added by the installer, shortcuts placed by the installer, and the installer's registry keys, while **preserving** user data and audit logs in `%LOCALAPPDATA%\op-reason`.
- Build and verify the MSI in GitHub Actions (`windows-exe.yml` on every PR and `release.yml` on `v*` tags), including real `msiexec` install / `PATH` / shortcut / modify / uninstall checks.

### Non-goals

- Code signing (`op-reason.exe` and `op-reason-windows.msi` remain unsigned; see §6 for Smart App Control).
- Per-machine (`Program Files` / `HKLM`) installation.
- Modifying `op-reason-windows.zip`'s directory layout or removing the zip asset.
- Automatically registering or removing the SSH relay scheduled task (`\op-reason-ssh-relay-<SID>`) or AI skill files (`~/.claude/skills/op-reason/SKILL.md`); those remain opt-in through `op-reason --settings`.
- Toast notification AppUserModelID registration (out of scope; `op-reason.exe` continues to borrow Windows PowerShell's AUMID).

## 3. Installer format and toolchain

### Choice: Windows Installer (`.msi`) built with WiX Toolset v3

| Option | Pros | Cons | Decision |
| --- | --- | --- | --- |
| **WiX Toolset v3 (`.msi`)** | Native `msiexec.exe` transactions, `Environment` table (safe `PATH` add/remove + `WM_SETTINGCHANGE`), `Shortcut` table, `MajorUpgrade` with feature migration, `WixUI_FeatureTree` + Modify/Repair/Remove in Installed Apps, ICE validation, zero custom-action binaries, preinstalled on GitHub Actions `windows-2025` (`WiX Toolset v3.14`), zero extra Cargo dependencies | WiX v3 is in maintenance mode (migratable to WiX v4/v5 later); not preinstalled on developer machines by default | **Chosen** |
| Inno Setup 6 (`.exe`) | Preinstalled on `windows-2025`; simple checkbox `[Tasks]` UI | Produces an unsigned `.exe` (always blocked by Smart App Control); `PATH` editing and uninstall require hand-written Pascal string parsing without MSI transactional rollback; no standard `msiexec` / Installed Apps Modify flow | Rejected |
| Pure Rust `msi` crate | Builds anywhere Cargo runs | Low-level table writer only — no UI wizard (`WixUI_FeatureTree` would require hand-authoring ~40 raw MSI tables) and no ICE validation | Rejected |
| MSIX | Modern Store packaging | Requires signing to install at all (cannot be installed unsigned without sideloading + trusting a self-signed cert); poor fit for CLI tools on `PATH` and WSL interop | Rejected |

## 4. Package structure and files

### Identity and scope

- **Asset name**: `op-reason-windows.msi` (+ `op-reason-windows.msi.sha256`), matching the unversioned naming of `op-reason-windows.zip` and `op-reason-<arch>-linux` so `releases/latest/download/op-reason-windows.msi` works directly.
- **Platform**: `x64`, `InstallerVersion="500"`, `InstallScope="perUser"`, `Compressed="yes"` (`<MediaTemplate EmbedCab="yes" CompressionLevel="high" />`). No `ALLUSERS` property is set, so Windows Installer never asks for UAC elevation.
- **UpgradeCode**: fixed GUID `7B94B729-8D4C-469E-A8F6-71A79E160354` (never changes across versions).
- **ProductCode**: `*` (generated per build so every version performs a clean major upgrade).
- **ProductVersion**: `X.Y.Z` read from `crates/op-reason-win/Cargo.toml` (matching `Cargo.toml` and `windows/op-reason.ps1`, enforced by `.github/scripts/release-notes.sh`).
- **Default install directory**: `%LOCALAPPDATA%\Programs\op-reason` (`LocalAppDataFolder\Programs\op-reason`). Users may choose another folder in the wizard or pass `INSTALLFOLDER=...` on the command line.

### Installed files (exact parity with `op-reason-windows.zip`)

The MSI stages and embeds the exact same 11 files as `.github/scripts/windows-dist.ps1`:

- `[INSTALLFOLDER]` (`%LOCALAPPDATA%\Programs\op-reason\`):
  - `op-reason.exe`
  - `launcher.ps1`
  - `SKILL.md`
  - `README.md`
  - `README.ja.md`
  - `LICENSE-MIT`
  - `LICENSE-APACHE`
- `[POWERSHELLENTRYDIR]` (`%LOCALAPPDATA%\Programs\op-reason\powershell-entry\`):
  - `op-reason.ps1`
  - `op-reason.cmd`
  - `launcher.ps1`
  - `SKILL.md`

A static test (`tests/windows/msi-source.test.ps1`) checks that the file list in `installer/windows/op-reason.wxs` matches `.github/scripts/windows-dist.ps1` 1:1 so the zip and MSI cannot drift apart.

### Per-user ICE compliance and remembered `INSTALLFOLDER`

- Every component under `LocalAppDataFolder`, `ProgramMenuFolder`, `DesktopFolder`, and `Environment` uses an `HKCU\Software\pollenjp\op-reason` registry value as its `KeyPath` (satisfying ICE38, ICE43, and ICE57).
- `RemoveFolder` elements clean up `POWERSHELLENTRYDIR`, `INSTALLFOLDER`, and `ProgramsFolder` on uninstall when empty (satisfying ICE64; `%LOCALAPPDATA%\Programs` is never removed if other applications use it).
- `light.exe` suppresses only `ICE91` (`-sice:ICE91`, the informational warning that per-user profile directories do not vary with `ALLUSERS`) and keeps all other ICE checks fatal.
- The WiX "Remember Property Pattern" persists `INSTALLFOLDER` in `HKCU\Software\pollenjp\op-reason\InstallDir` and restores it during maintenance, upgrades, and uninstallation (`Sequence="first"`), while letting an explicit command-line `INSTALLFOLDER=...` override it. This guarantees that `RemoveEnvironmentStrings` strips the exact folder that was added to `PATH` even if the user installed to a custom directory.

## 5. Features, PATH ordering, and shortcuts

### Feature tree (`WixUI_FeatureTree`, `INSTALLLEVEL=100`)

| Feature ID | UI title | Default | Level | What it installs |
| --- | --- | --- | --- | --- |
| `Core` | `op-reason` | Required (`Absent="disallow"`) | 1 | All 11 files, `InstallDir` registry entry, empty-folder cleanup |
| `PathExe` | `Add to user PATH` | On | 1 | Appends `[INSTALLFOLDER]` to `HKCU\Environment\Path` (`Part="last"`, `System="no"`, `Permanent="no"`) |
| `PathPowerShellEntry` (child of `PathExe`) | `Use PowerShell entry first (for Smart App Control)` | Off | 1000 | Prepends `[POWERSHELLENTRYDIR]` to `HKCU\Environment\Path` (`Part="first"`, `System="no"`, `Permanent="no"`) |
| `StartMenuShortcut` | `Start Menu shortcut` | On | 1 | `%APPDATA%\Microsoft\Windows\Start Menu\Programs\op-reason.lnk` |
| `DesktopShortcut` | `Desktop shortcut` | Off | 1000 | `%USERPROFILE%\Desktop\op-reason.lnk` |

- **Why `PathPowerShellEntry` uses `Part="first"` while `PathExe` uses `Part="last"`:**
  - In the default install (`PathExe` only), `[INSTALLFOLDER]` is appended at the end of user `PATH` so it never shadows system tools.
  - When `PathPowerShellEntry` is also enabled, `[POWERSHELLENTRYDIR]` is prepended at the start of user `PATH`, guaranteeing that `powershell-entry` precedes `[INSTALLFOLDER]`. Typing `op-reason` in a new Windows terminal resolves to `powershell-entry\op-reason.ps1` (in PowerShell) or `powershell-entry\op-reason.cmd` (in cmd.exe), while WSL still finds `op-reason.exe` and `launcher.ps1` in `[INSTALLFOLDER]`.
  - Each `<Environment>` element lives in its own Component with its own GUID and `HKCU` KeyPath so Windows Installer independently adds and removes each entry cleanly on install, Modify, and uninstall, and broadcasts `WM_SETTINGCHANGE`.
- **Silent installation examples:**
  - Default (`Core`, `PathExe`, `StartMenuShortcut`):
    `msiexec /i op-reason-windows.msi /qn`
  - Smart App Control (`powershell-entry` first, no Start Menu shortcut for the blocked exe):
    `msiexec /i op-reason-windows.msi /qn ADDLOCAL=Core,PathExe,PathPowerShellEntry`
  - Everything including Desktop shortcut (without PowerShell entry):
    `msiexec /i op-reason-windows.msi /qn ADDLOCAL=Core,PathExe,StartMenuShortcut,DesktopShortcut`

### Alignment with `op-reason --settings start-menu`

`crates/op-reason-win/src/win/settings/shortcut.rs` manages `%APPDATA%\Microsoft\Windows\Start Menu\Programs\op-reason.lnk` with:
- Target: `<install_dir>\op-reason.exe`
- Arguments: `--settings`
- Working directory: `<install_dir>`
- Description: `op-reason settings`
- Show command: `SW_SHOWMINNOACTIVE` (minimized, value `7`)

The MSI's `StartMenuShortcut` creates a **non-advertised** (`Advertise="no"`) `.lnk` in `ProgramMenuFolder` with those exact attributes (`Target="[#OpReasonExe]"`, `Arguments="--settings"`, `WorkingDirectory="INSTALLFOLDER"`, `Description="op-reason settings"`, `Show="minimized"`). Consequently:

- Immediately after installing via MSI with `StartMenuShortcut` enabled, `op-reason --settings get start-menu` reports `on` (`state: "ok"`), with no duplicate shortcut or subfolder conflict.
- The Desktop shortcut uses the same target, arguments, working directory, description, and minimized show command in `DesktopFolder`.
- If the user later removes the Start Menu shortcut via `op-reason --settings set start-menu off`, MSI uninstallation still succeeds cleanly; running MSI Repair or Upgrade restores the shortcut if the `StartMenuShortcut` feature remains selected (users who want it permanently off can uncheck it via Modify in Windows Installed Apps).
- Because the settings window is provided by `op-reason.exe` (not the PowerShell entry), users on Smart App Control machines can uncheck `Start Menu shortcut` and `Desktop shortcut`.

## 6. Smart App Control

Both `op-reason.exe` and `op-reason-windows.msi` are unsigned:

1. **Where the MSI can run** (Smart App Control off, or allowed by policy) while the user still wants the PowerShell entry first (for testing, consistency, or policies that allow MSI but block unsigned `.exe` binaries): enable **Use PowerShell entry first (for Smart App Control)** in the MSI feature tree (or `ADDLOCAL=Core,PathExe,PathPowerShellEntry`).
2. **Where Smart App Control blocks the unsigned `.msi` itself**: Windows 11 Smart App Control can reject unsigned `.msi` packages downloaded from the internet. In that case, `op-reason-windows.zip` remains the fallback: unpack it with PowerShell, unblock the `.ps1` scripts (`Unblock-File`), and prepend `<folder>\powershell-entry` ahead of `<folder>` in user `PATH`. Both `README.md` and `README.ja.md` document this fallback directly beneath the MSI instructions.

Note on PowerShell execution policy: placing `powershell-entry` on `PATH` does not bypass Windows PowerShell's execution policy (`Restricted` by default) or Mark of the Web. The README continues to document `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` / `op-reason.cmd` (note that files installed by MSI from an embedded cabinet do not carry Mark of the Web themselves, whereas extracted zip files may need `Unblock-File`).

## 7. Upgrade, running processes, and uninstall

### Upgrades (`MajorUpgrade`)

- `<MajorUpgrade Schedule="afterInstallInitialize" DowngradeErrorMessage="A newer version of [ProductName] is already installed." />` replaces older versions automatically while preserving `INSTALLFOLDER` and selected features (`MigrateFeatures="yes"` is the default).
- Re-running the same version opens Maintenance mode (Change / Repair / Remove).

### Running `op-reason.exe` (active calls and SSH relay)

- The MSI intentionally includes **zero unsigned custom action binaries or scripts**:
  - Calling `op-reason.exe --settings relay stop` from a custom action would fail on Smart App Control machines, could block for up to 30 seconds, or could fail with exit 1 when an approval window is open (aborting the MSI with error 1603).
  - Instead, Windows Installer's built-in **Restart Manager** detects locked `op-reason.exe` files: interactive installs show the standard Files in Use dialog, and silent installs return exit code `3010` (reboot required) without forcibly killing an active approval prompt.
- Documentation instructs users who run the SSH relay (`relay.autostart on`) to stop it before upgrading (`op-reason --settings relay stop`, or from the tray icon / settings window) so the scheduled task's 1-minute repeat trigger does not restart `op-reason.exe` mid-upgrade, and to start it again afterwards (`op-reason --settings relay start`).

### What uninstall removes vs preserves

- **Removed on uninstall**:
  - All 11 installed files in `[INSTALLFOLDER]` and `[INSTALLFOLDER]\powershell-entry`, and those folders if empty.
  - The user `PATH` entries added by `PathExe` and/or `PathPowerShellEntry`.
  - The Start Menu and/or Desktop `.lnk` shortcuts placed by `StartMenuShortcut` and/or `DesktopShortcut`.
  - Installer registry keys under `HKCU\Software\pollenjp\op-reason`.
- **Preserved on uninstall** (user data and opt-in OS integrations created by `op-reason --settings`):
  - `%LOCALAPPDATA%\op-reason\` (`log.jsonl`, `ssh-log.jsonl`, `settings.json`, `account.json`): keeps audit logs and preferences safe across reinstalls or zip/MSI switches.
  - The SSH relay scheduled task (`\op-reason-ssh-relay-<SID>`): remove first with `op-reason --settings set relay.autostart off` if no longer wanted.
  - AI agent skill copies placed with `op-reason --settings set skill.* on`: remove with `op-reason --settings set skill.windows off` (etc.) if no longer wanted.

## 8. Relationship with `op-reason-windows.zip` and automated zip deployments

- `op-reason-windows.zip` stays in every release with the exact same layout and SHA-256 file.
- **Recommended split**:
  - **Interactive / general Windows users**: install with `op-reason-windows.msi` (one click, `PATH` + shortcuts + Installed Apps + clean uninstall).
  - **Automated version-pinned zip deployments** (such as dotfiles runners that verify zip/tree SHA-256 hashes without running unsigned binaries, handle Smart App Control hosts uniformly, and orchestrate SSH relay stop/swap/restart) and **Smart App Control machines where unsigned MSI is blocked**: continue using `op-reason-windows.zip`.
- **Do not mix zip extraction and MSI in the same folder** (`%LOCALAPPDATA%\Programs\op-reason`): overwriting MSI-managed files from a zip causes Windows Installer's installed version record to drift. Choose one mechanism per machine; when switching from zip to MSI, remove any manual `PATH` entry for the folder first so MSI owns and cleans it up.

## 9. Build, CI, and release pipeline

- `installer/windows/op-reason.wxs`: WiX v3 source.
- `installer/windows/LICENSE.rtf`: RTF license text for `WixUI_FeatureTree` (dual MIT / Apache-2.0 notice + full texts).
- `.github/scripts/windows-msi.ps1`: builds `op-reason-windows.msi` and `op-reason-windows.msi.sha256` from a built `op-reason.exe` (or staged folder), reading `ProductVersion` from `crates/op-reason-win/Cargo.toml`, locating WiX (`$env:WIX\bin` or `candle.exe`/`light.exe` on `PATH`), running `candle.exe` and `light.exe -ext WixUIExtension -sice:ICE91`, verifying the MSI summary/properties via Windows Installer COM, and writing `op-reason-windows.msi.sha256`.
- `.github/workflows/windows-exe.yml`:
  - `windows` job (`windows-2025`): builds `op-reason-windows.msi` right after `windows-dist.ps1`, verifies `sha256sum -c op-reason-windows.msi.sha256`, uploads both zip and MSI in the `op-reason-windows` artifact, runs `tests/windows/msi-source.test.ps1` and `tests/windows/msi-install.test.ps1` (real `msiexec /i` and `/x` tests!).
  - `older-windows` job (`windows-2022`): tests installing and uninstalling `op-reason-windows.msi` silently in addition to checking the zip.
- `.github/workflows/release.yml`:
  - `windows` job runs `.github/scripts/windows-msi.ps1` alongside `.github/scripts/windows-dist.ps1` so the draft release attaches `op-reason-windows.msi` and `op-reason-windows.msi.sha256` alongside `op-reason-windows.zip` and `op-reason-windows.zip.sha256`.
- `.github/scripts/release-notes.sh` and `tests/release-notes.test.sh`:
  - Update the `## Assets` paragraph to mention `op-reason-windows.msi` alongside `op-reason-windows.zip`.

## 10. Decisions of the implementer

- **WiX Toolset v3.14 (`.msi`)** over Inno Setup (`.exe`) and raw Rust `msi` crate: native Windows Installer `Environment`/`Shortcut`/`MajorUpgrade`/`WixUI_FeatureTree`, zero custom-action binaries, preinstalled on `windows-2025` CI without extra Cargo or local system installs.
- **Per-user install (`%LOCALAPPDATA%\Programs\op-reason`)** without UAC elevation, matching existing docs, `op-reason.exe` (`asInvoker`), and WSL's `OPREASON_EXE`.
- **Feature defaults**: `PathExe` ON, `StartMenuShortcut` ON, `PathPowerShellEntry` OFF, `DesktopShortcut` OFF (all toggleable in GUI, Installed Apps Modify, and `ADDLOCAL=`).
- **`PathPowerShellEntry` as child of `PathExe` with `Part="first"`**: guarantees `powershell-entry` precedes `[INSTALLFOLDER]` in user `PATH` while keeping `[INSTALLFOLDER]` on `PATH` for WSL.
- **No custom actions for SSH relay stop**: avoids running unsigned `op-reason.exe` during MSI transactions and avoids aborting upgrades during active approval prompts; relies on Restart Manager + documented `op-reason --settings relay stop`.
- **Preserve `%LOCALAPPDATA%\op-reason` on uninstall**: protects audit logs and settings.
- **Exact parity with `op-reason-windows.zip`**: keep zip unchanged and verify 1:1 file parity in `tests/windows/msi-source.test.ps1`.
