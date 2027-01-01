//! The entry face, the whole call in one process: plan (core) → op.exe → lock → `start` → window and toast → op.exe →
//! sign-out → `end`. The approval of the 1Password app binds to this process, which exits after the call. `--run`
//! goes to the runner face ([`super::run`]), which shares the window, op.exe and sign-out code below.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use op_reason_core::args::{self, Invocation, Kind, Mode, Parsed, Plan, Refusal};
use op_reason_core::contract::{self, Facts, FactsCaller, Place, Status};
use op_reason_core::lang::{self, Lang};
use op_reason_core::log::{self, Caller, Watch};
use op_reason_core::{logview, messages, place, refs, result, settings, stdin, targets, time};
use serde_json::Value;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::WindowsAndMessaging::{
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT,
};

use super::opexe::{self, Found, Running};
use super::{console, holder, mutex, procs, toast, window};
use crate::account::{self, Account};
use crate::resolve::CallInput;
use crate::{cmdline, ui};

/// The version of op-reason.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The skill file for AI agents (the same file the WSL binary prints).
pub(super) const SKILL: &str = include_str!("../../../../skill/SKILL.md");
/// The fish completion; `__OPREASON_CMD__` is the command name.
const COMPLETION_FISH: &str = include_str!("../../../../completions/op.fish");
/// How long op.exe gets to exit by itself after Ctrl+C before it is terminated.
const INTERRUPT_GRACE: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_millis(250);
/// Exit codes when interrupted (the WSL numbers for SIGINT and SIGHUP).
pub(super) const EXIT_INTERRUPTED: i32 = 130;
pub(super) const EXIT_CONSOLE_CLOSED: i32 = 129;

