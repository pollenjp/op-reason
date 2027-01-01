//! Windows two-stage metadata resolution runner with strict session isolation (design `2027-01-01-item-links-design.md`
//! §4.3).
//!
//! When one or more targets across a call, batch, or pre-approval lack an account, vault, or item ID, [`prepare`] shows
//! the read-only metadata lookup window, runs the planned `op item list` / `op account get` query(ies), records learned
//! `(id, host)` pairs to `account.json` via `op whoami`, and unconditionally closes every CLI session with
//! `op signout --all` (enforced by [`SignOut`] on every return and panic path). If any query fails, is denied/timed out,
//! is interrupted, or if `op signout --all` fails, [`prepare`] returns `Err(Stopped)` so no main `op.exe` or holder
//! ever starts.

use std::ffi::OsString;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use op_reason_core::args::{self, Mode};
use op_reason_core::contract::{Facts, ResolveStatus, Status as CoreStatus};
use op_reason_core::lang::Lang;
use op_reason_core::log::{self, Caller};
use op_reason_core::{messages, result, time};
use windows::Win32::Foundation::HANDLE;

use super::app::{self, EXIT_INTERRUPTED, say};
use super::{console, opexe, procs, toast, window};
use crate::account;
use crate::look::StepState;
use crate::resolve::{self as plan_mod, CallInput, QueryKind, ResolvedCall};
use crate::signout::SignOut;
use crate::ui;

/// Result of [`prepare`] when no pre-stage was needed (`status: None`) or when the pre-stage succeeded and closed its
/// session (`status: Some(_)`).
pub(super) struct Prepared {
    pub calls: Vec<ResolvedCall>,
    pub status: Option<ResolveStatus>,
}

/// Result of [`prepare`] when the pre-stage failed, was denied/timed out/interrupted, or could not sign out.
pub(super) struct Stopped {
    pub code: i32,
    pub interrupted: bool,
    pub error: String,
    pub status: ResolveStatus,
}

/// Returns the single explicit `--account` selector used across `calls`, or `None` when none or multiple distinct
/// selectors were used (for `opexe::close_session_for`).
pub(super) fn single_account_selector(calls: &[CallInput]) -> Option<String> {
    let mut found: Option<String> = None;
    let mut consider = |acct: Option<&str>| -> bool {
        let Some(clean) = acct.map(str::trim).filter(|a| !a.is_empty()) else {
            return true;
        };
        match &found {
            None => {
                found = Some(clean.to_owned());
                true
            }
            Some(prev) => prev.eq_ignore_ascii_case(clean),
        }
    };
    for c in calls {
        if let Some(t) = &c.target
            && !consider(t.account.as_deref())
        {
            return None;
        }
        if let Some(r) = &c.refs
            && !consider(r.account.as_deref())
        {
            return None;
        }
    }
    found
}

/// Formats a `log::Resolve` JSON line matching `wrapper.rs::write_resolve`.
pub(super) fn log_line(
    for_id: &str,
    session: Option<&str>,
    caller: &Caller,
    reason: &str,
    rs: &ResolveStatus,
) -> String {
    let at = time::at(rs.start);
    let res_id = format!("{for_id}-resolve");
    log::line(&log::Resolve {
        v: 1,
        id: &res_id,
        for_id,
        event: "resolve",
        time: &at.iso,
        epoch: rs.start,
        session,
        caller,
        reason: &args::clip(reason, 500, "…"),
        commands: &rs.commands,
        result: &rs.result,
        exit: rs.exit,
        seconds: (rs.end - rs.start).max(0),
        window: &rs.window,
        toast: &rs.toast,
        others: rs.others,
        signout: &rs.signout,
        matched: rs.matched,
        missing: rs.missing,
        ambiguous: rs.ambiguous,
    })
}

