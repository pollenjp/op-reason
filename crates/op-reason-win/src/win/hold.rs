//! A pre-approval in `op-reason.exe` (design `2026-12-06-batch-approval-design.md` §4):
//!
//! - the declaring call ([`entry`] for `op-reason --pre-approve <file>`, [`declare`] for both faces) starts the holder,
//!   sends it the first request and relays the first call's output;
//! - a later call ([`try_pass`], both faces) asks a living holder, after taking the lock, whether it is a declared call;
//! - the holder ([`holder`], `op-reason.exe --hold`) keeps the approval: it starts every `op.exe` of the pre-approval,
//!   shows the first call's window and then the window that stays, and signs out when it ends ([`finish`]);
//! - `op-reason --pre-approve end` ([`end`]) asks it to end now.
//!
//! The holder serves a named pipe for the current user only (a DACL, remote clients refused, the first instance), whose
//! random name it keeps in `%LOCALAPPDATA%\op-reason\hold.json` with its process ID and creation time. A request is one
//! JSON line; the answer is one JSON line, then the frames of the call's output and its end ([`hold::Frame`]).

use std::ffi::{OsString, c_void};
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use op_reason_core::args::{self, Kind, Mode, Parsed};
use op_reason_core::batch;
use op_reason_core::contract::{self, BatchCall, Facts};
use op_reason_core::hold::{
    self, Answer, Book, Decision, Ended, Frame, HoldFile, HoldPlan, Request,
};
use op_reason_core::lang::Lang;
use op_reason_core::log::{self, BatchMark, Watch};
use op_reason_core::result::{self, StderrMatch};
use op_reason_core::{base64, messages, refs, stdin, time};
use serde_json::Value;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED};
use windows::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_UNICODE_ENVIRONMENT,
    CreateProcessW, DETACHED_PROCESS, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use super::app::{self, Ctx, EXIT_INTERRUPTED, say};
use super::opexe::{self, Found};
use super::relay::pipe;
use super::{console, holder, mutex, procs, toast, window};
use crate::look::StepState;
use crate::ui::{self, BatchStep, Button, HoldPhase};

/// How long the declaring call waits for the holder's pipe.
const HOLDER_START: Duration = Duration::from_secs(15);
/// How long a later call waits to connect to a living holder.
const CONNECT: Duration = Duration::from_secs(3);
/// A holder whose declaring call never sends its first request ends after this.
const FIRST_WAIT: Duration = Duration::from_secs(30);
/// The holder's main loop: how often it looks at the time, the button and its other threads.
const TICK: Duration = Duration::from_millis(50);