fn env_nonempty(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

fn out(text: &str) {
    let _ = std::io::stdout().lock().write_all(text.as_bytes());
}

pub(super) fn say(lines: &[String]) {
    let mut err = std::io::stderr().lock();
    for l in lines {
        let _ = writeln!(err, "{}{l}", messages::PREFIX);
    }
}

/// `%LOCALAPPDATA%\op-reason`
pub(super) fn state_dir() -> Option<PathBuf> {
    env_nonempty("LOCALAPPDATA").map(|d| PathBuf::from(d).join("op-reason"))
}

/// `%LOCALAPPDATA%\op-reason\settings.json`, where the window's switch keeps the chosen language.
pub(super) fn settings_file() -> Option<PathBuf> {
    state_dir().map(|d| d.join(settings::SETTINGS_FILE))
}

/// The language chosen in the window, when there is one (a missing or broken file is no choice).
pub(super) fn chosen() -> Option<Lang> {
    settings_file().and_then(|f| settings::read(&f).ok().flatten())
}

/// Writes down the language chosen with the window's switch; quiet when it cannot (design
/// `2026-11-15-language-toggle-design.md` §4).
pub(super) fn remember(lang: Lang) {
    if let Some(file) = settings_file() {
        super::settings::with_lock(|| {
            let _ = settings::write(&file, lang);
        });
    }
}

/// `%LOCALAPPDATA%\op-reason\account.json`, the copy of the account that whoami reported (design
/// `2026-11-17-refs-in-window-design.md` §5.2).
fn account_file() -> Option<PathBuf> {
    state_dir().map(|d| d.join(account::ACCOUNT_FILE))
}

/// Reads all remembered `(id, host)` pairs from `account.json` (empty when absent or unreadable).
pub(super) fn read_accounts() -> Vec<Account> {
    account_file()
        .map(|f| account::read(&f))
        .unwrap_or_default()
}

/// The account ID for the links of a call with a target item or references: the remembered account that `--account`
/// names, else the one seen last (design `2026-11-17-refs-in-window-design.md` §5.3).
pub(super) fn account_for(facts: &Facts) -> Option<String> {
    if facts.target.is_none() && facts.refs.is_none() {
        return None;
    }
    let want = facts
        .target
        .as_ref()
        .and_then(|t| t.account.as_deref())
        .or_else(|| facts.refs.as_ref().and_then(|r| r.account.as_deref()));
    let accounts = account::read(&account_file()?);
    account::pick(&accounts, want).map(|a| a.id.clone())
}

/// Keeps the account whoami reported at the end of a call; quiet when it cannot.
pub(super) fn remember_account(seen: Option<Account>) {
    remember_account_for(seen, false);
}

/// Like [`remember_account`], preserving an existing default account at index 0 when `explicit_account` is true.
pub(super) fn remember_account_for(seen: Option<Account>, explicit_account: bool) {
    if let (Some(seen), Some(file)) = (seen, account_file()) {
        let _ = account::remember_for(&file, &seen, explicit_account);
    }
}

/// The chosen language, then `OPREASON_LANG`, then English. The Windows display language and `LANG` no longer count.
fn resolve_lang() -> Lang {
    lang::pick(chosen())
}

/// Entry point of `op-reason.exe`. Returns the exit code.
pub fn run() -> i32 {
    console::install();
    window::set_dpi_awareness();
    let mut argv = std::env::args_os();
    let argv0 = argv.next().unwrap_or_default();
    let rest: Vec<OsString> = argv.collect();
    // The SSH relay (design 2026-11-17-ssh-relay-design.md)
    if rest
        .first()
        .is_some_and(|a| a == crate::relay_opts::RELAY_ARG)
    {
        return super::relay::run(&rest[1..]);
    }
    // The holder of a pre-approval, started by the call that declared it (design 2026-12-06-batch-approval-design.md §4)
    if rest
        .first()
        .is_some_and(|a| a == op_reason_core::hold::HOLD_ARG)
    {
        return super::hold::holder();
    }
    // The runner face: the WSL binary starts `op-reason.exe --run` with the call in OPREASON_PAYLOAD
    if rest.first().is_some_and(|a| a == contract::RUN_ARG) {
        if rest.len() > 1 {
            say(&["--run takes no other argument: the call comes in OPREASON_PAYLOAD".to_owned()]);
            return contract::EXIT_USAGE;
        }
        return super::run::run();
    }
    let lang = resolve_lang();
    let name = match args::invocation(&argv0) {
        Invocation::LogViewer => return log_viewer(&rest, lang),
        Invocation::Ssh => {
            say(&[crate::messages::ssh_name(lang)]);
            return contract::EXIT_USAGE;
        }
        Invocation::Wrapper(name) => name,
    };
    let env = |k: &str| std::env::var(k).ok();
    let (parsed, plan) = args::plan(name, &rest, &env);
    let (mode, kind) = match plan {
        Plan::Usage => {
            // A double click on op-reason.exe: the settings window, rather than the usage in a console that closes at
            // once, or in no console at all (designs 2026-11-23-settings-design.md §11.1 and
            // 2026-11-24-relay-no-console-window-design.md §5.3)
            if rest.is_empty() && console::started_alone() {
                return super::settings::launch(lang);
            }
            out(&crate::messages::usage_full(lang, VERSION));
            return 0;
        }
        Plan::Version => {
            out(&format!("op-reason {VERSION}\n"));
            return 0;
        }
        Plan::Skill => {
            out(SKILL);
            return 0;
        }
        Plan::Completion { command, .. } => {
            out(&COMPLETION_FISH.replace("__OPREASON_CMD__", &command));
            return 0;
        }
        Plan::UsageError(message) => {
            say(&[message]);
            return contract::EXIT_USAGE;
        }
        Plan::Log(rest) => return log_viewer(&rest, lang),
        Plan::Settings(rest) => return super::settings::run(&rest, lang),
        Plan::Hook(rest) => return hook(&rest, lang),
        Plan::Batch(file) => return super::batch::entry(lang, file),
        Plan::PreApprove(args::PreApprove::Usage) => {
            say(&[messages::pre_approve_usage(lang)]);
            return contract::EXIT_USAGE;
        }
        Plan::PreApprove(args::PreApprove::End) => return super::hold::end(lang),
        Plan::PreApprove(args::PreApprove::File(file)) => return super::hold::entry(lang, file),
        Plan::Refuse(refusal) => {
            let line = match refusal {
                Refusal::EmptyReason => messages::empty_reason(lang),
                Refusal::NoReason => messages::no_reason(lang),
            };
            return Ctx::collect(lang, &parsed).refuse(
                refusal.why(),
                args::EXIT_NO_REASON,
                true,
                &[line],
            );
        }
        Plan::Run { mode, kind } => (mode, kind),
    };
    run_call(&Ctx::collect(lang, &parsed), &parsed, mode, kind)
}

/// `op-reason.exe --hook claude|codex|agy`: the agent's call on stdin, the answer on stdout (design
/// `2026-12-06-ssh-reason-hook-design.md`), with `%LOCALAPPDATA%\op-reason\hook.json`.
fn hook(args: &[OsString], lang: Lang) -> i32 {
    let env = |key: &str| std::env::var(key).ok();
    let path = op_reason_core::hook::config::default_path(&env);
    op_reason_core::hook::run(
        args,
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
        path.as_deref(),
        lang,
    )
}

/// The log viewer (`op-reason --log`, or the exe named `op-reason-log.exe`), reading `%LOCALAPPDATA%\op-reason`.
fn log_viewer(argv: &[OsString], lang: Lang) -> i32 {
    let now = env_nonempty("OPREASON_LOG_NOW")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or_else(time::epoch_now);
    let mut o = std::io::stdout().lock();
    let mut e = std::io::stderr().lock();
    logview::run(
        argv,
        &state_dir().unwrap_or_default(),
        now,
        lang,
        &mut o,
        &mut e,
    )
}

/// Everything known about the call before it runs.
pub(super) struct Ctx {
    pub(super) lang: Lang,
    pub(super) state_dir: Option<PathBuf>,
    pub(super) id: String,
    pub(super) session: Option<String>,
    pub(super) caller: Caller,
    pub(super) facts_caller: FactsCaller,
    pub(super) is_claude: bool,
    pub(super) reason: String,
    pub(super) masked: Vec<String>,
    pub(super) display: String,
    pub(super) place: Place,
}

impl Ctx {
    pub(super) fn collect(lang: Lang, parsed: &Parsed) -> Ctx {
        let masked = args::mask(&parsed.op_args_text());
        let display = args::display(&masked);
        let cwd = std::env::current_dir().unwrap_or_default();
        let cwd_text = cwd.display().to_string();
        let info = place::detect(&cwd);
        let home = env_nonempty("USERPROFILE");

        // The caller as the A' entry finds it: Claude Code when it set its variables or a claude.exe is up the
        // process tree (its pid from CLAUDE_PID, else the tree); the detail is the process chain (this process and up
        // to five parents), then "Windows Terminal" for a Windows Terminal tab.
        let lineage = procs::lineage(&procs::snapshot());
        let tree_claude = lineage
            .iter()
            .skip(1)
            .find(|(_, name)| name.eq_ignore_ascii_case("claude.exe"))
            .map(|(pid, _)| *pid);
        let is_claude = env_nonempty("CLAUDECODE").as_deref() == Some("1")
            || env_nonempty("CLAUDE_CODE_SESSION_ID").is_some()
            || tree_claude.is_some();
        let claude_pid = if is_claude {
            env_nonempty("CLAUDE_PID")
                .and_then(|p| p.parse().ok())
                .or(tree_claude)
        } else {
            None
        };
        let mut detail = Vec::new();
        if !lineage.is_empty() {
            detail.push(
                lineage
                    .iter()
                    .take(6)
                    .map(|(_, name)| name.as_str())
                    .collect::<Vec<_>>()
                    .join(" ← "),
            );
        }
        if env_nonempty("WT_SESSION").is_some() {
            detail.push("Windows Terminal".to_owned());
        }
        let kind = if is_claude { "claude" } else { "human" };
        let session = env_nonempty("CLAUDE_CODE_SESSION_ID");
        Ctx {
            lang,
            state_dir: state_dir(),
            id: log::new_id(&time::now()),
            session: session.clone(),
            caller: Caller {
                kind: kind.to_owned(),
                claude_pid,
                herdr: None,
                cwd: cwd_text.clone(),
                repo: info.repo.clone(),
                branch: info.branch.clone(),
            },
            facts_caller: FactsCaller {
                kind: kind.to_owned(),
                pid: claude_pid,
                session,
                detail: (!detail.is_empty()).then(|| detail.join(" · ")),
            },
            is_claude,
            reason: parsed.reason.clone(),
            masked,
            display,
            place: Place {
                repo: info.repo,
                branch: info.branch,
                cwd: place::tilde(&cwd_text, home.as_deref()),
            },
        }
    }

    fn append(&self, line: String) {
        if let Some(dir) = &self.state_dir {
            log::append(dir, &line);
        }
    }

    /// Writes `refused`, prints the lines (after the short usage when `usage`) and returns the exit code.
    pub(super) fn refuse(&self, why: &str, code: i32, usage: bool, lines: &[String]) -> i32 {
        let now = time::now();
        self.append(log::line(&log::Refused {
            v: 1,
            id: &self.id,
            event: "refused",
            time: &now.iso,
            epoch: now.epoch,
            session: self.session.as_deref(),
            why,
            caller: &self.caller,
            reason: &args::clip(&self.reason, 500, "…"),
            args: &self.masked,
            batch: None,
        }));
        if usage {
            let _ = std::io::stderr()
                .lock()
                .write_all(crate::messages::usage_short(self.lang).as_bytes());
        }
        say(lines);
        code
    }
}

/// What the end of a call found (`None` is written as null: nothing was tried).
#[derive(Default)]
pub(super) struct Outcome {
    pub result: String,
    pub exit: i32,
    pub window: Option<String>,
    pub toast: Option<String>,
    pub others: Option<i64>,
    pub signout: Option<String>,
    /// op.exe was started.
    pub started: bool,
    /// Why op.exe could not be started.
    pub error: String,
    /// The end of op.exe's stderr ([`opexe::Stderr::Tee`] only).
    pub stderr: Vec<u8>,
}

/// How op.exe is started: its environment, its stderr, and its stdin (fed from bytes: the template the entry read from
/// stdin; `NUL`: no item template).
#[derive(Clone)]
pub(super) struct How {
    pub env: opexe::Env,
    pub stderr: opexe::Stderr,
    pub input: opexe::Input,
}

/// The fields an `end` line needs besides the outcome (cloned into the console-close hook).
#[derive(Clone)]
struct EndKey {
    id: String,
    session: Option<String>,
    start_epoch: i64,
}

/// The `end` line, timed now.
fn end_line(key: &EndKey, o: &Outcome) -> String {
    end_line_with(key, o, None)
}

/// The `end` line, with the mark of a call that ran in the holder of a pre-approval.
fn end_line_with(key: &EndKey, o: &Outcome, hold: Option<&log::BatchMark>) -> String {
    let now = time::now();
    log::line(&log::End {
        v: 1,
        id: &key.id,
        event: "end",
        time: &now.iso,
        epoch: now.epoch,
        session: key.session.as_deref(),
        result: &o.result,
        exit: o.exit,
        seconds: (now.epoch - key.start_epoch).max(0),
        window: o.window.clone().map(Value::from),
        toast: o.toast.clone().map(Value::from),
        others: o.others.map(Value::from),
        signout: o.signout.clone().map(Value::from),
        watch: Watch {
            start: None,
            end: None,
        },
        runner: None,
        fallback: None,
        hold,
    })
}

fn run_call(ctx: &Ctx, parsed: &Parsed, mode: Mode, kind: Kind) -> i32 {
    let lang = ctx.lang;
    let op = match opexe::find() {
        Found::At(p) => p,
        Found::Missing(tried) => {
            let m = crate::messages::no_op_exe(lang, tried.as_deref().unwrap_or(""));
            return ctx.refuse("no-op-exe", contract::EXIT_MISSING, false, &[m]);
        }
    };
    let len = cmdline::command_line_len(op.as_os_str(), &opexe::as_os_strs(&parsed.op_args));
    if len > cmdline::MAX_COMMAND_LINE {
        return ctx.refuse(
            "too-long",
            contract::EXIT_USAGE,
            false,
            &crate::messages::too_long(lang, len),
        );
    }

    // op inject without -i reads its template from stdin: read it before the lock (not from a console), to list its
    // references; op.exe gets the same bytes (design 2026-11-17-refs-in-window-design.md §2)
    let op_text = parsed.op_args_text();
    let template_on_stdin = mode == Mode::Desktop && refs::plan(&op_text).stdin;
    // op item create and op item edit read an item template from a pipe or a file: an empty one gives op.exe NUL, so
    // that op does not fail on it (design 2026-12-04-op-stdin-design.md)
    let stdin_plan = stdin::plan(
        stdin::reads_item_template(&op_text),
        console::stdin_caller(),
    );
    // The item template goes without the byte order mark that Windows PowerShell 5.1 puts in front of what it pipes
    let drained = stdin::without_bom(
        stdin_plan,
        ((template_on_stdin && console::stdin_is_readable()) || stdin_plan == stdin::Plan::Drain)
            .then(|| {
                let mut bytes = Vec::new();
                let _ = std::io::stdin().lock().read_to_end(&mut bytes);
                bytes
            }),
    );
    let collected = (mode == Mode::Desktop).then(|| {
        let text = drained
            .as_deref()
            .filter(|_| template_on_stdin)
            .map(String::from_utf8_lossy);
        refs::collect(&op_text, &refs::read_file, text.as_deref())
    });
    let piped_item_template =
        stdin_plan == stdin::Plan::Drain && drained.as_ref().is_some_and(|b| !b.is_empty());
    let target_collected = (mode == Mode::Desktop)
        .then(|| targets::collect(&op_text, piped_item_template))
        .flatten();
    let input = if stdin::null_after(stdin_plan, drained.as_deref()) {
        opexe::Input::Null
    } else {
        drained.map_or(opexe::Input::Inherit, opexe::Input::Bytes)
    };
    let log_refs = collected.as_ref().and_then(refs::Collected::log);
    let log_target = target_collected.as_ref().map(targets::Collected::log);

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
        // The mutex could not be used at all: run without it (two windows may then show at once) rather than block.
        Err(_) => (None, "failed"),
    };

    // Ctrl+C while the lock was being taken: stop before anything is shown or started.
    if console::interrupted() {
        drop(held);
        return ctx.refuse("interrupted", EXIT_INTERRUPTED, false, &[]);
    }

    let start = time::now();
    if held.is_some()
        && let Some(dir) = &ctx.state_dir
    {
        holder::write(
            dir,
            &start.hms,
            &messages::caller_short(lang, ctx.is_claude, ""),
            &ctx.reason,
            &ctx.display,
        );
    }
    ctx.append(log::line(&log::Start {
        v: 1,
        id: &ctx.id,
        event: "start",
        time: &start.iso,
        epoch: start.epoch,
        session: ctx.session.as_deref(),
        mode: mode.as_str(),
        kind: kind.as_str(),
        lock: lock_field,
        caller: &ctx.caller,
        reason: &args::clip(&ctx.reason, 500, "…"),
        args: &ctx.masked,
        refs: log_refs.as_ref(),
        target: log_target.as_ref(),
        batch: None,
    }));

    // Closing the console ends the process a few seconds after the handler: the hook writes `end` (timed then),
    // removes the holder file, and closes any CLI session. The main flow removes the hook before writing its own `end`,
    // under the same lock, so exactly one of them writes it.
    let key = EndKey {
        id: ctx.id.clone(),
        session: ctx.session.clone(),
        start_epoch: start.epoch,
    };
    {
        let key = key.clone();
        let dir = ctx.state_dir.clone();
        let holds = held.is_some();
        let op_close = op.clone();
        let close_sess = mode == Mode::Desktop && holds;
        console::on_close(Box::new(move || {
            if let Some(dir) = &dir {
                let o = Outcome {
                    result: "interrupted".to_owned(),
                    exit: EXIT_CONSOLE_CLOSED,
                    ..Outcome::default()
                };
                log::append(dir, &end_line(&key, &o));
                if holds {
                    holder::remove(dir);
                }
            }
            if close_sess {
                let _ = opexe::close_session(&op_close);
            }
        }));
    }

    // A call that a pre-approval allowed runs in its holder, without a window (design 2026-12-06-batch-approval-design.md
    // §4.2); any other desktop call ends the pre-approval before it runs
    if mode == Mode::Desktop && held.is_some() {
        let stdin = super::hold::has_stdin(&op_text, !matches!(input, opexe::Input::Null));
        match super::hold::try_pass(
            &op,
            &parsed.op_args,
            &super::hold::who_here(),
            &ctx.place.cwd,
            &ctx.reason,
            &ctx.display,
            stdin,
        ) {
            super::hold::Pass::Ran(ran) => {
                let (ended, answer) = *ran;
                let mark = log::BatchMark {
                    id: answer.id.clone(),
                    n: answer.n,
                    of: answer.of,
                    reason: args::clip(&answer.reason, 500, "…"),
                };
                if ended.why != super::hold::INTERRUPTED {
                    say(&[messages::passed(
                        lang,
                        answer.n,
                        answer.of,
                        &time::at(ended.until).hms,
                    )]);
                }
                let o = Outcome {
                    result: super::hold::pass_result(&ended, false).to_owned(),
                    exit: ended.exit,
                    window: Some("skipped".to_owned()),
                    toast: Some("skipped".to_owned()),
                    others: Some(0),
                    signout: Some(if ended.held {
                        "held".to_owned()
                    } else {
                        ended.signout.clone()
                    }),
                    started: true,
                    ..Outcome::default()
                };
                console::without_close_hook(|| {
                    ctx.append(end_line_with(&key, &o, Some(&mark)));
                    if let Some(dir) = &ctx.state_dir {
                        holder::remove(dir);
                    }
                });
                drop(held);
                return ended.exit;
            }
            super::hold::Pass::Over | super::hold::Pass::None => {}
        }
    }
    let facts = Facts {
        time: start.ymd_hms.clone(),
        caller: ctx.facts_caller.clone(),
        herdr: None,
        place: ctx.place.clone(),
        reason: args::clip(&ctx.reason, 200, "…"),
        command: args::clip(&ctx.display, 300, "…"),
        notes: Vec::new(),
        refs: collected.as_ref().and_then(refs::Collected::facts),
        target: target_collected.as_ref().map(targets::Collected::facts),
    };
    let mut o = Outcome::default();
    let how = How {
        env: opexe::Env::Kind(kind),
        stderr: opexe::Stderr::Tee,
        input,
    };
    let code = match mode {
        Mode::Desktop => {
            let call_input = CallInput {
                target: facts.target.clone(),
                refs: facts.refs.clone(),
            };
            let acct = crate::resolve::single_account_selector(std::slice::from_ref(&op_text));
            match super::resolve::prepare(
                &op,
                std::slice::from_ref(&call_input),
                &facts,
                std::slice::from_ref(&ctx.display),
                lang,
                opexe::Env::Kind(kind),
                true,
            ) {
                Ok(prepared) => {
                    if let Some(rs) = &prepared.status {
                        ctx.append(super::resolve::log_line(
                            &ctx.id,
                            ctx.session.as_deref(),
                            &ctx.caller,
                            &ctx.reason,
                            rs,
                        ));
                    }
                    let texts = ui::Both::build_resolved(&facts, &prepared.calls[0]);
                    run_desktop_for(
                        &op,
                        &parsed.op_args,
                        how,
                        lang,
                        Some(&texts),
                        true,
                        acct.as_deref(),
                        &mut o,
                    )
                }
                Err(stopped) => {
                    let stopped = *stopped;
                    ctx.append(super::resolve::log_line(
                        &ctx.id,
                        ctx.session.as_deref(),
                        &ctx.caller,
                        &ctx.reason,
                        &stopped.status,
                    ));
                    o.result = stopped.status.result;
                    o.exit = stopped.code;
                    o.window = Some("skipped".to_owned());
                    o.toast = Some("skipped".to_owned());
                    o.others = Some(stopped.status.others);
                    o.signout = Some(stopped.status.signout);
                    o.error = stopped.error;
                    stopped.code
                }
            }
        }
        Mode::Help => run_plain(&op, &parsed.op_args, how, mode, lang, true, &mut o),
        Mode::Service => run_plain(&op, &parsed.op_args, how, mode, lang, false, &mut o),
    };
    console::without_close_hook(|| {
        ctx.append(end_line(&key, &o));
        if held.is_some()
            && let Some(dir) = &ctx.state_dir
        {
            holder::remove(dir);
        }
    });
    drop(held);
    code
}

