//! The runner face: `op-reason.exe --run` takes one call from the WSL binary (the payload in `OPREASON_PAYLOAD`) and
//! does with it what `launcher.ps1` does: the mutex and its holder file, the window and the toast, `op.exe`, the
//! sign-out and the status file (design `2026-11-15-wsl-through-exe-design.md` §5, A' spec §5.1–§5.5). The WSL binary
//! writes the records; this face writes none.
//!
//! The language: the one chosen in the window (`settings.json`) first, then the payload's `lang`. The final status
//! says what `settings.json` holds as `chosenLang`, so that the WSL binary can keep its copy (design
//! `2026-11-15-language-toggle-design.md` §2 and §5).

use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use op_reason_core::args::Mode;
use op_reason_core::batch as core_batch;
use op_reason_core::contract::{self, CallStatus, Payload, StatusHold};
use op_reason_core::lang::Lang;
use op_reason_core::result::{self, StderrMatch};
use op_reason_core::{messages, settings, stdin, time};

use super::app::{self, How, Outcome};
use super::{batch, console, hold, holder, mutex, opexe, toast};
use crate::look::StepState;
use crate::payload::{self, Status};
use crate::resolve::CallInput;
use crate::ui::{self, BatchStep};

const EXIT_INTERRUPTED: i32 = 130;

fn say(line: &str) {
    let _ = writeln!(std::io::stderr().lock(), "{}{line}", messages::PREFIX);
}

/// Where the status goes (nowhere when the payload has no `status`), and the settings file whose choice it reports.
struct Out {
    path: Option<PathBuf>,
    settings: Option<PathBuf>,
}

impl Out {
    /// Writes the whole status (failures are ignored, as in the launcher: the first write already left the trace),
    /// with `chosenLang` read from the settings file now (after any click in this call): left out when it cannot be
    /// read.
    fn write(&self, st: &Status) {
        if let Some(p) = &self.path {
            let mut st = st.clone();
            st.chosen_lang = self
                .settings
                .as_deref()
                .and_then(|f| settings::read(f).ok())
                .map(|chosen| chosen.map(Lang::code));
            let _ = std::fs::write(p, st.text());
        }
    }

    /// Reports an error that stops the call before `op.exe`: one stderr line, the status, the exit code.
    fn fail(&self, mut st: Status, error: String, code: i32) -> i32 {
        say(&error);
        st.error = error;
        self.write(&st);
        code
    }
}

/// Runs the call of `OPREASON_PAYLOAD`. Returns the exit code: op's, 75 (lock time-out), 127 (no `op.exe`), 1 (other
/// failures before `op.exe`), 0 for `notify`.
pub fn run() -> i32 {
    let raw = std::env::var(contract::ENV_PAYLOAD).unwrap_or_default();
    if raw.trim().is_empty() {
        say("OPREASON_PAYLOAD is empty: op-reason.exe --run takes its call from op-reason on WSL");
        return 1;
    }
    // The first write comes before anything else. When the WSL binary finds no status file afterwards, it starts the
    // launcher instead: so nothing with an effect may happen unless the file was written.
    let out = match payload::status_path(&raw) {
        Ok(path) => Out {
            path: path.map(PathBuf::from),
            settings: app::settings_file(),
        },
        Err(e) => {
            say(&e);
            return 1;
        }
    };
    if let Some(path) = &out.path
        && let Err(e) = std::fs::write(path, payload::FIRST_STATUS)
    {
        say(&format!(
            "cannot write the status file {}: {e}",
            path.display()
        ));
        return 1;
    }
    let p = match payload::parse(&raw) {
        Ok(p) => p,
        Err(e) => return out.fail(Status::default(), e, 1),
    };
    let lang = app::chosen().unwrap_or_else(|| Lang::from_code(&p.lang));
    if p.mode == "notify" {
        return notify(&p, lang, &out);
    }
    if p.mode == "batch" {
        return run_batch(&p, lang, &out);
    }
    if p.mode == "pre-approve" {
        return run_pre_approve(&p, lang, &out);
    }
    call(&p, lang, &out)
}

/// `notify`: the toast only.
fn notify(p: &Payload, lang: Lang, out: &Out) -> i32 {
    let mut st = Status::default();
    if let Some(n) = &p.notify {
        let texts = ui::build_notify(n, lang);
        st.ui = Some(texts.json());
        st.toast = toast::start(texts.toast.clone()).result();
    }
    out.write(&st);
    0
}

