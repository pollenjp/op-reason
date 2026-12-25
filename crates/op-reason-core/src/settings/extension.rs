//! Companion cloud extension (`op-reason-cloud`) discovery and metadata
//! (design `2026-12-26-cloud-extension-integration-design.md` §3).

use std::ffi::OsStr;
use std::path::PathBuf;

use crate::args;

/// Companion extension name (Unix binary name).
pub const CLOUD_NAME: &str = "op-reason-cloud";
/// Windows executable name.
pub const CLOUD_EXE: &str = "op-reason-cloud.exe";
/// Companion extension repository URL.
pub const CLOUD_REPO_URL: &str = "https://github.com/pollenjp/op-reason-cloud";
/// Install guide URL opened from the MSI installer and settings window.
pub const CLOUD_URL: &str = "https://github.com/pollenjp/op-reason-cloud#readme";

/// Maximum length of the reported `--version` line.
const VERSION_MAX: usize = 100;

/// Installation state of `op-reason-cloud`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudExtState {
    /// Executable found; `version` is the trimmed first non-empty line of `--version` when readable.
    Installed { version: Option<String> },
    /// Executable not found in `PATH` or the default Windows install folder.
    NotInstalled,
}

/// What was found for `op-reason-cloud`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudExtNow {
    /// Installed (with optional version) or not installed.
    pub state: CloudExtState,
    /// Resolved executable path when installed; empty when not installed.
    pub path: String,
}

impl CloudExtNow {
    /// Not installed.
    pub fn not_installed() -> CloudExtNow {
        CloudExtNow {
            state: CloudExtState::NotInstalled,
            path: String::new(),
        }
    }
}

/// Finds `op-reason-cloud` in absolute `PATH` entries first, and on Windows falls back to
/// `%LOCALAPPDATA%\Programs\op-reason-cloud\op-reason-cloud.exe`. Relative `PATH` entries are skipped so a binary
/// planted in the current directory is never executed.
pub fn find_cloud_binary(
    path_env: Option<&OsStr>,
    local_appdata: Option<&OsStr>,
    windows: bool,
) -> Option<PathBuf> {
    let exe = if windows { CLOUD_EXE } else { CLOUD_NAME };
    if let Some(path) = path_env {
        for dir in std::env::split_paths(path) {
            if !dir.is_absolute() {
                continue;
            }
            let cand = dir.join(exe);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if windows
        && let Some(lad) = local_appdata
        && !lad.is_empty()
    {
        let cand = PathBuf::from(lad)
            .join("Programs")
            .join(CLOUD_NAME)
            .join(CLOUD_EXE);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Extracts the first non-empty line of `--version` output, normalized and bounded.
pub fn parse_version(stdout: &str) -> Option<String> {
    let line = stdout.lines().map(str::trim).find(|l| !l.is_empty())?;
    let clean = args::clip(&args::normalize(line), VERSION_MAX, "…");
    (!clean.is_empty()).then_some(clean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "op-reason-cloud-ext-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_in_path_and_falls_back_to_local_appdata_on_windows() {
        let root = temp_dir("find");
        let bin = root.join("bin");
        let lad = root.join("lad");
        let default_dir = lad.join("Programs").join("op-reason-cloud");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&default_dir).unwrap();

        let unix_bin = bin.join(CLOUD_NAME);
        let win_path_bin = bin.join(CLOUD_EXE);
        let win_default_bin = default_dir.join(CLOUD_EXE);
        fs::write(&unix_bin, b"").unwrap();
        fs::write(&win_default_bin, b"").unwrap();

        let joined_bin = std::env::join_paths([&bin]).unwrap();
        // Unix PATH lookup
        assert_eq!(
            find_cloud_binary(Some(&joined_bin), None, false),
            Some(unix_bin)
        );
        // Windows: not in PATH yet -> falls back to %LOCALAPPDATA%\Programs\op-reason-cloud\op-reason-cloud.exe
        assert_eq!(
            find_cloud_binary(Some(&joined_bin), Some(lad.as_os_str()), true),
            Some(win_default_bin.clone())
        );
        // Windows: PATH takes precedence once present there
        fs::write(&win_path_bin, b"").unwrap();
        assert_eq!(
            find_cloud_binary(Some(&joined_bin), Some(lad.as_os_str()), true),
            Some(win_path_bin)
        );
        // Relative PATH entries are skipped
        let rel = std::env::join_paths([PathBuf::from("."), PathBuf::from("bin")]).unwrap();
        assert_eq!(find_cloud_binary(Some(&rel), None, false), None);
        // Missing everywhere
        assert_eq!(find_cloud_binary(None, None, true), None);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_and_normalizes_version_lines() {
        assert_eq!(
            parse_version("op-reason-cloud 0.1.0\ncommit abc123\n"),
            Some("op-reason-cloud 0.1.0".into())
        );
        assert_eq!(
            parse_version("\n  op-reason-cloud   0.2.0 \r\n"),
            Some("op-reason-cloud 0.2.0".into())
        );
        assert_eq!(parse_version("   \n\t\n"), None);
        assert_eq!(
            parse_version("op-reason-cloud 0.1.0\u{202E}bad"),
            Some("op-reason-cloud 0.1.0<U+202E>bad".into())
        );
    }
}
