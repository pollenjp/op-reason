//! Black-box tests of op-reason.exe with the fake op.exe (crates/fake-op). Windows only.
//!
//! Build the fake first: `cargo build -p fake-op` (it lands next to the test binaries' parent, `target\debug\op.exe`;
//! `OPREASON_TEST_FAKE_OP` overrides the path). Desktop-mode tests really show the window on the runner's desktop.
//! Two tests click the window with the real mouse (its language switch, and a link of a reference, for which a handler of
//! `onepassword:` URLs is registered in HKCU for the time of the test): they run only where `CI` is set.
#![cfg(windows)]

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Write;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[path = "common/console_watch.rs"]
mod console_watch;

use console_watch::ConsoleWatch;

/// The exe takes a machine-wide mutex; run these tests one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_op-reason"))
}

fn fake_op() -> PathBuf {
    if let Some(p) = std::env::var_os("OPREASON_TEST_FAKE_OP") {
        return PathBuf::from(p);
    }
    let me = std::env::current_exe().expect("current_exe");
    let p = me
        .parent()
        .and_then(Path::parent)
        .map(|d| d.join("op.exe"))
        .expect("target dir");
    assert!(
        p.is_file(),
        "build the fake op.exe first: cargo build -p fake-op (looked at {})",
        p.display()
    );
    p
}

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "op-reason-exe-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("fake")).unwrap();
        fs::create_dir_all(root.join("lad")).unwrap();
        Sandbox { root }
    }

    fn fake_dir(&self) -> PathBuf {
        self.root.join("fake")
    }

    fn log(&self) -> String {
        fs::read_to_string(self.root.join("lad").join("op-reason").join("log.jsonl"))
            .unwrap_or_default()
    }

    fn calls(&self) -> usize {
        (1..)
            .take_while(|n| self.fake_dir().join(format!("call.{n}")).exists())
            .count()
    }

    /// The arguments of call `n`, decoded from UTF-16LE units separated by a NUL unit.
    fn call(&self, n: usize) -> Vec<OsString> {
        let bytes = fs::read(self.fake_dir().join(format!("call.{n}"))).unwrap_or_default();
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let mut out = Vec::new();
        let mut cur = Vec::new();
        for u in units {
            if u == 0 {
                out.push(OsString::from_wide(&cur));
                cur.clear();
            } else {
                cur.push(u);
            }
        }
        out
    }

    fn env_of(&self, n: usize) -> String {
        fs::read_to_string(self.fake_dir().join(format!("env.{n}"))).unwrap_or_default()
    }

    fn command(&self, args: &[&OsStr], envs: &[(&str, &str)]) -> Command {
        self.command_of(&exe(), args, envs)
    }

    /// Like [`Sandbox::command`], with another copy of the exe.
    fn command_of(&self, program: &Path, args: &[&OsStr], envs: &[(&str, &str)]) -> Command {
        let mut c = Command::new(program);
        c.args(args)
            .env("OPREASON_OP_EXE", fake_op())
            .env("LOCALAPPDATA", self.root.join("lad"))
            .env("FAKE_OP_DIR", self.fake_dir())
            .env("OPREASON_LANG", "en")
            .env("OPREASON_SOUND", "off")
            .env("OPREASON_TEST_WINDOW", "1")
            .env_remove("OP_SERVICE_ACCOUNT_TOKEN")
            .env_remove("OP_CONNECT_HOST")
            .env_remove("OP_CONNECT_TOKEN")
            .env_remove("FAKE_RC")
            .env_remove("FAKE_ECHO_ARGS")
            .env_remove("FAKE_FAIL_ARG")
            .env_remove("FAKE_FAIL_RC")
            .env_remove("FAKE_FAIL_STDERR")
            .env_remove("FAKE_WHOAMI_RC")
            .env_remove("FAKE_WHOAMI_OUT")
            .env_remove("FAKE_ITEM_LIST_OUT")
            .env_remove("FAKE_ACCOUNT_GET_OUT")
            .env_remove("FAKE_RESOLVE_RC")
            .env_remove("FAKE_RESOLVE_STDERR")
            .env_remove("FAKE_RESOLVE_SLEEP_MS")
            .env_remove("FAKE_SIGNOUT_RC")
            .env_remove("FAKE_SLEEP_MS")
            .env_remove("FAKE_STDERR")
            .env_remove("CLAUDECODE")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .env_remove("OPREASON_LOCK_WAIT");
        for (k, v) in envs {
            c.env(k, v);
        }
        c
    }

    fn run(&self, args: &[&OsStr], envs: &[(&str, &str)], stdin: &[u8]) -> Output {
        let mut child = self
            .command(args, envs)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn op-reason.exe");
        {
            let mut i = child.stdin.take().unwrap();
            let _ = i.write_all(stdin);
        }
        child.wait_with_output().expect("wait op-reason.exe")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn s(v: &str) -> &OsStr {
    OsStr::new(v)
}

/// The arguments of the end-of-call whoami.
fn whoami_call() -> Vec<OsString> {
    ["whoami", "--format", "json"].map(OsString::from).to_vec()
}

fn lines_with<'a>(log: &'a str, event: &str) -> Vec<&'a str> {
    let needle = format!(r#""event":"{event}""#);
    log.lines().filter(|l| l.contains(&needle)).collect()
}

#[test]
fn tricky_arguments_stdin_stderr_and_exit_code() {
    let _g = serial();
    let sb = Sandbox::new("tricky");
    let surrogate = OsString::from_wide(&[0xD800, u16::from(b'a')]);
    let tricky: Vec<OsString> = [
        "",
        "a b",
        "x\"y",
        "tr\\",
        "q\\\"z",
        "&|<>^%PATH%!",
        "日本語 の 引数",
        "  lead",
        "trail  ",
        "new\nline",
        "tab\there",
        "\"",
        "\\",
        "😀",
    ]
    .iter()
    .map(OsString::from)
    .chain(std::iter::once(surrogate))
    .collect();
    let mut args: Vec<&OsStr> = vec![s("--reason"), s("test tricky arguments")];
    args.extend(tricky.iter().map(OsString::as_os_str));
    let mut stdin: Vec<u8> = (0..40).flat_map(|_| 0u8..=255).collect();
    stdin.extend_from_slice(b"\r\n\0end\n");

    let out = sb.run(&args, &[("FAKE_RC", "42")], &stdin);

    assert_eq!(
        sb.call(1),
        tricky,
        "op got the arguments one by one, unchanged"
    );
    assert_eq!(out.stdout, stdin, "stdin bytes reach op's stdout unchanged");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "FAKE-ERR 日本語\n",
        "stderr carries only op's text"
    );
    assert_eq!(out.status.code(), Some(42), "the exit code is op's");
    assert_eq!(sb.call(2), whoami_call(), "whoami after op");
    assert_eq!(sb.calls(), 2, "no signout without a session");
    assert!(
        sb.env_of(1).contains("OPREASON_OP_EXE=<unset>"),
        "the override is not passed to op"
    );
}

