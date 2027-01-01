//! A batch in `op-reason.exe` (design `2026-12-06-batch-approval-design.md` §3): the calls in order under one approval,
//! in this process. One lock, one window that lists the calls, one notification; for each call a header on stdout and
//! `op.exe` with `NUL` as stdin; a stop at the first call that fails; one sign-out at the end, on every way out (a
//! panic too: [`SignOut`]). The approval of the 1Password app binds to this process, which starts every `op.exe`.
//!
//! [`entry`] is the entry face, `op-reason --batch <file>` (it writes the records); the runner face (`--run` with a
//! payload of mode `batch`, from WSL) runs [`run_steps`] from [`super::run`].

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use op_reason_core::args::{self, Kind, Mode, Parsed};
use op_reason_core::batch::{self, Problem, Ran};
use op_reason_core::contract::{self, CallStatus, Facts};
use op_reason_core::lang::Lang;
use op_reason_core::log::{self, BatchMark, Caller, Watch};
use op_reason_core::refs::{self, Collected};
use op_reason_core::result::{self, StderrMatch};
use op_reason_core::{messages, targets, time};
use serde_json::Value;
use windows::Win32::Foundation::HANDLE;

use super::app::{self, Ctx, EXIT_CONSOLE_CLOSED, EXIT_INTERRUPTED, say};
use super::opexe::{self, Found, Running};
use super::{console, holder, mutex, procs, toast, window};
use crate::cmdline;
use crate::look::StepState;
use crate::resolve::CallInput;
use crate::signout::SignOut;
use crate::ui::{self, BatchStep};

/// What a batch did.
pub(super) struct Done {
    /// Each call, in order; a call that did not start is left as it was (`started` false).
    pub calls: Vec<CallStatus>,
    pub window: String,
    pub toast: String,
    pub others: i64,
    pub signout: String,
    /// The exit code: 0, the code of the call that failed (1 when its `op.exe` could not be started), 130 after
    /// Ctrl+C.
    pub code: i32,
    /// Ctrl+C stopped the batch.
    pub interrupted: bool,
}

/// Runs the calls in order with one window and one notification, then signs out (when `close`). `texts` builds the
/// window's texts for the calls' states; `each` is told when a call starts (`end` not set yet) and when it ends.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_steps(
    op: &Path,
    calls: &[Vec<OsString>],
    commands: &[String],
    texts: &dyn Fn(&[StepState]) -> ui::Both,
    lang: Lang,
    env: opexe::Env,
    close: bool,
    account: Option<&str>,
    each: &mut dyn FnMut(usize, &CallStatus),
) -> Done {
    let n = calls.len();
    let mut done = Done {
        calls: vec![CallStatus::default(); n],
        window: "skipped".to_owned(),
        toast: "skipped".to_owned(),
        others: 0,
        signout: "skipped".to_owned(),
        code: 0,
        interrupted: false,
    };
    let mut guard = SignOut::new(close, || {
        let (signout, seen) = opexe::close_session_for(op, account);
        app::remember_account_for(seen, account.is_some());
        signout
    });
    let image = opexe::image_name(op);
    let me = std::env::current_exe().ok();
    let own = std::process::id();
    let mut others = procs::count_named(&image, &[own], me.as_deref()) as i64;
    let mut states = vec![StepState::Waiting; n];
    if n > 0 {
        states[0] = StepState::Running;
    }
    let first = texts(&states);
    let (win, shown) = app::show_window(&first, lang, others > 0);
    done.window = shown;
    let mut pending = Some(toast::start_for_window(first.get(lang).toast.clone()));
    // op.exe's handles stay open while the window watches them
    let mut runs: Vec<Running> = Vec::with_capacity(n);
    for i in 0..n {
        if console::interrupted() {
            done.interrupted = true;
            break;
        }
        if i > 0 {
            states[i] = StepState::Running;
            if let Some(w) = win.as_ref() {
                w.set_texts(&texts(&states));
                window::pump();
            }
        }
        {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(batch::header(i + 1, n, &commands[i]).as_bytes());
            let _ = out.flush();
        }
        done.calls[i] = CallStatus {
            started: true,
            start: Some(time::epoch_now()),
            ..CallStatus::default()
        };
        each(i, &done.calls[i]);
        let mut running =
            match opexe::start(op, &calls[i], env, opexe::Stderr::Tee, opexe::Input::Null) {
                Ok(r) => r,
                Err(e) => {
                    say(&[crate::messages::start_failed(lang, &e.to_string())]);
                    done.calls[i].exit = Some(1);
                    done.calls[i].end = Some(time::epoch_now());
                    each(i, &done.calls[i]);
                    done.code = 1;
                    break;
                }
            };
        let pid = running.child.id();
        if let Some(w) = win.as_ref() {
            w.watch(HANDLE(running.child.as_raw_handle()));
        }
        let code = app::wait_op(&mut running, win.is_some(), || {
            let k = procs::count_named(&image, &[own, pid], me.as_deref()) as i64;
            others = others.max(k);
            if k > 0
                && let Some(w) = win.as_ref()
            {
                w.set_others(true);
            }
        });
        let copy = running.stderr_copy();
        runs.push(running);
        done.calls[i].end = Some(time::epoch_now());
        if console::interrupted() {
            // stopped: no exit code
            each(i, &done.calls[i]);
            done.interrupted = true;
            break;
        }
        done.calls[i].exit = Some(i64::from(code));
        done.calls[i].stderr_match = result::scan_stderr(&copy).map(|m| {
            match m {
                StderrMatch::Denied => "denied",
                StderrMatch::Timeout => "timeout",
            }
            .to_owned()
        });
        each(i, &done.calls[i]);
        if code != 0 {
            done.code = code;
            break;
        }
        states[i] = StepState::Done;
    }
    if done.interrupted {
        done.code = EXIT_INTERRUPTED;
    }
    app::close_window(win, &mut pending);
    drop(runs);
    done.signout = guard.finish();
    done.toast = pending.map_or_else(|| "skipped".to_owned(), toast::Pending::result);
    done.others = others;
    done
}

