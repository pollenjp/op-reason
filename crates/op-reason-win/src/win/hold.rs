//! A pre-approval in `op-reason.exe` (design `2026-12-06-batch-approval-design.md` §4):
//!
//! - the declaring call ([`entry`] for `op-reason --pre-approve <file>`, [`declare`] for both faces) starts the holder,
//!   sends it the first request and relays the first call's output;
//! - a later call ([`try_pass`], both faces) asks a living holder, after taking the lock, whether it is a declared call;
//! - the holder ([`holder`], `op-reason.exe --hold`) keeps the approval: it starts every `op.exe` of the pre-approval,
//!   shows the first call's window and then the window that stays, and signs out when it ends ([`finish`]). Its process
//!   is created with rights that keep other processes from using the approval through it ([`HOLDER_RIGHTS`]);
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
use op_reason_core::{base64, messages, refs, targets, time};
use serde_json::Value;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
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
use crate::resolve::CallInput;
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

/// Relays a call's frames to our stdout and stderr; its end. Only what has come is read, so that Ctrl+C is seen while
/// op.exe runs: it stops relaying (`Interrupted`), and the holder, seeing the call go away, stops op.exe.
fn relay_frames(f: &mut File) -> io::Result<Ended> {
    let mut out = io::stdout();
    let err = io::stderr();
    loop {
        loop {
            match pipe::available(f) {
                Ok(0) if console::interrupted() => {
                    return Err(io::Error::from(io::ErrorKind::Interrupted));
                }
                Ok(0) => thread::sleep(Duration::from_millis(10)),
                Ok(_) => break,
                Err(e) => return Err(e),
            }
        }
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

/// The rights that anyone but SYSTEM has on the holder's process (design §4.6): end it, query it, read its memory, wait
/// for it, read its security (`PROCESS_TERMINATE`, `PROCESS_VM_READ`, `PROCESS_QUERY_INFORMATION`,
/// `PROCESS_QUERY_LIMITED_INFORMATION`, `SYNCHRONIZE`, `READ_CONTROL`). Not: start a process as its child (1Password
/// would take that process's `op.exe` for one of the holder's), create a thread in it, write its memory, duplicate its
/// handles, change its security.
const HOLDER_RIGHTS: u32 = 0x0012_1411;

/// The security descriptor of the holder's process, given when it is created (there is no moment with the usual
/// rights): the current user and `OWNER RIGHTS` (so that the owner cannot grant itself more) get [`HOLDER_RIGHTS`],
/// SYSTEM everything.
fn holder_security() -> io::Result<pipe::Security> {
    let sid = pipe::user_sid()?;
    pipe::Security::from_sddl(&format!(
        "D:P(A;;0x{HOLDER_RIGHTS:x};;;{sid})(A;;0x{HOLDER_RIGHTS:x};;;OW)(A;;GA;;;SY)"
    ))
}

/// Starts the holder and returns its process ID. It gets no handle of ours (`bInheritHandles` false): holding a pipe of
/// the caller's (our stdout, our stderr), it would keep the caller waiting for the end of our output until the holder
/// ends. Detached from our console and, where Windows allows it, from our job: it must outlive this call. It starts in
/// our current directory, where the declared calls run, with the rights of [`holder_security`].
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
    let security = holder_security()?;
    let attrs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: security.0.0,
        bInheritHandle: false.into(),
    };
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
        // SAFETY: the command line, the environment block, the security descriptor and the structures outlive the call.
        unsafe {
            CreateProcessW(
                &HSTRING::from(exe.as_os_str()),
                Some(PWSTR(line.as_mut_ptr())),
                Some(&attrs),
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
    let ended = relay_frames(&mut f).map_err(|e| {
        if e.kind() == io::ErrorKind::Interrupted {
            INTERRUPTED.to_owned()
        } else {
            e.to_string()
        }
    })?;
    Ok((ended, answer))
}

/// What [`declare`] returns, and the `why` of a pass, when Ctrl+C stopped the call.
pub(super) const INTERRUPTED: &str = "interrupted";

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
        steps: Vec::new(),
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
        // The holder died without signing out: close what it left before this call asks for its own approval (hold.json
        // stays when that fails, so that the next call tries again)
        if opexe::signout_all(op) == "ok"
            && let Some(f) = hold_file()
        {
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
        // Ctrl+C: the holder stops op.exe when the call goes away, and signs out when it gets the lock
        Err(e) if e.kind() == io::ErrorKind::Interrupted => Pass::Ran(Box::new((
            Ended {
                exit: EXIT_INTERRUPTED,
                why: INTERRUPTED.into(),
                signout: "skipped".into(),
                ..Ended::default()
            },
            answer,
        ))),
        // the holder went away in the middle of the call: whether it signed out is not known (the next call signs out
        // what a holder left)
        Err(_) => Pass::Ran(Box::new((
            Ended {
                exit: 1,
                why: "error".into(),
                signout: "failed: the holder went away".into(),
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
        // its holder died without signing out: sign out what it left
        let signout = match opexe::find() {
            Found::At(op) => opexe::signout_all(&op),
            Found::Missing(_) => "failed: op.exe not found".to_owned(),
        };
        if signout != "ok" {
            say(&[messages::hold_end_unsigned(lang, &signout)]);
            return 1;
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
        Ok(a) if a.ended && a.why == "ok" => {
            say(&[messages::hold_end(lang, true)]);
            0
        }
        Ok(a) if a.ended => {
            say(&[messages::hold_end_unsigned(lang, &a.why)]);
            1
        }
        Ok(a) => {
            say(&[messages::hold_unreachable(lang, &a.why)]);
            1
        }
        Err(e) => {
            say(&[messages::hold_unreachable(lang, &e.to_string())]);
            1
        }
    }
}

/// The result of a call that ran in the holder, as its `end` record says it: `passed` for a later call that exited 0,
/// `interrupted` after Ctrl+C, otherwise as for one call.
pub(super) fn pass_result(ended: &Ended, first: bool) -> &'static str {
    if ended.why == INTERRUPTED {
        return "interrupted";
    }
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
    let each: Vec<refs::Collected> = b
        .calls
        .iter()
        .map(|c| refs::collect(&c.args, &refs::read_file, None))
        .collect();
    let each_targets: Vec<Option<targets::Collected>> = b
        .calls
        .iter()
        .map(|c| targets::collect(&c.args, false))
        .collect();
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
                target: each_targets[i].as_ref().map(targets::Collected::facts),
                refs: each[i].facts(),
            }
        })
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
    let first_target = each_targets[0].as_ref().map(targets::Collected::log);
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
        target: first_target.as_ref(),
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
        target: None,
    };
    let until = start.epoch + hold::seconds(plan.minutes, &|k| std::env::var(k).ok());
    let mut hold_plan = plan_for(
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
    let inputs: Vec<CallInput> = hold_plan
        .calls
        .iter()
        .map(|c| CallInput {
            target: c.target.clone(),
            refs: c.refs.clone(),
        })
        .collect();
    let commands: Vec<String> = hold_plan.calls.iter().map(|c| c.command.clone()).collect();
    match super::resolve::prepare(
        &op,
        &inputs,
        &hold_plan.facts,
        &commands,
        lang,
        opexe::Env::Kind(Kind::Desktop),
        true,
    ) {
        Ok(prepared) => {
            if let Some(rs) = &prepared.status {
                append(super::resolve::log_line(
                    &ctx.id,
                    ctx.session.as_deref(),
                    &ctx.caller,
                    &b.reason,
                    rs,
                ));
            }
            hold_plan.steps = ui::hold_step_links(&prepared.calls);
        }
        Err(stopped) => {
            let stopped = *stopped;
            append(super::resolve::log_line(
                &ctx.id,
                ctx.session.as_deref(),
                &ctx.caller,
                &b.reason,
                &stopped.status,
            ));
            let now = time::now();
            append(log::line(&log::End {
                v: 1,
                id: &ctx.id,
                event: "end",
                time: &now.iso,
                epoch: now.epoch,
                session: ctx.session.as_deref(),
                result: &stopped.status.result,
                exit: stopped.code,
                seconds: (now.epoch - start.epoch).max(0),
                window: Some(Value::from("skipped")),
                toast: Some(Value::from("skipped")),
                others: Some(Value::from(stopped.status.others)),
                signout: Some(Value::from(stopped.status.signout)),
                watch: Watch {
                    start: None,
                    end: None,
                },
                runner: None,
                fallback: None,
                hold: None,
            }));
            if held.is_some()
                && let Some(dir) = &ctx.state_dir
            {
                holder::remove(dir);
            }
            drop(held);
            return stopped.code;
        }
    }
    let outcome = declare(&hold_plan);
    let now = time::now();
    let (code, result, ended) = match &outcome {
        Ok((ended, _)) => (ended.exit, pass_result(ended, true), Some(ended)),
        Err(e) if e == INTERRUPTED => (EXIT_INTERRUPTED, "interrupted", None),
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
        others: ended.map(|e| Value::from(e.others)),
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

/// How long the first call waits for its window before it gives up (no window, no first call).
const WINDOW_WAIT: Duration = Duration::from_secs(10);
/// How long the holder's own end waits for the lock (calls hold it while they run).
const END_LOCK_WAIT: Duration = Duration::from_secs(600);
/// How long a request waits while another call runs in the holder.
const BUSY_WAIT: Duration = Duration::from_secs(600);

/// What the holder's main thread is told to show.
enum Ui {
    /// The first call is about to run: its window lists them all (`others`: other op.exe processes run now).
    Ask {
        others: bool,
    },
    /// Other op.exe processes started while the first call runs: a prompt may be theirs.
    Others,
    /// The first call ended: whether the pre-approval goes on (the window that stays).
    Asked {
        held: bool,
    },
    /// A later call starts / ended (whether it exited 0).
    Running(usize),
    Ran(usize, bool),
}

/// The holder's state, shared by its threads. What decides whether a call passes and what ends the pre-approval is read
/// and changed under one lock of it (design §4.2).
struct State {
    book: Book,
    /// The first request came (from the declaring call).
    first_done: bool,
    /// The first call ended with a session: later calls may pass, until it ends.
    held: bool,
    /// A call runs in the holder now (the first, or a pass).
    busy: bool,
    /// An end asked for while a call ran: the call's thread ends it after the call.
    end_asked: Option<String>,
    /// Why it ended (set once): nothing passes from then on.
    ended: Option<String>,
    /// The record of the end is being written (set once).
    recorded: bool,
    /// The record of the end is written and `hold.json` dealt with: the main thread may close the windows and exit.
    finished: bool,
    /// The first call's window: whether it is up, and the record's field (`shown`, or why not). `None` until the main
    /// thread tried to show it.
    window: Option<(bool, String)>,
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
    /// The sign-out's result, once it ran: it runs once, whoever ends the pre-approval.
    signed: Mutex<Option<String>>,
    tx: Mutex<Sender<Ui>>,
}

impl Shared {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send(&self, ui: Ui) {
        let _ = self.tx.lock().unwrap_or_else(|e| e.into_inner()).send(ui);
    }

    fn signed(&self) -> Option<String> {
        self.signed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// Clears `busy` when a call's thread leaves without doing so (a panic): the holder must not wait for it for ever.
struct Busy<'a> {
    sh: &'a Shared,
    armed: bool,
}

impl<'a> Busy<'a> {
    fn new(sh: &'a Shared) -> Self {
        Busy { sh, armed: true }
    }

    /// `busy` was cleared under the state's lock, with what goes with it.
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.sh.state().busy = false;
        }
    }
}

/// Marks the pre-approval ended: nothing passes from now on. The first reason stays.
fn claim(st: &mut State, why: &str) {
    if st.ended.is_none() {
        st.ended = Some(why.to_owned());
    }
}

/// `signout --all`, once: whoever ends the pre-approval first runs it, the others get its result. Always `--all`,
/// whatever `whoami` would say: a `whoami` that fails or times out must not leave the session open.
fn sign_out_once(sh: &Shared) -> String {
    sh.signed
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(|| opexe::signout_all(&sh.op))
        .clone()
}

/// Ends the pre-approval (design §4.1): marks it ended, signs out once and writes the record of the end once. Returns
/// the `signout` field.
///
/// `locked`: the call that asked holds the op-reason lock and waits for the answer, so the sign-out runs now, before
/// that call goes on (with an approval of its own). Otherwise the lock is taken first, so that the sign-out never closes
/// the session of another call in the middle; when the lock stays taken, the holder does not sign out and leaves
/// `hold.json`, and the next call signs out what it left (§4.2).
fn finish(sh: &Shared, why: &str, locked: bool) -> String {
    claim(&mut sh.state(), why);
    let signout = if locked {
        sign_out_once(sh)
    } else {
        match mutex::acquire(
            contract::MUTEX_NAME,
            END_LOCK_WAIT,
            Duration::ZERO,
            || {},
            || false,
        ) {
            Ok(mutex::Acquired::Held(lock)) => {
                let s = sign_out_once(sh);
                drop(lock);
                s
            }
            Ok(_) => sh
                .signed()
                .unwrap_or_else(|| "failed: the lock stayed taken".to_owned()),
            // no lock at all (as a call runs then): sign out
            Err(_) => sign_out_once(sh),
        }
    };
    complete(sh, &signout);
    signout
}

/// Writes the record of the end once, removes `hold.json` when the sign-out succeeded (otherwise the next call signs out
/// what the holder left), and lets the main thread exit.
fn complete(sh: &Shared, signout: &str) {
    let (why, left) = {
        let mut st = sh.state();
        if st.recorded {
            return;
        }
        st.recorded = true;
        (st.ended.clone().unwrap_or_default(), st.book.left())
    };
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
                why: Some(&why),
                left: Some(left),
                signout: Some(signout),
            }),
        );
    }
    if signout == "ok"
        && let (Some(f), Some(h)) = (hold_file(), read_hold_file())
        && h.pid == std::process::id()
    {
        let _ = fs::remove_file(f);
    }
    sh.state().finished = true;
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
    /// The most other op.exe processes seen while it ran (watched for the first call only).
    others: i64,
}