/// Plans and (when needed and `close` is true) executes the read-only pre-stage metadata lookup before the main window
/// opens.
#[allow(clippy::too_many_arguments)]
pub(super) fn prepare(
    op: &Path,
    calls: &[CallInput],
    facts: &Facts,
    next_commands: &[String],
    lang: Lang,
    env: opexe::Env,
    close: bool,
) -> Result<Prepared, Stopped> {
    let accounts = app::read_accounts();
    if !close {
        return Ok(Prepared {
            calls: plan_mod::without_pre_stage(calls, &accounts),
            status: None,
        });
    }
    let plan = plan_mod::plan(calls, &accounts);
    if plan.queries.is_empty() {
        return Ok(Prepared {
            calls: plan_mod::without_pre_stage(calls, &accounts),
            status: None,
        });
    }

    let start = time::now();
    let commands: Vec<Vec<String>> = plan
        .queries
        .iter()
        .map(|q| args::mask(&q.op_args()))
        .collect();
    let query_displays: Vec<String> = plan
        .queries
        .iter()
        .map(plan_mod::Query::display_command)
        .collect();

    // Unconditional session-close guard on every return and panic path.
    let mut guard = SignOut::new(true, || opexe::signout_all(op));

    let image = opexe::image_name(op);
    let me = std::env::current_exe().ok();
    let own = std::process::id();
    let mut others = procs::count_named(&image, &[own], me.as_deref()) as i64;

    let n = plan.queries.len();
    let mut states = vec![StepState::Waiting; n];
    if n > 0 {
        states[0] = StepState::Running;
    }
    let texts_for =
        |st: &[StepState]| ui::Both::build_resolve(facts, &query_displays, st, next_commands);
    let first = texts_for(&states);
    let (win, window_shown) = app::show_window(&first, lang, others > 0);
    let mut pending = Some(toast::start_for_window(first.get(lang).toast.clone()));

    let mut outputs: Vec<String> = Vec::with_capacity(n);
    let mut runs: Vec<opexe::RunningMetadata> = Vec::with_capacity(n);
    let mut interrupted = false;
    let mut exit_code: i32 = 0;
    let mut last_stderr: Vec<u8> = Vec::new();
    let mut spawn_err: Option<String> = None;

    for i in 0..n {
        if console::interrupted() {
            interrupted = true;
            exit_code = EXIT_INTERRUPTED;
            break;
        }
        if i > 0 {
            states[i] = StepState::Running;
            if let Some(w) = win.as_ref() {
                w.set_texts(&texts_for(&states));
                window::pump();
            }
        }
        let q_os: Vec<OsString> = plan.queries[i]
            .op_args()
            .into_iter()
            .map(OsString::from)
            .collect();
        let mut meta = match opexe::start_metadata(op, &q_os, env) {
            Ok(m) => m,
            Err(e) => {
                say(&[crate::messages::start_failed(lang, &e.to_string())]);
                spawn_err = Some(crate::messages::start_failed(
                    Lang::En,
                    &opexe::short(&e.to_string(), 200),
                ));
                exit_code = 1;
                break;
            }
        };
        let pid = meta.running.child.id();
        if let Some(w) = win.as_ref() {
            w.watch(HANDLE(meta.running.child.as_raw_handle()));
        }
        let code = app::wait_op(&mut meta.running, win.is_some(), || {
            let k = procs::count_named(&image, &[own, pid], me.as_deref()) as i64;
            others = others.max(k);
            if k > 0
                && let Some(w) = win.as_ref()
            {
                w.set_others(true);
            }
        });
        let out_text = meta.stdout_copy();
        let err_bytes = meta.running.stderr_copy();
        runs.push(meta);
        if console::interrupted() {
            interrupted = true;
            exit_code = EXIT_INTERRUPTED;
            break;
        }
        if code != 0 {
            exit_code = code;
            last_stderr = err_bytes;
            states[i] = StepState::Failed;
            break;
        }
        outputs.push(out_text);
        states[i] = StepState::Done;
    }

    app::close_window(win, &mut pending);
    drop(runs);
    let toast_shown = pending.map_or_else(|| "skipped".to_owned(), toast::Pending::result);

    if !interrupted && exit_code == 0 && spawn_err.is_none() {
        for acct in &plan.account_groups {
            let from_get = plan.queries.iter().enumerate().find_map(|(idx, q)| {
                (matches!(q.kind, QueryKind::AccountGet) && q.account == *acct)
                    .then(|| outputs.get(idx))
                    .flatten()
                    .and_then(|s| account::from_account_get(s))
            });
            let from_whoami = opexe::whoami_account(op, acct.as_deref());
            app::remember_account(from_whoami.or(from_get));
        }
    }

    // Mandatory session closure BEFORE any main window, main `op.exe`, or pre-approval holder starts.
    let signout = guard.finish();
    let end_epoch = time::epoch_now().max(start.epoch);

    if interrupted {
        let status = ResolveStatus {
            start: start.epoch,
            end: end_epoch,
            commands,
            result: "interrupted".to_owned(),
            exit: EXIT_INTERRUPTED,
            window: window_shown,
            toast: toast_shown,
            others,
            signout,
            matched: 0,
            missing: 0,
            ambiguous: 0,
        };
        return Err(Stopped {
            code: EXIT_INTERRUPTED,
            interrupted: true,
            error: "interrupted".to_owned(),
            status,
        });
    }

    if spawn_err.is_some() || exit_code != 0 {
        let res = if spawn_err.is_some() {
            "launcher-failed"
        } else {
            let started = CoreStatus {
                started: true,
                ..CoreStatus::default()
            };
            result::classify(Some(&started), exit_code, Mode::Desktop, &last_stderr)
        };
        let status = ResolveStatus {
            start: start.epoch,
            end: end_epoch,
            commands,
            result: res.to_owned(),
            exit: exit_code,
            window: window_shown,
            toast: toast_shown,
            others,
            signout,
            matched: 0,
            missing: 0,
            ambiguous: 0,
        };
        return Err(Stopped {
            code: exit_code,
            interrupted: false,
            error: spawn_err.unwrap_or_default(),
            status,
        });
    }

    if signout != "ok" {
        say(&[messages::resolve_signout_failed(lang, &signout)]);
        let err_en = messages::resolve_signout_failed(Lang::En, &signout);
        let status = ResolveStatus {
            start: start.epoch,
            end: end_epoch,
            commands,
            result: "failed".to_owned(),
            exit: 1,
            window: window_shown,
            toast: toast_shown,
            others,
            signout,
            matched: 0,
            missing: 0,
            ambiguous: 0,
        };
        return Err(Stopped {
            code: 1,
            interrupted: false,
            error: err_en,
            status,
        });
    }

    let updated_accounts = app::read_accounts();
    let (resolved_calls, counts) = plan_mod::finish(&plan, &outputs, &updated_accounts);
    let status = ResolveStatus {
        start: start.epoch,
        end: end_epoch,
        commands,
        result: "approved".to_owned(),
        exit: 0,
        window: window_shown,
        toast: toast_shown,
        others,
        signout,
        matched: counts.matched,
        missing: counts.missing,
        ambiguous: counts.ambiguous,
    };
    Ok(Prepared {
        calls: resolved_calls,
        status: Some(status),
    })
}
