//! A batch from WSL (design `2026-12-06-batch-approval-design.md` §3): read and check the file, take the lock, start
//! `op-reason.exe --run` once for every call (payload mode `batch`), and write each call's records from the status the
//! runner writes after every call. The launcher runs one call at a time, so a batch never falls back to it.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use op_reason_core::args::{self, Kind, Mode, Parsed};
use op_reason_core::batch::{self, Problem, Ran};
use op_reason_core::contract::{
    self, BatchCall, CallStatus, Facts, FactsCaller, Note, Payload, Place, Status,
};
use op_reason_core::lang::Lang;
use op_reason_core::log::{self, BatchMark, Watch};
use op_reason_core::refs::{self, Collected};
use op_reason_core::{base64, messages, place, result, stdin, targets, time};

use crate::launch;
use crate::lock::{self, Holder, Outcome};
use crate::runner::{self, Runner, RunnerPlan};
use crate::wrapper::{self, Call, CleanUp, Progress, say};
use crate::{procfs, signals};

/// One call of the batch, as its records show it.
struct One {
    id: String,
    reason: String,
    own: bool,
    args: Vec<String>,
    masked: Vec<String>,
    display: String,
    refs: Collected,
    target: Option<targets::Collected>,
}

/// Everything the records of the batch share.
struct Ctx {
    call: Call,
    ones: Vec<One>,
    mark_reason: String,
    /// `held` or `skipped` (the lock), for the `start` records.
    lock: &'static str,
}

impl Ctx {
    fn mark(&self, i: usize) -> BatchMark {
        BatchMark {
            id: self.call.id.clone(),
            n: i + 1,
            of: self.ones.len(),
            reason: self.mark_reason.clone(),
        }
    }

    fn refused(&self, i: usize, why: &str) {
        let one = &self.ones[i];
        let now = time::now();
        log::append(
            &self.call.state_dir,
            &log::line(&log::Refused {
                v: 1,
                id: &one.id,
                event: "refused",
                time: &now.iso,
                epoch: now.epoch,
                session: self.call.session.as_deref(),
                why,
                caller: &self.call.caller,
                reason: &args::clip(&one.reason, 500, "…"),
                args: &one.masked,
                batch: Some(&self.mark(i)),
            }),
        );
    }

    /// Refuses every call (nothing ran): a `refused` for each, the lines on stderr, the exit code.
    fn refuse_all(&self, why: &str, code: i32, lines: &[String]) -> i32 {
        for i in 0..self.ones.len() {
            self.refused(i, why);
        }
        say(lines);
        code
    }
}

/// How the batch ended, for its records.
#[derive(Clone, Copy)]
enum Stop {
    /// The runner returned with this exit code.
    Done(i32),
    /// A signal stopped the wrapper (its exit code).
    Signal(i32),
}

/// Reads the file of a batch: a regular file of at most [`batch::FILE_MAX`] bytes, as UTF-8.
pub(crate) fn read_file(path: &Path) -> Result<String, Problem> {
    let meta = fs::metadata(path).map_err(|e| Problem::Unreadable(e.to_string()))?;
    if !meta.is_file() {
        return Err(Problem::Unreadable("not a file".into()));
    }
    if meta.len() > batch::FILE_MAX {
        return Err(Problem::TooBig);
    }
    let bytes = fs::read(path).map_err(|e| Problem::Unreadable(e.to_string()))?;
    String::from_utf8(bytes).map_err(|_| Problem::NotJson("the file is not UTF-8".into()))
}

/// Reads the batch from stdin (`--batch -`), at most [`batch::FILE_MAX`] bytes.
pub(crate) fn read_stdin() -> Result<String, Problem> {
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(batch::FILE_MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Problem::Unreadable(e.to_string()))?;
    if bytes.len() as u64 > batch::FILE_MAX {
        return Err(Problem::TooBig);
    }
    String::from_utf8(bytes).map_err(|_| Problem::NotJson("stdin is not UTF-8".into()))
}

