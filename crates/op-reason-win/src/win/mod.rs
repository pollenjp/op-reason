//! The Windows-only part: lock and holder file, process list, window, toast, op.exe and its Job Object, console events,
//! opening an item in the 1Password app ([`shell`]), the screen the windows open on ([`screen`]), Windows' app mode and
//! the windows' frame ([`theme`]), the relay's toasts ([`pass_window`]), the full text of a command the relay's window
//! cuts ([`whole`]), and the flows that tie them together (the entry face in [`app`], the runner face in [`run`], a batch
//! of calls in [`batch`], calls approved ahead in [`hold`], the SSH relay in [`relay`]).

pub mod app;
pub mod batch;
pub mod console;
pub mod hold;
pub mod holder;
pub mod icon;
pub mod job;
pub mod mutex;
pub mod opexe;
pub mod pass_window;
pub mod procs;
pub mod prompt;
pub mod relay;
pub mod resolve;
pub mod run;
pub mod screen;
pub mod settings;
pub mod shell;
pub mod sound;
pub mod theme;
pub mod toast;
pub mod tray_hint;
pub mod whole;
pub mod window;