/// One call of a batch, as its records show it.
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

/// What the records of a batch share; cloned into the console's close hook.
#[derive(Clone)]
struct Book {
    dir: Option<PathBuf>,
    session: Option<String>,
    caller: Caller,
    batch_id: String,
    mark_reason: String,
    lock: &'static str,
    ones: Arc<Vec<One>>,
}

impl Book {
    fn append(&self, line: String) {
        if let Some(dir) = &self.dir {
            log::append(dir, &line);
        }
    }

    fn mark(&self, i: usize) -> BatchMark {
        BatchMark {
            id: self.batch_id.clone(),
            n: i + 1,
            of: self.ones.len(),
            reason: self.mark_reason.clone(),
        }
    }

    fn refused(&self, i: usize, why: &str) {
        let one = &self.ones[i];
        let now = time::now();
        self.append(log::line(&log::Refused {
            v: 1,
            id: &one.id,
            event: "refused",
            time: &now.iso,
            epoch: now.epoch,
            session: self.session.as_deref(),
            why,
            caller: &self.caller,
            reason: &args::clip(&one.reason, 500, "…"),
            args: &one.masked,
            batch: Some(&self.mark(i)),
        }));
    }

    /// Refuses every call (nothing ran): a `refused` for each, the lines on stderr, the exit code.
    fn refuse_all(&self, why: &str, code: i32, lines: &[String]) -> i32 {
        for i in 0..self.ones.len() {
            self.refused(i, why);
        }
        say(lines);
        code
    }

    fn start(&self, i: usize, epoch: i64) {
        let one = &self.ones[i];
        let at = time::at(epoch);
        let refs = one.refs.log();
        let target = one.target.as_ref().map(targets::Collected::log);
        self.append(log::line(&log::Start {
            v: 1,
            id: &one.id,
            event: "start",
            time: &at.iso,
            epoch,
            session: self.session.as_deref(),
            mode: Mode::Desktop.as_str(),
            kind: Kind::Desktop.as_str(),
            lock: self.lock,
            caller: &self.caller,
            reason: &args::clip(&one.reason, 500, "…"),
            args: &one.masked,
            refs: refs.as_ref(),
            target: target.as_ref(),
            batch: Some(&self.mark(i)),
        }));
    }