/// Runs `op-reason --batch <file>` and returns the exit code.
pub fn run(lang: Lang, file: Option<OsString>) -> i32 {
    let Some(file) = file else {
        say(&[messages::batch_usage(lang)]);
        return contract::EXIT_USAGE;
    };
    let shown = file.to_string_lossy().into_owned();
    let from_stdin = file == "-";
    let read = if from_stdin {
        read_stdin()
    } else {
        read_file(Path::new(&file))
    };
    let b = match read.and_then(|text| batch::parse(&text)) {
        Ok(b) => b,
        Err(problem) => {
            let call = wrapper::collect(
                lang,
                &Parsed {
                    have_reason: true,
                    reason: String::new(),
                    op_args: vec![OsString::from("--batch"), file.clone()],
                },
            );
            return call.refuse(
                "bad-batch",
                contract::EXIT_USAGE,
                false,
                &messages::batch_problem(lang, &shown, &problem),
            );
        }
    };
    // The caller and the place, collected once; the batch's id is that of this collection
    let call = wrapper::collect(
        lang,
        &Parsed {
            have_reason: true,
            reason: b.reason.clone(),
            op_args: b.calls[0].args.iter().map(OsString::from).collect(),
        },
    );
    let ones = b
        .calls
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let masked = args::mask(&c.args);
            One {
                id: format!("{}-{}", call.id, i + 1),
                reason: b.reason_of(i).to_string(),
                own: c.own.is_some(),
                args: c.args.clone(),
                display: args::display(&masked),
                masked,
                refs: Collected::default(),
                target: None,
            }
        })
        .collect();
    let ctx = Ctx {
        call,
        ones,
        mark_reason: args::clip(&b.reason, 500, "…"),
        lock: "held",
    };
    run_batch(Arc::new(Mutex::new(ctx)), from_stdin)
}

fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