#[test]
fn closes_the_session_when_signed_in() {
    let _g = serial();
    let sb = Sandbox::new("close");
    let out = sb.run(
        &[s("--reason"), s("close"), s("item"), s("get"), s("x")],
        &[("FAKE_WHOAMI_RC", "0")],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(sb.calls(), 6, "pre-stage (3) + main call (3)");
    assert_eq!(
        sb.call(1),
        ["item", "list", "--include-archive", "--format", "json"]
            .map(OsString::from)
            .to_vec()
    );
    assert_eq!(
        sb.call(3),
        vec![OsString::from("signout"), OsString::from("--all")]
    );
    assert_eq!(
        sb.call(4),
        ["item", "get", "x"].map(OsString::from).to_vec()
    );
    assert_eq!(
        sb.call(6),
        vec![OsString::from("signout"), OsString::from("--all")]
    );
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !all.contains("SIGNOUT"),
        "whoami and signout output stays hidden: {all}"
    );
    let end = sb.log();
    let end = lines_with(&end, "end");
    assert_eq!(end.len(), 1);
    assert!(end[0].contains(r#""signout":"ok""#), "{}", end[0]);
    assert!(end[0].contains(r#""result":"approved""#), "{}", end[0]);
    assert!(
        end[0].contains(r#""window":"shown""#),
        "the window was shown: {}",
        end[0]
    );
}

#[test]
fn records_start_and_end_with_masked_arguments() {
    let _g = serial();
    let sb = Sandbox::new("records");
    let out = sb.run(
        &[
            s("--reason"),
            s("create an item"),
            s("item"),
            s("create"),
            s("password=hunter2"),
        ],
        &[("CLAUDE_CODE_SESSION_ID", "sess-1")],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    let log = sb.log();
    assert!(
        !log.contains("hunter2"),
        "secrets are masked in the record: {log}"
    );
    let start = lines_with(&log, "start");
    assert_eq!(start.len(), 1, "{log}");
    for want in [
        r#""v":1"#,
        r#""mode":"desktop""#,
        r#""kind":"desktop""#,
        r#""lock":"held""#,
        r#""session":"sess-1""#,
        r#""reason":"create an item""#,
        r#""args":["item","create","password=***"]"#,
        r#""herdr":null"#,
    ] {
        assert!(start[0].contains(want), "start has {want}: {}", start[0]);
    }
    let end = lines_with(&log, "end");
    assert!(
        end[0].contains(r#""watch":{"start":null,"end":null}"#),
        "{}",
        end[0]
    );
    assert!(end[0].contains(r#""exit":0"#), "{}", end[0]);
}

#[test]
fn denied_and_timed_out_prompts_are_classified() {
    let _g = serial();
    let sb = Sandbox::new("denied");
    let out = sb.run(
        &[s("--reason"), s("deny"), s("vault"), s("list")],
        &[
            ("FAKE_RC", "1"),
            (
                "FAKE_STDERR",
                "[ERROR] 2026/11/15 06:05:00 authorization prompt dismissed, please try again",
            ),
        ],
        b"",
    );
    assert_eq!(out.status.code(), Some(1));
    let log = sb.log();
    assert!(
        lines_with(&log, "end")[0].contains(r#""result":"denied""#),
        "{log}"
    );

    let sb = Sandbox::new("timeout");
    let _ = sb.run(
        &[s("--reason"), s("time out"), s("vault"), s("list")],
        &[
            ("FAKE_RC", "1"),
            (
                "FAKE_STDERR",
                "[ERROR] 2026/11/15 06:05:00 authorization timeout",
            ),
        ],
        b"",
    );
    let log = sb.log();
    assert!(
        lines_with(&log, "end")[0].contains(r#""result":"timeout""#),
        "{log}"
    );
}

#[test]
fn help_runs_without_window_and_closes_the_session() {
    let _g = serial();
    let sb = Sandbox::new("help");
    // `--help` after an op command is op's help (help mode); `op-reason --help` alone would be the wrapper's
    let out = sb.run(&[s("vault"), s("--help")], &[("FAKE_WHOAMI_RC", "0")], b"");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        sb.call(1),
        vec![OsString::from("vault"), OsString::from("--help")]
    );
    assert_eq!(sb.calls(), 3);
    let log = sb.log();
    let end = lines_with(&log, "end");
    assert!(
        end[0].contains(r#""window":"skipped""#) && end[0].contains(r#""toast":"skipped""#),
        "{}",
        end[0]
    );
    assert!(
        lines_with(&log, "start")[0].contains(r#""mode":"help""#),
        "{log}"
    );
}

#[test]
fn service_account_keeps_the_token_and_skips_signout() {
    let _g = serial();
    let sb = Sandbox::new("service");
    let out = sb.run(
        &[s("--reason"), s("ci"), s("vault"), s("list")],
        &[("OP_SERVICE_ACCOUNT_TOKEN", "tok-test")],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(sb.calls(), 1, "no whoami, no signout");
    let env = sb.env_of(1);
    assert!(env.contains("OP_SERVICE_ACCOUNT_TOKEN=tok-test"), "{env}");
    assert!(env.contains("OP_BIOMETRIC_UNLOCK_ENABLED=false"), "{env}");
    let log = sb.log();
    assert!(
        lines_with(&log, "end")[0].contains(r#""signout":"skipped""#),
        "{log}"
    );
    assert!(
        lines_with(&log, "start")[0].contains(r#""kind":"service-account""#),
        "{log}"
    );
}

#[test]
fn desktop_removes_service_variables() {
    let _g = serial();
    let sb = Sandbox::new("desktop-env");
    let out = sb.run(
        &[s("--reason"), s("d"), s("vault"), s("list")],
        &[("OP_CONNECT_HOST", "h")],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(
        sb.env_of(1).contains("OP_CONNECT_HOST=<unset>"),
        "{}",
        sb.env_of(1)
    );
}

#[test]
fn refusals() {
    let _g = serial();
    let sb = Sandbox::new("refuse");
    let out = sb.run(&[s("vault"), s("list")], &[], b"");
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("Usage: op-reason --reason")
            && err.contains("op-reason: There is no reason (--reason)"),
        "{err}"
    );
    let out = sb.run(&[s("--reason"), s(" \t "), s("vault"), s("list")], &[], b"");
    assert_eq!(out.status.code(), Some(2));
    let out = sb.run(
        &[s("--reason"), s("x"), s("vault"), s("list")],
        &[("OPREASON_OP_EXE", r"C:\no\such\op.exe")],
        b"",
    );
    assert_eq!(out.status.code(), Some(127));
    assert_eq!(sb.calls(), 0, "op never ran");
    let log = sb.log();
    assert_eq!(
        refusal_whys(&log),
        ["no-reason", "no-reason", "no-op-exe"],
        "{log}"
    );
}

fn refusal_whys(log: &str) -> Vec<&str> {
    lines_with(log, "refused")
        .iter()
        .map(|l| {
            let i = l.find(r#""why":""#).unwrap() + 7;
            &l[i..i + l[i..].find('"').unwrap()]
        })
        .collect()
}

/// op-reason's own command line holds op's arguments too, so a command line too long for op.exe is usually too long
/// for op-reason.exe already. It can only fit op-reason and not op when op.exe's path is longer: copy the fake op
/// into a long directory and pick an argument that falls in between.
#[test]
fn too_long_for_op_exe_is_refused_before_starting_it() {
    use op_reason_win::cmdline::{MAX_COMMAND_LINE, command_line_len};
    let _g = serial();
    let sb = Sandbox::new("long");
    let dir = sb.root.join("d".repeat(150));
    fs::create_dir_all(&dir).unwrap();
    let long_op = dir.join("op.exe");
    fs::copy(fake_op(), &long_op).unwrap();
    let exe = exe();
    let one = OsString::from("y");
    let base_e = command_line_len(exe.as_os_str(), &[s("--reason"), s("x"), s("read"), &one]) - 1;
    let base_o = command_line_len(long_op.as_os_str(), &[s("read"), &one]) - 1;
    assert!(
        base_o > base_e + 32,
        "the op path is long enough ({base_o} vs {base_e})"
    );
    let len = MAX_COMMAND_LINE - base_e - 16;
    assert!(base_o + len > MAX_COMMAND_LINE);
    let arg = OsString::from("y".repeat(len));
    let out = sb.run(
        &[s("--reason"), s("x"), s("read"), &arg],
        &[("OPREASON_OP_EXE", long_op.to_str().unwrap())],
        b"",
    );
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(sb.calls(), 0, "op never ran");
    let log = sb.log();
    assert_eq!(refusal_whys(&log), ["too-long"], "{log}");
}

#[test]
fn no_arguments_prints_usage_and_records_nothing() {
    let _g = serial();
    let sb = Sandbox::new("usage");
    let out = sb.run(&[], &[], b"");
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("Usage: op-reason --reason"));
    assert_eq!(sb.log(), "");
    assert_eq!(sb.calls(), 0);
}

/// The manifest asks Windows for no console that the exe does not inherit (design
/// `2026-11-24-relay-no-console-window-design.md` §5.1). The manifest is UTF-8 text among the exe's resources.
#[test]
fn the_exe_asks_for_no_console_of_its_own() {
    let bytes = fs::read(exe()).expect("read op-reason.exe");
    let has = |text: &str| bytes.windows(text.len()).any(|w| w == text.as_bytes());
    assert!(
        has(
            r#"<consoleAllocationPolicy xmlns="http://schemas.microsoft.com/SMI/2024/WindowsSettings">detached</consoleAllocationPolicy>"#
        ),
        "the manifest has the console allocation policy"
    );
    assert!(
        has("permonitorv2")
            && has(r#"level="asInvoker""#)
            && has(r#"name="Microsoft.Windows.Common-Controls""#)
            && has(&format!(r#"version="{}.0""#, env!("CARGO_PKG_VERSION"))),
        "the rest of the manifest stays"
    );
}

#[test]
fn a_second_call_waits_for_the_lock_and_times_out() {
    let _g = serial();
    let first = Sandbox::new("lock1");
    let mut holder = first
        .command(
            &[s("--reason"), s("hold the lock"), s("vault"), s("list")],
            &[("FAKE_SLEEP_MS", "6000")],
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // op starts only after the lock is taken
    let t0 = Instant::now();
    while first.calls() == 0 && t0.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(first.calls(), 1, "the first call started op");
    // the same LOCALAPPDATA as the first call: the holder file is there
    let second = Sandbox::new("lock2");
    let lad = first.root.join("lad");
    let t1 = Instant::now();
    let out = second.run(
        &[s("--reason"), s("wait"), s("vault"), s("list")],
        &[
            ("OPREASON_LOCK_WAIT", "1"),
            ("LOCALAPPDATA", lad.to_str().unwrap()),
        ],
        b"",
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(75), "{err}");
    assert!(
        t1.elapsed() >= Duration::from_millis(900),
        "it waited about a second"
    );
    assert!(
        err.contains(r#"reason "hold the lock" op vault list"#),
        "names the holder: {err}"
    );
    assert_eq!(second.calls(), 0);
    assert!(first.log().contains(r#""why":"lock-timeout""#));
    assert_eq!(holder.wait().unwrap().code(), Some(0));
    assert!(
        !lad.join("op-reason").join("holder.json").exists(),
        "the holder file is removed at the end"
    );
}

/// The wrapper's own options come from the core's planning, as in the WSL binary: nothing is started or recorded.
#[test]
fn wrapper_options_from_the_core() {
    let _g = serial();
    let sb = Sandbox::new("options");
    let out = sb.run(&[s("--version")], &[], b"");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("op-reason {}\n", env!("CARGO_PKG_VERSION"))
    );
    let out = sb.run(&[s("--skill")], &[], b"");
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("---\nname: op-reason"));
    let out = sb.run(&[s("--completion"), s("fish"), s("op-reason")], &[], b"");
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("op-reason"));
    let out = sb.run(&[s("--completion"), s("zsh")], &[], b"");
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(sb.calls(), 0, "op never ran");
    assert_eq!(sb.log(), "", "nothing recorded");
}

/// `op-reason --log` reads the Windows records with the core's log viewer (A' has no viewer on Windows).
#[test]
fn log_viewer_reads_the_windows_records() {
    let _g = serial();
    let sb = Sandbox::new("logview");
    let out = sb.run(
        &[s("--reason"), s("view me later"), s("vault"), s("list")],
        &[],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    let out = sb.run(&[s("--log"), s("--json")], &[], b"");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("view me later") && text.contains(r#""result":"approved""#),
        "{text}"
    );
}

/// Installed under the name `op.exe` (to type `op` as on WSL), the exe must not count itself as "another op.exe":
/// the orange warning would always show and the record's `others` would never be 0.
#[test]
fn installed_as_op_exe_does_not_count_itself() {
    let _g = serial();
    let sb = Sandbox::new("as-op");
    let dir = sb.root.join("bin");
    fs::create_dir_all(&dir).unwrap();
    let as_op = dir.join("op.exe");
    fs::copy(exe(), &as_op).unwrap();
    let out = sb
        .command_of(
            &as_op,
            &[s("--reason"), s("installed as op"), s("vault"), s("list")],
            &[],
        )
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let log = sb.log();
    let end = lines_with(&log, "end");
    assert!(end[0].contains(r#""others":0"#), "{}", end[0]);
}

/// From PowerShell the exe is a native command, so the `--` before `op run`'s command reaches op as typed, quoted or
/// not (the PowerShell entry is a script, which takes an unquoted `--` for itself). Windows PowerShell 5.1, and pwsh
/// when it is installed. Service-account calls: no window.
#[test]
fn powershell_passes_the_double_dash_to_op() {
    let _g = serial();
    let mut shells = vec![PathBuf::from("powershell.exe")];
    if Command::new("pwsh.exe").arg("-Version").output().is_ok() {
        shells.push(PathBuf::from("pwsh.exe"));
    }
    let script = "& $env:OPREASON_TEST_EXE --reason 'dash test' run -- a; \
                  & $env:OPREASON_TEST_EXE --reason 'dash test' run '--' b";
    for shell in shells {
        let sb = Sandbox::new("psdash");
        let out = sb
            .command_of(
                &shell,
                &[
                    s("-NoProfile"),
                    s("-NonInteractive"),
                    s("-Command"),
                    s(script),
                ],
                &[
                    ("OPREASON_TEST_EXE", exe().to_str().unwrap()),
                    ("OP_SERVICE_ACCOUNT_TOKEN", "test-token"),
                ],
            )
            .stdin(Stdio::null())
            .output()
            .expect("start PowerShell");
        let shell = shell.display();
        assert_eq!(
            out.status.code(),
            Some(0),
            "{shell}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            sb.call(1),
            ["run", "--", "a"].map(OsString::from),
            "{shell}, unquoted"
        );
        assert_eq!(
            sb.call(2),
            ["run", "--", "b"].map(OsString::from),
            "{shell}, quoted"
        );
    }
}

// --- the runner face (`op-reason.exe --run`, started by the WSL binary) and the Job Object

fn b64(text: &str) -> String {
    op_reason_core::base64::encode(text.as_bytes())
}

impl Sandbox {
    fn status_path(&self) -> PathBuf {
        self.root.join("status.json")
    }

    /// The status file as JSON (null when there is none).
    fn status(&self) -> serde_json::Value {
        fs::read_to_string(self.status_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(serde_json::Value::Null)
    }

    /// A desktop payload as the WSL binary sends it (herdr and a note in the facts).
    fn payload(&self, mode: &str, args: &[&str]) -> serde_json::Value {
        let mut p = serde_json::json!({
            "v": 1,
            "mode": mode,
            "op": fake_op(),
            "args64": args.iter().map(|a| b64(a)).collect::<Vec<_>>(),
            "status": self.status_path(),
            "lang": "en",
            "lock": "held",
            "lockWait": 5,
            "stderr": "inherit",
        });
        if mode == "desktop" {
            p["facts"] = serde_json::json!({
                "time": "2026-11-15 12:00:00",
                "caller": {"type": "claude", "pid": 4242, "session": "s", "detail": null},
                "herdr": {"workspace": "w1", "label": "ws label", "pane": "w1:p2"},
                "place": {"repo": "o/r", "branch": "main", "cwd": "~/src/r"},
                "reason": "test the runner",
                "command": "op item get x",
                "notes": [{"kind": "shared-cleared"}]
            });
        }
        p
    }

    /// `op-reason.exe --run` with the payload in `OPREASON_PAYLOAD`.
    fn run_payload(&self, payload: &str, envs: &[(&str, &str)], stdin: &[u8]) -> Output {
        let mut child = self
            .command(&[s("--run")], envs)
            .env("OPREASON_PAYLOAD", payload)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn op-reason.exe --run");
        {
            let mut i = child.stdin.take().unwrap();
            let _ = i.write_all(stdin);
        }
        child.wait_with_output().expect("wait op-reason.exe --run")
    }

    /// The process id that the fake op.exe of call `n` recorded.
    fn op_pid(&self, n: usize) -> Option<u32> {
        self.env_of(n)
            .lines()
            .find_map(|l| l.strip_prefix("PID="))
            .and_then(|p| p.trim().parse().ok())
    }
}

fn process_alive(pid: u32) -> bool {
    let out = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .expect("tasklist");
    String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
}

/// Waits until `cond` holds, up to `limit`.
fn wait_until(limit: Duration, cond: impl Fn() -> bool) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < limit {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    cond()
}

#[test]
fn run_desktop_follows_the_launcher_contract() {
    let _g = serial();
    let sb = Sandbox::new("run-desktop");
    let p = sb.payload("desktop", &["item", "get", "a b", "日本語"]);
    let stdin: Vec<u8> = (0u8..=255).chain(*b"\r\n\0end\n").collect();
    let out = sb.run_payload(
        &p.to_string(),
        &[("FAKE_RC", "7"), ("FAKE_STDERR", "op says hi")],
        &stdin,
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(7), "op's exit code: {err}");
    assert_eq!(
        out.stdout, stdin,
        "stdin reaches op and comes out on stdout"
    );
    assert_eq!(
        err.trim_end(),
        "op says hi",
        "stderr has only op's (inherited)"
    );
    assert_eq!(
        sb.call(1),
        ["item", "get", "a b", "日本語"]
            .map(OsString::from)
            .to_vec()
    );
    assert!(
        sb.env_of(1).contains("OPREASON_PAYLOAD=<unset>"),
        "the payload does not reach op: {}",
        sb.env_of(1)
    );
    assert_eq!(sb.call(2), whoami_call());
    assert_eq!(sb.calls(), 2, "not signed in: no signout");
    let st = sb.status();
    assert_eq!(st["started"], true, "{st}");
    assert_eq!(st["exit"], 7, "{st}");
    assert_eq!(st["error"], "", "{st}");
    assert_eq!(st["window"], "shown", "{st}");
    assert_eq!(st["signout"], "not-signed-in", "{st}");
    assert_eq!(st["lock"], "held", "{st}");
    assert_eq!(st["runner"], "exe", "{st}");
    assert_eq!(st["ui"]["title"], "1Password CLI approval request", "{st}");
    let lines = st["ui"]["lines"].as_array().cloned().unwrap_or_default();
    assert!(
        lines.contains(&serde_json::json!([
            "herdr",
            "workspace \"ws label\" · pane w1:p2"
        ])),
        "the herdr line of a WSL call: {st}"
    );
    assert!(
        lines.iter().any(|l| l[0] == "Note"),
        "the note of a WSL call: {st}"
    );
    assert_eq!(st["ui"]["toast"].as_array().map(Vec::len), Some(3), "{st}");
    assert!(sb.log().is_empty(), "the runner writes no records");
    assert!(
        !sb.root
            .join("lad")
            .join("op-reason")
            .join("holder.json")
            .exists(),
        "the holder file is removed at the end"
    );
}

#[test]
fn run_closes_the_session_and_scans_stderr_when_asked() {
    let _g = serial();
    let sb = Sandbox::new("run-scan");
    let mut p = sb.payload("desktop", &["item", "get", "x"]);
    p["stderr"] = "scan".into();
    let denial = "[ERROR] 2026/11/15 00:00:00 authorization prompt dismissed, please try again";
    let out = sb.run_payload(
        &p.to_string(),
        &[
            ("FAKE_RC", "1"),
            ("FAKE_WHOAMI_RC", "0"),
            ("FAKE_STDERR", denial),
        ],
        b"",
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(denial),
        "relayed"
    );
    let st = sb.status();
    assert_eq!(st["stderrMatch"], "denied", "{st}");
    assert_eq!(st["signout"], "ok", "{st}");
    assert_eq!(sb.calls(), 6);
    assert_eq!(
        sb.call(3),
        vec![OsString::from("signout"), OsString::from("--all")]
    );
    assert_eq!(
        sb.call(6),
        vec![OsString::from("signout"), OsString::from("--all")]
    );
}

#[test]
fn run_help_and_service_modes() {
    let _g = serial();
    let sb = Sandbox::new("run-help");
    let out = sb.run_payload(&sb.payload("help", &["--version"]).to_string(), &[], b"");
    assert_eq!(out.status.code(), Some(0));
    let st = sb.status();
    assert_eq!(
        (&st["window"], &st["toast"], &st["signout"], st.get("ui")),
        (
            &serde_json::json!("skipped"),
            &serde_json::json!("skipped"),
            &serde_json::json!("not-signed-in"),
            None
        ),
        "{st}"
    );
    assert_eq!(sb.call(2), whoami_call());

    let sb = Sandbox::new("run-service");
    let out = sb.run_payload(
        &sb.payload("service", &["vault", "list"]).to_string(),
        &[("OP_SERVICE_ACCOUNT_TOKEN", "tok-run")],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(
        sb.env_of(1).contains("OP_SERVICE_ACCOUNT_TOKEN=tok-run"),
        "the token the WSL binary passed reaches op: {}",
        sb.env_of(1)
    );
    assert_eq!(sb.calls(), 1, "service mode closes no session");
    assert_eq!(sb.status()["signout"], "skipped");
}

/// Starts an entry-face call that holds the mutex while its op sleeps; returns it once op runs.
fn hold_the_lock(first: &Sandbox, ms: &str) -> std::process::Child {
    let holder = first
        .command(
            &[s("--reason"), s("hold the lock"), s("vault"), s("list")],
            &[("FAKE_SLEEP_MS", ms)],
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(20), || first.calls() == 1),
        "the first call started op"
    );
    holder
}

#[test]
fn run_shows_its_first_write_while_waiting_and_times_out() {
    let _g = serial();
    let first = Sandbox::new("run-lock1");
    let mut holder = hold_the_lock(&first, "8000");
    let sb = Sandbox::new("run-lock2");
    let lad = first.root.join("lad");
    let mut p = sb.payload("desktop", &["vault", "list"]);
    p["lockWait"] = 2.into();
    let child = sb
        .command(&[s("--run")], &[("LOCALAPPDATA", lad.to_str().unwrap())])
        .env("OPREASON_PAYLOAD", p.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // (a file being written may be seen empty for a moment)
    let read = || fs::read_to_string(sb.status_path()).unwrap_or_default();
    assert!(
        wait_until(Duration::from_secs(10), || !read().is_empty()),
        "the first write comes at once"
    );
    let first_write = read();
    let out = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        first_write,
        op_reason_win::payload::FIRST_STATUS,
        "while waiting for the mutex, the status file holds the first write"
    );
    assert_eq!(out.status.code(), Some(75), "{err}");
    assert!(
        err.contains("Waiting for another op call"),
        "says once that it waits: {err}"
    );
    let st = sb.status();
    assert_eq!(
        (&st["started"], &st["error"], &st["lock"]),
        (
            &serde_json::json!(false),
            &serde_json::json!("lock-timeout"),
            &serde_json::json!("timeout")
        ),
        "{st}"
    );
    assert!(
        st["holder"]
            .as_str()
            .is_some_and(|h| h.contains(r#"reason "hold the lock""#)),
        "names the holder: {st}"
    );
    assert_eq!(sb.calls(), 0, "op was not started");
    assert_eq!(holder.wait().unwrap().code(), Some(0));
}

#[test]
fn run_with_lock_skipped_does_not_wait_and_keeps_the_sessions() {
    let _g = serial();
    let first = Sandbox::new("run-skip1");
    let mut holder = hold_the_lock(&first, "6000");
    let sb = Sandbox::new("run-skip2");
    let mut p = sb.payload("desktop", &["item", "list"]);
    p["lock"] = "skipped".into();
    let t0 = Instant::now();
    let out = sb.run_payload(&p.to_string(), &[("FAKE_WHOAMI_RC", "0")], b"");
    assert_eq!(out.status.code(), Some(0));
    assert!(
        t0.elapsed() < Duration::from_secs(4),
        "did not wait for the mutex"
    );
    let st = sb.status();
    assert_eq!(
        (&st["lock"], &st["signout"]),
        (&"skipped".into(), &"skipped".into()),
        "{st}"
    );
    assert_eq!(sb.calls(), 1, "no whoami, no signout");
    assert_eq!(holder.wait().unwrap().code(), Some(0));
}

#[test]
fn run_notify_shows_the_toast_only() {
    let _g = serial();
    let sb = Sandbox::new("run-notify");
    let mut p = sb.payload("notify", &[]);
    p["notify"] = serde_json::json!({"kind": "shared-approval", "when": "start", "cleared": true, "time": "12:34:56"});
    p["lock"] = "skipped".into();
    // Normal mode sends the WinRT toast notification
    let out = sb.run_payload(&p.to_string(), &[("OPREASON_TEST_WINDOW", "0")], b"");
    assert_eq!(out.status.code(), Some(0));
    let st = sb.status();
    assert_eq!(
        st["ui"]["title"], "Cleared a shared 1Password CLI approval",
        "{st}"
    );
    assert_eq!(
        st["ui"]["lines"][0],
        serde_json::json!(["Time", "12:34:56"]),
        "{st}"
    );
    assert_ne!(st["toast"], "skipped", "{st}");
    assert_eq!(sb.calls(), 0, "notify starts no op");

    // Test mode suppresses the WinRT toast notification
    let out = sb.run_payload(&p.to_string(), &[("OPREASON_TEST_WINDOW", "1")], b"");
    assert_eq!(out.status.code(), Some(0));
    let st = sb.status();
    assert_eq!(st["toast"], "skipped", "{st}");
    assert_eq!(sb.calls(), 0, "notify starts no op");
}

#[test]
fn run_refuses_bad_payloads_without_starting_op() {
    let _g = serial();
    let sb = Sandbox::new("run-bad");
    let out = sb.run_payload("", &[], b"");
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("OPREASON_PAYLOAD is empty"));
    let out = sb.run_payload("not json", &[], b"");
    assert_eq!(out.status.code(), Some(1));
    assert!(!sb.status_path().exists(), "no status path known");

    let mut p = sb.payload("desktop", &["x"]);
    p["v"] = 2.into();
    let out = sb.run_payload(&p.to_string(), &[], b"");
    assert_eq!(out.status.code(), Some(1));
    let st = sb.status();
    assert!(
        st["error"]
            .as_str()
            .is_some_and(|e| e.contains("version 1, the caller sent 2")),
        "{st}"
    );
    assert_eq!(st["started"], false);

    let mut p = sb.payload("desktop", &["x"]);
    p["mode"] = "later".into();
    assert_eq!(
        sb.run_payload(&p.to_string(), &[], b"").status.code(),
        Some(1)
    );
    assert_eq!(sb.status()["error"], "unknown mode: later");

    let mut p = sb.payload("desktop", &["x"]);
    p["args64"] = serde_json::json!(["***"]);
    assert_eq!(
        sb.run_payload(&p.to_string(), &[], b"").status.code(),
        Some(1)
    );
    assert_eq!(
        sb.status()["error"],
        "argument 1 of the payload is not base64"
    );

    let mut p = sb.payload("desktop", &["x"]);
    p["op"] = sb
        .root
        .join("no-such-op.exe")
        .to_string_lossy()
        .into_owned()
        .into();
    let out = sb.run_payload(&p.to_string(), &[], b"");
    assert_eq!(out.status.code(), Some(127));
    assert!(
        sb.status()["error"]
            .as_str()
            .is_some_and(|e| e.starts_with("op.exe not found: ")),
        "{}",
        sb.status()
    );

    let out = sb.run(&[s("--run"), s("extra")], &[], b"");
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(sb.calls(), 0, "op never started");
}

#[test]
fn run_stops_when_the_status_file_cannot_be_written() {
    let _g = serial();
    let sb = Sandbox::new("run-nostatus");
    let mut p = sb.payload("desktop", &["item", "get", "x"]);
    p["status"] = sb
        .root
        .join("no-such-dir")
        .join("status.json")
        .to_string_lossy()
        .into_owned()
        .into();
    let out = sb.run_payload(&p.to_string(), &[], b"");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("cannot write the status file"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        sb.calls(),
        0,
        "without the first write nothing starts: the WSL binary may start the launcher instead"
    );

    // an empty status path (wslpath -w gave nothing) is no path to write: the same
    p["status"] = "".into();
    let out = sb.run_payload(&p.to_string(), &[], b"");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("status path of the payload is empty"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(sb.calls(), 0, "op never started");
}

/// Starts a call whose op sleeps, kills the exe once op runs, and checks that op ends too.
fn killing_the_exe_ends_op(sb: &Sandbox, mut cmd: Command) {
    let mut child = cmd
        .env("FAKE_SLEEP_MS", "60000")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(20), || sb.op_pid(1).is_some()),
        "op started"
    );
    let pid = sb.op_pid(1).unwrap();
    assert!(process_alive(pid), "op runs");
    child.kill().unwrap();
    let _ = child.wait();
    assert!(
        wait_until(Duration::from_secs(10), || !process_alive(pid)),
        "op.exe {pid} ended with the exe (Job Object)"
    );
}

#[test]
fn killing_the_exe_ends_op_exe() {
    let _g = serial();
    let sb = Sandbox::new("job-entry");
    let cmd = sb.command(
        &[s("--reason"), s("kill the exe"), s("vault"), s("list")],
        &[],
    );
    killing_the_exe_ends_op(&sb, cmd);

    let sb = Sandbox::new("job-run");
    let mut cmd = sb.command(&[s("--run")], &[]);
    cmd.env(
        "OPREASON_PAYLOAD",
        sb.payload("desktop", &["vault", "list"]).to_string(),
    );
    killing_the_exe_ends_op(&sb, cmd);
}

// ---- The language chosen in the window (design 2026-11-15-language-toggle-design.md)

impl Sandbox {
    /// `%LOCALAPPDATA%\op-reason\settings.json` of this sandbox.
    fn settings_file(&self) -> PathBuf {
        self.root
            .join("lad")
            .join("op-reason")
            .join("settings.json")
    }

    fn set_settings(&self, text: &str) {
        let f = self.settings_file();
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, text).unwrap();
    }
}

#[test]
fn the_entry_face_speaks_the_chosen_language_before_opreason_lang() {
    let _g = serial();
    let sb = Sandbox::new("lang-entry");
    sb.set_settings(r#"{"v":1,"lang":"ja"}"#);
    let out = sb.run(&[s("vault"), s("list")], &[("OPREASON_LANG", "en")], b"");
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2));
    assert!(err.contains("理由 (--reason) がありません"), "{err}");
    sb.set_settings("{broken");
    let out = sb.run(&[s("vault"), s("list")], &[("OPREASON_LANG", "en")], b"");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("There is no reason (--reason)"),
        "a broken settings.json is no choice: {err}"
    );
    let out = sb.run(
        &[s("vault"), s("list")],
        &[("OPREASON_LANG", ""), ("LANG", "ja_JP.UTF-8")],
        b"",
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("There is no reason (--reason)"),
        "LANG no longer chooses Japanese: {err}"
    );
}

#[test]
fn run_follows_the_chosen_language_and_reports_it() {
    let _g = serial();
    let sb = Sandbox::new("lang-run");
    let p = sb.payload("desktop", &["vault", "list"]).to_string();
    let out = sb.run_payload(&p, &[], b"");
    assert_eq!(out.status.code(), Some(0));
    let st = sb.status();
    assert_eq!(st["ui"]["title"], "1Password CLI approval request", "{st}");
    assert!(
        st.get("chosenLang").is_some_and(serde_json::Value::is_null),
        "nothing chosen: chosenLang null: {st}"
    );
    sb.set_settings(r#"{"v":1,"lang":"ja","later":[1]}"#);
    let out = sb.run_payload(&p, &[("OPREASON_LANG", "en")], b"");
    assert_eq!(out.status.code(), Some(0));
    let st = sb.status();
    assert_eq!(
        st["ui"]["title"], "1Password CLI の承認の依頼",
        "the chosen language beats the payload's en: {st}"
    );
    assert_eq!(st["chosenLang"], "ja", "{st}");
    assert_eq!(
        fs::read_to_string(sb.settings_file()).unwrap(),
        r#"{"v":1,"lang":"ja","later":[1]}"#,
        "a call without a click leaves the file alone"
    );
    let mut n = sb.payload("notify", &[]);
    n["notify"] = serde_json::json!({"kind": "shared-approval", "when": "end", "cleared": false, "time": "12:00:00"});
    n["lock"] = "skipped".into();
    sb.run_payload(&n.to_string(), &[], b"");
    let st = sb.status();
    assert_eq!(
        st["ui"]["title"], "共有の 1Password CLI の承認を消せませんでした",
        "{st}"
    );
    sb.set_settings("not json");
    sb.run_payload(&p, &[], b"");
    let st = sb.status();
    assert_eq!(st["ui"]["title"], "1Password CLI approval request", "{st}");
    assert!(
        st["chosenLang"].is_null(),
        "a broken file: chosenLang null: {st}"
    );
}

// ---- The references a call reads (design 2026-11-17-refs-in-window-design.md)

const ID_REF: &str = "op://abcdefghijklmnopqrstuvwxyz/0123456789abcdefghijklmnop/password";
const ITEM_URL: &str = "onepassword://view-item?a=ABCDEFGHIJKLMNOPQRSTUVWXYZ&v=abcdefghijklmnopqrstuvwxyz&i=0123456789abcdefghijklmnop";
/// The same URL as the Windows shell hands it to the handler: it adds the `/` of an empty path before the query.
const ITEM_URL_SHELL: &str = "onepassword://view-item/?a=ABCDEFGHIJKLMNOPQRSTUVWXYZ&v=abcdefghijklmnopqrstuvwxyz&i=0123456789abcdefghijklmnop";
/// What `op whoami --format json` prints, with the fields that must never be kept.
const WHOAMI_JSON: &str = r#"{"url":"https://example.1password.com/","email":"someone@example.com","user_uuid":"USERUSERUSERUSERUSERUSER12","account_uuid":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","user_type":"HUMAN"}"#;
const ACCOUNT_JSON: &str =
    r#"{"v":1,"accounts":[{"id":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","host":"example.1password.com"}]}"#;

impl Sandbox {
    /// `%LOCALAPPDATA%\op-reason\account.json` of this sandbox.
    fn account_file(&self) -> PathBuf {
        self.root.join("lad").join("op-reason").join("account.json")
    }

    /// A desktop payload whose facts carry references (an ID reference first, then a name).
    fn payload_with_refs(&self) -> serde_json::Value {
        let mut p = self.payload("desktop", &["inject"]);
        p["facts"]["command"] = "op inject".into();
        p["facts"]["refs"] = serde_json::json!({
            "total": 2,
            "from": [{"kind": "stdin"}],
            "list": [ID_REF, "op://Private/proxmox/token"]
        });
        p
    }
}

#[test]
fn run_lists_the_references_and_links_them_once_whoami_told_the_account() {
    let _g = serial();
    let sb = Sandbox::new("refs-run");
    let p = sb.payload_with_refs().to_string();
    let envs = [("FAKE_WHOAMI_RC", "0"), ("FAKE_WHOAMI_OUT", WHOAMI_JSON)];
    let out = sb.run_payload(&p, &envs, b"x");
    assert_eq!(out.status.code(), Some(0));
    let st = sb.status();
    let refs = &st["ui"]["refs"];
    assert_eq!(refs["head"], "References to read (2, from stdin)", "{st}");
    assert_eq!(
        refs["items"],
        serde_json::json!([
            {"text": ID_REF, "linked": true},
            {"text": "op://Private/proxmox/token — not found", "linked": false}
        ]),
        "first call learns account in pre-stage, links ID_REF, and notes unfound name ref: {st}"
    );
    assert!(refs["hint"].is_null(), "{st}");
    assert_eq!(st["resolve"]["signout"], "ok", "{st}");
    assert_eq!(sb.call(2), whoami_call());
    assert_eq!(
        sb.call(3),
        vec![OsString::from("signout"), OsString::from("--all")]
    );
    assert_eq!(
        fs::read_to_string(sb.account_file()).unwrap_or_default(),
        ACCOUNT_JSON,
        "whoami's account ID and host, nothing else"
    );
    let items_json = r#"[{"id":"ponmlkjihgfedcba9876543210","title":"Proxmox","vault":{"id":"abcdefghijklmnopqrstuvwxyz","name":"Private"}}]"#;
    let out = sb.run_payload(
        &p,
        &[
            ("FAKE_WHOAMI_RC", "0"),
            ("FAKE_WHOAMI_OUT", WHOAMI_JSON),
            ("FAKE_ITEM_LIST_OUT", items_json),
        ],
        b"x",
    );
    assert_eq!(out.status.code(), Some(0));
    let st = sb.status();
    assert_eq!(st["ui"]["refs"]["items"][0]["linked"], true, "{st}");
    assert_eq!(
        st["ui"]["refs"]["items"][1],
        serde_json::json!({"text": "op://Private/proxmox/token — Proxmox", "linked": true}),
        "{st}"
    );
    assert!(st["ui"]["refs"]["hint"].is_null(), "{st}");
    let mut other = sb.payload_with_refs();
    other["facts"]["refs"]["account"] = "other".into();
    sb.run_payload(&other.to_string(), &[], b"x");
    let st = sb.status();
    assert_eq!(
        st["ui"]["refs"]["items"][0]["linked"], false,
        "--account of an account not remembered: {st}"
    );
    assert!(st["ui"]["refs"]["hint"].is_string(), "{st}");
    let mut named = sb.payload_with_refs();
    named["facts"]["refs"]["account"] = "example".into();
    sb.run_payload(&named.to_string(), &[], b"x");
    assert_eq!(
        sb.status()["ui"]["refs"]["items"][0]["linked"],
        true,
        "--account by the host's first label"
    );
}

#[test]
fn whoami_output_keeps_only_the_account_id_and_host() {
    let _g = serial();
    let sb = Sandbox::new("refs-whoami");
    let out = sb.run(
        &[s("--reason"), s("whoami copy"), s("vault"), s("list")],
        &[("FAKE_WHOAMI_RC", "0"), ("FAKE_WHOAMI_OUT", WHOAMI_JSON)],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(sb.call(2), whoami_call());
    assert_eq!(
        sb.call(3),
        vec![OsString::from("signout"), OsString::from("--all")]
    );
    let copy = fs::read_to_string(sb.account_file()).unwrap_or_default();
    assert_eq!(copy, ACCOUNT_JSON);
    let all = format!(
        "{}{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
        sb.log()
    );
    assert!(
        !all.contains("someone@") && !all.contains("USERUSER"),
        "whoami's output goes nowhere: {all}"
    );
    let sb = Sandbox::new("refs-whoami-out");
    sb.run(
        &[s("--reason"), s("not signed in"), s("vault"), s("list")],
        &[("FAKE_WHOAMI_OUT", WHOAMI_JSON)],
        b"",
    );
    assert!(
        !sb.account_file().exists(),
        "a whoami that failed is not remembered"
    );
}

#[test]
fn the_entry_face_reads_a_template_on_stdin_and_hands_op_the_same_bytes() {
    let _g = serial();
    let sb = Sandbox::new("refs-stdin");
    let template = format!("a={{{{ op://Private/db/password }}}}\nb={ID_REF}\n");
    let out = sb.run(
        &[s("--reason"), s("stdin template"), s("inject")],
        &[],
        template.as_bytes(),
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        out.stdout,
        template.as_bytes(),
        "op.exe got the template on its stdin"
    );
    let log = sb.log();
    let start = lines_with(&log, "start");
    assert_eq!(start.len(), 1);
    let rec: serde_json::Value = serde_json::from_str(start[0]).unwrap();
    assert_eq!(
        rec["refs"],
        serde_json::json!({"total": 2, "from": [{"kind": "stdin"}], "list": ["op://Private/db/password", ID_REF]}),
        "{log}"
    );
}

/// What the fake op.exe of call `n` had on stdin (`char`, `pipe`, `disk`, `none`).
fn stdin_of(sb: &Sandbox, n: usize) -> String {
    sb.env_of(n)
        .lines()
        .find_map(|l| l.strip_prefix("STDIN="))
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn the_entry_face_gives_op_item_edit_nul_for_an_empty_pipe_and_the_template_otherwise() {
    let _g = serial();
    let sb = Sandbox::new("item-edit-empty");
    let edit = [
        s("--reason"),
        s("add a note"),
        s("item"),
        s("edit"),
        s("x"),
        s("notesPlain=line 1\nline 2"),
    ];
    let out = sb.run(&edit, &[], b"");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        stdin_of(&sb, 4),
        "char",
        "an empty pipe: main op.exe (call 4 after pre-stage) gets NUL, so that op reads no template: {}",
        sb.env_of(4)
    );

    let sb = Sandbox::new("item-create-json");
    let template = br#"{"title":"t","category":"SECURE_NOTE"}"#;
    let out = sb.run(
        &[
            s("--reason"),
            s("create an item"),
            s("item"),
            s("create"),
            s("--vault"),
            s("v"),
            s("-"),
        ],
        &[],
        template,
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stdin_of(&sb, 1), "pipe", "{}", sb.env_of(1));
    assert_eq!(out.stdout, template, "op.exe got the template on its stdin");

    // Other calls keep the caller's stdin as it is.
    let sb = Sandbox::new("item-get-pipe");
    let out = sb.run(
        &[s("--reason"), s("read"), s("item"), s("get"), s("x")],
        &[],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stdin_of(&sb, 1), "char", "pre-stage item list gets NUL");
    assert_eq!(stdin_of(&sb, 4), "pipe", "{}", sb.env_of(4));
}

#[test]
fn the_entry_face_takes_the_byte_order_mark_off_an_item_template() {
    // Windows PowerShell 5.1 puts EF BB BF in front of what it pipes to a native command
    let _g = serial();
    let create = [
        s("--reason"),
        s("create an item"),
        s("item"),
        s("create"),
        s("-"),
    ];
    let sb = Sandbox::new("item-create-bom");
    let template = "{\"title\":\"caf\u{e9}\"}\r\n".as_bytes();
    let out = sb.run(&create, &[], &[b"\xEF\xBB\xBF", template].concat());
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stdin_of(&sb, 1), "pipe", "{}", sb.env_of(1));
    assert_eq!(
        out.stdout, template,
        "op.exe got the template without the mark"
    );

    // only the mark: as empty as no template, so op.exe gets NUL
    let sb = Sandbox::new("item-create-bom-only");
    let out = sb.run(&create, &[], b"\xEF\xBB\xBF");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stdin_of(&sb, 1), "char", "{}", sb.env_of(1));

    // other calls keep the bytes as they are
    let sb = Sandbox::new("document-create-bom");
    let bytes = b"\xEF\xBB\xBFtext";
    let out = sb.run(
        &[
            s("--reason"),
            s("store a file"),
            s("document"),
            s("create"),
            s("-"),
        ],
        &[],
        bytes,
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(out.stdout, bytes, "a document keeps its first bytes");
}

#[test]
fn run_gives_op_nul_when_the_payload_says_stdin_null() {
    let _g = serial();
    let sb = Sandbox::new("run-stdin-null");
    let mut p = sb.payload("desktop", &["item", "edit", "x", "notesPlain=a"]);
    p["stdin"] = serde_json::json!("null");
    let out = sb.run_payload(&p.to_string(), &[], b"not for op");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(stdin_of(&sb, 4), "char", "{}", sb.env_of(4));
    assert!(
        out.stdout.is_empty(),
        "op read nothing of the runner's stdin"
    );

    let sb = Sandbox::new("run-stdin-service");
    let mut p = sb.payload("service", &["item", "edit", "x", "notesPlain=a"]);
    p["stdin"] = serde_json::json!("null");
    let out = sb.run_payload(&p.to_string(), &[("OP_SERVICE_ACCOUNT_TOKEN", "tok")], b"");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        stdin_of(&sb, 1),
        "char",
        "service mode too: {}",
        sb.env_of(1)
    );

    let sb = Sandbox::new("run-stdin-inherit");
    let p = sb.payload("help", &["--version"]);
    let out = sb.run_payload(&p.to_string(), &[], b"");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        stdin_of(&sb, 1),
        "pipe",
        "no stdin field: op.exe gets the runner's stdin: {}",
        sb.env_of(1)
    );
}

#[test]
fn the_entry_face_reads_template_and_env_files_relative_to_its_directory() {
    let _g = serial();
    let sb = Sandbox::new("refs-files");
    let dir = sb.root.join("work");
    fs::create_dir_all(dir.join("conf")).unwrap();
    fs::write(
        dir.join("conf").join("app.tpl"),
        "x={{ op://Shared/db/password }}",
    )
    .unwrap();
    fs::write(dir.join(".env"), "TOKEN=op://Shared/api/token\n").unwrap();
    for (args, want) in [
        (
            vec!["--reason", "file", "inject", "-i", "conf/app.tpl"],
            serde_json::json!({"total": 1, "from": [{"kind": "file", "name": "app.tpl"}], "list": ["op://Shared/db/password"]}),
        ),
        (
            vec!["--reason", "env", "run", "--env-file", ".env", "--", "cmd"],
            serde_json::json!({"total": 1, "from": [{"kind": "env-file", "name": ".env"}], "list": ["op://Shared/api/token"]}),
        ),
    ] {
        let _ = fs::remove_file(sb.root.join("lad").join("op-reason").join("log.jsonl"));
        let args: Vec<&OsStr> = args.iter().map(|a| s(a)).collect();
        let out = sb
            .command(&args, &[])
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .expect("run op-reason.exe");
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        let log = sb.log();
        let rec: serde_json::Value = serde_json::from_str(lines_with(&log, "start")[0]).unwrap();
        assert_eq!(rec["refs"], want, "{args:?}: {log}");
    }
}

/// The handler of `onepassword:` URLs in HKCU, for the time of a test: the fake op.exe appends each URL to a file. Only
/// where no such key exists yet (a machine with 1Password has one; it is never replaced).
struct UrlHandler;

impl UrlHandler {
    const KEY: &'static str = r"HKCU\Software\Classes\onepassword";

    fn register(record: &Path) -> Option<UrlHandler> {
        let exists = Command::new("reg")
            .args(["query", Self::KEY])
            .output()
            .is_ok_and(|o| o.status.success());
        if exists {
            return None;
        }
        let command = format!(
            "\"{}\" --opened \"{}\" \"%1\"",
            fake_op().display(),
            record.display()
        );
        let shell_open = format!(r"{}\shell\open\command", Self::KEY);
        let steps: [&[&str]; 3] = [
            &["add", Self::KEY, "/ve", "/d", "URL:onepassword", "/f"],
            &["add", Self::KEY, "/v", "URL Protocol", "/d", "", "/f"],
            &["add", &shell_open, "/ve", "/d", &command, "/f"],
        ];
        let handler = UrlHandler;
        for step in steps {
            let ok = Command::new("reg")
                .args(step)
                .output()
                .is_ok_and(|o| o.status.success());
            assert!(ok, "reg {step:?}");
        }
        Some(handler)
    }
}

impl Drop for UrlHandler {
    fn drop(&mut self) {
        let _ = Command::new("reg")
            .args(["delete", Self::KEY, "/f"])
            .output();
    }
}

#[test]
fn a_click_on_a_link_opens_the_item_and_leaves_the_focus_where_it_was() {
    if std::env::var_os("CI").is_none() {
        eprintln!("skipped: it moves the mouse and registers a URL handler (set CI=1 to run it)");
        return;
    }
    let _g = serial();
    let sb = Sandbox::new("refs-click");
    let record = sb.root.join("opened.txt");
    let Some(_handler) = UrlHandler::register(&record) else {
        eprintln!("skipped: a handler of onepassword: URLs exists already");
        return;
    };
    fs::create_dir_all(sb.account_file().parent().unwrap()).unwrap();
    fs::write(sb.account_file(), ACCOUNT_JSON).unwrap();
    let p = sb.payload_with_refs().to_string();
    let mut child = sb
        .command(
            &[s("--run")],
            &[("FAKE_SLEEP_MS", "40000"), ("OPREASON_TEST_WINDOW", "0")],
        )
        .env("OPREASON_PAYLOAD", &p)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn op-reason.exe --run");
    assert!(
        wait_until(Duration::from_secs(10), || {
            click::window()
                .is_some_and(|h| click::title(h) == "op-reason — 1Password CLI approval request")
        }),
        "the main approval window appears"
    );
    let h = click::window().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let before = click::foreground();
    let opened = || fs::read_to_string(&record).is_ok_and(|t| !t.is_empty());
    let found = click::click_down_until(h, &opened);
    // a click on the link just before the handler wrote may have opened it again
    std::thread::sleep(Duration::from_secs(2));
    let after = click::foreground();
    let text = fs::read_to_string(&record).unwrap_or_default();
    let _ = child.kill();
    let _ = child.wait();
    assert!(
        found.is_some(),
        "a click down the left of the window opened something"
    );
    assert!(
        !text.is_empty() && text.lines().all(|l| l == ITEM_URL || l == ITEM_URL_SHELL),
        "exactly the item's URL ({found:?}): {text:?}"
    );
    assert_ne!(
        after, h,
        "the window did not take the focus (before: {before:?})"
    );
}

mod click {
    //! Real clicks on the window, through the mouse of the desktop (CI only).
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetClientRect, GetForegroundWindow, GetWindowTextW, IsWindowVisible,
        SetCursorPos,
    };
    use windows::core::{PCWSTR, w};

    #[link(name = "user32")]
    unsafe extern "system" {
        fn mouse_event(flags: u32, dx: u32, dy: u32, data: u32, extra: usize);
    }
    const LEFTDOWN: u32 = 0x0002;
    const LEFTUP: u32 = 0x0004;

    /// The approval window, once visible.
    pub fn window() -> Option<HWND> {
        // SAFETY: plain Win32 queries with valid arguments.
        unsafe {
            let h = FindWindowW(w!("op-reason-approval"), PCWSTR::null()).ok()?;
            IsWindowVisible(h).as_bool().then_some(h)
        }
    }

    pub fn title(h: HWND) -> String {
        let mut buf = [0u16; 256];
        // SAFETY: valid buffer.
        let n = unsafe { GetWindowTextW(h, &mut buf) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    pub fn foreground() -> HWND {
        // SAFETY: no arguments.
        unsafe { GetForegroundWindow() }
    }

    /// Clicks down the left of the text, 40 DIPs in (past the padding and the references' indent, away from the switch
    /// at the bottom right), every 6 DIPs (less than a line), until `done` says that a click opened something; it waits
    /// up to half a second after each click. The pointer's shape cannot tell where the link is: the runner's desktop has
    /// no visible pointer. Returns the client point of the click after which it happened.
    pub fn click_down_until(h: HWND, done: &dyn Fn() -> bool) -> Option<(i32, i32)> {
        // SAFETY: Win32 calls with valid arguments; the window belongs to another process of this desktop.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            let k = GetDpiForWindow(h).max(96) as f32 / 96.0;
            let x = (40.0 * k).round() as i32;
            let step = (6.0 * k).round().max(1.0) as i32;
            // Start below the clickable accordion header band (~72 DIPs) so scanning does not collapse the window.
            let mut y = (95.0 * k).round() as i32;
            while y < rc.bottom {
                let mut pt = POINT { x, y };
                let _ = ClientToScreen(h, &mut pt);
                let _ = SetCursorPos(pt.x, pt.y);
                std::thread::sleep(std::time::Duration::from_millis(60));
                mouse_event(LEFTDOWN, 0, 0, 0, 0);
                std::thread::sleep(std::time::Duration::from_millis(60));
                mouse_event(LEFTUP, 0, 0, 0, 0);
                let t0 = std::time::Instant::now();
                while t0.elapsed() < std::time::Duration::from_millis(500) {
                    if done() {
                        return Some((x, y));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                y += step;
            }
            None
        }
    }

    /// Clicks `日本語`, the right end of the switch: 26 DIPs left of the client area's right edge (its 14 DIP padding,
    /// then about the middle of the word) and 21 DIPs above its bottom (its 12 DIP padding and 2 DIP gap, then a little
    /// above the footer's last baseline). Returns where it clicked, for the failure message.
    pub fn click_japanese(h: HWND) -> String {
        // SAFETY: Win32 calls with valid arguments; the window belongs to another process of this desktop.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            let k = GetDpiForWindow(h).max(96) as f32 / 96.0;
            let mut pt = POINT {
                x: rc.right - (26.0 * k).round() as i32,
                y: rc.bottom - (21.0 * k).round() as i32,
            };
            let client = pt;
            let _ = ClientToScreen(h, &mut pt);
            let _ = SetCursorPos(pt.x, pt.y);
            std::thread::sleep(std::time::Duration::from_millis(100));
            mouse_event(LEFTDOWN, 0, 0, 0, 0);
            std::thread::sleep(std::time::Duration::from_millis(60));
            mouse_event(LEFTUP, 0, 0, 0, 0);
            format!(
                "client {}x{} at {k}x, clicked client ({}, {}) = screen ({}, {})",
                rc.right, rc.bottom, client.x, client.y, pt.x, pt.y
            )
        }
    }
}

#[test]
fn a_click_on_the_switch_changes_the_language_and_leaves_the_focus_where_it_was() {
    if std::env::var_os("CI").is_none() {
        eprintln!("skipped: it moves the mouse (set CI=1 to run it)");
        return;
    }
    let _g = serial();
    let sb = Sandbox::new("lang-click");
    let p = sb.payload("desktop", &["vault", "list"]).to_string();
    let mut child = sb
        .command(
            &[s("--run")],
            &[("FAKE_SLEEP_MS", "8000"), ("OPREASON_TEST_WINDOW", "0")],
        )
        .env("OPREASON_PAYLOAD", &p)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn op-reason.exe --run");
    assert!(
        wait_until(Duration::from_secs(10), || {
            click::window()
                .is_some_and(|h| click::title(h) == "op-reason — 1Password CLI approval request")
        }),
        "the main approval window appears"
    );
    let h = click::window().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        click::title(h),
        "op-reason — 1Password CLI approval request"
    );
    let before = click::foreground();
    let at = click::click_japanese(h);
    let switched = wait_until(Duration::from_secs(3), || {
        click::title(h) == "op-reason — 1Password CLI の承認の依頼"
    });
    let after = click::foreground();
    // The window writes the file after it has switched (`choose` in src/win/window.rs): the new caption does not mean
    // that the file is there yet, so wait for the file too
    let read = || fs::read_to_string(sb.settings_file()).unwrap_or_default();
    let written = wait_until(Duration::from_secs(5), || {
        read() == r#"{"v":1,"lang":"ja"}"#
    });
    let settings = read();
    let _ = child.wait();
    let st = sb.status();
    assert!(
        switched,
        "the caption switches to Japanese ({at}; caption now {:?})",
        click::title(h)
    );
    assert!(
        written,
        "the choice is written down within 5 s of the switch (settings.json now {settings:?})"
    );
    assert_eq!(
        after, before,
        "the foreground window is the same as before the click ({at})"
    );
    assert_ne!(after, h, "the window did not take the focus");
    assert_eq!(
        st["chosenLang"], "ja",
        "the status reports the choice: {st}"
    );
    assert_eq!(
        st["ui"]["title"], "1Password CLI approval request",
        "ui keeps the texts the call started with: {st}"
    );
}

/// The notifications of a process in the notification center (its tags in the group `op-reason`), read with the
/// AppUserModelID op-reason borrows; `None` when the history cannot be read.
fn notices(pid: u32) -> Option<usize> {
    use windows::UI::Notifications::ToastNotificationManager;
    use windows::core::HSTRING;
    let aumid = HSTRING::from(
        r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe",
    );
    let list = ToastNotificationManager::History()
        .ok()?
        .GetHistoryWithId(&aumid)
        .ok()?;
    let mine = format!("{pid}-");
    let mut n = 0;
    for i in 0..list.Size().ok()? {
        let t = list.GetAt(i).ok()?;
        let group = t.Group().map(|g| g.to_string()).unwrap_or_default();
        let tag = t.Tag().map(|g| g.to_string()).unwrap_or_default();
        if group == "op-reason" && tag.starts_with(&mine) {
            n += 1;
        }
    }
    Some(n)
}

#[test]
fn a_desktop_call_removes_its_notification_with_its_window() {
    let _g = serial();
    let sb = Sandbox::new("notice");
    let child = sb
        .command(
            &[
                s("--reason"),
                s("notification check"),
                s("vault"),
                s("list"),
            ],
            &[("FAKE_SLEEP_MS", "4000"), ("OPREASON_TEST_WINDOW", "0")],
        )
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let kept = wait_until(Duration::from_secs(4), || {
        notices(pid).is_some_and(|n| n > 0)
    });
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    use std::io::Write;
    if !kept {
        let _ = writeln!(
            std::io::stderr(),
            "exe notification: not checked, the notification center keeps no history here (history: {:?})",
            notices(pid)
        );
        return;
    }
    let _ = writeln!(
        std::io::stderr(),
        "exe notification: in the history while the window was open, after the call {:?}",
        notices(pid)
    );
    assert_eq!(notices(pid), Some(0), "removed when the window closed");
    assert!(
        lines_with(&sb.log(), "end")[0].contains(r#""toast":"shown""#),
        "the record still says shown: {}",
        sb.log()
    );
}

// --- Starts without a console to inherit (design 2026-11-24-relay-no-console-window-design.md)

/// Calls started without a terminal, with pipes for their streams (design `2026-11-24-relay-no-console-window-design.md`
/// §3.2, §5.2): as WSL starts one without a terminal (`CREATE_NO_WINDOW`: op-reason.exe has a console that is never
/// shown, which op.exe shares), and as a program without a console starts one (`DETACHED_PROCESS`: no console at all, as
/// the manifest's console allocation policy leaves a start without flags from a scheduled task or a GUI program). The
/// output and the exit code come through the pipes, and op.exe never gets a console window of its own.
#[test]
fn a_call_without_a_console_shows_no_console_window_for_op() {
    use std::os::windows::process::CommandExt;
    use windows::Win32::System::Threading::{CREATE_NO_WINDOW, DETACHED_PROCESS};
    let _g = serial();
    let started = |mut c: Command, flags: u32| {
        let mut child = c
            .creation_flags(flags)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn op-reason.exe");
        {
            let mut i = child.stdin.take().unwrap();
            let _ = i.write_all(b"through the pipe");
        }
        child.wait_with_output().expect("wait op-reason.exe")
    };
    let watch = ConsoleWatch::start(&fake_op());
    for (how, flags) in [
        ("as WSL starts it", CREATE_NO_WINDOW.0),
        ("without a console", DETACHED_PROCESS.0),
    ] {
        // the entry face (help mode: no window of op-reason's), op.exe running for a second and a half
        let sb = Sandbox::new("no-console");
        let out = started(
            sb.command(&[s("vault"), s("--help")], &[("FAKE_SLEEP_MS", "1500")]),
            flags,
        );
        assert_eq!(
            out.status.code(),
            Some(0),
            "{how}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "through the pipe",
            "{how}"
        );
        assert_eq!(
            sb.call(1),
            vec![OsString::from("vault"), OsString::from("--help")],
            "{how}"
        );
        // the runner face, as the WSL binary starts it
        let sb = Sandbox::new("no-console-run");
        let mut run = sb.command(&[s("--run")], &[("FAKE_SLEEP_MS", "1500")]);
        run.env(
            "OPREASON_PAYLOAD",
            sb.payload("help", &["--version"]).to_string(),
        );
        let out = started(run, flags);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{how}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "through the pipe",
            "{how}"
        );
    }
    let shown = watch.stop();
    assert!(
        shown.is_empty(),
        "no console window for op.exe of a call without a console: {shown:?}"
    );
}

/// As WSL starts a call from a terminal: attached to a pseudoconsole, without standard handles of its own (WSL's interop
/// passes the pseudoconsole and null handles). A pseudoconsole is inherited, so the policy leaves it: the output reaches
/// the terminal (§3.2).
#[test]
fn a_pseudoconsole_is_the_console_of_a_call() {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Storage::FileSystem::ReadFile;
    use windows::Win32::System::Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON};
    use windows::Win32::System::Pipes::CreatePipe;
    use windows::Win32::System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
        GetExitCodeProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
        PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
        STARTUPINFOEXW, STARTUPINFOW, UpdateProcThreadAttribute, WaitForSingleObject,
    };
    use windows::core::{HSTRING, PWSTR};
    let _g = serial();
    // SAFETY: the handles made here are closed here; the attribute list, the strings and the structures outlive the
    // calls that use them; the reader thread owns the read end of the output pipe until the pseudoconsole has closed.
    let (ended, code, text) = unsafe {
        let (mut in_read, mut in_write) = (HANDLE::default(), HANDLE::default());
        let (mut out_read, mut out_write) = (HANDLE::default(), HANDLE::default());
        CreatePipe(&mut in_read, &mut in_write, None, 0).unwrap();
        CreatePipe(&mut out_read, &mut out_write, None, 0).unwrap();
        let pc = CreatePseudoConsole(COORD { X: 120, Y: 30 }, in_read, out_write, 0).unwrap();
        // the pseudoconsole keeps its own copies
        let _ = CloseHandle(in_read);
        let _ = CloseHandle(out_write);
        // the pseudoconsole writes only while its output is read
        let read_end = out_read.0 as usize;
        let reader = std::thread::spawn(move || {
            let h = HANDLE(read_end as *mut c_void);
            let mut all = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let mut n = 0u32;
                if ReadFile(h, Some(&mut buf), Some(&mut n), None).is_err() || n == 0 {
                    break;
                }
                all.extend_from_slice(&buf[..n as usize]);
            }
            let _ = CloseHandle(h);
            all
        });
        let mut size = 0usize;
        let _ = InitializeProcThreadAttributeList(None, 1, None, &mut size);
        // u64: the list holds pointers
        let mut buffer = vec![0u64; size.div_ceil(8).max(1)];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr() as *mut c_void);
        InitializeProcThreadAttributeList(Some(list), 1, None, &mut size).unwrap();
        UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            Some(pc.0 as *const c_void),
            size_of::<HPCON>(),
            None,
            None,
        )
        .unwrap();
        let startup = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: size_of::<STARTUPINFOEXW>() as u32,
                dwFlags: STARTF_USESTDHANDLES,
                ..Default::default()
            },
            lpAttributeList: list,
        };
        let mut line: Vec<u16> = format!("\"{}\" --version", exe().display())
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mut info = PROCESS_INFORMATION::default();
        CreateProcessW(
            &HSTRING::from(exe().as_os_str()),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            EXTENDED_STARTUPINFO_PRESENT,
            None,
            None,
            &startup.StartupInfo,
            &mut info,
        )
        .unwrap();
        let ended = WaitForSingleObject(info.hProcess, 10_000) == WAIT_OBJECT_0;
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hThread);
        let _ = CloseHandle(info.hProcess);
        DeleteProcThreadAttributeList(list);
        ClosePseudoConsole(pc);
        let _ = CloseHandle(in_write);
        let out = reader.join().unwrap_or_default();
        (ended, code, String::from_utf8_lossy(&out).into_owned())
    };
    assert!(
        ended && code == 0,
        "op-reason.exe --version under a pseudoconsole ended with 0: ended {ended}, code {code}, output {text:?}"
    );
    assert!(
        text.contains(&format!("op-reason {}", env!("CARGO_PKG_VERSION"))),
        "the version reached the pseudoconsole: {text:?}"
    );
}

// ---- A batch: several calls under one approval (design 2026-12-06-batch-approval-design.md §3)

const BATCH: &str = r#"{
  "reason": "clean up the duplicate tokens",
  "calls": [
    {"args": ["read", "op://Private/api/token"]},
    {"args": ["item", "get", "deploy token", "--vault", "Private"]},
    {"args": ["item", "delete", "older", "--vault", "Private"], "reason": "delete the older copy"}
  ]
}"#;

impl Sandbox {
    /// Writes a batch file into the sandbox and returns its path.
    fn batch_file(&self, text: &str) -> PathBuf {
        let p = self.root.join("calls.json");
        fs::write(&p, text).unwrap();
        p
    }

    /// The `stdin` that the fake op.exe of call `n` saw.
    fn stdin_of(&self, n: usize) -> String {
        self.env_of(n)
            .lines()
            .find_map(|l| l.strip_prefix("STDIN="))
            .unwrap_or("")
            .to_owned()
    }
}

const BATCH_OUT: &str = "==> [1/3] op read op://Private/api/token <==\r\nout read op://Private/api/token\r\n==> [2/3] op item get \"deploy token\" --vault Private <==\r\nout item get deploy token --vault Private\r\n==> [3/3] op item delete older --vault Private <==\r\nout item delete older --vault Private\r\n";

#[test]
fn a_batch_runs_its_calls_in_order_under_one_window_and_signs_out_once() {
    let _g = serial();
    let sb = Sandbox::new("batch");
    let file = sb.batch_file(BATCH);
    let out = sb.run(
        &[s("--batch"), file.as_os_str()],
        &[
            ("FAKE_WHOAMI_RC", "0"),
            ("FAKE_ECHO_ARGS", "1"),
            ("CLAUDE_CODE_SESSION_ID", "sess-b"),
        ],
        b"not for op",
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{err}");
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert_eq!(
        stdout,
        BATCH_OUT.replace("\r\n", "\n"),
        "each call's header, then its output, in order"
    );
    assert!(
        err.trim_end()
            .ends_with("op-reason: the batch ran all 3 calls."),
        "{err}"
    );
    assert_eq!(
        sb.calls(),
        8,
        "pre-stage (item list + whoami + signout), then three calls, whoami and signout"
    );
    assert_eq!(
        sb.call(1),
        [
            "item",
            "list",
            "--vault",
            "Private",
            "--include-archive",
            "--format",
            "json"
        ]
        .map(OsString::from)
        .to_vec()
    );
    assert_eq!(
        sb.call(3),
        vec![OsString::from("signout"), OsString::from("--all")]
    );
    assert_eq!(
        sb.call(5),
        ["item", "get", "deploy token", "--vault", "Private"]
            .map(OsString::from)
            .to_vec()
    );
    for n in 4..=6 {
        assert_eq!(
            sb.stdin_of(n),
            "char",
            "call {n} gets NUL, not the caller's stdin"
        );
    }
    assert_eq!(sb.call(7), whoami_call());
    assert_eq!(
        sb.call(8),
        vec![OsString::from("signout"), OsString::from("--all")]
    );
    let log = sb.log();
    let starts = lines_with(&log, "start");
    let ends = lines_with(&log, "end");
    assert_eq!((starts.len(), ends.len()), (3, 3), "{log}");
    for (i, start) in starts.iter().enumerate() {
        let n = i + 1;
        assert!(start.contains(&format!(r#""n":{n},"of":3"#)), "{start}");
        assert!(start.contains(r#""session":"sess-b""#), "{start}");
        assert!(
            start.contains(&format!(r#"-{n}","event":"start""#)),
            "{start}"
        );
    }
    assert!(
        starts[0].contains(r#""reason":"clean up the duplicate tokens""#),
        "{}",
        starts[0]
    );
    assert!(
        starts[2].contains(r#""reason":"delete the older copy""#),
        "{}",
        starts[2]
    );
    assert!(
        ends.iter().all(|e| e.contains(r#""result":"approved""#)),
        "{log}"
    );
    assert!(
        ends[0].contains(r#""signout":null"#) && ends[1].contains(r#""signout":null"#),
        "{log}"
    );
    assert!(ends[2].contains(r#""signout":"ok""#), "{}", ends[2]);
    assert!(ends[2].contains(r#""window":"shown""#), "{}", ends[2]);
    assert!(
        !sb.root
            .join("lad")
            .join("op-reason")
            .join("holder.json")
            .exists(),
        "the holder file is removed at the end"
    );
}

#[test]
fn a_batch_stops_at_the_first_failure_and_still_signs_out() {
    let _g = serial();
    let sb = Sandbox::new("batch-fail");
    let file = sb.batch_file(BATCH);
    let out = sb.run(
        &[s("--batch"), file.as_os_str()],
        &[
            ("FAKE_WHOAMI_RC", "0"),
            ("FAKE_FAIL_ARG", "deploy token"),
            ("FAKE_FAIL_RC", "5"),
            (
                "FAKE_FAIL_STDERR",
                "[ERROR] 2026/12/06 10:00:00 \"deploy token\" isn't an item",
            ),
        ],
        b"",
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(5),
        "the code of the call that failed: {err}"
    );
    assert!(
        err.contains("op-reason: call 2 of 3 failed (exit 5); the calls after it were not run."),
        "{err}"
    );
    assert_eq!(
        sb.calls(),
        7,
        "pre-stage (3), then two calls, whoami and signout: {err}"
    );
    assert_eq!(sb.call(6), whoami_call());
    assert_eq!(
        sb.call(7),
        vec![OsString::from("signout"), OsString::from("--all")]
    );
    let log = sb.log();
    let ends = lines_with(&log, "end");
    assert_eq!(ends.len(), 2, "{log}");
    assert!(
        ends[1].contains(r#""result":"failed""#) && ends[1].contains(r#""exit":5"#),
        "{}",
        ends[1]
    );
    assert!(ends[1].contains(r#""signout":"ok""#), "{}", ends[1]);
    let refused = lines_with(&log, "refused");
    assert_eq!(refused.len(), 1, "{log}");
    assert!(
        refused[0].contains(r#""why":"batch-stopped""#),
        "{}",
        refused[0]
    );
    assert!(refused[0].contains(r#""n":3,"of":3"#), "{}", refused[0]);
}

#[test]
fn a_denied_batch_asks_once() {
    let _g = serial();
    let sb = Sandbox::new("batch-deny");
    let file = sb.batch_file(BATCH);
    let out = sb.run(
        &[s("--batch"), file.as_os_str()],
        &[
            ("FAKE_FAIL_ARG", "op://Private/api/token"),
            (
                "FAKE_FAIL_STDERR",
                "[ERROR] 2026/12/06 10:00:00 authorization prompt dismissed, please try again",
            ),
        ],
        b"",
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        sb.calls(),
        5,
        "pre-stage (3), then one call and whoami (not signed in): no second main prompt"
    );
    let log = sb.log();
    assert!(
        lines_with(&log, "end")[0].contains(r#""result":"denied""#),
        "{log}"
    );
    assert_eq!(
        refusal_whys(&log),
        ["batch-stopped", "batch-stopped"],
        "{log}"
    );
}

#[test]
fn bad_batches_are_refused_before_anything_runs() {
    let _g = serial();
    let sb = Sandbox::new("batch-bad");
    let file = sb.batch_file(r#"{"reason":"r","calls":[{"arg":["x"]}]}"#);
    let out = sb.run(&[s("--batch"), file.as_os_str()], &[], b"");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown field `arg`"));
    assert_eq!(sb.calls(), 0);
    let log = sb.log();
    assert_eq!(refusal_whys(&log), ["bad-batch"], "{log}");
    assert!(log.contains(r#""args":["--batch","#), "{log}");
    let out = sb.run(&[s("--batch")], &[], b"");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--batch takes one file"));
    let sb = Sandbox::new("batch-service");
    let file = sb.batch_file(BATCH);
    let out = sb.run(
        &[s("--batch"), file.as_os_str()],
        &[("OP_SERVICE_ACCOUNT_TOKEN", "ops_x")],
        b"",
    );
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(sb.calls(), 0);
    assert_eq!(
        refusal_whys(&sb.log()),
        ["bad-batch", "bad-batch", "bad-batch"]
    );
}

#[test]
fn a_batch_reads_its_file_from_stdin() {
    let _g = serial();
    let sb = Sandbox::new("batch-stdin");
    let out = sb.run(&[s("--batch"), s("-")], &[], BATCH.as_bytes());
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(sb.calls(), 7, "pre-stage (3), then three calls and whoami");
}

#[test]
fn run_batch_writes_each_call_into_the_status() {
    let _g = serial();
    let sb = Sandbox::new("run-batch");
    let mut p = sb.payload("desktop", &[]);
    p["mode"] = "batch".into();
    p["stdin"] = "null".into();
    p["stderr"] = "scan".into();
    p["facts"] = serde_json::json!({
        "time": "2026-12-06 10:00:00",
        "caller": {"type": "claude", "pid": 4242, "session": "s", "detail": null},
        "herdr": null,
        "place": {"repo": "o/r", "branch": "main", "cwd": "~/src/r"},
        "reason": "clean up the duplicate tokens",
        "command": "op read op://Private/api/token",
        "notes": []
    });
    p["calls"] = serde_json::json!([
        {"args64": [b64("read"), b64("op://Private/api/token")], "reason": "clean up the duplicate tokens", "command": "op read op://Private/api/token"},
        {"args64": [b64("item"), b64("get"), b64("deploy token"), b64("--vault"), b64("Private")], "reason": "clean up the duplicate tokens", "command": "op item get \"deploy token\" --vault Private"},
        {"args64": [b64("item"), b64("delete"), b64("older"), b64("--vault"), b64("Private")], "reason": "delete the older copy", "own": true, "command": "op item delete older --vault Private"}
    ]);
    let out = sb.run_payload(
        &p.to_string(),
        &[
            ("FAKE_WHOAMI_RC", "0"),
            ("FAKE_ECHO_ARGS", "1"),
            ("FAKE_FAIL_ARG", "older"),
            ("FAKE_FAIL_RC", "3"),
            (
                "FAKE_FAIL_STDERR",
                "[ERROR] 2026/12/06 10:00:00 authorization timeout",
            ),
        ],
        b"",
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{err}");
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert!(
        stdout.starts_with("==> [1/3] op read op://Private/api/token <==\nout read"),
        "{stdout}"
    );
    assert!(
        stdout.contains("==> [3/3] op item delete older --vault Private <==\n"),
        "{stdout}"
    );
    assert_eq!(
        sb.calls(),
        8,
        "pre-stage (3), three calls, whoami and signout"
    );
    let st = sb.status();
    assert_eq!(st["started"], true, "{st}");
    assert_eq!(st["exit"], 3, "{st}");
    assert_eq!(st["signout"], "ok", "{st}");
    assert_eq!(st["window"], "shown", "{st}");
    assert_eq!(
        st["resolve"]["commands"].as_array().map(Vec::len),
        Some(1),
        "{st}"
    );
    assert_eq!(st["resolve"]["signout"], "ok", "{st}");
    let calls = st["calls"].as_array().cloned().unwrap_or_default();
    assert_eq!(calls.len(), 3, "{st}");
    assert_eq!(calls[0]["exit"], 0, "{st}");
    assert_eq!(calls[2]["exit"], 3, "{st}");
    assert_eq!(calls[2]["stderrMatch"], "timeout", "{st}");
    assert!(
        calls
            .iter()
            .all(|c| c["start"].is_i64() && c["end"].is_i64()),
        "{st}"
    );
    assert_eq!(st["ui"]["steps"]["items"][2]["pill"], "deletes", "{st}");
    assert!(sb.log().is_empty(), "the runner writes no records");
    for n in 4..=6 {
        assert_eq!(sb.stdin_of(n), "char", "call {n} gets NUL");
    }
}

// ---- Calls approved ahead (design 2026-12-06-batch-approval-design.md §4)

const AHEAD: &str = r#"{
  "reason": "tidy up the test items",
  "calls": [
    {"args": ["item", "get", "first"]},
    {"args": ["item", "get", "second"], "reason": "read the second one"},
    {"args": ["item", "delete", "third"], "reason": "delete the third one"}
  ]
}"#;

impl Sandbox {
    fn hold_file(&self) -> PathBuf {
        self.root.join("lad").join("op-reason").join("hold.json")
    }

    /// The holder's process ID, from hold.json.
    fn holder_pid(&self) -> Option<u32> {
        let text = fs::read_to_string(self.hold_file()).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        v["pid"].as_u64().map(|p| p as u32)
    }

    /// The `pre-approval` record of the end, once the holder wrote it.
    fn hold_end(&self) -> Option<String> {
        lines_with(&self.log(), "pre-approval")
            .into_iter()
            .find(|l| l.contains(r#""what":"end""#))
            .map(str::to_owned)
    }

    /// What to look at when hold.json is not there: the records and the files of the state directory.
    fn hold_story(&self) -> String {
        let dir = self.root.join("lad").join("op-reason");
        let files: Vec<String> = fs::read_dir(&dir)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        format!("files: {files:?}\nlog:\n{}", self.log())
    }

    /// Ends what is left (a test that failed half-way must not leave a holder behind).
    fn end_holder(&self) {
        let _ = self.run(&[s("--pre-approve"), s("end")], &[], b"");
    }
}

const SIGNED_IN: (&str, &str) = ("FAKE_WHOAMI_RC", "0");

/// Whether this process may open process `pid` with `rights`.
fn may_open(pid: u32, rights: u32) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_ACCESS_RIGHTS};
    // SAFETY: a handle that is closed at once.
    unsafe {
        match OpenProcess(PROCESS_ACCESS_RIGHTS(rights), false, pid) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

/// Runs `f` on this thread as an ordinary program of the user would: through an impersonation token of this process
/// without SeDebugPrivilege, which opens any process whatever its rights say (CI's runners have it enabled).
fn without_debug_privilege<T>(f: impl FnOnce() -> T) -> T {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID};
    use windows::Win32::Security::{
        AdjustTokenPrivileges, ImpersonateSelf, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW,
        RevertToSelf, SE_PRIVILEGE_REMOVED, SecurityImpersonation, TOKEN_ADJUST_PRIVILEGES,
        TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};
    use windows::core::{PCWSTR, w};
    // SAFETY: this thread impersonates a copy of its process's token, removes the privilege from that copy, and stops
    // impersonating before it returns; the token handle is closed.
    unsafe {
        ImpersonateSelf(SecurityImpersonation).expect("ImpersonateSelf");
        let mut token = HANDLE::default();
        OpenThreadToken(
            GetCurrentThread(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            true,
            &mut token,
        )
        .expect("OpenThreadToken");
        let mut luid = LUID::default();
        LookupPrivilegeValueW(PCWSTR::null(), w!("SeDebugPrivilege"), &mut luid)
            .expect("LookupPrivilegeValueW");
        let removed = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_REMOVED,
            }],
        };
        let adjusted = AdjustTokenPrivileges(token, false, Some(&removed), 0, None, None);
        let _ = CloseHandle(token);
        adjusted.expect("AdjustTokenPrivileges");
        let r = f();
        RevertToSelf().expect("RevertToSelf");
        r
    }
}

#[test]
fn a_pre_approval_runs_its_first_call_then_lets_the_same_caller_pass() {
    let _g = serial();
    let sb = Sandbox::new("ahead");
    let file = sb.batch_file(AHEAD);
    let envs = [
        SIGNED_IN,
        ("FAKE_ECHO_ARGS", "1"),
        ("OPREASON_HOLD_SECONDS", "60"),
        ("CLAUDE_CODE_SESSION_ID", "sess-h"),
    ];
    let out = sb.run(&[s("--pre-approve"), file.as_os_str()], &envs, b"");
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(0), "{err}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "out item get first\n",
        "the first call's output, without a header"
    );
    assert!(
        err.contains("calls 2–3 of the pre-approval may run until"),
        "{err}"
    );
    let holder = sb
        .holder_pid()
        .unwrap_or_else(|| panic!("hold.json names the holder: {err}\n{}", sb.hold_story()));
    assert!(
        process_alive(holder),
        "the holder outlives the call that declared it"
    );
    // The holder's process (design §4.6): another program of the user may look at it, wait for it or end it, but not
    // start a process as its child (that op.exe would use the approval), create a thread in it, write its memory,
    // duplicate its handles or change its rights. Opened as such a program would: without SeDebugPrivilege.
    let rights = [
        ("query it", 0x1000, true),
        ("end it and wait for it", 0x0010_0001, true),
        ("start a process as its child", 0x0080, false),
        ("create a thread in it", 0x0002, false),
        ("write its memory", 0x0020 | 0x0008, false),
        ("duplicate its handles", 0x0040, false),
        ("change its rights (WRITE_DAC)", 0x0004_0000, false),
    ];
    let opened: Vec<bool> = without_debug_privilege(|| {
        rights
            .iter()
            .map(|(_, r, _)| may_open(holder, *r))
            .collect()
    });
    for ((what, _, want), got) in rights.iter().zip(&opened) {
        assert_eq!(got, want, "may another program open the holder to {what}?");
    }
    assert_ne!(sb.op_pid(1), None);
    let log = sb.log();
    let first_end = lines_with(&log, "end");
    assert!(first_end[0].contains(r#""result":"approved""#), "{log}");
    assert!(
        first_end[0].contains(r#""signout":"held""#),
        "the holder keeps the session: {log}"
    );
    assert!(
        first_end[0].contains(r#""hold":{"#) && first_end[0].contains(r#""n":1,"of":3"#),
        "{log}"
    );
    let start = lines_with(&log, "pre-approval");
    assert!(
        start.iter().any(|l| l.contains(r#""what":"start""#)),
        "{log}"
    );

    // the same caller (this test process), the same directory, the same arguments: no window, no new approval
    let out = sb.run(
        &[
            s("--reason"),
            s("read the second one"),
            s("item"),
            s("get"),
            s("second"),
        ],
        &envs,
        b"",
    );
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(0), "{err}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "out item get second\n"
    );
    assert!(
        err.contains("ran without a window: call 2 of 3 of the pre-approval"),
        "{err}"
    );
    let log = sb.log();
    let ends = lines_with(&log, "end");
    let pass = ends.last().unwrap();
    assert!(pass.contains(r#""result":"passed""#), "{pass}");
    assert!(pass.contains(r#""window":"skipped""#), "{pass}");
    assert!(pass.contains(r#""n":2,"of":3"#), "{pass}");

    // the same call again: used, so not a declared one any more; it ends the pre-approval and asks as usual
    let out = sb.run(
        &[
            s("--reason"),
            s("read it again"),
            s("item"),
            s("get"),
            s("second"),
        ],
        &envs,
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(
        wait_until(Duration::from_secs(20), || sb.hold_end().is_some()),
        "the holder wrote its end: {}",
        sb.log()
    );
    let end = sb.hold_end().unwrap();
    assert!(end.contains(r#""why":"not-declared""#), "{end}");
    assert!(end.contains(r#""left":1"#), "{end}");
    assert!(
        wait_until(Duration::from_secs(20), || !process_alive(holder)),
        "the holder exits"
    );
    assert!(!sb.hold_file().exists(), "hold.json goes with it");
    let log = sb.log();
    let ends = lines_with(&log, "end");
    assert!(
        ends.last().unwrap().contains(r#""window":"shown""#),
        "the call after it shows its window: {:?}",
        ends.last()
    );
}

#[test]
fn a_declared_call_with_data_on_stdin_never_passes() {
    let _g = serial();
    let sb = Sandbox::new("ahead-stdin");
    let file = sb.batch_file(
        r#"{"reason":"replace the test notes","calls":[{"args":["item","get","first"]},{"args":["document","create","-","--title","notes"]}]}"#,
    );
    let envs = [SIGNED_IN, ("OPREASON_HOLD_SECONDS", "60")];
    let out = sb.run(&[s("--pre-approve"), file.as_os_str()], &envs, b"");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let holder = sb
        .holder_pid()
        .unwrap_or_else(|| panic!("hold.json: {}", sb.hold_story()));
    // the declared arguments, with the document on stdin: a pass would give op.exe NUL in its place
    let out = sb.run(
        &[
            s("--reason"),
            s("store the notes"),
            s("document"),
            s("create"),
            s("-"),
            s("--title"),
            s("notes"),
        ],
        &envs,
        b"the notes\n",
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !String::from_utf8_lossy(&out.stderr).contains("ran without a window"),
        "it does not pass"
    );
    assert!(
        wait_until(Duration::from_secs(20), || sb.hold_end().is_some()),
        "{}",
        sb.log()
    );
    assert!(sb.hold_end().unwrap().contains(r#""why":"not-declared""#));
    assert!(wait_until(Duration::from_secs(20), || !process_alive(
        holder
    )));
    let log = sb.log();
    assert!(
        lines_with(&log, "end")
            .last()
            .is_some_and(|l| l.contains(r#""window":"shown""#)),
        "it asked as usual: {log}"
    );
    sb.end_holder();
}

#[test]
fn another_caller_ends_a_pre_approval() {
    let _g = serial();
    let sb = Sandbox::new("ahead-other");
    let file = sb.batch_file(AHEAD);
    let envs = [SIGNED_IN, ("OPREASON_HOLD_SECONDS", "60")];
    let out = sb.run(&[s("--pre-approve"), file.as_os_str()], &envs, b"");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let holder = sb
        .holder_pid()
        .unwrap_or_else(|| panic!("hold.json: {}", sb.hold_story()));
    // the same arguments from another parent process (cmd.exe): another caller
    let out = Command::new("cmd.exe")
        .args(["/d", "/c"])
        .arg(exe())
        .args(["--reason", "read the second one", "item", "get", "second"])
        .env("OPREASON_OP_EXE", fake_op())
        .env("LOCALAPPDATA", sb.root.join("lad"))
        .env("FAKE_OP_DIR", sb.fake_dir())
        .env("OPREASON_LANG", "en")
        .env("FAKE_WHOAMI_RC", "0")
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("FAKE_FAIL_ARG")
        .stdin(Stdio::null())
        .output()
        .expect("cmd.exe");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !String::from_utf8_lossy(&out.stderr).contains("ran without a window"),
        "another caller does not pass"
    );
    assert!(
        wait_until(Duration::from_secs(20), || sb.hold_end().is_some()),
        "{}",
        sb.log()
    );
    assert!(sb.hold_end().unwrap().contains(r#""why":"other-caller""#));
    assert!(wait_until(Duration::from_secs(20), || !process_alive(
        holder
    )));
    sb.end_holder();
}

#[test]
fn pre_approve_end_ends_it_and_signs_out() {
    let _g = serial();
    let sb = Sandbox::new("ahead-end");
    let file = sb.batch_file(AHEAD);
    let envs = [SIGNED_IN, ("OPREASON_HOLD_SECONDS", "60")];
    let out = sb.run(&[s("--pre-approve"), file.as_os_str()], &envs, b"");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let holder = sb
        .holder_pid()
        .unwrap_or_else(|| panic!("hold.json: {}", sb.hold_story()));
    let out = sb.run(&[s("--pre-approve"), s("end")], &envs, b"");
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stderr).contains("ended the pre-approval and signed out"));
    assert!(
        sb.hold_end()
            .is_some_and(|l| l.contains(r#""why":"ended""#) && l.contains(r#""signout":"ok""#)),
        "{}",
        sb.log()
    );
    assert!(wait_until(Duration::from_secs(20), || !process_alive(
        holder
    )));
    assert!(!sb.hold_file().exists());
    let signouts = (1..=sb.calls())
        .filter(|n| sb.call(*n).first().is_some_and(|a| a == "signout"))
        .count();
    assert_eq!(
        signouts, 2,
        "one sign-out closing the pre-stage metadata session, then one by the holder"
    );
    let out = sb.run(&[s("--pre-approve"), s("end")], &[], b"");
    assert!(String::from_utf8_lossy(&out.stderr).contains("no pre-approval runs"));
}

#[test]
fn a_pre_approval_ends_at_its_time() {
    let _g = serial();
    let sb = Sandbox::new("ahead-time");
    let file = sb.batch_file(AHEAD);
    let envs = [SIGNED_IN, ("OPREASON_HOLD_SECONDS", "3")];
    let out = sb.run(&[s("--pre-approve"), file.as_os_str()], &envs, b"");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let holder = sb
        .holder_pid()
        .unwrap_or_else(|| panic!("hold.json: {}", sb.hold_story()));
    assert!(
        wait_until(Duration::from_secs(30), || sb.hold_end().is_some()),
        "{}",
        sb.log()
    );
    assert!(sb.hold_end().unwrap().contains(r#""why":"expired""#));
    assert!(wait_until(Duration::from_secs(20), || !process_alive(
        holder
    )));
    assert!(!sb.hold_file().exists());
    // a declared call after the time asks as usual
    let out = sb.run(
        &[
            s("--reason"),
            s("read the second one"),
            s("item"),
            s("get"),
            s("second"),
        ],
        &envs,
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(!String::from_utf8_lossy(&out.stderr).contains("ran without a window"));
}

#[test]
fn a_denied_first_call_starts_no_pre_approval() {
    let _g = serial();
    let sb = Sandbox::new("ahead-deny");
    let file = sb.batch_file(AHEAD);
    let out = sb.run(
        &[s("--pre-approve"), file.as_os_str()],
        &[
            ("FAKE_FAIL_ARG", "first"),
            (
                "FAKE_FAIL_STDERR",
                "[ERROR] 2026/12/06 10:00:00 authorization prompt dismissed, please try again",
            ),
        ],
        b"",
    );
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(
        err.contains("the pre-approval did not start (denied)"),
        "{err}"
    );
    assert!(!sb.hold_file().exists());
    let log = sb.log();
    assert!(
        lines_with(&log, "end")[0].contains(r#""result":"denied""#),
        "{log}"
    );
    assert!(
        sb.hold_end()
            .is_some_and(|l| l.contains(r#""why":"denied""#)),
        "{log}"
    );
}

#[test]
fn pre_approvals_that_cannot_be_are_refused() {
    let _g = serial();
    let sb = Sandbox::new("ahead-bad");
    let one = sb.batch_file(r#"{"reason":"r","calls":[{"args":["item","get","a"]}]}"#);
    let out = sb.run(&[s("--pre-approve"), one.as_os_str()], &[], b"");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs two calls or more"));
    let run = sb.batch_file(
        r#"{"reason":"r","calls":[{"args":["item","get","a"]},{"args":["run","--","env"]}]}"#,
    );
    let out = sb.run(&[s("--pre-approve"), run.as_os_str()], &[], b"");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot be approved ahead"));
    assert_eq!(sb.calls(), 0);
    assert_eq!(
        refusal_whys(&sb.log()),
        ["bad-pre-approval", "bad-pre-approval"]
    );
}

#[test]
fn run_pre_approve_then_a_pass_through_run() {
    let _g = serial();
    let sb = Sandbox::new("run-ahead");
    let facts = serde_json::json!({
        "time": "2026-12-06 10:00:00",
        "caller": {"type": "claude", "pid": 4242, "session": "s", "detail": null},
        "herdr": null,
        "place": {"repo": "o/r", "branch": "main", "cwd": "~/src/r"},
        "reason": "tidy up the test items",
        "command": "op item get first",
        "notes": []
    });
    let mut p = sb.payload("desktop", &[]);
    p["mode"] = "pre-approve".into();
    p["stdin"] = "null".into();
    p["stderr"] = "scan".into();
    p["facts"] = facts.clone();
    p["who"] = "claude:4242:7:s".into();
    p["calls"] = serde_json::json!([
        {"args64": [b64("item"), b64("get"), b64("first")], "reason": "tidy up the test items", "command": "op item get first"},
        {"args64": [b64("item"), b64("get"), b64("second")], "reason": "read the second one", "own": true, "command": "op item get second"}
    ]);
    p["hold"] = serde_json::json!({
        "until": op_reason_core::time::epoch_now() + 60,
        "logDir": sb.root.join("wsl-state"),
        "caller": {"type": "claude", "claude_pid": 4242, "herdr": null, "cwd": "/src/r", "repo": null, "branch": null},
        "session": "s"
    });
    let envs = [SIGNED_IN, ("FAKE_ECHO_ARGS", "1")];
    let out = sb.run_payload(&p.to_string(), &envs, b"");
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(0), "{err}");
    let st = sb.status();
    assert_eq!(st["hold"]["held"], true, "{st}");
    assert_eq!(st["hold"]["n"], 1, "{st}");
    assert_eq!(st["hold"]["of"], 2, "{st}");
    assert_eq!(st["signout"], "held", "{st}");
    assert!(sb.log().is_empty(), "the runner writes no records");
    // a later call from the same caller and place, through --run
    let mut d = sb.payload("desktop", &["item", "get", "second"]);
    d["who"] = "claude:4242:7:s".into();
    d["facts"] = facts;
    d["stdin"] = "null".into();
    let out = sb.run_payload(&d.to_string(), &envs, b"");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "out item get second\n"
    );
    let st = sb.status();
    assert_eq!(st["hold"]["passed"], true, "{st}");
    assert_eq!(st["window"], "skipped", "{st}");
    assert_eq!(st["hold"]["held"], false, "every call used: {st}");
    assert_eq!(st["hold"]["why"], "used-up", "{st}");
    assert_eq!(st["signout"], "ok", "{st}");
    let wsl_log =
        fs::read_to_string(sb.root.join("wsl-state").join("log.jsonl")).unwrap_or_default();
    assert!(
        wsl_log.contains(r#""what":"end""#) && wsl_log.contains(r#""why":"used-up""#),
        "the holder writes its end into the declaring side's log: {wsl_log}"
    );
    sb.end_holder();
}

#[test]
fn test_window_env_opens_collapsed_with_test_caption_and_normal_opens_expanded() {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

    let _g = serial();
    let sb = Sandbox::new("test-window-env");

    let run_and_measure = |test_env: &str| -> (String, i32, i32) {
        let mut child = sb
            .command(
                &[
                    s("--reason"),
                    s("measure window height"),
                    s("vault"),
                    s("list"),
                ],
                &[
                    ("FAKE_SLEEP_MS", "15000"),
                    ("OPREASON_TEST_WINDOW", test_env),
                ],
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn op-reason.exe");
        assert!(
            wait_until(Duration::from_secs(10), || click::window().is_some()),
            "the window appears for OPREASON_TEST_WINDOW={test_env}"
        );
        let h = click::window().unwrap();
        let caption = click::title(h);
        let mut rc = RECT::default();
        // SAFETY: valid handle and stack rect.
        unsafe {
            let _ = GetClientRect(h, &mut rc);
        }
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            wait_until(Duration::from_secs(5), || click::window().is_none()),
            "the window closes"
        );
        (caption, rc.right - rc.left, rc.bottom - rc.top)
    };

    let (test_title, test_w, test_h) = run_and_measure("1");
    let (normal_title, normal_w, normal_h) = run_and_measure("0");

    assert_eq!(
        test_title,
        "[TEST] op-reason — 1Password CLI approval request"
    );
    assert_eq!(normal_title, "op-reason — 1Password CLI approval request");
    assert_eq!(
        test_w, normal_w,
        "width is identical between collapsed and expanded"
    );
    assert!(
        normal_h > test_h + 120,
        "test mode opens collapsed ({test_h}px) while normal opens expanded ({normal_h}px)"
    );

    // A quick desktop call in test mode also skips WinRT toast notifications.
    let out = sb.run(
        &[
            s("--reason"),
            s("test mode toast skipped"),
            s("vault"),
            s("list"),
        ],
        &[("OPREASON_TEST_WINDOW", "1")],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    let log = sb.log();
    let ends = lines_with(&log, "end");
    let last = ends.last().expect("end record");
    assert!(
        last.contains(r#""toast":"skipped""#),
        "test mode suppresses WinRT toast: {last}"
    );
}

// ---- Target item links & two-stage metadata resolution (design 2027-01-01-item-links-design.md)

const TARGET_VID: &str = "abcdefghijklmnopqrstuvwxyz";
const TARGET_IID: &str = "0123456789abcdefghijklmnop";
const TARGET_IID2: &str = "ponmlkjihgfedcba9876543210";

#[test]
fn fast_path_id_complete_target_runs_zero_pre_stage_queries_and_links_item() {
    let _g = serial();
    let sb = Sandbox::new("target-fast");
    fs::create_dir_all(sb.account_file().parent().unwrap()).unwrap();
    fs::write(sb.account_file(), ACCOUNT_JSON).unwrap();

    // Entry face: 1 main call + whoami + signout (zero pre-stage calls, zero `resolve` records).
    let out = sb.run(
        &[
            s("--reason"),
            s("delete old deploy token"),
            s("item"),
            s("delete"),
            s(TARGET_IID),
            s("--vault"),
            s(TARGET_VID),
        ],
        &[SIGNED_IN],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        sb.calls(),
        3,
        "fast path: main op + whoami + signout (0 pre-stage calls)"
    );
    assert_eq!(
        sb.call(1),
        ["item", "delete", TARGET_IID, "--vault", TARGET_VID]
            .map(OsString::from)
            .to_vec()
    );
    let log = sb.log();
    assert!(lines_with(&log, "resolve").is_empty(), "{log}");
    let start: serde_json::Value = serde_json::from_str(lines_with(&log, "start")[0]).unwrap();
    assert_eq!(
        start["target"],
        serde_json::json!({"kind": "item", "item": TARGET_IID, "vault": TARGET_VID}),
        "{log}"
    );

    // Runner face (`--run`): status.ui.target is linked and status.resolve is omitted.
    let sb_run = Sandbox::new("target-fast-run");
    fs::create_dir_all(sb_run.account_file().parent().unwrap()).unwrap();
    fs::write(sb_run.account_file(), ACCOUNT_JSON).unwrap();
    let mut p = sb_run.payload(
        "desktop",
        &["item", "delete", TARGET_IID, "--vault", TARGET_VID],
    );
    p["facts"]["command"] = format!("op item delete {TARGET_IID} --vault {TARGET_VID}").into();
    p["facts"]["target"] = serde_json::json!({
        "kind": "item",
        "item": TARGET_IID,
        "vault": TARGET_VID
    });
    let out = sb_run.run_payload(&p.to_string(), &[SIGNED_IN], b"");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(sb_run.calls(), 3);
    let st = sb_run.status();
    assert!(st.get("resolve").is_none(), "{st}");
    assert_eq!(
        st["ui"]["target"],
        serde_json::json!({
            "head": "Target item",
            "items": [{"text": format!("{TARGET_IID} (vault {TARGET_VID})"), "linked": true}],
            "more": null,
            "hint": null
        }),
        "{st}"
    );

    // Real mouse click on the target item link in CI opens `ITEM_URL` without activating the window.
    if std::env::var_os("CI").is_some() {
        let record = sb_run.root.join("target-opened.txt");
        if let Some(_handler) = UrlHandler::register(&record) {
            let mut child = sb_run
                .command(
                    &[s("--run")],
                    &[("FAKE_SLEEP_MS", "30000"), ("OPREASON_TEST_WINDOW", "0")],
                )
                .env("OPREASON_PAYLOAD", p.to_string())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn op-reason.exe --run");
            assert!(
                wait_until(Duration::from_secs(10), || {
                    click::window().is_some_and(|h| {
                        click::title(h) == "op-reason — 1Password CLI approval request"
                    })
                }),
                "the target-link window appears"
            );
            let h = click::window().unwrap();
            std::thread::sleep(Duration::from_millis(500));
            let opened = || fs::read_to_string(&record).is_ok_and(|t| !t.is_empty());
            let found = click::click_down_until(h, &opened);
            std::thread::sleep(Duration::from_secs(1));
            let after = click::foreground();
            let text = fs::read_to_string(&record).unwrap_or_default();
            let _ = child.kill();
            let _ = child.wait();
            assert!(found.is_some(), "click opened target link");
            assert!(
                !text.is_empty() && text.lines().all(|l| l == ITEM_URL || l == ITEM_URL_SHELL),
                "target item URL opened: {text:?}"
            );
            assert_ne!(after, h, "window did not steal focus");
        }
    }
}

#[test]
fn first_ever_id_complete_call_learns_account_via_account_get_and_links_first_window() {
    let _g = serial();
    let sb = Sandbox::new("target-acct-get");
    let acct_json =
        r#"{"id":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","domain":"example.1password.com","name":"Team"}"#;
    let mut p = sb.payload(
        "desktop",
        &["document", "delete", TARGET_IID, "--vault", TARGET_VID],
    );
    p["facts"]["target"] = serde_json::json!({
        "kind": "document",
        "item": TARGET_IID,
        "vault": TARGET_VID
    });
    let out = sb.run_payload(
        &p.to_string(),
        &[("FAKE_ACCOUNT_GET_OUT", acct_json), SIGNED_IN],
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        sb.calls(),
        6,
        "account get + whoami + signout, then document delete + whoami + signout"
    );
    assert_eq!(
        sb.call(1),
        ["account", "get", "--format", "json"]
            .map(OsString::from)
            .to_vec()
    );
    assert_eq!(
        sb.call(3),
        vec![OsString::from("signout"), OsString::from("--all")]
    );
    assert_eq!(
        sb.call(4),
        ["document", "delete", TARGET_IID, "--vault", TARGET_VID]
            .map(OsString::from)
            .to_vec()
    );
    let st = sb.status();
    assert_eq!(
        st["resolve"]["commands"].as_array().map(Vec::len),
        Some(1),
        "{st}"
    );
    assert_eq!(st["resolve"]["matched"], 1, "{st}");
    assert_eq!(st["resolve"]["signout"], "ok", "{st}");
    assert_eq!(
        st["ui"]["target"]["items"][0]["linked"], true,
        "linked on the very first call after account get: {st}"
    );
    assert_eq!(
        fs::read_to_string(sb.account_file()).unwrap_or_default(),
        ACCOUNT_JSON
    );
}

#[test]
fn two_stage_resolves_named_targets_logs_resolve_event_and_handles_zero_or_multiple_matches() {
    let _g = serial();
    let sb = Sandbox::new("target-two-stage");
    let items_json = format!(
        r#"[
          {{"id":"{TARGET_IID}","title":"Deploy Token","vault":{{"id":"{TARGET_VID}","name":"Private"}},"notesPlain":"TOP-SECRET-NEVER-LOGGED"}},
          {{"id":"{TARGET_IID2}","title":"Dup Key","vault":{{"id":"{TARGET_VID}","name":"Private"}}}},
          {{"id":"11111111111111111111111111","title":"dup key","vault":{{"id":"zyxwvutsrqponmlkjihgfedcba","name":"Shared"}}}}
        ]"#
    );
    let envs = [
        SIGNED_IN,
        ("FAKE_WHOAMI_OUT", WHOAMI_JSON),
        ("FAKE_ITEM_LIST_OUT", items_json.as_str()),
    ];

    // 1. Exact single match (`op item delete "deploy token" --vault Private`): entry + `--log`
    let out = sb.run(
        &[
            s("--reason"),
            s("delete duplicate deploy token"),
            s("item"),
            s("delete"),
            s("deploy token"),
            s("--vault"),
            s("Private"),
        ],
        &envs,
        b"",
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        sb.call(1),
        [
            "item",
            "list",
            "--vault",
            "Private",
            "--include-archive",
            "--format",
            "json"
        ]
        .map(OsString::from)
        .to_vec()
    );
    assert_eq!(
        sb.call(3),
        vec![OsString::from("signout"), OsString::from("--all")],
        "mandatory signout --all before main item delete"
    );
    assert_eq!(
        sb.call(4),
        ["item", "delete", "deploy token", "--vault", "Private"]
            .map(OsString::from)
            .to_vec()
    );
    assert!(
        !String::from_utf8_lossy(&out.stdout).contains("Deploy Token"),
        "pre-stage JSON never leaks to caller stdout"
    );
    let log = sb.log();
    assert!(
        !log.contains("TOP-SECRET-NEVER-LOGGED"),
        "extra JSON fields are ignored and never logged: {log}"
    );
    let resolves = lines_with(&log, "resolve");
    assert_eq!(resolves.len(), 1, "{log}");
    let r: serde_json::Value = serde_json::from_str(resolves[0]).unwrap();
    assert_eq!(
        (
            &r["result"],
            r["commands"].as_array().map(Vec::len),
            &r["matched"],
            &r["signout"]
        ),
        (
            &serde_json::json!("approved"),
            Some(1),
            &serde_json::json!(1),
            &serde_json::json!("ok")
        ),
        "{r}"
    );
    let log_out = sb.run(&[s("--log")], &[], b"");
    assert_eq!(log_out.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&log_out.stdout).contains("approved (metadata)"),
        "{}",
        String::from_utf8_lossy(&log_out.stdout)
    );

    // 2. `--run` checks `status.ui.target` for single match, 0 matches, and 2 matches (vault-less).
    let mut p1 = sb.payload("desktop", &["item", "get", "deploy token"]);
    p1["facts"]["target"] = serde_json::json!({"kind": "item", "item": "deploy token"});
    assert_eq!(
        sb.run_payload(&p1.to_string(), &envs, b"").status.code(),
        Some(0)
    );
    assert_eq!(
        sb.status()["ui"]["target"]["items"],
        serde_json::json!([{
            "text": format!("Deploy Token · Private ({TARGET_IID})"),
            "linked": true
        }])
    );

    let mut p0 = sb.payload("desktop", &["item", "get", "ghost"]);
    p0["facts"]["target"] = serde_json::json!({"kind": "item", "item": "ghost"});
    assert_eq!(
        sb.run_payload(&p0.to_string(), &envs, b"").status.code(),
        Some(0)
    );
    assert_eq!(
        sb.status()["ui"]["target"]["items"],
        serde_json::json!([{"text": "ghost — not found", "linked": false}])
    );

    let mut p2 = sb.payload("desktop", &["item", "delete", "dup key"]);
    p2["facts"]["target"] = serde_json::json!({"kind": "item", "item": "dup key"});
    assert_eq!(
        sb.run_payload(&p2.to_string(), &envs, b"").status.code(),
        Some(0)
    );
    let st = sb.status();
    assert_eq!(
        st["ui"]["target"]["head"], "Target item (2 matches)",
        "{st}"
    );
    assert_eq!(
        st["ui"]["target"]["items"].as_array().map(Vec::len),
        Some(2),
        "{st}"
    );
    assert_eq!(st["ui"]["target"]["items"][0]["linked"], true, "{st}");
    assert_eq!(st["ui"]["target"]["items"][1]["linked"], true, "{st}");
}

#[test]
fn pre_stage_denial_or_signout_failure_stops_before_running_main_op() {
    let _g = serial();

    // 1. Pre-stage denied: main op item delete NEVER runs.
    let sb = Sandbox::new("resolve-denied");
    let out = sb.run(
        &[
            s("--reason"),
            s("delete named item"),
            s("item"),
            s("delete"),
            s("deploy token"),
            s("--vault"),
            s("Private"),
        ],
        &[
            ("FAKE_RESOLVE_RC", "1"),
            (
                "FAKE_RESOLVE_STDERR",
                "[ERROR] 2027/01/01 12:00:00 authorization prompt dismissed, please try again",
            ),
        ],
        b"",
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        sb.calls(),
        2,
        "only pre-stage item list (1) and unconditional signout --all (2); main item delete never started"
    );
    assert_eq!(
        sb.call(2),
        vec![OsString::from("signout"), OsString::from("--all")]
    );
    let log = sb.log();
    assert!(
        lines_with(&log, "resolve")[0].contains(r#""result":"denied""#),
        "{log}"
    );
    assert!(
        lines_with(&log, "end")[0].contains(r#""result":"denied""#),
        "{log}"
    );

    // 2. Pre-stage `item list` succeeded, but `op signout --all` failed: HARD STOP before main op.exe!
    let sb_sig = Sandbox::new("resolve-signout-fail");
    let out = sb_sig.run(
        &[
            s("--reason"),
            s("delete named item"),
            s("item"),
            s("delete"),
            s("deploy token"),
            s("--vault"),
            s("Private"),
        ],
        &[
            SIGNED_IN,
            ("FAKE_WHOAMI_OUT", WHOAMI_JSON),
            ("FAKE_SIGNOUT_RC", "9"),
        ],
        b"",
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(
        err.contains("could not close the metadata session"),
        "{err}"
    );
    assert_eq!(
        sb_sig.calls(),
        3,
        "item list (1) + whoami (2) + failed signout (3); main item delete NEVER ran!"
    );
    assert!(
        !(1..=sb_sig.calls())
            .any(|n| sb_sig.call(n).get(1).and_then(|a| a.to_str()) == Some("delete")),
        "main delete command was never invoked"
    );
}

#[test]
fn lock_skipped_skips_pre_stage_so_pipe_sender_never_signs_out_receiver() {
    let _g = serial();
    let sb = Sandbox::new("resolve-lock-skipped");
    let mut p = sb.payload(
        "desktop",
        &["item", "get", "deploy token", "--vault", "Private"],
    );
    p["lock"] = "skipped".into();
    p["facts"]["target"] = serde_json::json!({
        "kind": "item",
        "item": "deploy token",
        "vault": "Private"
    });
    let out = sb.run_payload(&p.to_string(), &[SIGNED_IN], b"");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        sb.calls(),
        1,
        "lock=skipped runs neither pre-stage nor signout"
    );
    assert_eq!(
        sb.call(1),
        ["item", "get", "deploy token", "--vault", "Private"]
            .map(OsString::from)
            .to_vec()
    );
    let st = sb.status();
    assert!(st.get("resolve").is_none(), "{st}");
    assert_eq!(st["signout"], "skipped", "{st}");
}

#[test]
fn batch_and_pre_approve_coalesce_pre_stage_attach_per_step_links_and_try_pass_skips_pre_stage() {
    let _g = serial();
    let items_json = format!(
        r#"[
          {{"id":"{TARGET_IID}","title":"First Item","vault":{{"id":"{TARGET_VID}","name":"Private"}}}},
          {{"id":"{TARGET_IID2}","title":"Second Item","vault":{{"id":"{TARGET_VID}","name":"Private"}}}}
        ]"#
    );
    let envs = [
        SIGNED_IN,
        ("FAKE_WHOAMI_OUT", WHOAMI_JSON),
        ("FAKE_ITEM_LIST_OUT", items_json.as_str()),
        ("FAKE_ECHO_ARGS", "1"),
        ("OPREASON_HOLD_SECONDS", "60"),
    ];

    // 1. `--run` batch: 2 steps in `Private` coalesce to 1 `item list --vault Private`, per-step links in `ui.steps`.
    let sb_b = Sandbox::new("batch-links");
    let mut pb = sb_b.payload("desktop", &[]);
    pb["mode"] = "batch".into();
    pb["stdin"] = "null".into();
    pb["facts"] = serde_json::json!({
        "time": "2027-01-01 12:00:00",
        "caller": {"type": "claude", "pid": 4242, "session": "s", "detail": null},
        "herdr": null,
        "place": {"repo": "o/r", "branch": "main", "cwd": "~/src/r"},
        "reason": "rotate items",
        "command": "op item get \"First Item\" --vault Private",
        "notes": []
    });
    pb["calls"] = serde_json::json!([
        {
            "args64": [b64("item"), b64("get"), b64("First Item"), b64("--vault"), b64("Private")],
            "reason": "rotate items",
            "command": "op item get \"First Item\" --vault Private",
            "target": {"kind": "item", "item": "First Item", "vault": "Private"}
        },
        {
            "args64": [b64("item"), b64("delete"), b64("Second Item"), b64("--vault"), b64("Private")],
            "reason": "delete second",
            "own": true,
            "command": "op item delete \"Second Item\" --vault Private",
            "target": {"kind": "item", "item": "Second Item", "vault": "Private"}
        }
    ]);
    assert_eq!(
        sb_b.run_payload(&pb.to_string(), &envs, b"").status.code(),
        Some(0)
    );
    let stb = sb_b.status();
    assert_eq!(
        stb["resolve"]["commands"].as_array().map(Vec::len),
        Some(1),
        "{stb}"
    );
    assert_eq!(stb["resolve"]["matched"], 2, "{stb}");
    assert_eq!(
        stb["ui"]["steps"]["items"][0]["links"],
        serde_json::json!([{
            "text": format!("First Item · Private ({TARGET_IID})"),
            "linked": true
        }]),
        "{stb}"
    );
    assert_eq!(
        stb["ui"]["steps"]["items"][1]["links"],
        serde_json::json!([{
            "text": format!("Second Item · Private ({TARGET_IID2})"),
            "linked": true
        }]),
        "{stb}"
    );

    // 2. `--pre-approve`: declares 2 named steps (1 pre-stage `item list` + `signout --all` before holder starts),
    //    then the second step passes via `try_pass` with ZERO pre-stage calls (does NOT sign out the holder early!).
    let sb_h = Sandbox::new("ahead-links");
    let ahead_file = sb_h.batch_file(
        r#"{
          "reason": "rotate items ahead",
          "calls": [
            {"args": ["item", "get", "First Item", "--vault", "Private"]},
            {"args": ["item", "get", "Second Item", "--vault", "Private"]}
          ]
        }"#,
    );
    let out = sb_h.run(&[s("--pre-approve"), ahead_file.as_os_str()], &envs, b"");
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let calls_after_declare = sb_h.calls();
    // Second call by name: `try_pass` runs BEFORE pre-stage, so zero `item list` runs here!
    let out2 = sb_h.run(
        &[
            s("--reason"),
            s("second step"),
            s("item"),
            s("get"),
            s("Second Item"),
            s("--vault"),
            s("Private"),
        ],
        &envs,
        b"",
    );
    let err2 = String::from_utf8_lossy(&out2.stderr);
    assert_eq!(out2.status.code(), Some(0), "{err2}");
    assert!(
        err2.contains("ran without a window: call 2 of 2 of the pre-approval"),
        "{err2}"
    );
    for n in (calls_after_declare + 1)..=sb_h.calls() {
        assert_ne!(
            sb_h.call(n).get(1).and_then(|a| a.to_str()),
            Some("list"),
            "try_pass never ran a pre-stage item list: {:?}",
            sb_h.call(n)
        );
    }
    assert_eq!(
        lines_with(&sb_h.log(), "resolve").len(),
        1,
        "only the declaring call ran pre-stage"
    );
    sb_h.end_holder();
}

#[test]
fn run_piped_item_edit_skips_target_fallback_and_explicit_account_preserves_default_account() {
    let _g = serial();
    // 1. `--run` with piped JSON on `op item edit <item>` (`stdin: "inherit"`, `facts.target` omitted by WSL)
    //    must NOT re-extract `<item>` or run a pre-stage lookup.
    let sb_p = Sandbox::new("run-piped-item-edit");
    let mut p = sb_p.payload(
        "desktop",
        &["item", "edit", "deploy token", "--vault", "Private"],
    );
    p["stdin"] = "inherit".into();
    let out_p = sb_p.run_payload(&p.to_string(), &[SIGNED_IN], br#"{"title":"Updated"}"#);
    assert_eq!(out_p.status.code(), Some(0));
    assert_eq!(
        sb_p.calls(),
        3,
        "piped item edit runs zero pre-stage queries (main + whoami + signout)"
    );
    let st_p = sb_p.status();
    assert!(st_p.get("resolve").is_none(), "{st_p}");
    assert!(st_p["ui"].get("target").is_none(), "{st_p}");

    // 2. Explicit `--account user@work.example.com` links via learned group `Account` and keeps existing default
    //    account at `account.json`'s `accounts[0]`.
    let sb_a = Sandbox::new("resolve-email-account");
    fs::create_dir_all(sb_a.account_file().parent().unwrap()).unwrap();
    fs::write(sb_a.account_file(), ACCOUNT_JSON).unwrap();
    let default_id = serde_json::from_str::<serde_json::Value>(ACCOUNT_JSON).unwrap()["accounts"]
        [0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let work_account = "ZYXWVUTSRQPONMLKJIHGFEDCBA";
    let work_whoami =
        format!(r#"{{"url":"https://team.1password.eu/","account_uuid":"{work_account}"}}"#);
    let items_json = format!(
        r#"[{{"id":"{TARGET_IID}","title":"deploy token","vault":{{"id":"{TARGET_VID}","name":"Private"}}}}]"#
    );
    let mut p_a = sb_a.payload(
        "desktop",
        &[
            "item",
            "get",
            "deploy token",
            "--vault",
            "Private",
            "--account",
            "user@work.example.com",
        ],
    );
    p_a["facts"]["target"] = serde_json::json!({
        "kind": "item",
        "item": "deploy token",
        "vault": "Private",
        "account": "user@work.example.com"
    });
    let out_a = sb_a.run_payload(
        &p_a.to_string(),
        &[
            ("FAKE_WHOAMI_RC", "0"),
            ("FAKE_WHOAMI_OUT", work_whoami.as_str()),
            ("FAKE_ITEM_LIST_OUT", items_json.as_str()),
        ],
        b"",
    );
    assert_eq!(out_a.status.code(), Some(0));
    let st_a = sb_a.status();
    assert_eq!(st_a["ui"]["target"]["items"][0]["linked"], true, "{st_a}");
    let accounts_raw = fs::read_to_string(sb_a.account_file()).unwrap();
    let accounts_val: serde_json::Value = serde_json::from_str(&accounts_raw).unwrap();
    assert_eq!(
        accounts_val["accounts"][0]["id"].as_str(),
        Some(default_id.as_str()),
        "default account stays at index 0: {accounts_val}"
    );
    assert_eq!(
        accounts_val["accounts"][1]["id"].as_str(),
        Some(work_account),
        "explicit --account is appended after default: {accounts_val}"
    );
}