fn env_nonempty(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

/// Who calls, seen from this process (design §4.3): the nearest `claude.exe` ancestor (its PID, its creation time and
/// `CLAUDE_CODE_SESSION_ID`), else the parent (its PID and creation time: the shell or the script).
pub(super) fn who_here() -> String {
    let lineage = procs::lineage(&procs::snapshot());
    let session = env_nonempty("CLAUDE_CODE_SESSION_ID");
    if let Some((pid, _)) = lineage
        .iter()
        .skip(1)
        .find(|(_, name)| name.eq_ignore_ascii_case("claude.exe"))
    {
        return hold::who_claude(*pid, procs::created(*pid).unwrap_or(0), session.as_deref());
    }
    match lineage.get(1) {
        Some((pid, _)) => hold::who_parent(*pid, procs::created(*pid).unwrap_or(0)),
        None => hold::who_parent(0, 0),
    }
}

fn hold_file() -> Option<PathBuf> {
    app::state_dir().map(|d| d.join(hold::HOLD_FILE))
}

fn read_hold_file() -> Option<HoldFile> {
    serde_json::from_str(&fs::read_to_string(hold_file()?).ok()?).ok()
}

/// The holder of `hold.json` still runs: its PID names a process created when it was.
fn alive(h: &HoldFile) -> bool {
    h.created != 0 && procs::created(h.pid) == Some(h.created)
}

/// Connects to the holder's pipe, waiting up to `wait` for it to appear, and checks that `pid` serves it.
fn connect(name: &str, pid: u32, wait: Duration) -> io::Result<File> {
    let deadline = Instant::now() + wait;
    loop {
        match pipe::connect(name) {
            Ok(f) => {
                return match pipe::server_pid(&f) {
                    Some(p) if p == pid => Ok(f),
                    other => Err(io::Error::other(format!(
                        "the pipe is served by another process ({other:?})"
                    ))),
                };
            }
            Err(e) if Instant::now() < deadline => {
                let _ = e;
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e),
        }
    }
}

/// Relays a call's frames to our stdout and stderr; its end.
fn relay_frames(f: &mut File) -> io::Result<Ended> {
    let mut out = io::stdout();
    let err = io::stderr();
    loop {
        match hold::read_frame(f)? {
            Some(Frame::Stdout(d)) => {
                let _ = out.write_all(&d);
                let _ = out.flush();
            }
            Some(Frame::Stderr(d)) => opexe::relay(&mut err.lock(), &d),
            Some(Frame::End(e)) => return Ok(e),
            None => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
        }
    }
}

/// This process's variables with `set` added and `remove` left out, as an environment block (sorted, UTF-16).
fn env_block(set: &[(&str, &str)], remove: &[&str]) -> Vec<u16> {
    let mut vars: std::collections::BTreeMap<String, (OsString, OsString)> = std::env::vars_os()
        .map(|(k, v)| (k.to_string_lossy().to_uppercase(), (k, v)))
        .collect();
    for k in remove {
        vars.remove(&k.to_uppercase());
    }
    for (k, v) in set {
        vars.insert(k.to_uppercase(), ((*k).into(), (*v).into()));
    }
    let mut block = Vec::new();
    for (k, v) in vars.values() {
        block.extend(k.encode_wide());
        block.push(u16::from(b'='));
        block.extend(v.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

/// Starts the holder and returns its process ID. It gets no handle of ours (`bInheritHandles` false): holding a pipe of
/// the caller's (our stdout, our stderr), it would keep the caller waiting for the end of our output until the holder
/// ends. Detached from our console and, where Windows allows it, from our job: it must outlive this call. It starts in
/// our current directory, where the declared calls run.
fn spawn_holder(plan: &HoldPlan) -> io::Result<u32> {
    let exe = std::env::current_exe()?;
    let json =
        op_reason_core::json::to_ascii(&serde_json::to_string(plan).map_err(io::Error::other)?);
    if json.len() > contract::PAYLOAD_MAX {
        return Err(io::Error::other(format!(
            "the calls are too large to hand on ({} characters)",
            json.len()
        )));
    }
    let env = env_block(&[(hold::ENV_HOLD, &json)], &[contract::ENV_PAYLOAD]);
    let start = |flags: PROCESS_CREATION_FLAGS| -> windows::core::Result<PROCESS_INFORMATION> {
        let mut line: Vec<u16> = format!("\"{}\" {}", exe.display(), hold::HOLD_ARG)
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut info = PROCESS_INFORMATION::default();
        // SAFETY: the command line, the environment block and the structures outlive the call.
        unsafe {
            CreateProcessW(
                &HSTRING::from(exe.as_os_str()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                flags | CREATE_UNICODE_ENVIRONMENT,
                Some(env.as_ptr() as *const c_void),
                PCWSTR::null(),
                &startup,
                &mut info,
            )
        }
        .map(|()| info)
    };
    let base = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    let info = match start(base | CREATE_BREAKAWAY_FROM_JOB) {
        Ok(i) => i,
        // our job does not let its processes break away: the holder then ends with it
        Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => {
            start(base).map_err(io::Error::other)?
        }
        Err(e) => return Err(io::Error::other(e)),
    };
    // SAFETY: the handles that CreateProcessW returned, closed once.
    unsafe {
        let _ = CloseHandle(info.hThread);
        let _ = CloseHandle(info.hProcess);
    }
    Ok(info.dwProcessId)
}

/// The declaring call, both faces: starts the holder, asks it to run the first call (its window lists them all) and
/// relays its output. The end of the first call, or why the holder could not be used.
pub(super) fn declare(plan: &HoldPlan) -> Result<(Ended, Answer), String> {
    let pid = spawn_holder(plan).map_err(|e| e.to_string())?;
    let mut f = connect(&plan.pipe, pid, HOLDER_START).map_err(|e| e.to_string())?;
    let req = Request {
        op: "first".into(),
        who: plan.who.clone(),
        cwd: plan.cwd.clone(),
        ..Request::default()
    };
    hold::write_line(&mut f, &req).map_err(|e| e.to_string())?;
    let answer: Answer = hold::read_line(&mut f).map_err(|e| e.to_string())?;
    if !answer.ok {
        return Err(answer.why);
    }
    let ended = relay_frames(&mut f).map_err(|e| e.to_string())?;
    Ok((ended, answer))
}

/// A random name for the holder's pipe.
fn pipe_name() -> String {
    format!(
        "{}{:016x}{:016x}",
        hold::PIPE_PREFIX,
        log::random_u64(),
        log::random_u64() ^ u64::from(std::process::id())
    )
}

/// The holder's plan, from the declaring call.
#[allow(clippy::too_many_arguments)]
pub(super) fn plan_for(
    id: &str,
    who: String,
    cwd: String,
    until: i64,
    lang: Lang,
    op: &Path,
    calls: Vec<BatchCall>,
    facts: Facts,
    log_dir: String,
    caller: Option<log::Caller>,
    session: Option<String>,
) -> HoldPlan {
    HoldPlan {
        id: id.to_owned(),
        pipe: pipe_name(),
        declarer: std::process::id(),
        who,
        cwd,
        until,
        lang: lang.code().to_owned(),
        op: op.display().to_string(),
        calls,
        facts,
        log_dir,
        caller,
        session,
    }
}

/// What a later call learned from the holder.
pub(super) enum Pass {
    /// No holder (none, or one that died: its session was signed out).
    None,
    /// The call ran in the holder, without a window: its end and the holder's answer.
    Ran(Box<(Ended, Answer)>),
    /// It is not a declared call: the holder ended the pre-approval and signed out; the call runs as usual.
    Over,
}

/// A later desktop call, after it took the lock (design §4.2): asks a living holder whether it is a declared call; when
/// it is, relays its output. `stdin`: the call has something on stdin for op (a pass gets `NUL`, so it is not one).
pub(super) fn try_pass(
    op: &Path,
    args: &[OsString],
    who: &str,
    cwd: &str,
    reason: &str,
    command: &str,
    stdin: bool,
) -> Pass {
    let Some(h) = read_hold_file() else {
        return Pass::None;
    };
    if !alive(&h) {
        // The holder died without signing out: close what it left before this call asks for its own approval.
        let _ = opexe::signout_all(op);
        if let Some(f) = hold_file() {
            let _ = fs::remove_file(f);
        }
        return Pass::None;
    }
    let Ok(mut f) = connect(&h.pipe, h.pid, CONNECT) else {
        return Pass::None;
    };
    let req = Request {
        op: if stdin { "pass-stdin" } else { "pass" }.into(),
        who: who.to_owned(),
        cwd: cwd.to_owned(),
        args64: args
            .iter()
            .map(|a| base64::encode(a.to_string_lossy().as_bytes()))
            .collect(),
        reason: reason.to_owned(),
        command: command.to_owned(),
    };
    if hold::write_line(&mut f, &req).is_err() {
        return Pass::None;
    }
    let Ok(answer) = hold::read_line::<Answer>(&mut f) else {
        return Pass::None;
    };
    if !answer.ok {
        return Pass::Over;
    }
    match relay_frames(&mut f) {
        Ok(ended) => Pass::Ran(Box::new((ended, answer))),
        // the holder went away in the middle of the call
        Err(_) => Pass::Ran(Box::new((
            Ended {
                exit: 1,
                why: "error".into(),
                ..Ended::default()
            },
            answer,
        ))),
    }
}

/// Ends a living pre-approval before a call that is not one of its calls (a batch, a new pre-approval): the holder
/// signs out first, as for any other desktop call, so that two approvals never wait at once. The caller holds the lock.
pub(super) fn end_living(op: &Path) {
    if read_hold_file().is_some() {
        let _ = try_pass(op, &[], "", "", "", "", true);
    }
}

/// `op-reason --pre-approve end`. Returns the exit code.
pub(super) fn end(lang: Lang) -> i32 {
    let Some(h) = read_hold_file() else {
        say(&[messages::hold_end(lang, false)]);
        return 0;
    };
    if !alive(&h) {
        if let Found::At(op) = opexe::find() {
            let _ = opexe::signout_all(&op);
        }
        if let Some(f) = hold_file() {
            let _ = fs::remove_file(f);
        }
        say(&[messages::hold_end(lang, true)]);
        return 0;
    }
    let done = connect(&h.pipe, h.pid, CONNECT).and_then(|mut f| {
        hold::write_line(
            &mut f,
            &Request {
                op: "end".into(),
                ..Request::default()
            },
        )?;
        hold::read_line::<Answer>(&mut f)
    });
    match done {
        Ok(a) if a.ended => {
            say(&[messages::hold_end(lang, true)]);
            0
        }
        Ok(a) => {
            say(&[a.why]);
            1
        }
        Err(e) => {
            say(&[messages::hold_cannot_start(lang, &e.to_string())]);
            1
        }
    }
}

/// The result of a call that ran in the holder, as its `end` record says it: `passed` for a later call that exited 0,
/// otherwise as for one call.
pub(super) fn pass_result(ended: &Ended, first: bool) -> &'static str {
    let status = contract::Status {
        started: true,
        stderr_match: ended.stderr_match.clone(),
        ..contract::Status::default()
    };
    match result::classify(Some(&status), ended.exit, Mode::Desktop, b"") {
        "approved" if !first => "passed",
        r => r,
    }
}

/// The entry face: `op-reason --pre-approve <file>`. Returns the exit code.
pub(super) fn entry(lang: Lang, file: OsString) -> i32 {
    let shown = file.to_string_lossy().into_owned();
    let read = if file == "-" {
        super::batch::read_stdin()
    } else {
        super::batch::read_file(Path::new(&file))
    };
    let plan = match read
        .map_err(hold::Problem::Batch)
        .and_then(|t| hold::parse(&t))
    {
        Ok(p) => p,
        Err(problem) => {
            let ctx = Ctx::collect(
                lang,
                &Parsed {
                    have_reason: true,
                    reason: String::new(),
                    op_args: vec![OsString::from("--pre-approve"), file.clone()],
                },
            );
            return ctx.refuse(
                "bad-pre-approval",
                contract::EXIT_USAGE,
                false,
                &messages::hold_problem(lang, &shown, &problem),
            );
        }
    };
    let b = &plan.batch;
    let ctx = Ctx::collect(
        lang,
        &Parsed {
            have_reason: true,
            reason: b.reason_of(0).to_owned(),
            op_args: b.calls[0].args.iter().map(OsString::from).collect(),
        },
    );
    if env_nonempty("OP_SERVICE_ACCOUNT_TOKEN").is_some()
        || (env_nonempty("OP_CONNECT_HOST").is_some() && env_nonempty("OP_CONNECT_TOKEN").is_some())
    {
        return ctx.refuse(
            "bad-pre-approval",
            contract::EXIT_USAGE,
            false,
            &[messages::hold_service(lang)],
        );
    }
    let op = match opexe::find() {
        Found::At(p) => p,
        Found::Missing(tried) => {
            let m = crate::messages::no_op_exe(lang, tried.as_deref().unwrap_or(""));
            return ctx.refuse("no-op-exe", contract::EXIT_MISSING, false, &[m]);
        }
    };
    for c in &b.calls {
        let args: Vec<OsString> = c.args.iter().map(OsString::from).collect();
        let len = crate::cmdline::command_line_len(op.as_os_str(), &opexe::as_os_strs(&args));
        if len > crate::cmdline::MAX_COMMAND_LINE {
            return ctx.refuse(
                "too-long",
                contract::EXIT_USAGE,
                false,
                &crate::messages::too_long(lang, len),
            );
        }
    }
    let who = who_here();
    let wait = env_nonempty("OPREASON_LOCK_WAIT")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(contract::LOCK_WAIT_DEFAULT);
    let on_wait = || {
        if console::stderr_is_console() {
            say(&[messages::lock_waiting(lang, wait)]);
        }
    };
    let (held, lock_field) = match mutex::acquire(
        contract::MUTEX_NAME,
        Duration::from_secs(wait),
        Duration::ZERO,
        on_wait,
        console::interrupted,
    ) {
        Ok(mutex::Acquired::Held(h)) => (Some(h), "held"),
        Ok(mutex::Acquired::TimedOut) => {
            let lines =
                messages::mutex_timeout(lang, &holder::describe(ctx.state_dir.as_deref(), lang));
            return ctx.refuse("lock-timeout", contract::EXIT_LOCK_TIMEOUT, false, &lines);
        }
        Ok(mutex::Acquired::Interrupted) => {
            return ctx.refuse("interrupted", EXIT_INTERRUPTED, false, &[]);
        }
        Err(_) => (None, "failed"),
    };
    // The first call: its records are those of one call, with the pre-approval's mark in its end
    let start = time::now();
    let calls: Vec<BatchCall> = b
        .calls
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let masked = args::mask(&c.args);
            BatchCall {
                args64: c
                    .args
                    .iter()
                    .map(|a| base64::encode(a.as_bytes()))
                    .collect(),
                reason: args::clip(b.reason_of(i), 200, "…"),
                own: c.own.is_some(),
                command: args::clip(&args::display(&masked), 300, "…"),
            }
        })
        .collect();
    let each: Vec<refs::Collected> = b
        .calls
        .iter()
        .map(|c| refs::collect(&c.args, &refs::read_file, None))
        .collect();
    if held.is_some()
        && let Some(dir) = &ctx.state_dir
    {
        holder::write(
            dir,
            &start.hms,
            &messages::caller_short(lang, ctx.is_claude, ""),
            &b.reason,
            &ctx.display,
        );
    }
    let first_refs = each[0].log();
    let append = |line: String| {
        if let Some(dir) = &ctx.state_dir {
            log::append(dir, &line);
        }
    };
    append(log::line(&log::Start {
        v: 1,
        id: &ctx.id,
        event: "start",
        time: &start.iso,
        epoch: start.epoch,
        session: ctx.session.as_deref(),
        mode: Mode::Desktop.as_str(),
        kind: Kind::Desktop.as_str(),
        lock: lock_field,
        caller: &ctx.caller,
        reason: &args::clip(&ctx.reason, 500, "…"),
        args: &ctx.masked,
        refs: first_refs.as_ref(),
        batch: None,
    }));
    let facts = Facts {
        time: start.ymd_hms.clone(),
        caller: ctx.facts_caller.clone(),
        herdr: None,
        place: ctx.place.clone(),
        reason: args::clip(&b.reason, 200, "…"),
        command: args::clip(&ctx.display, 300, "…"),
        notes: Vec::new(),
        refs: batch::merge_refs(&each).facts(),
    };
    let until = start.epoch + hold::seconds(plan.minutes, &|k| std::env::var(k).ok());
    let hold_plan = plan_for(
        &ctx.id,
        who,
        ctx.place.cwd.clone(),
        until,
        lang,
        &op,
        calls,
        facts,
        ctx.state_dir
            .as_ref()
            .map(|d| d.display().to_string())
            .unwrap_or_default(),
        Some(ctx.caller.clone()),
        ctx.session.clone(),
    );
    end_living(&op);
    let outcome = declare(&hold_plan);
    let now = time::now();
    let (code, result, ended) = match &outcome {
        Ok((ended, _)) => (ended.exit, pass_result(ended, true), Some(ended)),
        Err(e) => {
            say(&[messages::hold_cannot_start(lang, e)]);
            (1, "launcher-failed", None)
        }
    };
    let mark = BatchMark {
        id: ctx.id.clone(),
        n: 1,
        of: b.calls.len(),
        reason: args::clip(&b.reason, 500, "…"),
    };
    let signout = ended.map(|e| {
        if e.held {
            "held".to_owned()
        } else {
            e.signout.clone()
        }
    });
    append(log::line(&log::End {
        v: 1,
        id: &ctx.id,
        event: "end",
        time: &now.iso,
        epoch: now.epoch,
        session: ctx.session.as_deref(),
        result,
        exit: code,
        seconds: (now.epoch - start.epoch).max(0),
        window: ended.map(|e| Value::from(e.window.clone())),
        toast: None,
        others: None,
        signout: signout.map(Value::from),
        watch: Watch {
            start: None,
            end: None,
        },
        runner: None,
        fallback: None,
        hold: ended.is_some().then_some(&mark),
    }));
    if let Some(e) = ended {
        if e.held {
            let masked: Vec<Vec<String>> = b.calls.iter().map(|c| args::mask(&c.args)).collect();
            append(log::line(&log::PreApproval {
                v: 1,
                id: &ctx.id,
                event: "pre-approval",
                time: &now.iso,
                epoch: now.epoch,
                what: "start",
                session: ctx.session.as_deref(),
                caller: Some(&ctx.caller),
                reason: Some(&mark.reason),
                calls: Some(&masked),
                until: e.until,
                why: None,
                left: Some(e.left),
                signout: None,
            }));
            say(&[messages::held(lang, b.calls.len(), &time::at(e.until).hms)]);
        } else {
            say(&[messages::not_held(lang, &e.why)]);
        }
    }
    if held.is_some()
        && let Some(dir) = &ctx.state_dir
    {
        holder::remove(dir);
    }
    drop(held);
    code
}

// ---- The holder (`op-reason.exe --hold`)

/// What the holder's main thread is told to show.
enum Ui {
    /// The first call runs: its window lists them all.
    Ask,
    /// The first call ended: whether the pre-approval goes on (the window that stays).
    Asked {
        held: bool,
    },
    /// A later call starts / ended (whether it exited 0).
    Running(usize),
    Ran(usize, bool),
}

/// The holder's state, shared by its threads.
struct State {
    book: Book,
    first_done: bool,
    /// A call runs in the holder now.
    busy: bool,
    /// An end asked for while a call ran: the call's thread ends it after the call.
    end_asked: Option<String>,
    /// Why it ended (set once): nothing more runs.
    ended: Option<String>,
    /// The sign-out is done (the main thread may close the windows and exit).
    finished: bool,
    /// The first call's window: `shown`, or why not (empty until the main thread has shown it).
    window: String,
    /// Connections being served: the holder exits only when none is left (each may still write its last frame).
    active: usize,
    /// When the holder started (the first request must come within [`FIRST_WAIT`]).
    born: Instant,
}

struct Shared {
    plan: HoldPlan,
    op: PathBuf,
    calls: Vec<Vec<OsString>>,
    state: Mutex<State>,
    tx: Mutex<Sender<Ui>>,
}

impl Shared {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send(&self, ui: Ui) {
        let _ = self.tx.lock().unwrap_or_else(|e| e.into_inner()).send(ui);
    }
}

/// Ends the pre-approval once (design §4.1): marks it ended, signs out (taking the lock first when no call holds it, so
/// that no other call loses its session in the middle), writes the record of the end and removes `hold.json`. Returns
/// the `signout` field; empty when it had ended already.
fn finish(sh: &Shared, why: &str, take_lock: bool) -> String {
    let left = {
        let mut st = sh.state();
        if st.ended.is_some() {
            return String::new();
        }
        st.ended = Some(why.to_owned());
        st.book.left()
    };
    let lock = take_lock
        .then(|| {
            mutex::acquire(
                contract::MUTEX_NAME,
                Duration::from_secs(contract::LOCK_WAIT_DEFAULT),
                Duration::ZERO,
                || {},
                || false,
            )
        })
        .and_then(Result::ok);
    let (signout, _) = opexe::close_session(&sh.op);
    drop(lock);
    let now = time::now();
    if !sh.plan.log_dir.is_empty() {
        log::append(
            Path::new(&sh.plan.log_dir),
            &log::line(&log::PreApproval {
                v: 1,
                id: &sh.plan.id,
                event: "pre-approval",
                time: &now.iso,
                epoch: now.epoch,
                what: "end",
                session: sh.plan.session.as_deref(),
                caller: None,
                reason: None,
                calls: None,
                until: sh.plan.until,
                why: Some(why),
                left: Some(left),
                signout: Some(&signout),
            }),
        );
    }
    if let (Some(f), Some(h)) = (hold_file(), read_hold_file())
        && h.pid == std::process::id()
    {
        let _ = fs::remove_file(f);
    }
    sh.state().finished = true;
    signout
}

/// Writes `hold.json` (through a temporary file): this process, its creation time, its pipe, the id and the end.
fn write_hold_file(sh: &Shared) -> io::Result<()> {
    let dir = app::state_dir().ok_or_else(|| io::Error::other("no LOCALAPPDATA"))?;
    log::ensure_dir(&dir)?;
    let pid = std::process::id();
    let file = HoldFile {
        pid,
        created: procs::created(pid).unwrap_or(0),
        pipe: sh.plan.pipe.clone(),
        id: sh.plan.id.clone(),
        until: sh.plan.until,
    };
    let json = serde_json::to_string(&file).map_err(io::Error::other)?;
    let tmp = dir.join(format!("{}.{pid}", hold::HOLD_FILE));
    fs::write(&tmp, json)?;
    fs::rename(&tmp, dir.join(hold::HOLD_FILE)).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// What running a call in the holder gave.
struct CallRun {
    exit: i32,
    stderr_match: Option<String>,
    start: i64,
    end: i64,
    /// The call went away (its pipe broke): op.exe was stopped.
    gone: bool,
}

/// Runs call `i` with `NUL` as stdin, sending its stdout and stderr to the call as frames.
fn run_call(sh: &Shared, i: usize, f: &File) -> CallRun {
    let start = time::epoch_now();
    let mut captured = match opexe::start_captured(&sh.op, &sh.calls[i], opexe::Env::AsIs) {
        Ok(c) => c,
        Err(e) => {
            let mut w = f;
            let _ = hold::write_frame(
                &mut w,
                &Frame::Stderr(
                    format!("{}could not start op.exe: {e}\n", messages::PREFIX).into_bytes(),
                ),
            );
            return CallRun {
                exit: 1,
                stderr_match: None,
                start,
                end: time::epoch_now(),
                gone: false,
            };
        }
    };
    let writer = Arc::new(Mutex::new(match f.try_clone() {
        Ok(w) => w,
        Err(_) => {
            captured.kill();
            return CallRun {
                exit: 1,
                stderr_match: None,
                start,
                end: time::epoch_now(),
                gone: true,
            };
        }
    }));
    let gone = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let pump = |src: Option<Box<dyn io::Read + Send>>, err: bool| {
        let writer = Arc::clone(&writer);
        let gone = Arc::clone(&gone);
        thread::spawn(move || {
            let mut tail: Vec<u8> = Vec::new();
            let Some(mut src) = src else {
                return tail;
            };
            let mut buf = [0u8; 16 * 1024];
            loop {
                match src.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let chunk = buf[..n].to_vec();
                        if err {
                            tail.extend_from_slice(&chunk);
                            if tail.len() > 64 * 1024 {
                                let cut = tail.len() - 64 * 1024;
                                tail.drain(..cut);
                            }
                        }
                        let frame = if err {
                            Frame::Stderr(chunk)
                        } else {
                            Frame::Stdout(chunk)
                        };
                        let mut w = writer.lock().unwrap_or_else(|e| e.into_inner());
                        if hold::write_frame(&mut *w, &frame).is_err() {
                            gone.store(true, std::sync::atomic::Ordering::SeqCst);
                        }
                    }
                }
            }
            tail
        })
    };
    let out = pump(
        captured
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn io::Read + Send>),
        false,
    );
    let err = pump(
        captured
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn io::Read + Send>),
        true,
    );
    let code = loop {
        if let Ok(Some(st)) = captured.child.try_wait() {
            break st.code().unwrap_or(1);
        }
        if gone.load(std::sync::atomic::Ordering::SeqCst) || pipe::gone(f) {
            captured.kill();
            let _ = captured.child.wait();
            gone.store(true, std::sync::atomic::Ordering::SeqCst);
            break 1;
        }
        thread::sleep(Duration::from_millis(20));
    };
    let is_gone = gone.load(std::sync::atomic::Ordering::SeqCst);
    if !is_gone {
        captured.release();
    }
    let _ = out.join();
    let tail = err.join().unwrap_or_default();
    CallRun {
        exit: code,
        stderr_match: result::scan_stderr(&tail).map(|m| {
            match m {
                StderrMatch::Denied => "denied",
                StderrMatch::Timeout => "timeout",
            }
            .to_owned()
        }),
        start,
        end: time::epoch_now(),
        gone: is_gone,
    }
}