fn run_batch(shared: Arc<Mutex<Ctx>>, from_stdin: bool) -> i32 {
    let mut ctx = shared.lock().unwrap_or_else(|e| e.into_inner());
    let lang = ctx.call.lang;

    // A batch is for the desktop app
    if env_nonempty("OP_SERVICE_ACCOUNT_TOKEN").is_some()
        || (env_nonempty("OP_CONNECT_HOST").is_some() && env_nonempty("OP_CONNECT_TOKEN").is_some())
    {
        return ctx.refuse_all(
            "bad-batch",
            contract::EXIT_USAGE,
            &[messages::batch_service(lang)],
        );
    }
    // Tools: op.exe, op-reason.exe (never the launcher), wslpath
    let op_exe = match env_nonempty("OPREASON_OP_EXE") {
        Some(p) => Some(PathBuf::from(p)),
        None => launch::which("op.exe"),
    };
    let op_exe = match op_exe {
        Some(p) if p.is_file() => p,
        other => {
            let shown = other.map(|p| p.display().to_string()).unwrap_or_default();
            return ctx.refuse_all(
                "no-op-exe",
                contract::EXIT_MISSING,
                &[messages::no_op_exe(lang, &shown)],
            );
        }
    };
    let lookup_env = |k: &str| std::env::var(k).ok();
    let lookup_which = |k: &str| launch::which(k);
    let lookup = runner::Lookup {
        env: &lookup_env,
        which: &lookup_which,
    };
    let choice = runner::Choice::parse(env_nonempty(runner::ENV_RUNNER).as_deref());
    let plan = match lookup.plan(choice) {
        Ok(plan @ RunnerPlan::Exe { .. }) => plan,
        Ok(RunnerPlan::Launcher { .. }) => {
            return ctx.refuse_all(
                "no-exe",
                contract::EXIT_MISSING,
                &[messages::batch_no_exe(lang)],
            );
        }
        Err(missing) => {
            return ctx.refuse_all(
                missing.why(),
                contract::EXIT_MISSING,
                &[
                    wrapper::missing_line(lang, &missing),
                    messages::batch_no_exe(lang),
                ],
            );
        }
    };
    let RunnerPlan::Exe { exe, .. } = &plan else {
        unreachable!("only the exe is left")
    };
    let exe = exe.clone();
    if launch::which("wslpath").is_none() {
        return ctx.refuse_all(
            "no-wslpath",
            contract::EXIT_MISSING,
            &[messages::no_wslpath(lang)],
        );
    }
    // Each call's arguments travel in the payload, a Windows environment variable
    for one in &ctx.ones {
        let os: Vec<OsString> = one.args.iter().map(OsString::from).collect();
        let len = args::args_b64_len(&os);
        if len > args::ARGS_B64_MAX {
            return ctx.refuse_all(
                "too-long",
                contract::EXIT_USAGE,
                &messages::too_long(lang, len),
            );
        }
    }

    // From here a signal writes what the status holds, and the leftovers are removed
    let progress = Arc::new(Mutex::new(Progress::default()));
    {
        let shared = Arc::clone(&shared);
        let progress = Arc::clone(&progress);
        signals::install(move |code| {
            let p = progress.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(pid) = p.child
                && code != 130
            {
                // SAFETY: kill only sends a signal; the pid is our child, not reaped yet.
                unsafe {
                    libc::kill(pid as libc::pid_t, code - 128);
                }
            }
            // The main flow holds the context until the runner starts; try_lock never waits for it
            if !p.ended
                && let Ok(ctx) = shared.try_lock()
            {
                match (p.started_epoch, &p.run_dir) {
                    (Some(epoch), Some(dir)) => {
                        let status = read_status(&dir.join("status.json"));
                        write_records(
                            &ctx,
                            status.as_ref(),
                            epoch,
                            Stop::Signal(code),
                            p.watch_start.as_deref(),
                            None,
                        );
                    }
                    _ => {
                        for i in 0..ctx.ones.len() {
                            ctx.refused(i, "interrupted");
                        }
                    }
                }
            }
            wrapper::clean_up(&ctx_state_dir(&shared), &p);
            std::process::exit(code);
        });
    }
    let state_dir = ctx.call.state_dir.clone();
    let run_dir = state_dir.join("run").join(&ctx.call.id);
    let _ = log::ensure_dir(&state_dir);
    let _ = log::ensure_dir(&run_dir);
    progress.lock().unwrap().run_dir = Some(run_dir.clone());
    // Declared before the clean-up guard so that it is dropped after it: current.json goes before the lock is released
    let mut _lock_file: Option<File> = None;
    let _cleanup = CleanUp {
        state_dir: state_dir.clone(),
        progress: Arc::clone(&progress),
    };

    // stdin is not the calls' (they get NUL); a pipe from another op-reason is read away, so that it cannot wait for
    // the lock this batch holds (design 6.4)
    let mut drained = (!from_stdin && procfs::op_upstream()).then(lock::drain_stdin);
    let wait = wrapper::lock_wait();
    let acquired = lock::acquire(
        &state_dir,
        Duration::from_secs(wait),
        lang,
        &mut drained,
        || {
            if signals::isatty(2) {
                say(&[messages::lock_waiting(lang, wait)]);
            }
        },
    );
    let mut holder_reason = None;
    let mut remaining = wait;
    let lock_mode = match acquired {
        Ok((Outcome::Held(f), left)) => {
            _lock_file = Some(f);
            remaining = left;
            "held"
        }
        Ok((Outcome::Skipped { holder_reason: r }, left)) => {
            holder_reason = Some(r);
            remaining = left;
            "skipped"
        }
        Ok((Outcome::Timeout { holder }, _)) => {
            return ctx.refuse_all(
                "lock-timeout",
                contract::EXIT_LOCK_TIMEOUT,
                &messages::lock_timeout(lang, wait, &holder),
            );
        }
        Err(_) => "held",
    };
    let held = lock_mode == "held";
    ctx.lock = lock_mode;
    wrapper::remove_stale_runs(&state_dir.join("run"), &run_dir);
    let first = ctx.ones[0].display.clone();
    let more = ctx.ones.len() - 1;
    if held {
        let command = if more == 0 {
            first.clone()
        } else {
            format!("{first} (+{more})")
        };
        let holder = Holder {
            time: time::now().hms,
            caller: ctx.call.caller_short(),
            reason: args::clip(&ctx.call.reason, 100, "…"),
            command: args::clip(&command, 100, "…"),
            pid: Some(std::process::id()),
        };
        if holder.write(&state_dir) {
            progress.lock().unwrap().wrote_current = true;
        }
    }

    // Shared approval watchdog
    let runner_plan = plan.clone();
    let watch_start = held.then(|| {
        wrapper::watch_shared(&ctx.call, &op_exe, &runner_plan, &lookup, &run_dir, "start")
    });
    progress.lock().unwrap().watch_start = watch_start.clone();

    // The references and target items every call touches (files relative to the current directory)
    for one in ctx.ones.iter_mut() {
        one.refs = refs::collect(&one.args, &refs::read_file, None);
        one.target = targets::collect(&one.args, false);
    }
    let merged = batch::merge_refs(&ctx.ones.iter().map(|o| o.refs.clone()).collect::<Vec<_>>());
    let start = time::now();
    let mut notes = Vec::new();
    if watch_start.as_deref() == Some("cleared") {
        notes.push(Note {
            kind: "shared-cleared".into(),
            holder_reason: None,
        });
    }
    if let Some(r) = &holder_reason {
        notes.push(Note {
            kind: "lock-skipped".into(),
            holder_reason: Some(args::clip(r, 60, "…")),
        });
    }
    let home = env_nonempty("HOME");
    let facts = Facts {
        time: start.ymd_hms.clone(),
        caller: FactsCaller {
            kind: ctx.call.caller.kind.clone(),
            pid: ctx.call.caller.claude_pid,
            session: ctx.call.session.clone(),
            detail: None,
        },
        herdr: ctx.call.caller.herdr.clone(),
        place: Place {
            repo: ctx.call.caller.repo.clone(),
            branch: ctx.call.caller.branch.clone(),
            cwd: place::tilde(&ctx.call.caller.cwd, home.as_deref()),
        },
        reason: args::clip(&ctx.call.reason, 200, "…"),
        command: args::clip(&first, 300, "…"),
        notes,
        refs: merged.facts(),
        target: None,
    };
    let status_file = run_dir.join("status.json");
    let op_win = launch::wslpath_w(&op_exe);
    let status_win = launch::wslpath_w(&status_file);
    for (linux, windows) in [(&op_exe, &op_win), (&status_file, &status_win)] {
        if windows.is_empty() {
            return ctx.refuse_all(
                "no-wslpath",
                contract::EXIT_MISSING,
                &[messages::wslpath_failed(lang, &linux.display().to_string())],
            );
        }
    }
    let payload = Payload {
        v: contract::CONTRACT_VERSION,
        mode: "batch".to_string(),
        op: Some(op_win),
        args64: Vec::new(),
        status: Some(status_win),
        lang: lang.code().to_string(),
        lock: lock_mode.to_string(),
        lock_wait: remaining.max(1),
        stderr: "scan".to_string(),
        stdin: stdin::NULL.to_string(),
        facts: Some(facts),
        calls: ctx
            .ones
            .iter()
            .map(|o| BatchCall {
                args64: o
                    .args
                    .iter()
                    .map(|a| base64::encode(a.as_bytes()))
                    .collect(),
                reason: args::clip(&o.reason, 200, "…"),
                own: o.own,
                command: args::clip(&o.display, 300, "…"),
                target: o.target.as_ref().map(targets::Collected::facts),
                refs: o.refs.facts(),
            })
            .collect(),
        who: None,
        hold: None,
        notify: None,
    };
    let payload_json = contract::payload_json(&payload);
    if payload_json.len() > contract::PAYLOAD_MAX {
        return ctx.refuse_all(
            "too-long",
            contract::EXIT_USAGE,
            &messages::payload_too_long(lang, payload_json.len()),
        );
    }

    // The runner: the exe only. The context is let go while it runs, so that a signal can write the records.
    {
        let mut p = progress.lock().unwrap();
        p.started_epoch = Some(start.epoch);
        p.runner = Some("exe");
    }
    drop(ctx);
    let runner = Runner::Exe(exe);
    let outcome =
        wrapper::start_runner(&runner, &payload_json, Kind::Desktop, None, true, &progress);
    let ctx = shared.lock().unwrap_or_else(|e| e.into_inner());
    let rc = match outcome {
        Ok((rc, _)) => {
            if wrapper::no_trace(&run_dir, &status_file) {
                say(&[
                    messages::exe_no_status(lang, rc),
                    messages::batch_no_exe(lang),
                ]);
            }
            rc
        }
        Err(e) => {
            say(&[messages::cannot_start(
                lang,
                &runner.program().display().to_string(),
                &e.to_string(),
            )]);
            contract::EXIT_MISSING
        }
    };
    let status = read_status(&status_file);
    wrapper::remember_choice(&state_dir, status.as_ref());
    if let Some(st) = &status
        && !st.started
        && st.error.as_deref() == Some("lock-timeout")
    {
        let holder = st
            .holder_text()
            .unwrap_or_else(|| messages::unknown(lang).to_string());
        say(&messages::mutex_timeout(lang, &holder));
    }
    let watch_end = held
        .then(|| wrapper::watch_shared(&ctx.call, &op_exe, &runner_plan, &lookup, &run_dir, "end"));
    let mut p = progress.lock().unwrap();
    if let Some(ran) = write_records(
        &ctx,
        status.as_ref(),
        start.epoch,
        Stop::Done(rc),
        watch_start.as_deref(),
        watch_end.as_deref(),
    ) {
        say(&[messages::batch_ran(lang, ran)]);
    }
    p.ended = true;
    rc
}

