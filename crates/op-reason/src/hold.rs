//! A pre-approval from WSL (design `2026-12-06-batch-approval-design.md` §4): `op-reason --pre-approve <file>` reads and
//! checks the calls, takes the lock, and starts `op-reason.exe --run` with a payload of mode `pre-approve`. The runner
//! starts the holder, which runs the first call with the window that lists them all and keeps the approval for the
//! others; this executable writes the first call's records and the `pre-approval` record of the start. A later call is
//! an ordinary desktop call whose payload says who calls (`who`); the runner asks the holder.
//!
//! `op-reason --pre-approve end` runs `op-reason.exe --pre-approve end`.

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use op_reason_core::args::{self, Kind, Mode, Parsed, PreApprove};
use op_reason_core::contract::{
    self, BatchCall, Facts, FactsCaller, Note, Payload, PayloadHold, Place, Status,
};
use op_reason_core::hold::{self, Problem};
use op_reason_core::lang::Lang;
use op_reason_core::log::{self, BatchMark};
use op_reason_core::refs;
use op_reason_core::{base64, batch, messages, place, result, stdin, targets, time};

use crate::launch::{self, print_stderr};
use crate::lock::{self, Holder, Outcome};
use crate::runner::{self, Runner, RunnerPlan};
use crate::wrapper::{self, CleanUp, Progress, say};
use crate::{procfs, signals};

/// Who calls (design §4.3): the nearest `claude` ancestor (its PID, its start time and the session), else this
/// executable's parent (its PID and start time: the shell or the script that runs `op`).
pub(crate) fn who(session: Option<&str>) -> String {
    let root = std::env::var("OPREASON_PROC_ROOT")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/proc".to_string());
    let start = std::env::var("OPREASON_PROC_START")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or_else(std::process::id);
    let chain = procfs::chain(Path::new(&root), start);
    if let Some(c) = chain.iter().skip(1).find(|l| l.node.name == "claude") {
        return hold::who_claude(c.pid, c.start, session);
    }
    match chain.get(1) {
        Some(p) => hold::who_parent(p.pid, p.start),
        None => hold::who_parent(0, 0),
    }
}

fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

/// `op-reason --pre-approve …`. Returns the exit code.
pub fn run(lang: Lang, what: PreApprove) -> i32 {
    match what {
        PreApprove::Usage => {
            say(&[messages::pre_approve_usage(lang)]);
            contract::EXIT_USAGE
        }
        PreApprove::End => end(lang),
        PreApprove::File(file) => declare(lang, file),
    }
}

/// `op-reason --pre-approve end`: `op-reason.exe --pre-approve end`, with the terminal's output.
fn end(lang: Lang) -> i32 {
    let env = |k: &str| std::env::var(k).ok();
    let lookup = runner::Lookup {
        env: &env,
        which: &launch::which,
    };
    let Some(exe) = lookup.exe().filter(|p| p.is_file()) else {
        say(&[messages::hold_no_exe(lang)]);
        return contract::EXIT_MISSING;
    };
    match launch::command(&exe)
        .args(["--pre-approve", "end"])
        .env("OPREASON_LANG", lang.code())
        .env("WSLENV", launch::wslenv_plus(&["OPREASON_LANG"]))
        .status()
    {
        Ok(s) => launch::exit_code(s),
        Err(e) => {
            print_stderr(&format!(
                "{}{}\n",
                messages::PREFIX,
                messages::cannot_start(lang, &exe.display().to_string(), &e.to_string())
            ));
            contract::EXIT_MISSING
        }
    }
}

/// One declared call, as its records show it.
struct One {
    reason: String,
    own: bool,
    args: Vec<String>,
    masked: Vec<String>,
    display: String,
}