/// Waits for op.exe. `tick` runs every 250 ms (and the message queue is served when `with_messages`).
/// After Ctrl+C, op.exe gets two seconds to exit by itself, then it and what it started are terminated. When it ends by
/// itself, what it left running is released from the job. Returns op's exit code.
pub(super) fn wait_op(running: &mut Running, with_messages: bool, mut tick: impl FnMut()) -> i32 {
    let handle = HANDLE(running.child.as_raw_handle());
    let mut interrupted_at: Option<Instant> = None;
    let mut last_tick = Instant::now();
    loop {
        // SAFETY: the process handle stays valid while `running.child` lives.
        let r = unsafe {
            if with_messages {
                MsgWaitForMultipleObjectsEx(
                    Some(&[handle]),
                    TICK.as_millis() as u32,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            } else {
                WaitForSingleObject(handle, TICK.as_millis() as u32)
            }
        };
        if r == WAIT_OBJECT_0 {
            break;
        }
        if with_messages {
            window::pump();
        }
        if last_tick.elapsed() >= TICK {
            last_tick = Instant::now();
            tick();
        }
        if console::interrupted() {
            let at = *interrupted_at.get_or_insert_with(Instant::now);
            if at.elapsed() >= INTERRUPT_GRACE {
                running.kill();
            }
        }
    }
    if interrupted_at.is_none() {
        running.release();
    }
    running
        .child
        .wait()
        .ok()
        .and_then(|s| s.code())
        .unwrap_or(1)
}

/// The `result` and the exit code, once op.exe has run.
fn finish(o: &mut Outcome, code: i32, mode: Mode, stderr_copy: &[u8]) -> i32 {
    if console::interrupted() {
        o.result = "interrupted".to_owned();
        o.exit = EXIT_INTERRUPTED;
        return EXIT_INTERRUPTED;
    }
    let started = Status {
        started: true,
        ..Status::default()
    };
    o.result = result::classify(Some(&started), code, mode, stderr_copy).to_owned();
    o.exit = code;
    code
}

/// op.exe could not be started after `start` was written.
fn start_failed(lang: Lang, err: &std::io::Error, o: &mut Outcome) -> i32 {
    o.error = crate::messages::start_failed(Lang::En, &opexe::short(&err.to_string(), 200));
    say(&[crate::messages::start_failed(lang, &err.to_string())]);
    o.result = result::classify(None, 1, Mode::Desktop, b"").to_owned();
    o.exit = 1;
    1
}

/// Desktop mode: window, toast, op.exe, then sign-out (when `close`). Without texts (a payload without facts) no window
/// and no toast, as in the launcher. The window starts in `lang`; its switch moves to the other language and writes
/// the choice down. The toast stays in `lang`, and goes when the window closes; without a window it stays, the only sign
/// of the call (design `2026-11-18-pass-toasts-design.md` §6).
pub(super) fn run_desktop(
    op: &Path,
    args: &[OsString],
    how: How,
    lang: Lang,
    texts: Option<&ui::Both>,
    close: bool,
    o: &mut Outcome,
) -> i32 {
    run_desktop_for(op, args, how, lang, texts, close, None, o)
}

/// Like [`run_desktop`], passing `account` to `opexe::close_session_for` when closing the CLI session.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_desktop_for(
    op: &Path,
    args: &[OsString],
    how: How,
    lang: Lang,
    texts: Option<&ui::Both>,
    close: bool,
    account: Option<&str>,
    o: &mut Outcome,
) -> i32 {
    let image = opexe::image_name(op);
    // Before op.exe starts, any op.exe is someone else's (but not this exe, if it was installed as op.exe).
    let me = std::env::current_exe().ok();
    let own = std::process::id();
    let mut others = procs::count_named(&image, &[own], me.as_deref()) as i64;
    let win = match texts {
        None => {
            o.window = Some("skipped".to_owned());
            None
        }
        Some(t) => {
            let (w, shown) = show_window(t, lang, others > 0);
            o.window = Some(shown);
            w
        }
    };
    let mut pending = texts.map(|t| toast::start_for_window(t.get(lang).toast.clone()));
    let toast_result = |pending: Option<toast::Pending>| {
        pending.map_or_else(|| "skipped".to_owned(), toast::Pending::result)
    };
    if console::interrupted() {
        // Ctrl+C before op.exe started: no prompt is raised
        close_window(win, &mut pending);
        o.toast = Some(toast_result(pending));
        o.others = Some(others);
        o.result = "interrupted".to_owned();
        o.exit = EXIT_INTERRUPTED;
        return EXIT_INTERRUPTED;
    }
    let mut running = match opexe::start(op, args, how.env, how.stderr, how.input) {
        Ok(r) => r,
        Err(e) => {
            close_window(win, &mut pending);
            o.toast = Some(toast_result(pending));
            o.others = Some(others);
            return start_failed(lang, &e, o);
        }
    };
    o.started = true;
    let pid = running.child.id();
    if let Some(w) = win.as_ref() {
        w.watch(HANDLE(running.child.as_raw_handle()));
    }
    let code = wait_op(&mut running, win.is_some(), || {
        let n = procs::count_named(&image, &[own, pid], me.as_deref()) as i64;
        others = others.max(n);
        if n > 0
            && let Some(w) = win.as_ref()
        {
            w.set_others(true);
        }
    });
    close_window(win, &mut pending);
    o.stderr = running.stderr_copy();
    o.signout = Some(if close {
        let (signout, seen) = opexe::close_session_for(op, account);
        remember_account_for(seen, account.is_some());
        signout
    } else {
        "skipped".to_owned()
    });
    o.toast = Some(toast_result(pending));
    o.others = Some(others);
    let copy = std::mem::take(&mut o.stderr);
    let code = finish(o, code, Mode::Desktop, &copy);
    o.stderr = copy;
    code
}

