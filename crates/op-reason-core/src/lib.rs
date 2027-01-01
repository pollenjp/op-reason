//! Core of op-reason: the parts that do not depend on WSL, so that they build for Linux and Windows.
//!
//! - [`args`]: the wrapper's options, the reason, the mode, masking (the call table keeps the PowerShell entry in step)
//! - [`invisible`]: the characters that are not drawn as themselves (the marks that change the direction of text,
//!   zero-width ones, tags), shown as `<U+202E>`, and line breaks shown as spaces
//! - [`batch`]: several calls under one approval (the file that lists them, what each does, the lines around them)
//! - [`contract`]: the payload the entry passes to the runner and the status the runner writes back
//! - [`hold`]: calls approved ahead (the file, who calls, what counts as the same call, the wire to the holder)
//! - [`log`]: log records and appending with rotation; [`logview`]: the log viewer
//! - [`place`]: the repository and branch of a directory, read from git files
//! - [`lang`] and [`messages`]: English and Japanese texts; [`sound`]: notification sound presets and WAV paths;
//!   [`settings`]: the settings chosen in the window or CLI
//! - [`result`]: the result of a call from the status, the exit code and `op`'s stderr
//! - [`refs`]: the `op://` references a call reads (the reference table keeps the PowerShell entry in step)
//! - [`targets`]: the target item of an `op item` or `op document` call (the target table keeps the PowerShell entry
//!   in step)
//! - [`stdin`]: what `op.exe` gets on stdin (`NUL` when op would read an empty item template)
//! - [`ssh`]: the SSH relay's portable parts (the agent protocol, the roots of calls, decisions, records);
//!   [`sha256`]: the digest of its key fingerprints
//! - [`hook`]: `op-reason --hook claude|codex|agy`, the reason of each SSH call from a coding agent's shell commands

pub mod args;
pub mod base64;
pub mod batch;
pub mod colors;
pub mod contract;
pub mod hold;
pub mod hook;
pub mod invisible;
pub mod json;
pub mod lang;
pub mod log;
pub mod logview;
pub mod messages;
pub mod place;
pub mod refs;
pub mod result;
pub mod settings;
pub mod sha256;
pub mod sound;
pub mod ssh;
pub mod stdin;
pub mod targets;
pub mod time;