/// The state directory, read without waiting for the context (the signal handler).
fn ctx_state_dir(shared: &Arc<Mutex<Ctx>>) -> PathBuf {
    match shared.try_lock() {
        Ok(ctx) => ctx.call.state_dir.clone(),
        Err(_) => wrapper::state_dir(),
    }
}

fn read_status(path: &Path) -> Option<Status> {
    fs::read_to_string(path)
        .ok()
        .and_then(|t| Status::parse(&t))
}

/// Writes the records of the batch from the runner's status: `start` and `end` for each call that started (at least
/// the first: when the runner started none, its failure is that call's end, as for one call), then `refused` for the
/// rest (`batch-stopped`, or `interrupted` after a signal). Returns what ran, when a call started.
fn write_records(
    ctx: &Ctx,
    status: Option<&Status>,
    start_epoch: i64,
    stop: Stop,
    watch_start: Option<&str>,
    watch_end: Option<&str>,
) -> Option<Ran> {
    if let Some(rs) = status.and_then(|s| s.resolve.as_ref()) {
        wrapper::write_resolve(&ctx.call, rs);
    }
    let calls: Vec<CallStatus> = status
        .and_then(|s| s.calls.clone())
        .unwrap_or_default()
        .into_iter()
        .take_while(|c| c.started)
        .collect();
    if calls.is_empty()
        && status
            .and_then(|s| s.resolve.as_ref())
            .is_some_and(|r| r.exit != 0)
    {
        let why = match stop {
            Stop::Signal(_) => "interrupted",
            Stop::Done(_) => "resolve-stopped",
        };
        for i in 0..ctx.ones.len() {
            ctx.refused(i, why);
        }
        return None;
    }
    let with_end = calls.len().max(1);
    let of = ctx.ones.len();
    for (i, one) in ctx.ones.iter().enumerate() {
        if i >= with_end {
            ctx.refused(
                i,
                match stop {
                    Stop::Signal(_) => "interrupted",
                    Stop::Done(_) => "batch-stopped",
                },
            );
            continue;
        }
        let cs = calls.get(i);
        let s_epoch = cs.and_then(|c| c.start).unwrap_or(start_epoch);
        let s_time = time::at(s_epoch);
        let mark = ctx.mark(i);
        let log_refs = one.refs.log();
        let log_target = one.target.as_ref().map(targets::Collected::log);
        log::append(
            &ctx.call.state_dir,
            &log::line(&log::Start {
                v: 1,
                id: &one.id,
                event: "start",
                time: &s_time.iso,
                epoch: s_epoch,
                session: ctx.call.session.as_deref(),
                mode: Mode::Desktop.as_str(),
                kind: Kind::Desktop.as_str(),
                lock: ctx.lock,
                caller: &ctx.call.caller,
                reason: &args::clip(&one.reason, 500, "…"),
                args: &one.masked,
                refs: log_refs.as_ref(),
                target: log_target.as_ref(),
                batch: Some(&mark),
            }),
        );
        let (result, exit) = match (cs, stop) {
            (Some(c), _) if c.exit.is_some() => (batch::call_result(c), c.exit.unwrap_or(1) as i32),
            (_, Stop::Signal(code)) => ("interrupted", code),
            (Some(_), Stop::Done(rc)) => ("interrupted", rc),
            (None, Stop::Done(rc)) => (result::classify(status, rc, Mode::Desktop, b""), rc),
        };
        let e_epoch = cs
            .and_then(|c| c.end)
            .unwrap_or_else(time::epoch_now)
            .max(s_epoch);
        let e_time = time::at(e_epoch);
        let last = i + 1 == with_end;
        log::append(
            &ctx.call.state_dir,
            &log::line(&log::End {
                v: 1,
                id: &one.id,
                event: "end",
                time: &e_time.iso,
                epoch: e_epoch,
                session: ctx.call.session.as_deref(),
                result,
                exit,
                seconds: e_epoch - s_epoch,
                window: status.and_then(|s| s.window.clone()),
                toast: status.and_then(|s| s.toast.clone()),
                others: status.and_then(|s| s.others.clone()),
                signout: if last {
                    status.and_then(|s| s.signout.clone())
                } else {
                    None
                },
                watch: Watch {
                    start: watch_start,
                    end: watch_end,
                },
                runner: Some("exe"),
                fallback: None,
                hold: None,
            }),
        );
    }
    if calls.is_empty() {
        return None;
    }
    let exits: Vec<Option<i32>> = calls.iter().map(|c| c.exit.map(|e| e as i32)).collect();
    Some(Ran::from_exits(&exits, of))
}