/// Runs call `i` with `NUL` as stdin, sending its stdout and stderr to the call as frames. `others`: for the first call,
/// the other op.exe processes counted before it; they are watched while it runs, and the window told when there are.
fn run_call(sh: &Shared, i: usize, f: &File, others: Option<i64>) -> CallRun {
    let start = time::epoch_now();
    let failed = |gone: bool| CallRun {
        exit: 1,
        stderr_match: None,
        start,
        end: time::epoch_now(),
        gone,
        others: others.unwrap_or(0),
    };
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
            return failed(false);
        }
    };
    let writer = Arc::new(Mutex::new(match f.try_clone() {
        Ok(w) => w,
        Err(_) => {
            captured.kill();
            return failed(true);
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
    // Other op.exe (the first call only): before op.exe started any was someone else's; now ours is left out
    let image = opexe::image_name(&sh.op);
    let me = std::env::current_exe().ok();
    let skip = [std::process::id(), captured.child.id()];
    let mut seen = others.unwrap_or(0);
    let mut told = seen > 0;
    let mut looked = Instant::now();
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
        if others.is_some() && looked.elapsed() >= Duration::from_millis(500) {
            looked = Instant::now();
            let n = procs::count_named(&image, &skip, me.as_deref()) as i64;
            seen = seen.max(n);
            if n > 0 && !told {
                told = true;
                sh.send(Ui::Others);
            }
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
        others: seen,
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

/// The first request: from the declaring process only, once. Runs the first call with the window that lists them all,
/// and only once that window is up; the pre-approval goes on when the holder then has a session (the person approved)
/// before the end. The declaring call holds the lock and waits for the answer.
fn first(sh: &Shared, f: &mut File, client: Option<u32>) {
    {
        let mut st = sh.state();
        if st.first_done || client != Some(sh.plan.declarer) {
            drop(st);
            reply(f, &answer_no("not the declaring call", false));
            return;
        }
        if let Some(why) = st.ended.clone() {
            // too late: the holder gave up waiting for it
            drop(st);
            reply(f, &answer_no(&why, true));
            return;
        }
        st.first_done = true;
        st.busy = true;
    }
    let mut busy = Busy::new(sh);
    let me = std::env::current_exe().ok();
    let before = procs::count_named(
        &opexe::image_name(&sh.op),
        &[std::process::id()],
        me.as_deref(),
    ) as i64;
    sh.send(Ui::Ask { others: before > 0 });
    // op-reason's window comes before op.exe, so that 1Password's prompt never comes without it: no window, no call
    let t0 = Instant::now();
    let window = loop {
        if let Some(w) = sh.state().window.clone() {
            break w;
        }
        if t0.elapsed() >= WINDOW_WAIT {
            break (false, "failed: not shown in time".to_owned());
        }
        thread::sleep(Duration::from_millis(10));
    };
    if !window.0 {
        let why = format!("error: no window ({})", window.1);
        {
            let mut st = sh.state();
            st.busy = false;
            claim(&mut st, &why);
        }
        busy.disarm();
        sh.send(Ui::Asked { held: false });
        finish(sh, &why, true);
        reply(f, &answer_no(&why, true));
        return;
    }
    reply(f, &answer_ok(sh, 0));
    let run = run_call(sh, 0, f, Some(before));
    // Later calls find the holder through hold.json: without it nothing could pass, so the pre-approval does not start
    let why = if run.gone {
        Some("caller-gone".to_owned())
    } else if time::epoch_now() >= sh.plan.until {
        Some("expired".to_owned())
    } else if !opexe::signed_in(&sh.op) {
        Some(match run.stderr_match.as_deref() {
            Some(m) => m.to_owned(),
            None => "no-session".to_owned(),
        })
    } else if let Err(e) = write_hold_file(sh) {
        Some(format!("error: cannot write hold.json ({e})"))
    } else {
        None
    };
    let (why, left) = {
        let mut st = sh.state();
        st.busy = false;
        // an end asked for while it ran (`--pre-approve end`) stops it now
        let why = why.or_else(|| st.end_asked.take());
        match &why {
            None => {
                st.held = true;
                st.book.take(0);
            }
            Some(w) => claim(&mut st, w),
        }
        (why, st.book.left())
    };
    busy.disarm();
    let mut ended = Ended {
        exit: run.exit,
        stderr_match: run.stderr_match.clone(),
        start: run.start,
        end: run.end,
        until: sh.plan.until,
        left,
        window: window.1,
        others: run.others,
        ..Ended::default()
    };
    match why {
        None => {
            sh.send(Ui::Asked { held: true });
            ended.held = true;
            ended.signout = "held".into();
        }
        Some(why) => {
            sh.send(Ui::Asked { held: false });
            // the declaring call still holds the lock and waits for this frame; one that went away does not
            ended.signout = finish(sh, &why, !run.gone);
            ended.why = why;
        }
    }
    let _ = hold::write_frame(f, &Frame::End(ended));
}

/// What the holder decided about a later call.
enum Verdict {
    /// It passes: call `i`, taken.
    Run(usize),
    /// It ended (now or before): why.
    End(String),
    /// Another call runs in the holder: ask again after it.
    Wait,
}

/// A later call: the same call from the same caller in the same place passes once; anything else ends the
/// pre-approval (that call's own sign-out would close the session anyway). The caller holds the lock and waits for the
/// answer; whether the call passes, and taking it, happen under one lock of the state, so that a call never runs
/// twice and nothing passes once the pre-approval ended.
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
    let t0 = Instant::now();
    let i = loop {
        let verdict = {
            let mut st = sh.state();
            if let Some(why) = &st.ended {
                Verdict::End(why.clone())
            } else if st.busy {
                Verdict::Wait
            } else if !st.held {
                // before the first call: nothing to pass
                claim(&mut st, "not-declared");
                Verdict::End("not-declared".to_owned())
            } else {
                let d = if req.op == "pass-stdin" {
                    // a pass gets NUL: a call with something on stdin for op is not a declared one
                    Decision::NotDeclared
                } else {
                    st.book.decide(&req.who, &req.cwd, &args, time::epoch_now())
                };
                match d {
                    Decision::Pass(i) => {
                        // taken before it runs: once only, even when it fails
                        st.book.take(i);
                        st.busy = true;
                        Verdict::Run(i)
                    }
                    other => {
                        claim(&mut st, other.why());
                        Verdict::End(other.why().to_owned())
                    }
                }
            }
        };
        match verdict {
            Verdict::Run(i) => break i,
            Verdict::End(why) => {
                // the caller holds the lock: the sign-out runs now, before it asks for an approval of its own (also when
                // the holder's own end waits for that lock)
                finish(sh, &why, true);
                reply(f, &answer_no(&why, true));
                return;
            }
            Verdict::Wait if t0.elapsed() < BUSY_WAIT => thread::sleep(TICK),
            Verdict::Wait => {
                reply(f, &answer_no("busy", false));
                return;
            }
        }
    };
    let mut busy = Busy::new(sh);
    // The session must still be there: otherwise op.exe would bring 1Password's prompt without op-reason's window
    if !opexe::signed_in(&sh.op) {
        {
            let mut st = sh.state();
            st.busy = false;
            claim(&mut st, "no-session");
        }
        busy.disarm();
        finish(sh, "no-session", true);
        reply(f, &answer_no("no-session", true));
        return;
    }
    reply(f, &answer_ok(sh, i));
    sh.send(Ui::Running(i));
    let run = run_call(sh, i, f, None);
    sh.send(Ui::Ran(i, run.exit == 0));
    let (left, why) = {
        let mut st = sh.state();
        st.busy = false;
        let left = st.book.left();
        let asked = st.end_asked.take();
        let why = if run.gone {
            Some("caller-gone".to_owned())
        } else if left == 0 {
            Some("used-up".to_owned())
        } else {
            asked
        };
        if let Some(w) = &why {
            claim(&mut st, w);
        }
        (left, why)
    };
    busy.disarm();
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
    match why {
        Some(why) => {
            // the caller still holds the lock and waits for this frame; one that went away does not
            ended.signout = finish(sh, &why, !run.gone);
            ended.why = why;
        }
        None => {
            ended.held = true;
            ended.signout = "held".into();
        }
    }
    let _ = hold::write_frame(f, &Frame::End(ended));
}

/// `end` (`op-reason --pre-approve end`): ends it now, or after the call that runs; answers once it really ended, with
/// the sign-out's result in `why`.
fn end_now(sh: &Shared, f: &mut File) {
    let now = {
        let mut st = sh.state();
        if st.ended.is_some() {
            // ending already: wait for it below
            false
        } else if st.busy {
            if st.end_asked.is_none() {
                st.end_asked = Some("ended".into());
            }
            false
        } else {
            claim(&mut st, "ended");
            true
        }
    };
    if now {
        finish(sh, "ended", false);
    }
    let t0 = Instant::now();
    while !sh.state().finished && t0.elapsed() < BUSY_WAIT + END_LOCK_WAIT {
        thread::sleep(TICK);
    }
    let finished = sh.state().finished;
    reply(
        f,
        &Answer {
            ok: finished,
            ended: finished,
            why: if finished {
                sh.signed().unwrap_or_default()
            } else {
                "a call still runs in the holder".to_owned()
            },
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

/// Accepts connections, each served on a thread of its own, as the SSH relay does: the next instance is created as soon
/// as a client is connected (or the wait failed), so that a client that leaves early never stops the holder accepting,
/// and the name always has an instance of ours.
fn serve(sh: Arc<Shared>, first: pipe::Server) {
    let create = || loop {
        if sh.state().finished {
            return None;
        }
        match pipe::Server::create(&sh.plan.pipe, false) {
            Ok(s) => return Some(s),
            Err(_) => thread::sleep(Duration::from_millis(250)),
        }
    };
    let mut server = first;
    loop {
        let connected = server.accept().is_ok();
        let Some(next) = create() else {
            return;
        };
        if connected {
            let client = server.client_pid();
            let file = server.into_file();
            let one = Arc::clone(&sh);
            // A thread that cannot be started drops the connection; the holder goes on.
            let _ = thread::Builder::new().spawn(move || serve_one(&one, file, client));
        }
        server = next;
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
    if !sh.plan.steps.is_empty() {
        return ui::Both::build_hold_resolved(
            &sh.plan.facts,
            &steps,
            &sh.plan.steps,
            states,
            phase,
        );
    }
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
    let mut finished_at: Option<Instant> = None;
    loop {
        window::pump();
        while let Ok(m) = rx.try_recv() {
            match m {
                Ui::Ask { others } => {
                    states[0] = StepState::Running;
                    let t = texts(
                        sh,
                        &states,
                        &HoldPhase::Ask {
                            until: until_hms.clone(),
                        },
                    );
                    let (w, shown) = app::show_window(&t, lang, others);
                    sh.state().window = Some((w.is_some(), shown));
                    ask_toast = Some(toast::start_for_window(t.get(lang).toast.clone()));
                    ask = w;
                }
                Ui::Others => {
                    if let Some(w) = ask.as_ref() {
                        w.set_others(true);
                    }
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
        let button = stay
            .as_ref()
            .is_some_and(|w| w.answer() == Some(Button::Deny) || !w.is_open());
        // What ends it is decided under the state's lock: while a call runs, that call's thread ends it after the call
        let (finished, active, end) = {
            let mut st = sh.state();
            let why = if st.ended.is_some() {
                None
            } else if !st.first_done && st.born.elapsed() >= FIRST_WAIT {
                Some("caller-gone")
            } else if st.first_done && !st.held && !st.busy {
                // the first call's thread left without saying how it ended (a panic)
                Some("error")
            } else if st.held && Instant::now() >= deadline {
                Some("expired")
            } else if button {
                Some("ended")
            } else {
                None
            };
            let end = match why {
                Some(w) if st.busy => {
                    if st.end_asked.is_none() {
                        st.end_asked = Some(w.to_owned());
                    }
                    None
                }
                Some(w) => {
                    claim(&mut st, w);
                    Some(w)
                }
                None => None,
            };
            (st.finished, st.active, end)
        };
        if let Some(why) = end {
            // on a thread of its own, so that the windows keep being served while the lock is waited for
            let one = Arc::clone(sh);
            thread::spawn(move || {
                finish(&one, why, false);
            });
        }
        if finished {
            // every connection has written its last frame (or ten seconds went by)
            let since = *finished_at.get_or_insert_with(Instant::now);
            if active == 0 || since.elapsed() >= Duration::from_secs(10) {
                break;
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
    let Ok(mut plan) = serde_json::from_str::<HoldPlan>(&raw) else {
        say(&["OPREASON_HOLD is not a holder's plan: op-reason.exe --hold is started by op-reason itself".to_owned()]);
        return contract::EXIT_USAGE;
    };
    if !plan.pipe.starts_with(hold::PIPE_PREFIX) || plan.calls.is_empty() {
        return contract::EXIT_USAGE;
    }
    // never more than ten minutes from now, whatever the plan says
    plan.until = hold::clamp_until(plan.until, time::epoch_now());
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
            held: false,
            busy: false,
            end_asked: None,
            ended: None,
            recorded: false,
            finished: false,
            window: None,
            active: 0,
            born: Instant::now(),
        }),
        signed: Mutex::new(None),
        tx: Mutex::new(tx),
    });
    {
        let sh = Arc::clone(&sh);
        thread::spawn(move || serve(sh, server));
    }
    main_loop(&sh, rx, lang);
    0
}

/// The `stdin` flag of a later call: op would read something from the caller's stdin (an item template, a document,
/// the template of `op inject`) that a pass, with `NUL`, would not give it. `input_given`: the call would hand op.exe
/// its caller's stdin or bytes read from it.
pub(super) fn has_stdin(op_args: &[String], input_given: bool) -> bool {
    input_given && hold::reads_stdin(op_args)
}
