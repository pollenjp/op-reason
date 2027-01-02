//! A stand-in for op.exe in tests. Never talks to 1Password.
//!
//! - `FAKE_OP_DIR`: each call takes the next free number `n` and writes `call.<n>` (the arguments) and `env.<n>`
//!   (which variables it saw, `PID=` its process id and `STDIN=` what its stdin is: `char` (a console or `NUL`),
//!   `pipe`, `disk`, `none` or, outside Windows, `n/a`). Windows arguments are written as UTF-16LE units separated by
//!   a NUL unit, so the test can compare them exactly (unpaired surrogates included); elsewhere as UTF-8 bytes
//!   separated by NUL.
//! - `whoami`: prints `FAKE_WHOAMI_OUT` (when set) and exits with `FAKE_WHOAMI_RC` (default 1, "not signed in").
//! - `signout`: prints `SIGNOUT-OUT` and `SIGNOUT-ERR`, exits with `FAKE_SIGNOUT_RC` (default 0).
//! - `item list … --format json` / `account get … --format json` (pre-stage metadata queries): sleeps
//!   `FAKE_RESOLVE_SLEEP_MS` (when set), prints `FAKE_ITEM_LIST_OUT` (default `[]`) or `FAKE_ACCOUNT_GET_OUT`
//!   (default `{}`) when exiting 0, prints `FAKE_RESOLVE_STDERR` (when set), and exits with `FAKE_RESOLVE_RC`
//!   (default 0).
//! - anything else: copies stdin to stdout, prints `out <arguments>` when `FAKE_ECHO_ARGS` is set, sleeps
//!   `FAKE_SLEEP_MS`, prints `FAKE_STDERR` (default `FAKE-ERR 日本語`) to stderr and exits with `FAKE_RC` (default 0).
//!   When one of its arguments is `FAKE_FAIL_ARG` (a call of a batch), it prints `FAKE_FAIL_STDERR` (default the same)
//!   and exits with `FAKE_FAIL_RC` (default 1) instead.
//! - `--opened <file> <url>` (not op's: the tests register it as the handler of `onepassword:` URLs): appends the URL
//!   and a newline to the file, records no call and exits 0.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::Duration;

fn var(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

fn encode_args(args: &[OsString]) -> Vec<u8> {
    let mut out = Vec::new();
    for a in args {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            for u in a.encode_wide() {
                out.extend_from_slice(&u.to_le_bytes());
            }
            out.extend_from_slice(&[0, 0]);
        }
        #[cfg(not(windows))]
        {
            out.extend_from_slice(a.to_string_lossy().as_bytes());
            out.push(0);
        }
    }
    out
}

/// Writes `call.<n>` and `env.<n>` with the first free `n` (create_new makes concurrent calls safe).
fn record(dir: &Path, args: &[OsString]) {
    let _ = fs::create_dir_all(dir);
    for n in 1..10_000 {
        let Ok(mut f) = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(format!("call.{n}")))
        else {
            continue;
        };
        let _ = f.write_all(&encode_args(args));
        let seen = |k: &str| match std::env::var_os(k) {
            Some(v) => format!("{k}={}\n", v.to_string_lossy()),
            None => format!("{k}=<unset>\n"),
        };
        let env = [
            "OP_SERVICE_ACCOUNT_TOKEN",
            "OP_CONNECT_HOST",
            "OP_CONNECT_TOKEN",
            "OP_BIOMETRIC_UNLOCK_ENABLED",
            "OPREASON_OP_EXE",
            "OPREASON_PAYLOAD",
        ]
        .iter()
        .map(|k| seen(k))
        .collect::<String>()
            + &format!("PID={}\nSTDIN={}\n", std::process::id(), stdin_kind());
        let _ = fs::write(dir.join(format!("env.{n}")), env);
        return;
    }
}

