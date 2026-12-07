# Windows MSI installer — implementation plan

Design: [docs/superpowers/specs/2026-12-07-windows-installer-design.md](../specs/2026-12-07-windows-installer-design.md).

## Tasks

1. **WiX source and license RTF** (`installer/windows/op-reason.wxs`, `installer/windows/LICENSE.rtf`)
   - Per-user x64 MSI (`InstallScope="perUser"`, `InstallerVersion="500"`, `Compressed="yes"`), fixed `UpgradeCode`, `Product Id="*"`, `Version="$(var.ProductVersion)"`.
   - Default `INSTALLFOLDER` at `%LOCALAPPDATA%\Programs\op-reason`, `POWERSHELLENTRYDIR` at `powershell-entry`, with Remember Property Pattern (`HKCU\Software\pollenjp\op-reason\InstallDir`).
   - All 11 files matching `.github/scripts/windows-dist.ps1`, each component with an HKCU `RegistryValue` `KeyPath="yes"` and `RemoveFolder` entries for ICE38/43/57/64 compliance.
   - `WixUI_FeatureTree` with `INSTALLLEVEL=100`, `Core` (required), `PathExe` (Level 1, `Part="last"`), child `PathPowerShellEntry` (Level 1000, `Part="first"`), `StartMenuShortcut` (Level 1, exact match with `shortcut.rs`), `DesktopShortcut` (Level 1000).
   - `LICENSE.rtf` containing the dual MIT / Apache-2.0 notice and both license texts.

2. **MSI build script** (`.github/scripts/windows-msi.ps1`)
   - UTF-8 BOM, `#Requires -Version 7` (matching `windows-dist.ps1`).
   - Parameters: `-Exe`, `-Out`, optional `-Version` (defaults to `crates/op-reason-win/Cargo.toml`), optional `-WixBin` (defaults to `$env:WIX\bin` or `candle.exe` on `PATH`).
   - Stages the same 11 files as `windows-dist.ps1`, compiles with `candle.exe -arch x64`, links with `light.exe -ext WixUIExtension -sice:ICE91`, checks the built MSI metadata with `WindowsInstaller.Installer` COM, and writes `op-reason-windows.msi.sha256` (`sha256sum` format with LF).

3. **Automated tests**
   - `tests/windows/msi-source.test.ps1` (runs locally on Windows PowerShell 5.1 / PowerShell 7 without WiX):
     - Validates `op-reason.wxs` XML, per-user scope (`InstallScope="perUser"`, no `ALLUSERS`), fixed `UpgradeCode`, unique component GUIDs, HKCU `KeyPath="yes"` on every component, feature tree IDs/levels, `Part="last"` / `Part="first"` on `PATH`, Start Menu shortcut properties matching `shortcut.rs`, 1:1 file parity with `windows-dist.ps1`, and valid `LICENSE.rtf`.
   - `tests/windows/msi-install.test.ps1` (runs on Windows with a built `op-reason-windows.msi`, in CI on `windows-2025` and `windows-2022`):
     - Saves and restores original `HKCU\Environment\Path` if needed (and asserts pre-existing dummy `PATH` entries survive untouched).
     - Test 1 (default install): `msiexec /i ... /qn` -> checks all 11 files in `%LOCALAPPDATA%\Programs\op-reason`, checks `HKCU\Environment\Path` contains install dir (not `powershell-entry`), spawns a fresh `cmd.exe` and `pwsh` with the updated user `PATH` and runs `op-reason --version`, checks `%APPDATA%\Microsoft\Windows\Start Menu\Programs\op-reason.lnk` exists and `op-reason.exe --settings check start-menu=on --json` exits 0 with `same: true`, checks Desktop shortcut does NOT exist, writes a marker file in `%LOCALAPPDATA%\op-reason`.
     - Test 2 (uninstall): `msiexec /x ... /qn` -> checks install folder, `PATH` entry, Start Menu shortcut, and `HKCU\Software\pollenjp\op-reason` are removed, pre-existing `PATH` entry is preserved, and `%LOCALAPPDATA%\op-reason` marker file is preserved.
     - Test 3 (Smart App Control + Desktop + custom `INSTALLFOLDER`): `msiexec /i ... /qn INSTALLFOLDER=<custom> ADDLOCAL=Core,PathExe,PathPowerShellEntry,DesktopShortcut` -> checks `powershell-entry` precedes `<custom>` in `HKCU\Environment\Path`, fresh `cmd.exe` resolves `where op-reason` to `powershell-entry\op-reason.cmd`, Desktop shortcut exists, Start Menu shortcut does NOT exist -> uninstall -> checks `<custom>`, BOTH `PATH` entries, and Desktop shortcut are cleanly removed.

4. **CI and Release workflows**
   - `.github/workflows/windows-exe.yml`: run `msi-source.test.ps1`, build MSI via `windows-msi.ps1`, verify `sha256sum -c op-reason-windows.msi.sha256`, run `msi-install.test.ps1`, upload both zip and MSI in `op-reason-windows` artifact, and test MSI install/uninstall in `older-windows` (`windows-2022`).
   - `.github/workflows/windows.yml`: run `tests\windows\msi-source.test.ps1` on Windows PowerShell 5.1 as well.
   - `.github/workflows/release.yml`: build MSI alongside zip in the `windows` job so draft releases include `op-reason-windows.msi` and `.sha256`.
   - `.github/scripts/release-notes.sh` and `tests/release-notes.test.sh`: mention `op-reason-windows.msi` in `## Assets` (keep `shfmt` and `shellcheck` clean).

5. **Documentation**
   - `README.md` and `README.ja.md`: add Windows MSI installer instructions (download, SHA-256 verification, interactive options, silent `msiexec` options for standard and Smart App Control `powershell-entry`, upgrade/uninstall behavior, Smart App Control fallback to `op-reason-windows.zip`, and design doc link in Development).
   - `docs/manual-verification.md` and `docs/manual-verification.ja.md`: add interactive GUI installer manual verification checks (M1–M4).
   - `docs/architecture/README.md`: list `installer/windows/` in the Parts table.

6. **Verification and PR**
   - Run local `cargo test` (root and `crates/op-reason-win`), `tests/windows/msi-source.test.ps1`, `tests/windows/entry-plan.test.ps1`, `tests/windows/entry.test.ps1`, `tests/windows/launcher.test.ps1`, and `bash tests/release-notes.test.sh`.
   - Commit, push `feat/windows-installer`, open a pull request, and verify GitHub Actions CI (`windows-exe.yml`, `ci.yml`, `windows.yml`).