/// The holder file's reason and command, by the launcher's `Write-Holder`.
fn holder_reason_command(p: &Payload) -> (String, String) {
    let command = p
        .facts
        .as_ref()
        .map(|f| f.command.clone())
        .unwrap_or_default();
    let reason = match &p.facts {
        Some(f) if p.mode != "help" => f.reason.clone(),
        _ => "(no reason: help)".to_owned(),
    };
    (reason, command)
}

/// Takes the mutex unless the payload skipped the lock, writing the holder file: the guard (`None` without the mutex),
/// or the exit code of a time-out or Ctrl+C, after writing the status.
fn lock(p: &Payload, lang: Lang, out: &Out, st: &mut Status) -> Result<Option<mutex::Held>, i32> {
    if p.lock == "skipped" {
        return Ok(None);
    }
    let state_dir = app::state_dir();
    let wait = p.lock_wait;
    match mutex::acquire(
        contract::MUTEX_NAME,
        Duration::from_secs(wait),
        Duration::from_secs(1),
        || say(&messages::lock_waiting(lang, wait)),
        console::interrupted,
    ) {
        Ok(mutex::Acquired::Held(h)) => {
            st.lock = "held".into();
            if let Some(dir) = &state_dir {
                let (reason, command) = holder_reason_command(p);
                holder::write(
                    dir,
                    &time::now().hms,
                    &ui::caller_short(p.facts.as_ref(), lang),
                    &reason,
                    &command,
                );
            }
            Ok(Some(h))
        }
        Ok(mutex::Acquired::TimedOut) => {
            st.error = "lock-timeout".into();
            st.lock = "timeout".into();
            st.holder = Some(holder::describe(state_dir.as_deref(), lang));
            out.write(st);
            Err(contract::EXIT_LOCK_TIMEOUT)
        }
        Ok(mutex::Acquired::Interrupted) => {
            st.error = "interrupted".into();
            out.write(st);
            Err(EXIT_INTERRUPTED)
        }
        // The mutex could not be used at all: run without it rather than not at all (as the entry face does).
        Err(_) => {
            st.lock = "failed".into();
            Ok(None)
        }
    }
}

/// `batch`: every call in order under one approval, the status written as each call starts and ends (design
/// `2026-12-06-batch-approval-design.md` §3.4). The WSL binary writes the records from it.
fn run_batch(p: &Payload, lang: Lang, out: &Out) -> i32 {
    let mut st = Status::default();
    let calls = match payload::batch_args(p) {
        Ok(c) => c,
        Err(e) => return out.fail(st, e, 1),
    };
    let steps: Vec<BatchStep> = p
        .calls
        .iter()
        .zip(&calls)
        .map(|(c, args)| BatchStep {
            reason: c.own.then(|| c.reason.clone()),
            command: c.command.clone(),
            effect: core_batch::effect(
                &args
                    .iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect::<Vec<_>>(),
            ),
        })
        .collect();
    let facts = p.facts.clone().unwrap_or_default();
    let account = app::account_for(&facts);
    st.ui = Some(ui::build_batch(&facts, &steps, &[], lang, account.as_deref()).json());
    let close = p.lock != "skipped";
    let held = match lock(p, lang, out, &mut st) {
        Ok(h) => h,
        Err(code) => return code,
    };
    let op = PathBuf::from(p.op.clone().unwrap_or_default());
    let code = if op.as_os_str().is_empty() || !op.is_file() {
        let error = format!("op.exe not found: {}", op.display());
        say(&error);
        st.error = error;
        contract::EXIT_MISSING
    } else {
        if close {
            hold::end_living(&op);
        }
        let decoded_strs: Vec<Vec<String>> = calls
            .iter()
            .map(|a| a.iter().map(|s| s.to_string_lossy().into_owned()).collect())
            .collect();
        let inputs: Vec<CallInput> = p
            .calls
            .iter()
            .zip(&decoded_strs)
            .map(|(c, a)| CallInput::from_batch_call(c, a))
            .collect();
        let acct = crate::resolve::single_account_selector(&decoded_strs);
        let commands: Vec<String> = p.calls.iter().map(|c| c.command.clone()).collect();
        match super::resolve::prepare(
            &op,
            &inputs,
            &facts,
            &commands,
            lang,
            opexe::Env::AsIs,
            close,
        ) {
            Ok(prepared) => {
                st.resolve = prepared.status;
                let resolved = prepared.calls;
                st.ui = Some(ui::build_batch_resolved(&facts, &steps, &resolved, &[], lang).json());
                let texts = |states: &[StepState]| {
                    ui::Both::build_batch_resolved(&facts, &steps, &resolved, states)
                };
                let mut so_far: Vec<CallStatus> = Vec::new();
                let done = {
                    let st = &mut st;
                    batch::run_steps(
                        &op,
                        &calls,
                        &commands,
                        &texts,
                        lang,
                        opexe::Env::AsIs,
                        close,
                        acct.as_deref(),
                        &mut |i, cs| {
                            so_far.truncate(i);
                            so_far.push(cs.clone());
                            st.started = true;
                            st.calls = Some(so_far.clone());
                            out.write(st);
                        },
                    )
                };
                st.started = done.calls.iter().any(|c| c.started);
                st.exit = st.started.then_some(done.code);
                if done.interrupted {
                    st.error = "interrupted".into();
                }
                st.window = done.window;
                st.toast = done.toast;
                st.others = done.others;
                st.signout = done.signout;
                st.calls = Some(done.calls.into_iter().filter(|c| c.started).collect());
                done.code
            }
            Err(stopped) => {
                let stopped = *stopped;
                st.resolve = Some(stopped.status);
                st.error = stopped.error;
                stopped.code
            }
        }
    };
    if held.is_some()
        && let Some(dir) = &app::state_dir()
    {
        holder::remove(dir);
    }
    drop(held);
    out.write(&st);
    code
}