fn reply(f: &mut File, a: &Answer) {
    let _ = hold::write_line(f, a);
}

fn answer_ok(sh: &Shared, i: usize) -> Answer {
    Answer {
        ok: true,
        id: sh.plan.id.clone(),
        n: i + 1,
        of: sh.calls.len(),
        reason: sh.plan.facts.reason.clone(),
        ..Answer::default()
    }
}

fn answer_no(why: &str, ended: bool) -> Answer {
    Answer {
        ok: false,
        why: why.to_owned(),
        ended,
        ..Answer::default()
    }
}

/// The first request: from the declaring process only, once. Runs the first call with the window that lists them all;
/// the pre-approval goes on when the holder then has a session (the person approved).
fn first(sh: &Shared, f: &mut File, client: Option<u32>) {
    {
        let mut st = sh.state();
        if st.first_done || client != Some(sh.plan.declarer) || st.ended.is_some() {
            drop(st);
            reply(f, &answer_no("not the declaring call", false));
            return;
        }
        st.first_done = true;
        st.busy = true;
    }
    reply(f, &answer_ok(sh, 0));
    sh.send(Ui::Ask);
    // op-reason's window comes before op.exe, so that 1Password's prompt never comes without it
    let t0 = Instant::now();
    while sh.state().window.is_empty() && t0.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(10));
    }
    let run = run_call(sh, 0, f);
    let mut held = !run.gone && opexe::signed_in(&sh.op);
    // Later calls find the holder through hold.json: without it nothing could pass, so the pre-approval does not start
    let mut why_not = None;
    if held && let Err(e) = write_hold_file(sh) {
        held = false;
        why_not = Some(format!("error: cannot write hold.json ({e})"));
    }
    let window = sh.state().window.clone();
    let mut ended = Ended {
        exit: run.exit,
        stderr_match: run.stderr_match.clone(),
        start: run.start,
        end: run.end,
        until: sh.plan.until,
        window,
        ..Ended::default()
    };
    if held {
        let left = {
            let mut st = sh.state();
            st.book.take(0);
            st.busy = false;
            st.book.left()
        };
        sh.send(Ui::Asked { held: true });
        ended.held = true;
        ended.left = left;
        ended.signout = "held".into();
    } else {
        sh.state().busy = false;
        sh.send(Ui::Asked { held: false });
        let why = if run.gone {
            "caller-gone".to_owned()
        } else if let Some(w) = why_not {
            w
        } else {
            match run.stderr_match.as_deref() {
                Some(m) => m.to_owned(),
                None => "no-session".to_owned(),
            }
        };
        // the declaring call holds the lock
        ended.signout = finish(sh, &why, false);
        ended.why = why;
        ended.left = sh.state().book.left();
    }
    let _ = hold::write_frame(f, &Frame::End(ended));
}