/// What stdin is, by `GetFileType`.
#[cfg(windows)]
fn stdin_kind() -> &'static str {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> isize;
        fn GetFileType(handle: isize) -> u32;
    }
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    // SAFETY: both only read process state; GetFileType fails (FILE_TYPE_UNKNOWN) for a value that is no handle.
    let kind = unsafe {
        let h = GetStdHandle(STD_INPUT_HANDLE);
        if h == 0 || h == -1 { 0 } else { GetFileType(h) }
    };
    match kind {
        1 => "disk",
        2 => "char",
        3 => "pipe",
        _ => "none",
    }
}

#[cfg(not(windows))]
fn stdin_kind() -> &'static str {
    "n/a"
}

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.first().and_then(|a| a.to_str()) == Some("--opened") {
        if let (Some(file), Some(url)) = (args.get(1), args.get(2)) {
            let line = format!("{}\n", url.to_string_lossy());
            let _ = OpenOptions::new()
                .create(true)
                .append(true)
                .open(file)
                .and_then(|mut f| f.write_all(line.as_bytes()));
        }
        return;
    }
    if let Some(dir) = std::env::var_os("FAKE_OP_DIR") {
        record(Path::new(&dir), &args);
    }
    match args.first().and_then(|a| a.to_str()) {
        Some("whoami") => {
            if let Some(out) = var("FAKE_WHOAMI_OUT") {
                println!("{out}");
            }
            let rc = var("FAKE_WHOAMI_RC")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            std::process::exit(rc);
        }
        Some("signout") => {
            println!("SIGNOUT-OUT");
            eprintln!("SIGNOUT-ERR");
            let rc = var("FAKE_SIGNOUT_RC")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            std::process::exit(rc);
        }
        _ => {}
    }
    let has_format_json = args
        .windows(2)
        .any(|w| w[0].to_str() == Some("--format") && w[1].to_str() == Some("json"));
    let second = args.get(1).and_then(|a| a.to_str());
    match (args.first().and_then(|a| a.to_str()), second) {
        (Some("item"), Some("list")) | (Some("account"), Some("get")) if has_format_json => {
            if let Some(ms) = var("FAKE_RESOLVE_SLEEP_MS").and_then(|v| v.parse().ok()) {
                std::thread::sleep(Duration::from_millis(ms));
            }
            let rc = var("FAKE_RESOLVE_RC")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            if rc == 0 {
                let body = if args.first().and_then(|a| a.to_str()) == Some("item") {
                    var("FAKE_ITEM_LIST_OUT").unwrap_or_else(|| "[]".to_owned())
                } else {
                    var("FAKE_ACCOUNT_GET_OUT").unwrap_or_else(|| "{}".to_owned())
                };
                println!("{body}");
            }
            if let Some(msg) = var("FAKE_RESOLVE_STDERR") {
                eprintln!("{msg}");
            }
            std::process::exit(rc);
        }
        _ => {}
    }
    let mut input = Vec::new();
    let _ = io::stdin().lock().read_to_end(&mut input);
    let mut out = io::stdout().lock();
    let _ = out.write_all(&input);
    if var("FAKE_ECHO_ARGS").is_some() {
        let words: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let _ = writeln!(out, "out {}", words.join(" "));
    }
    let _ = out.flush();
    if let Some(ms) = var("FAKE_SLEEP_MS").and_then(|v| v.parse().ok()) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    let fail =
        var("FAKE_FAIL_ARG").is_some_and(|f| args.iter().any(|a| a.to_str() == Some(f.as_str())));
    let msg = var("FAKE_STDERR").unwrap_or_else(|| "FAKE-ERR 日本語".to_owned());
    let msg = if fail {
        var("FAKE_FAIL_STDERR").unwrap_or(msg)
    } else {
        msg
    };
    let mut err = io::stderr().lock();
    let _ = writeln!(err, "{msg}");
    let rc = if fail {
        var("FAKE_FAIL_RC")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1)
    } else {
        var("FAKE_RC").and_then(|v| v.parse().ok()).unwrap_or(0)
    };
    std::process::exit(rc);
}