/// `denied` or `timeout` as the status writes them.
fn stderr_word(m: Option<&str>) -> Option<&'static str> {
    match m {
        Some("denied") => Some("denied"),
        Some("timeout") => Some("timeout"),
        _ => None,
    }
}

/// `pre-approve`: starts the holder, which runs the first call with the window that lists them all and keeps the
/// approval for the others (design `2026-12-06-batch-approval-design.md` §4). The WSL binary writes the records from the
/// status's `hold`.
fn run_pre_approve(p: &Payload, lang: Lang, out: &Out) -> i32 {
    let mut st = Status::default();
    let (Some(h), Some(who), Some(facts)) = (&p.hold, &p.who, &p.facts) else {
        return out.fail(st, "a pre-approval without its end".to_owned(), 1);
    };
    let calls = match payload::batch_args(p) {
        Ok(c) => c,
        Err(e) => return out.fail(st, e, 1),
    };
    let close = p.lock != "skipped";
    let held = match lock(p, lang, out, &mut st) {
        Ok(h) => h,
        Err(code) => return code,
    };
    let op = PathBuf::from(p.op.clone().unwrap_or_default());
    let code = if op.as_os_str().is_empty() || !op.is_file() {
        let error = format!("op.exe not found: {}", op.display());
        say(&error);
        st.error = error;
        contract::EXIT_MISSING
    } else {
        let id = op_reason_core::log::new_id(&time::now());
        let mut plan = hold::plan_for(
            &id,
            who.clone(),
            facts.place.cwd.clone(),
            // never more than ten minutes from now, whatever the payload says
            op_reason_core::hold::clamp_until(h.until, time::epoch_now()),
            lang,
            &op,
            p.calls.clone(),
            facts.clone(),
            h.log_dir.clone(),
            Some(h.caller.clone()),
            h.session.clone(),
        );
        if close {
            hold::end_living(&op);
        }
        let decoded_strs: Vec<Vec<String>> = calls
            .iter()
            .map(|a| a.iter().map(|s| s.to_string_lossy().into_owned()).collect())
            .collect();
        let inputs: Vec<CallInput> = p
            .calls
            .iter()
            .zip(&decoded_strs)
            .map(|(c, a)| CallInput::from_batch_call(c, a))
            .collect();
        let commands: Vec<String> = p.calls.iter().map(|c| c.command.clone()).collect();
        match super::resolve::prepare(
            &op,
            &inputs,
            facts,
            &commands,
            lang,
            opexe::Env::AsIs,
            close,
        ) {
            Ok(prepared) => {
                st.resolve = prepared.status;
                plan.steps = ui::hold_step_links(&prepared.calls);
                match hold::declare(&plan) {
                    Ok((ended, answer)) => {
                        st.started = true;
                        st.exit = Some(ended.exit);
                        st.window = ended.window.clone();
                        st.others = ended.others;
                        st.signout = if ended.held {
                            "held".to_owned()
                        } else {
                            ended.signout.clone()
                        };
                        st.stderr_match = Some(stderr_word(ended.stderr_match.as_deref()));
                        st.hold = Some(StatusHold {
                            id: answer.id,
                            n: 1,
                            of: answer.of,
                            reason: answer.reason,
                            passed: false,
                            held: ended.held,
                            until: ended.until,
                            left: ended.left,
                            why: ended.why,
                        });
                        ended.exit
                    }
                    Err(e) => {
                        say(&messages::hold_cannot_start(lang, &e));
                        st.error = e;
                        1
                    }
                }
            }
            Err(stopped) => {
                let stopped = *stopped;
                st.resolve = Some(stopped.status);
                st.error = stopped.error;
                stopped.code
            }
        }
    };
    if held.is_some()
        && let Some(dir) = &app::state_dir()
    {
        holder::remove(dir);
    }
    drop(held);
    out.write(&st);
    code
}