/// A later call: the same call from the same caller in the same place passes once; anything else ends the
/// pre-approval (that call's own sign-out would close the session anyway). The caller holds the lock.
fn pass(sh: &Shared, f: &mut File, req: &Request) {
    let args: Vec<String> = req
        .args64
        .iter()
        .map(|a| {
            base64::decode(a)
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default()
        })
        .collect();
    let decision = {
        let st = sh.state();
        if st.ended.is_some() {
            drop(st);
            reply(f, &answer_no("ended", true));
            return;
        }
        if req.op == "pass-stdin" {
            // a pass gets NUL: a call with something on stdin for op is not a declared one
            Decision::NotDeclared
        } else {
            st.book.decide(&req.who, &req.cwd, &args, time::epoch_now())
        }
    };
    let i = match decision {
        Decision::Pass(i) => i,
        other => {
            finish(sh, other.why(), false);
            reply(f, &answer_no(other.why(), true));
            return;
        }
    };
    // The session must still be there: otherwise op.exe would bring 1Password's prompt without op-reason's window
    if !opexe::signed_in(&sh.op) {
        finish(sh, "no-session", false);
        reply(f, &answer_no("no-session", true));
        return;
    }
    {
        let mut st = sh.state();
        // taken before it runs: once only, even when it fails
        st.book.take(i);
        st.busy = true;
    }
    reply(f, &answer_ok(sh, i));
    sh.send(Ui::Running(i));
    let run = run_call(sh, i, f);
    sh.send(Ui::Ran(i, run.exit == 0));
    let (left, asked) = {
        let mut st = sh.state();
        st.busy = false;
        (st.book.left(), st.end_asked.take())
    };
    let mut ended = Ended {
        exit: run.exit,
        stderr_match: run.stderr_match.clone(),
        start: run.start,
        end: run.end,
        until: sh.plan.until,
        left,
        window: "skipped".into(),
        ..Ended::default()
    };
    let why = if run.gone {
        Some("caller-gone".to_owned())
    } else if left == 0 {
        Some("used-up".to_owned())
    } else {
        asked
    };
    match why {
        Some(why) => {
            ended.signout = finish(sh, &why, false);
            ended.why = why;
        }
        None => {
            ended.held = true;
            ended.signout = "held".into();
        }
    }
    let _ = hold::write_frame(f, &Frame::End(ended));
}