/// Creates and shows the window, and waits up to half a second for its first frame: the window, and the record's
/// `window` field (`shown`, or why not).
pub(super) fn show_window(
    t: &ui::Both,
    lang: Lang,
    others: bool,
) -> (Option<window::Window>, String) {
    match window::Window::create(t, lang, others, Box::new(remember)) {
        Ok(w) => {
            w.show();
            super::sound::play_configured();
            // The first frame is drawn while the queue is served; `shown` means it was presented.
            let t0 = Instant::now();
            loop {
                window::pump();
                if w.painted() || t0.elapsed() >= Duration::from_millis(500) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            let shown = if w.painted() {
                "shown".to_owned()
            } else {
                "failed: the window was not painted".to_owned()
            };
            (Some(w), shown)
        }
        Err(e) => (None, format!("failed: {}", opexe::short(&e.message(), 120))),
    }
}

/// Closes the window, and its notification with it; a notification without a window stays.
pub(super) fn close_window(win: Option<window::Window>, pending: &mut Option<toast::Pending>) {
    let shown = win.is_some();
    drop(win);
    if shown && let Some(p) = pending.as_mut() {
        p.hide();
    }
}

/// Help and service modes: op.exe without a window. `close` closes a session in case one was opened (help).
pub(super) fn run_plain(
    op: &Path,
    args: &[OsString],
    how: How,
    mode: Mode,
    lang: Lang,
    close: bool,
    o: &mut Outcome,
) -> i32 {
    o.window = Some("skipped".to_owned());
    o.toast = Some("skipped".to_owned());
    o.others = Some(0);
    if console::interrupted() {
        o.result = "interrupted".to_owned();
        o.exit = EXIT_INTERRUPTED;
        return EXIT_INTERRUPTED;
    }
    let mut running = match opexe::start(op, args, how.env, how.stderr, how.input) {
        Ok(r) => r,
        Err(e) => return start_failed(lang, &e, o),
    };
    o.started = true;
    let code = wait_op(&mut running, false, || {});
    let copy = running.stderr_copy();
    o.signout = Some(if close {
        let (signout, seen) = opexe::close_session(op);
        remember_account(seen);
        signout
    } else {
        "skipped".to_owned()
    });
    let code = finish(o, code, mode, &copy);
    o.stderr = copy;
    code
}