    #[allow(clippy::too_many_arguments)]
    fn end(
        &self,
        i: usize,
        cs: &CallStatus,
        result: &str,
        exit: i32,
        window: Option<&str>,
        toast: Option<&str>,
        others: Option<i64>,
        signout: Option<&str>,
    ) {
        let one = &self.ones[i];
        let start = cs.start.unwrap_or_else(time::epoch_now);
        let epoch = cs.end.unwrap_or_else(time::epoch_now).max(start);
        let at = time::at(epoch);
        self.append(log::line(&log::End {
            v: 1,
            id: &one.id,
            event: "end",
            time: &at.iso,
            epoch,
            session: self.session.as_deref(),
            result,
            exit,
            seconds: epoch - start,
            window: window.map(Value::from),
            toast: toast.map(Value::from),
            others: others.map(Value::from),
            signout: signout.map(Value::from),
            watch: Watch {
                start: None,
                end: None,
            },
            runner: None,
            fallback: None,
            hold: None,
        }));
    }
}

/// Reads the file of a batch: a regular file of at most [`batch::FILE_MAX`] bytes, as UTF-8.
pub(super) fn read_file(path: &Path) -> Result<String, Problem> {
    let meta = std::fs::metadata(path).map_err(|e| Problem::Unreadable(e.to_string()))?;
    if !meta.is_file() {
        return Err(Problem::Unreadable("not a file".into()));
    }
    if meta.len() > batch::FILE_MAX {
        return Err(Problem::TooBig);
    }
    let bytes = std::fs::read(path).map_err(|e| Problem::Unreadable(e.to_string()))?;
    String::from_utf8(bytes).map_err(|_| Problem::NotJson("the file is not UTF-8".into()))
}