/// `end`: ends it now (after the call that runs, if one does).
fn end_now(sh: &Shared, f: &mut File) {
    let busy = {
        let mut st = sh.state();
        if st.busy {
            st.end_asked = Some("ended".into());
        }
        st.busy
    };
    if busy {
        let t0 = Instant::now();
        while !sh.state().finished && t0.elapsed() < Duration::from_secs(600) {
            thread::sleep(TICK);
        }
    } else {
        finish(sh, "ended", true);
    }
    reply(
        f,
        &Answer {
            ok: true,
            ended: true,
            ..Answer::default()
        },
    );
}

/// Counts a connection being served while it lives.
struct Active<'a>(&'a Shared);

impl<'a> Active<'a> {
    fn new(sh: &'a Shared) -> Self {
        sh.state().active += 1;
        Active(sh)
    }
}

impl Drop for Active<'_> {
    fn drop(&mut self) {
        let mut st = self.0.state();
        st.active = st.active.saturating_sub(1);
    }
}

/// Serves one connection.
fn serve_one(sh: &Shared, mut f: File, client: Option<u32>) {
    let _active = Active::new(sh);
    let Ok(req) = hold::read_line::<Request>(&mut f) else {
        return;
    };
    match req.op.as_str() {
        "first" => first(sh, &mut f, client),
        "pass" | "pass-stdin" => pass(sh, &mut f, &req),
        "end" => end_now(sh, &mut f),
        _ => reply(&mut f, &answer_no("unknown request", false)),
    }
}