/// `desktop`, `help` and `service`.
fn call(p: &Payload, lang: Lang, out: &Out) -> i32 {
    let mut st = Status::default();
    let texts = if p.mode == "desktop" {
        p.facts
            .as_ref()
            .map(|f| ui::Both::build(f, app::account_for(f).as_deref()))
    } else {
        None
    };
    st.ui = texts.as_ref().map(|t| t.get(lang).json());
    let args = match payload::args(p) {
        Ok(a) => a,
        Err(e) => return out.fail(st, e, 1),
    };

    // A call that did not wait for the lock (the sender of a pipe whose receiver holds it) leaves the mutex and the
    // sessions alone: signout --all would close the receiver's session while the receiver's op.exe still runs.
    let close = p.lock != "skipped";
    let state_dir = app::state_dir();
    let held = if close {
        let wait = p.lock_wait;
        match mutex::acquire(
            contract::MUTEX_NAME,
            Duration::from_secs(wait),
            Duration::from_secs(1),
            || say(&messages::lock_waiting(lang, wait)),
            console::interrupted,
        ) {
            Ok(mutex::Acquired::Held(h)) => {
                st.lock = "held".into();
                if let Some(dir) = &state_dir {
                    let (reason, command) = holder_reason_command(p);
                    holder::write(
                        dir,
                        &time::now().hms,
                        &ui::caller_short(p.facts.as_ref(), lang),
                        &reason,
                        &command,
                    );
                }
                Some(h)
            }
            Ok(mutex::Acquired::TimedOut) => {
                st.error = "lock-timeout".into();
                st.lock = "timeout".into();
                st.holder = Some(holder::describe(state_dir.as_deref(), lang));
                out.write(&st);
                return contract::EXIT_LOCK_TIMEOUT;
            }
            Ok(mutex::Acquired::Interrupted) => {
                st.error = "interrupted".into();
                out.write(&st);
                return EXIT_INTERRUPTED;
            }
            // The mutex could not be used at all: run without it rather than not at all (as the entry face does).
            Err(_) => {
                st.lock = "failed".into();
                None
            }
        }
    } else {
        None
    };

    let op = PathBuf::from(p.op.clone().unwrap_or_default());
    let code = if op.as_os_str().is_empty() || !op.is_file() {
        let error = format!("op.exe not found: {}", op.display());
        say(&error);
        st.error = error;
        contract::EXIT_MISSING
    } else {
        let scan = p.stderr == "scan";
        let how = How {
            env: opexe::Env::AsIs,
            stderr: if scan {
                opexe::Stderr::Tee
            } else {
                opexe::Stderr::Inherit
            },
            input: if p.stdin == stdin::NULL {
                opexe::Input::Null
            } else {
                opexe::Input::Inherit
            },
        };
        // A call that a pre-approval allowed runs in its holder, without a window; any other desktop call ends the
        // pre-approval before it runs (design 2026-12-06-batch-approval-design.md §4.2)
        if p.mode == "desktop"
            && held.is_some()
            && let (Some(who), Some(f)) = (&p.who, &p.facts)
        {
            let text: Vec<String> = args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            let stdin = hold::has_stdin(&text, p.stdin != stdin::NULL);
            if let hold::Pass::Ran(ran) =
                hold::try_pass(&op, &args, who, &f.place.cwd, &f.reason, &f.command, stdin)
            {
                let (ended, answer) = *ran;
                st.started = true;
                st.exit = Some(ended.exit);
                if ended.why == hold::INTERRUPTED {
                    st.error = hold::INTERRUPTED.into();
                }
                st.signout = if ended.held {
                    "held".to_owned()
                } else {
                    ended.signout.clone()
                };
                if scan {
                    st.stderr_match = Some(stderr_word(ended.stderr_match.as_deref()));
                }
                st.hold = Some(StatusHold {
                    id: answer.id,
                    n: answer.n,
                    of: answer.of,
                    reason: answer.reason,
                    passed: true,
                    held: ended.held,
                    until: ended.until,
                    left: ended.left,
                    why: ended.why,
                });
                if let Some(dir) = &state_dir {
                    holder::remove(dir);
                }
                drop(held);
                out.write(&st);
                return ended.exit;
            }
        } else if p.mode == "desktop" && held.is_some() {
            hold::end_living(&op);
        }
        let mut o = Outcome::default();
        let code = match p.mode.as_str() {
            "desktop" => {
                if let Some(f) = &p.facts {
                    let arg_strs: Vec<String> = args
                        .iter()
                        .map(|a| a.to_string_lossy().into_owned())
                        .collect();
                    let call_input =
                        CallInput::from_facts(f, Some(&arg_strs), p.stdin != stdin::NULL);
                    let acct =
                        crate::resolve::single_account_selector(std::slice::from_ref(&arg_strs));
                    let next_cmd = vec![f.command.clone()];
                    match super::resolve::prepare(
                        &op,
                        std::slice::from_ref(&call_input),
                        f,
                        &next_cmd,
                        lang,
                        opexe::Env::AsIs,
                        close,
                    ) {
                        Ok(prepared) => {
                            st.resolve = prepared.status;
                            let resolved_texts = ui::Both::build_resolved(f, &prepared.calls[0]);
                            st.ui = Some(resolved_texts.get(lang).json());
                            app::run_desktop_for(
                                &op,
                                &args,
                                how,
                                lang,
                                Some(&resolved_texts),
                                close,
                                acct.as_deref(),
                                &mut o,
                            )
                        }
                        Err(stopped) => {
                            let stopped = *stopped;
                            st.resolve = Some(stopped.status);
                            o.error = stopped.error;
                            o.window = Some("skipped".to_owned());
                            o.toast = Some("skipped".to_owned());
                            o.signout = Some(
                                st.resolve
                                    .as_ref()
                                    .map(|r| r.signout.clone())
                                    .unwrap_or_else(|| "skipped".to_owned()),
                            );
                            stopped.code
                        }
                    }
                } else {
                    app::run_desktop(&op, &args, how, lang, texts.as_ref(), close, &mut o)
                }
            }
            "help" => app::run_plain(&op, &args, how, Mode::Help, lang, close, &mut o),
            _ => app::run_plain(&op, &args, how, Mode::Service, lang, false, &mut o),
        };
        st.started = o.started;
        st.exit = o.started.then_some(code);
        st.error = o.error;
        if o.result == "interrupted" {
            st.error = "interrupted".into();
        }
        st.window = o.window.unwrap_or_else(|| "skipped".into());
        st.toast = o.toast.unwrap_or_else(|| "skipped".into());
        st.others = o.others.unwrap_or(0);
        st.signout = o.signout.unwrap_or_else(|| "skipped".into());
        if scan && o.started {
            st.stderr_match = Some(result::scan_stderr(&o.stderr).map(|m| match m {
                StderrMatch::Denied => "denied",
                StderrMatch::Timeout => "timeout",
            }));
        }
        code
    };
    // As the launcher: release the lock (and remove the holder file), then write the status.
    if held.is_some()
        && let Some(dir) = &state_dir
    {
        holder::remove(dir);
    }
    drop(held);
    out.write(&st);
    code
}