/// Reads the batch from stdin (`--batch -`), at most [`batch::FILE_MAX`] bytes.
pub(super) fn read_stdin() -> Result<String, Problem> {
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

fn env_nonempty(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

/// The entry face: `op-reason --batch <file>`. Returns the exit code.
pub(super) fn entry(lang: Lang, file: Option<OsString>) -> i32 {
    let Some(file) = file else {
        say(&[messages::batch_usage(lang)]);
        return contract::EXIT_USAGE;
    };
    let shown = file.to_string_lossy().into_owned();
    let read = if file == "-" {
        read_stdin()
    } else {
        read_file(Path::new(&file))
    };
    let b = match read.and_then(|text| batch::parse(&text)) {
        Ok(b) => b,
        Err(problem) => {
            let ctx = Ctx::collect(
                lang,
                &Parsed {
                    have_reason: true,
                    reason: String::new(),
                    op_args: vec![OsString::from("--batch"), file.clone()],
                },
            );
            return ctx.refuse(
                "bad-batch",
                contract::EXIT_USAGE,
                false,
                &messages::batch_problem(lang, &shown, &problem),
            );
        }
    };
    let ctx = Ctx::collect(
        lang,
        &Parsed {
            have_reason: true,
            reason: b.reason.clone(),
            op_args: b.calls[0].args.iter().map(OsString::from).collect(),
        },
    );
    let ones: Vec<One> = b
        .calls
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let masked = args::mask(&c.args);
            One {
                id: format!("{}-{}", ctx.id, i + 1),
                reason: b.reason_of(i).to_owned(),
                own: c.own.is_some(),
                args: c.args.clone(),
                display: args::display(&masked),
                masked,
                // files relative to the current directory, read before the lock (no stdin: a batch gives op none)
                refs: refs::collect(&c.args, &refs::read_file, None),
                target: targets::collect(&c.args, false),
            }
        })
        .collect();
    let mut book = Book {
        dir: ctx.state_dir.clone(),
        session: ctx.session.clone(),
        caller: ctx.caller.clone(),
        batch_id: ctx.id.clone(),
        mark_reason: args::clip(&b.reason, 500, "…"),
        lock: "held",
        ones: Arc::new(ones),
    };

    // A batch is for the desktop app
    if env_nonempty("OP_SERVICE_ACCOUNT_TOKEN").is_some()
        || (env_nonempty("OP_CONNECT_HOST").is_some() && env_nonempty("OP_CONNECT_TOKEN").is_some())
    {
        return book.refuse_all(
            "bad-batch",
            contract::EXIT_USAGE,
            &[messages::batch_service(lang)],
        );
    }
    let op = match opexe::find() {
        Found::At(p) => p,
        Found::Missing(tried) => {
            let m = crate::messages::no_op_exe(lang, tried.as_deref().unwrap_or(""));
            return book.refuse_all("no-op-exe", contract::EXIT_MISSING, &[m]);
        }
    };
    let calls: Vec<Vec<OsString>> = book
        .ones
        .iter()
        .map(|o| o.args.iter().map(OsString::from).collect())
        .collect();
    for args in &calls {
        let len = cmdline::command_line_len(op.as_os_str(), &opexe::as_os_strs(args));
        if len > cmdline::MAX_COMMAND_LINE {
            return book.refuse_all(
                "too-long",
                contract::EXIT_USAGE,
                &crate::messages::too_long(lang, len),
            );
        }
    }

    // The lock, once for the whole batch
    let wait = env_nonempty("OPREASON_LOCK_WAIT")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(contract::LOCK_WAIT_DEFAULT);
    let on_wait = || {
        if console::stderr_is_console() {
            say(&[messages::lock_waiting(lang, wait)]);
        }
    };
    let held = match mutex::acquire(
        contract::MUTEX_NAME,
        Duration::from_secs(wait),
        Duration::ZERO,
        on_wait,
        console::interrupted,
    ) {
        Ok(mutex::Acquired::Held(h)) => Some(h),
        Ok(mutex::Acquired::TimedOut) => {
            let lines =
                messages::mutex_timeout(lang, &holder::describe(ctx.state_dir.as_deref(), lang));
            return book.refuse_all("lock-timeout", contract::EXIT_LOCK_TIMEOUT, &lines);
        }
        Ok(mutex::Acquired::Interrupted) => {
            return book.refuse_all("interrupted", EXIT_INTERRUPTED, &[]);
        }
        Err(_) => {
            book.lock = "failed";
            None
        }
    };
    if console::interrupted() {
        drop(held);
        return book.refuse_all("interrupted", EXIT_INTERRUPTED, &[]);
    }
    let n = book.ones.len();
    let first = book.ones[0].display.clone();
    let start = time::now();
    if held.is_some()
        && let Some(dir) = &ctx.state_dir
    {
        let command = if n > 1 {
            format!("{first} (+{})", n - 1)
        } else {
            first.clone()
        };
        holder::write(
            dir,
            &start.hms,
            &messages::caller_short(lang, ctx.is_claude, ""),
            &b.reason,
            &command,
        );
    }

    // Closing the console ends the process a few seconds after the handler: the hook writes what the calls did so far
    // and signs out. The main flow removes it before it writes the ends.
    let progress: Arc<Mutex<Vec<CallStatus>>> =
        Arc::new(Mutex::new(vec![CallStatus::default(); n]));
    {
        let book = book.clone();
        let progress = Arc::clone(&progress);
        let op = op.clone();
        let holds = held.is_some();
        console::on_close(Box::new(move || {
            let calls = progress.lock().unwrap_or_else(|e| e.into_inner()).clone();
            for (i, cs) in calls.iter().enumerate() {
                if cs.started {
                    let (result, exit) = match cs.exit {
                        Some(x) => (batch::call_result(cs), x as i32),
                        None => ("interrupted", EXIT_CONSOLE_CLOSED),
                    };
                    book.end(i, cs, result, exit, None, None, None, None);
                } else {
                    book.refused(i, "interrupted");
                }
            }
            if holds && let Some(dir) = &book.dir {
                holder::remove(dir);
            }
            let _ = opexe::close_session(&op);
        }));
    }

    let merged = batch::merge_refs(&book.ones.iter().map(|o| o.refs.clone()).collect::<Vec<_>>());
    let facts = Facts {
        time: start.ymd_hms.clone(),
        caller: ctx.facts_caller.clone(),
        herdr: None,
        place: ctx.place.clone(),
        reason: args::clip(&b.reason, 200, "…"),
        command: args::clip(&first, 300, "…"),
        notes: Vec::new(),
        refs: merged.facts(),
        target: None,
    };
    let steps: Vec<BatchStep> = book
        .ones
        .iter()
        .map(|o| BatchStep {
            reason: o.own.then(|| args::clip(&o.reason, 200, "…")),
            command: args::clip(&o.display, 300, "…"),
            effect: batch::effect(&o.args),
        })
        .collect();
    let commands: Vec<String> = book.ones.iter().map(|o| o.display.clone()).collect();
    if held.is_some() {
        super::hold::end_living(&op);
    }
    let inputs: Vec<CallInput> = book
        .ones
        .iter()
        .map(|o| CallInput {
            target: o.target.as_ref().map(targets::Collected::facts),
            refs: o.refs.facts(),
        })
        .collect();
    let acct = crate::resolve::single_account_selector(
        &book
            .ones
            .iter()
            .map(|o| o.args.as_slice())
            .collect::<Vec<_>>(),
    );
    let resolved = match super::resolve::prepare(
        &op,
        &inputs,
        &facts,
        &commands,
        lang,
        opexe::Env::Kind(Kind::Desktop),
        true,
    ) {
        Ok(prepared) => {
            if let Some(rs) = &prepared.status {
                book.append(super::resolve::log_line(
                    &book.batch_id,
                    book.session.as_deref(),
                    &book.caller,
                    &b.reason,
                    rs,
                ));
            }
            prepared.calls
        }
        Err(stopped) => {
            let stopped = *stopped;
            book.append(super::resolve::log_line(
                &book.batch_id,
                book.session.as_deref(),
                &book.caller,
                &b.reason,
                &stopped.status,
            ));
            let why = if stopped.interrupted {
                "interrupted"
            } else {
                "resolve-stopped"
            };
            let rc = console::without_close_hook(|| {
                let code = book.refuse_all(why, stopped.code, &[]);
                if held.is_some()
                    && let Some(dir) = &ctx.state_dir
                {
                    holder::remove(dir);
                }
                code
            });
            drop(held);
            return rc;
        }
    };
    let texts =
        |states: &[StepState]| ui::Both::build_batch_resolved(&facts, &steps, &resolved, states);
    let done = run_steps(
        &op,
        &calls,
        &commands,
        &texts,
        lang,
        opexe::Env::Kind(Kind::Desktop),
        true,
        acct.as_deref(),
        &mut |i, cs| {
            if let Ok(mut p) = progress.lock() {
                p[i] = cs.clone();
            }
            if cs.end.is_none() {
                book.start(i, cs.start.unwrap_or(start.epoch));
            }
        },
    );

    console::without_close_hook(|| {
        let ran = done.calls.iter().take_while(|c| c.started).count();
        for i in 0..n {
            if i >= ran {
                book.refused(
                    i,
                    if done.interrupted {
                        "interrupted"
                    } else {
                        "batch-stopped"
                    },
                );
                continue;
            }
            let cs = &done.calls[i];
            let (result, exit) = match cs.exit {
                Some(x) => (batch::call_result(cs), x as i32),
                None => ("interrupted", EXIT_INTERRUPTED),
            };
            let last = i + 1 == ran;
            book.end(
                i,
                cs,
                result,
                exit,
                Some(&done.window),
                Some(&done.toast),
                Some(done.others),
                last.then_some(done.signout.as_str()),
            );
        }
        if held.is_some()
            && let Some(dir) = &ctx.state_dir
        {
            holder::remove(dir);
        }
    });
    drop(held);
    let exits: Vec<Option<i32>> = done
        .calls
        .iter()
        .take_while(|c| c.started)
        .map(|c| c.exit.map(|e| e as i32))
        .collect();
    if !exits.is_empty() {
        say(&[messages::batch_ran(lang, Ran::from_exits(&exits, n))]);
    }
    done.code
}