/// Accepts connections, each served on a thread of its own (the next instance waits before the client is served).
fn serve(sh: Arc<Shared>, mut server: pipe::Server) {
    loop {
        if server.accept().is_err() {
            if sh.state().ended.is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
            continue;
        }
        let client = server.client_pid();
        let file = server.into_file();
        let next = pipe::Server::create(&sh.plan.pipe, false);
        let one = Arc::clone(&sh);
        thread::spawn(move || serve_one(&one, file, client));
        match next {
            Ok(n) => server = n,
            Err(_) => return,
        }
    }
}

/// The texts of the holder's windows.
fn texts(sh: &Shared, states: &[StepState], phase: &HoldPhase) -> ui::Both {
    let steps: Vec<BatchStep> = sh
        .plan
        .calls
        .iter()
        .zip(&sh.calls)
        .map(|(c, args)| {
            let text: Vec<String> = args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            BatchStep {
                reason: c.own.then(|| c.reason.clone()),
                command: c.command.clone(),
                effect: batch::effect(&text),
            }
        })
        .collect();
    let account = app::account_for(&sh.plan.facts);
    ui::Both {
        en: ui::build_hold(
            &sh.plan.facts,
            &steps,
            states,
            Lang::En,
            account.as_deref(),
            phase,
        ),
        ja: ui::build_hold(
            &sh.plan.facts,
            &steps,
            states,
            Lang::Ja,
            account.as_deref(),
            phase,
        ),
    }
}