fn declare(lang: Lang, file: OsString) -> i32 {
    let shown = file.to_string_lossy().into_owned();
    let read = if file == "-" {
        crate::batch::read_stdin()
    } else {
        crate::batch::read_file(Path::new(&file))
    };
    let plan = match read.map_err(Problem::Batch).and_then(|t| hold::parse(&t)) {
        Ok(p) => p,
        Err(problem) => {
            let call = wrapper::collect(
                lang,
                &Parsed {
                    have_reason: true,
                    reason: String::new(),
                    op_args: vec![OsString::from("--pre-approve"), file.clone()],
                },
            );
            return call.refuse(
                "bad-pre-approval",
                contract::EXIT_USAGE,
                false,
                &messages::hold_problem(lang, &shown, &problem),
            );
        }
    };
    let b = &plan.batch;
    // The first call is the one that runs now: its records are those of one call
    let call = Arc::new(wrapper::collect(
        lang,
        &Parsed {
            have_reason: true,
            reason: b.reason_of(0).to_string(),
            op_args: b.calls[0].args.iter().map(OsString::from).collect(),
        },
    ));
    let ones: Vec<One> = b
        .calls
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let masked = args::mask(&c.args);
            One {
                reason: b.reason_of(i).to_string(),
                own: c.own.is_some(),
                args: c.args.clone(),
                display: args::display(&masked),
                masked,
            }
        })
        .collect();

    if env_nonempty("OP_SERVICE_ACCOUNT_TOKEN").is_some()
        || (env_nonempty("OP_CONNECT_HOST").is_some() && env_nonempty("OP_CONNECT_TOKEN").is_some())
    {
        return call.refuse(
            "bad-pre-approval",
            contract::EXIT_USAGE,
            false,
            &[messages::hold_service(lang)],
        );
    }
    let op_exe = match env_nonempty("OPREASON_OP_EXE") {
        Some(p) => Some(PathBuf::from(p)),
        None => launch::which("op.exe"),
    };
    let op_exe = match op_exe {
        Some(p) if p.is_file() => p,
        other => {
            let shown = other.map(|p| p.display().to_string()).unwrap_or_default();
            return call.refuse(
                "no-op-exe",
                contract::EXIT_MISSING,
                false,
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
    let plan_runner = match lookup.plan(choice) {
        Ok(p @ RunnerPlan::Exe { .. }) => p,
        Ok(RunnerPlan::Launcher { .. }) => {
            return call.refuse(
                "no-exe",
                contract::EXIT_MISSING,
                false,
                &[messages::hold_no_exe(lang)],
            );
        }
        Err(missing) => {
            return call.refuse(
                missing.why(),
                contract::EXIT_MISSING,
                false,
                &[
                    wrapper::missing_line(lang, &missing),
                    messages::hold_no_exe(lang),
                ],
            );
        }
    };
    let RunnerPlan::Exe { exe, .. } = &plan_runner else {
        unreachable!("only the exe is left")
    };
    let exe = exe.clone();
    if launch::which("wslpath").is_none() {
        return call.refuse(
            "no-wslpath",
            contract::EXIT_MISSING,
            false,
            &[messages::no_wslpath(lang)],
        );
    }
    for one in &ones {
        let os: Vec<OsString> = one.args.iter().map(OsString::from).collect();
        let len = args::args_b64_len(&os);
        if len > args::ARGS_B64_MAX {
            return call.refuse(
                "too-long",
                contract::EXIT_USAGE,
                false,
                &messages::too_long(lang, len),
            );
        }
    }

    // From here a signal is logged (interrupted) and the leftovers are removed
    let progress = Arc::new(Mutex::new(Progress::default()));
    {
        let call = Arc::clone(&call);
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
            if !p.ended {
                match p.started_epoch {
                    Some(epoch) => write_end(
                        &call,
                        epoch,
                        ("interrupted", code),
                        None,
                        (p.watch_start.as_deref(), None),
                        None,
                    ),
                    None => call.log_refused("interrupted"),
                }
            }
            wrapper::clean_up(&call.state_dir, &p);
            std::process::exit(code);
        });
    }
    let state_dir = call.state_dir.clone();
    let run_dir = state_dir.join("run").join(&call.id);
    let _ = log::ensure_dir(&state_dir);
    let _ = log::ensure_dir(&run_dir);
    progress.lock().unwrap().run_dir = Some(run_dir.clone());
    let mut _lock_file: Option<File> = None;
    let _cleanup = CleanUp {
        state_dir: state_dir.clone(),
        progress: Arc::clone(&progress),
    };

    let from_stdin = file == "-";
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
    let mut remaining = wait;
    let lock_mode = match acquired {
        Ok((Outcome::Held(f), left)) => {
            _lock_file = Some(f);
            remaining = left;
            "held"
        }
        // A pre-approval never waits on a pipe's receiver: it would keep a session for calls that cannot come
        Ok((Outcome::Skipped { .. }, _)) => {
            return call.refuse(
                "lock-timeout",
                contract::EXIT_LOCK_TIMEOUT,
                false,
                &[messages::hold_cannot_start(
                    lang,
                    "the next op in the pipe holds the lock",
                )],
            );
        }
        Ok((Outcome::Timeout { holder }, _)) => {
            return call.refuse(
                "lock-timeout",
                contract::EXIT_LOCK_TIMEOUT,
                false,
                &messages::lock_timeout(lang, wait, &holder),
            );
        }
        Err(_) => "held",
    };
    wrapper::remove_stale_runs(&state_dir.join("run"), &run_dir);
    let holder = Holder {
        time: time::now().hms,
        caller: call.caller_short(),
        reason: args::clip(&b.reason, 100, "…"),
        command: args::clip(&ones[0].display, 100, "…"),
        pid: Some(std::process::id()),
    };
    if holder.write(&state_dir) {
        progress.lock().unwrap().wrote_current = true;
    }
    let watch_start =
        wrapper::watch_shared(&call, &op_exe, &plan_runner, &lookup, &run_dir, "start");
    progress.lock().unwrap().watch_start = Some(watch_start.clone());

    // The payload: every call, the pre-approval's facts, who calls, its end, where the holder writes its last record
    let each: Vec<refs::Collected> = ones
        .iter()
        .map(|o| refs::collect(&o.args, &refs::read_file, None))
        .collect();
    let each_targets: Vec<Option<targets::Collected>> = ones
        .iter()
        .map(|o| targets::collect(&o.args, false))
        .collect();
    let merged = batch::merge_refs(&each);
    let start = time::now();
    let until = start.epoch + hold::seconds(plan.minutes, &|k| std::env::var(k).ok());
    let mut notes = Vec::new();
    if watch_start == "cleared" {
        notes.push(Note {
            kind: "shared-cleared".into(),
            holder_reason: None,
        });
    }
    let home = env_nonempty("HOME");
    let facts = Facts {
        time: start.ymd_hms.clone(),
        caller: FactsCaller {
            kind: call.caller.kind.clone(),
            pid: call.caller.claude_pid,
            session: call.session.clone(),
            detail: None,
        },
        herdr: call.caller.herdr.clone(),
        place: Place {
            repo: call.caller.repo.clone(),
            branch: call.caller.branch.clone(),
            cwd: place::tilde(&call.caller.cwd, home.as_deref()),
        },
        reason: args::clip(&b.reason, 200, "…"),
        command: args::clip(&ones[0].display, 300, "…"),
        notes,
        refs: merged.facts(),
        target: None,
    };
    let status_file = run_dir.join("status.json");
    let op_win = launch::wslpath_w(&op_exe);
    let status_win = launch::wslpath_w(&status_file);
    let log_win = launch::wslpath_w(&state_dir);
    for (linux, windows) in [
        (&op_exe, &op_win),
        (&status_file, &status_win),
        (&state_dir, &log_win),
    ] {
        if windows.is_empty() {
            return call.refuse(
                "no-wslpath",
                contract::EXIT_MISSING,
                false,
                &[messages::wslpath_failed(lang, &linux.display().to_string())],
            );
        }
    }
    let payload = Payload {
        v: contract::CONTRACT_VERSION,
        mode: "pre-approve".to_string(),
        op: Some(op_win),
        args64: Vec::new(),
        status: Some(status_win),
        lang: lang.code().to_string(),
        lock: lock_mode.to_string(),
        lock_wait: remaining.max(1),
        stderr: "scan".to_string(),
        stdin: stdin::NULL.to_string(),
        facts: Some(facts),
        calls: ones
            .iter()
            .enumerate()
            .map(|(i, o)| BatchCall {
                args64: o
                    .args
                    .iter()
                    .map(|a| base64::encode(a.as_bytes()))
                    .collect(),
                reason: args::clip(&o.reason, 200, "…"),
                own: o.own,
                command: args::clip(&o.display, 300, "…"),
                target: each_targets[i].as_ref().map(targets::Collected::facts),
                refs: each[i].facts(),
            })
            .collect(),
        who: Some(who(call.session.as_deref())),
        hold: Some(PayloadHold {
            until,
            log_dir: log_win,
            caller: call.caller.clone(),
            session: call.session.clone(),
        }),
        notify: None,
    };
    let payload_json = contract::payload_json(&payload);
    if payload_json.len() > contract::PAYLOAD_MAX {
        return call.refuse(
            "too-long",
            contract::EXIT_USAGE,
            false,
            &messages::payload_too_long(lang, payload_json.len()),
        );
    }

    // The first call's start, then the runner (the exe only)
    {
        let mut p = progress.lock().unwrap();
        p.started_epoch = Some(start.epoch);
        p.runner = Some("exe");
    }
    let refs_log = each[0].log();
    let target_log = each_targets[0].as_ref().map(targets::Collected::log);
    log::append(
        &state_dir,
        &log::line(&log::Start {
            v: 1,
            id: &call.id,
            event: "start",
            time: &start.iso,
            epoch: start.epoch,
            session: call.session.as_deref(),
            mode: Mode::Desktop.as_str(),
            kind: Kind::Desktop.as_str(),
            lock: lock_mode,
            caller: &call.caller,
            reason: &args::clip(&call.reason, 500, "…"),
            args: &call.masked,
            refs: refs_log.as_ref(),
            target: target_log.as_ref(),
            batch: None,
        }),
    );
    let runner = Runner::Exe(exe);
    let outcome =
        wrapper::start_runner(&runner, &payload_json, Kind::Desktop, None, true, &progress);
    let rc = match outcome {
        Ok((rc, _)) => {
            if wrapper::no_trace(&run_dir, &status_file) {
                say(&[
                    messages::exe_no_status(lang, rc),
                    messages::hold_no_exe(lang),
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
    let status = std::fs::read_to_string(&status_file)
        .ok()
        .and_then(|t| Status::parse(&t));
    wrapper::remember_choice(&state_dir, status.as_ref());
    let first = status.as_ref().and_then(|s| s.hold.clone());
    let mark = first.as_ref().map(|h| BatchMark {
        id: h.id.clone(),
        n: 1,
        of: h.of,
        reason: args::clip(&b.reason, 500, "…"),
    });
    let result = result::classify(status.as_ref(), rc, Mode::Desktop, b"");
    let watch_end = wrapper::watch_shared(&call, &op_exe, &plan_runner, &lookup, &run_dir, "end");
    let mut p = progress.lock().unwrap();
    if let Some(rs) = status.as_ref().and_then(|s| s.resolve.as_ref()) {
        wrapper::write_resolve(&call, rs);
    }
    write_end(
        &call,
        start.epoch,
        (result, rc),
        status.as_ref(),
        (Some(&watch_start), Some(&watch_end)),
        mark.as_ref(),
    );
    match &first {
        Some(h) if h.held => {
            let calls: Vec<Vec<String>> = ones.iter().map(|o| o.masked.clone()).collect();
            let now = time::now();
            log::append(
                &state_dir,
                &log::line(&log::PreApproval {
                    v: 1,
                    id: &h.id,
                    event: "pre-approval",
                    time: &now.iso,
                    epoch: now.epoch,
                    what: "start",
                    session: call.session.as_deref(),
                    caller: Some(&call.caller),
                    reason: Some(&args::clip(&b.reason, 500, "…")),
                    calls: Some(&calls),
                    until: h.until,
                    why: None,
                    left: Some(h.left),
                    signout: None,
                }),
            );
            say(&[messages::held(lang, h.of, &time::at(h.until).hms)]);
        }
        Some(h) => say(&[messages::not_held(lang, &h.why)]),
        None => {}
    }
    p.ended = true;
    rc
}

/// The first call's `end` record (its result and exit code; the window, the toast and the sign-out of the runner's
/// status; the watchdog before and after).
fn write_end(
    call: &wrapper::Call,
    start_epoch: i64,
    (result, exit): (&str, i32),
    status: Option<&Status>,
    (watch_start, watch_end): (Option<&str>, Option<&str>),
    mark: Option<&BatchMark>,
) {
    let now = time::now();
    log::append(
        &call.state_dir,
        &log::line(&log::End {
            v: 1,
            id: &call.id,
            event: "end",
            time: &now.iso,
            epoch: now.epoch,
            session: call.session.as_deref(),
            result,
            exit,
            seconds: (now.epoch - start_epoch).max(0),
            window: status.and_then(|s| s.window.clone()),
            toast: status.and_then(|s| s.toast.clone()),
            others: status.and_then(|s| s.others.clone()),
            signout: status.and_then(|s| s.signout.clone()),
            watch: log::Watch {
                start: watch_start,
                end: watch_end,
            },
            runner: Some("exe"),
            fallback: None,
            hold: mark,
        }),
    );
}
