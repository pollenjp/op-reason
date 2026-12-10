//! The portable parts of the SSH relay (`op-reason.exe --ssh-agent`, design `2026-11-17-ssh-relay-design.md`), tested
//! on Linux and used by the exe and by `op-reason-ssh` on WSL:
//!
//! - [`wire`]: the SSH agent protocol's framing and the messages the relay reads
//! - [`cmdline`]: Windows command lines, masked as the records show them, and ssh's destination
//! - [`shell`]: the masking inside command lines that an argument holds (`bash -c "…"`, `eval '…'`, a remote command)
//! - [`roots`]: the root of a call, up the chain of the process that asks (`tests/cases/roots.json`)
//! - [`call`]: `OPREASON_SSH_CALL`, the facts of a call from WSL
//! - [`decide`]: what per-call mode remembers of the answers, and the order of the windows
//! - [`ctl`]: the relay's control pipe, where the settings list the remembered answers and forget them
//! - [`record`]: the relay's records (`ssh-log.jsonl`)

pub mod call;
pub mod cmdline;
pub mod ctl;
pub mod decide;
pub mod record;
pub mod roots;
pub mod shell;
pub mod wire;