/// The holder's main thread: its windows, the time, the button, the end.
fn main_loop(sh: &Arc<Shared>, rx: Receiver<Ui>, lang: Lang) {
    let n = sh.calls.len();
    let until_hms = time::at(sh.plan.until).hms;
    let left_secs = (sh.plan.until - time::epoch_now()).max(0) as u64;
    let deadline = Instant::now() + Duration::from_secs(left_secs);
    let total = Duration::from_secs(left_secs.max(1));
    let mut states = vec![StepState::Waiting; n];
    let mut ask: Option<window::Window> = None;
    let mut ask_toast: Option<toast::Pending> = None;
    let mut stay: Option<window::Window> = None;
    let mut stay_toast: Option<toast::Pending> = None;
    let mut asked_end = false;
    let mut finished_at: Option<Instant> = None;
    loop {
        window::pump();
        while let Ok(m) = rx.try_recv() {
            match m {
                Ui::Ask => {
                    states[0] = StepState::Running;
                    let t = texts(
                        sh,
                        &states,
                        &HoldPhase::Ask {
                            until: until_hms.clone(),
                        },
                    );
                    let (w, shown) = app::show_window(&t, lang, false);
                    sh.state().window = if shown.is_empty() {
                        "failed".to_owned()
                    } else {
                        shown
                    };
                    ask_toast = Some(toast::start_for_window(t.get(lang).toast.clone()));
                    ask = w;
                }
                Ui::Asked { held } => {
                    app::close_window(ask.take(), &mut ask_toast);
                    if held {
                        states[0] = StepState::Done;
                        let left = sh.state().book.left();
                        let t = texts(
                            sh,
                            &states,
                            &HoldPhase::Held {
                                until: until_hms.clone(),
                                left,
                            },
                        );
                        let (w, _) = app::show_window(&t, lang, false);
                        if let Some(w) = w.as_ref() {
                            w.set_deadline(deadline, total);
                        }
                        stay_toast = Some(toast::start_for_window(t.get(lang).toast.clone()));
                        stay = w;
                    }
                }
                Ui::Running(i) => {
                    states[i] = StepState::Running;
                    refresh(sh, &stay, &states, &until_hms);
                }
                Ui::Ran(i, ok) => {
                    states[i] = if ok {
                        StepState::Done
                    } else {
                        StepState::Failed
                    };
                    refresh(sh, &stay, &states, &until_hms);
                }
            }
        }
        let (ended, finished, busy, first_done, born, active) = {
            let st = sh.state();
            (
                st.ended.is_some(),
                st.finished,
                st.busy,
                st.first_done,
                st.born,
                st.active,
            )
        };
        if finished {
            // every connection has written its last frame (or ten seconds went by)
            let since = *finished_at.get_or_insert_with(Instant::now);
            if active == 0 || since.elapsed() >= Duration::from_secs(10) {
                break;
            }
        }
        if !ended && !asked_end {
            let why = if !first_done && born.elapsed() >= FIRST_WAIT {
                Some("caller-gone")
            } else if first_done && Instant::now() >= deadline && !busy {
                Some("expired")
            } else if let Some(w) = stay.as_ref() {
                if w.answer() == Some(Button::Deny) || !w.is_open() {
                    Some("ended")
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(why) = why {
                asked_end = true;
                if busy {
                    sh.state().end_asked = Some(why.to_owned());
                } else {
                    // on a thread of its own, so that the window keeps being served while the lock is waited for
                    let one = Arc::clone(sh);
                    thread::spawn(move || {
                        finish(&one, why, true);
                    });
                }
            }
        }
        thread::sleep(TICK);
    }
    app::close_window(ask.take(), &mut ask_toast);
    app::close_window(stay.take(), &mut stay_toast);
}

/// The window that stays, with the calls' states and the calls left.
fn refresh(sh: &Shared, stay: &Option<window::Window>, states: &[StepState], until: &str) {
    if let Some(w) = stay.as_ref() {
        let left = sh.state().book.left();
        w.set_texts(&texts(
            sh,
            states,
            &HoldPhase::Held {
                until: until.to_owned(),
                left,
            },
        ));
    }
}

/// The holder's face: `op-reason.exe --hold`, with its plan in `OPREASON_HOLD`. Returns the exit code.
pub fn holder() -> i32 {
    let raw = std::env::var(hold::ENV_HOLD).unwrap_or_default();
    let Ok(plan) = serde_json::from_str::<HoldPlan>(&raw) else {
        say(&["OPREASON_HOLD is not a holder's plan: op-reason.exe --hold is started by op-reason itself".to_owned()]);
        return contract::EXIT_USAGE;
    };
    if !plan.pipe.starts_with(hold::PIPE_PREFIX) || plan.calls.is_empty() {
        return contract::EXIT_USAGE;
    }
    // The first instance: nobody else can serve this name
    let Ok(server) = pipe::Server::create(&plan.pipe, true) else {
        return 1;
    };
    let lang = app::chosen().unwrap_or_else(|| Lang::from_code(&plan.lang));
    let calls: Vec<Vec<OsString>> = plan
        .calls
        .iter()
        .map(|c| {
            c.args64
                .iter()
                .map(|a| {
                    OsString::from(
                        base64::decode(a)
                            .map(|b| String::from_utf8_lossy(&b).into_owned())
                            .unwrap_or_default(),
                    )
                })
                .collect()
        })
        .collect();
    let book = Book::new(
        calls
            .iter()
            .map(|c| c.iter().map(|a| a.to_string_lossy().into_owned()).collect())
            .collect(),
        plan.who.clone(),
        plan.cwd.clone(),
        plan.until,
    );
    let (tx, rx) = mpsc::channel();
    let sh = Arc::new(Shared {
        op: PathBuf::from(&plan.op),
        plan,
        calls,
        state: Mutex::new(State {
            book,
            first_done: false,
            busy: false,
            end_asked: None,
            ended: None,
            finished: false,
            window: String::new(),
            active: 0,
            born: Instant::now(),
        }),
        tx: Mutex::new(tx),
    });
    {
        let sh = Arc::clone(&sh);
        thread::spawn(move || serve(sh, server));
    }
    main_loop(&sh, rx, lang);
    0
}

/// The `stdin` flag of a later call: it has something on stdin for op (a template that op would read), which a pass
/// would not give it.
pub(super) fn has_stdin(op_args: &[String], input_given: bool) -> bool {
    input_given && (stdin::reads_item_template(op_args) || refs::plan(op_args).stdin)
}
