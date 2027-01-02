//! A pre-approval (design `2026-12-06-batch-approval-design.md` §4): calls declared ahead; the first runs at once, the
//! others may then run as ordinary op calls, without a window, for a few minutes. A holder process (`op-reason.exe
//! --hold`) keeps the approval and starts every `op.exe` of the pre-approval.
//!
//! The portable parts: the file ([`parse`]: a batch file with `minutes`, two calls or more, data commands only, one
//! account), who calls ([`who_claude`], [`who_parent`]), the holder's book of declared calls and what counts as the same
//! call ([`Book::decide`]), and the wire between a call and the holder ([`Request`], [`Answer`], [`Frame`]).

use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::batch::{self, Batch};
use crate::{refs, stdin};

/// How long a pre-approval lasts when the file does not say.
pub const DEFAULT_MINUTES: u64 = 5;
/// The longest a pre-approval may last: below the ten idle minutes after which 1Password's CLI session ends.
pub const MAX_MINUTES: u64 = 10;
/// A pre-approval has a call to run now and at least one for later.
pub const MIN_CALLS: usize = 2;
/// The commands that may be pre-approved: they read or write data and start nothing else. `run`, `inject` and `plugin`
/// read templates or start programs, whose effect the window could not show ahead.
pub const COMMANDS: [&str; 8] = [
    "read", "item", "document", "vault", "user", "group", "account", "whoami",
];
/// The environment variable that carries the holder's plan (`op-reason.exe --hold`).
pub const ENV_HOLD: &str = "OPREASON_HOLD";
/// The argument of the holder's face.
pub const HOLD_ARG: &str = "--hold";
/// The file (in `%LOCALAPPDATA%\op-reason`) that names the holder while it lives: its process and its pipe.
pub const HOLD_FILE: &str = "hold.json";
/// The prefix of the holder's pipe; a random part follows.
pub const PIPE_PREFIX: &str = r"\\.\pipe\op-reason-hold-";
/// Tests only: the length of a pre-approval in seconds (at most [`MAX_MINUTES`]), instead of the file's minutes.
pub const ENV_SECONDS: &str = "OPREASON_HOLD_SECONDS";

/// A pre-approval, read and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub batch: Batch,
    pub minutes: u64,
}

/// Why a pre-approval's file is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// What would refuse it as a batch (`minutes` aside).
    Batch(batch::Problem),
    /// Only one call: nothing to approve ahead.
    OneCall,
    /// `minutes` is not a whole number from 1 to [`MAX_MINUTES`] (as written).
    Minutes(String),
    /// Call `n` (from 1) runs a command that may not be pre-approved (the command).
    Command(usize, String),
    /// The calls do not all use the same `--account` (or none): another account would bring 1Password's prompt
    /// without op-reason's window.
    Accounts,
}

/// The command a call runs (`read`, `item`, …), lowercased, op's plural aliases as their singular; empty without one.
pub fn command(args: &[String]) -> String {
    let sub = refs::plan(args)
        .subcommand
        .unwrap_or_default()
        .to_ascii_lowercase();
    match sub.as_str() {
        "items" | "documents" | "vaults" | "users" | "groups" | "accounts" => {
            sub[..sub.len() - 1].to_string()
        }
        _ => sub,
    }
}

/// Reads a pre-approval from the text of its file.
pub fn parse(text: &str) -> Result<Plan, Problem> {
    let (batch, minutes) = batch::parse_file(text).map_err(Problem::Batch)?;
    if batch.calls.len() < MIN_CALLS {
        return Err(Problem::OneCall);
    }
    let minutes = match minutes {
        None => DEFAULT_MINUTES,
        Some(v) => match v.as_u64() {
            Some(m) if (1..=MAX_MINUTES).contains(&m) => m,
            _ => return Err(Problem::Minutes(v.to_string())),
        },
    };
    for (i, c) in batch.calls.iter().enumerate() {
        let cmd = command(&c.args);
        if !COMMANDS.contains(&cmd.as_str()) {
            return Err(Problem::Command(i + 1, cmd));
        }
    }
    let first = account(&batch.calls[0].args);
    if batch.calls.iter().any(|c| account(&c.args) != first) {
        return Err(Problem::Accounts);
    }
    Ok(Plan { batch, minutes })
}

/// The call may read data from stdin: an item template (`item create`, `item edit`), a document's content (`document
/// create`, `document edit`), the template of `op inject` without `-i`. A call that passes gets `NUL` as stdin, so such
/// a call never passes when its caller gives it something there (design §4.4).
pub fn reads_stdin(args: &[String]) -> bool {
    let w = batch::words(args);
    stdin::reads_item_template(args)
        || refs::plan(args).stdin
        || matches!(
            (w.first().map(String::as_str), w.get(1).map(String::as_str)),
            (Some("document"), Some("create" | "edit"))
        )
}

/// The end of a pre-approval as the holder keeps it: never more than [`MAX_MINUTES`] after `now`, whatever a payload
/// says.
pub fn clamp_until(until: i64, now: i64) -> i64 {
    until.min(now + (MAX_MINUTES * 60) as i64)
}

/// The call's `--account` (the last one before `--`), as op reads it.
pub fn account(args: &[String]) -> Option<String> {
    refs::plan(args).account
}

/// Who calls, for Claude Code (design §4.3): its process ID, its start time and its session.
pub fn who_claude(pid: u32, start: u64, session: Option<&str>) -> String {
    format!("claude:{pid}:{start}:{}", session.unwrap_or("-"))
}

/// Who calls, for a person or another program: the entry's parent process (its ID and start time), that is the same
/// shell or script.
pub fn who_parent(pid: u32, start: u64) -> String {
    format!("parent:{pid}:{start}")
}

/// What the holder decides about a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// It is the declared call with this index: it runs in the holder, without a window.
    Pass(usize),
    /// The time is over.
    Expired,
    /// Another caller.
    OtherCaller,
    /// Another current directory.
    OtherPlace,
    /// No declared call that is not used yet has these arguments.
    NotDeclared,
}

impl Decision {
    /// The `why` of the `pre-approval` record that ends it (not for [`Decision::Pass`]).
    pub fn why(self) -> &'static str {
        match self {
            Decision::Pass(_) => "",
            Decision::Expired => "expired",
            Decision::OtherCaller => "other-caller",
            Decision::OtherPlace => "other-place",
            Decision::NotDeclared => "not-declared",
        }
    }
}

/// The holder's book: the declared calls, which are used, who declared them, where, and until when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    pub calls: Vec<Vec<String>>,
    pub used: Vec<bool>,
    pub who: String,
    pub cwd: String,
    /// The end (UNIX seconds).
    pub until: i64,
}

impl Book {
    pub fn new(calls: Vec<Vec<String>>, who: String, cwd: String, until: i64) -> Book {
        let used = vec![false; calls.len()];
        Book {
            calls,
            used,
            who,
            cwd,
            until,
        }
    }

    /// Whether this call is a declared one (design §4.3): the time is not over, the caller and the directory are the
    /// declaring ones, and its arguments equal, element by element, those of a declared call not used yet (the first
    /// such one).
    pub fn decide(&self, who: &str, cwd: &str, args: &[String], now: i64) -> Decision {
        if now >= self.until {
            return Decision::Expired;
        }
        if who != self.who {
            return Decision::OtherCaller;
        }
        if cwd != self.cwd {
            return Decision::OtherPlace;
        }
        self.calls
            .iter()
            .zip(&self.used)
            .position(|(c, used)| !*used && c.as_slice() == args)
            .map_or(Decision::NotDeclared, Decision::Pass)
    }

    /// Marks call `i` used: it never passes again.
    pub fn take(&mut self, i: usize) {
        if let Some(u) = self.used.get_mut(i) {
            *u = true;
        }
    }

    /// How many declared calls are not used yet.
    pub fn left(&self) -> usize {
        self.used.iter().filter(|u| !**u).count()
    }
}

/// What a call asks the holder: one JSON line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    /// `first` (the declaring call: run the first call with the window that lists them all), `pass` (a later call), or
    /// `end` (end the pre-approval now).
    pub op: String,
    /// Who calls ([`who_claude`], [`who_parent`]).
    #[serde(default)]
    pub who: String,
    /// The caller's current directory, as its records show it.
    #[serde(default)]
    pub cwd: String,
    /// op's arguments, each UTF-8 then base64.
    #[serde(default)]
    pub args64: Vec<String>,
    /// The call's reason and its masked command (shown in the status window and recorded).
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub command: String,
}

/// The holder's answer: one JSON line. `ok`: the call runs in the holder (frames follow); otherwise `why` says why it
/// does not, and the pre-approval has ended (signed out) when `ended`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub ok: bool,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub ended: bool,
    /// The pre-approval's id and the call's place in it (from 1), for the records.
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub n: usize,
    #[serde(default)]
    pub of: usize,
    /// The pre-approval's reason.
    #[serde(default)]
    pub reason: String,
}

/// The end of a call that ran in the holder (the last frame).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    /// op's exit code (1 when op.exe could not be started).
    pub exit: i32,
    /// `denied`, `timeout` or null: what op's stderr said.
    #[serde(default, rename = "stderrMatch")]
    pub stderr_match: Option<String>,
    /// When it started and ended (UNIX seconds).
    #[serde(default)]
    pub start: i64,
    #[serde(default)]
    pub end: i64,
    /// The pre-approval goes on: its end and the calls left. Otherwise `why` says why it ended.
    #[serde(default)]
    pub held: bool,
    #[serde(default)]
    pub until: i64,
    #[serde(default)]
    pub left: usize,
    #[serde(default)]
    pub why: String,
    /// The first call's window: `shown`, or why not (for its record).
    #[serde(default)]
    pub window: String,
    /// The sign-out when the pre-approval ended with this call.
    #[serde(default)]
    pub signout: String,
    /// The first call: the most other op.exe processes seen while it ran (a prompt without the window may be theirs).
    #[serde(default)]
    pub others: i64,
}

/// A piece of a call's output, or its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    End(Ended),
}

/// The longest JSON line or frame read: a reply or a request is small, a frame of output is at most this.
pub const WIRE_MAX: usize = 1024 * 1024;

const KIND_STDOUT: u8 = 1;
const KIND_STDERR: u8 = 2;
const KIND_END: u8 = 3;

/// Writes a value as one JSON line.
pub fn write_line<T: Serialize>(w: &mut impl Write, value: &T) -> io::Result<()> {
    let mut text = serde_json::to_vec(value).map_err(io::Error::other)?;
    text.push(b'\n');
    w.write_all(&text)?;
    w.flush()
}

/// Reads one JSON line (byte by byte, so that nothing after it is taken from the stream).
pub fn read_line<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<T> {
    let mut line = Vec::new();
    let mut b = [0u8; 1];
    loop {
        match r.read(&mut b)? {
            0 => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            _ if b[0] == b'\n' => break,
            _ => {
                line.push(b[0]);
                if line.len() > WIRE_MAX {
                    return Err(io::Error::other("line too long"));
                }
            }
        }
    }
    serde_json::from_slice(&line).map_err(io::Error::other)
}

/// Writes a frame: its kind (one byte), the length of its data (four bytes, little-endian) and the data.
pub fn write_frame(w: &mut impl Write, frame: &Frame) -> io::Result<()> {
    let (kind, data) = match frame {
        Frame::Stdout(d) => (KIND_STDOUT, d.clone()),
        Frame::Stderr(d) => (KIND_STDERR, d.clone()),
        Frame::End(e) => (KIND_END, serde_json::to_vec(e).map_err(io::Error::other)?),
    };
    let len = u32::try_from(data.len()).map_err(io::Error::other)?;
    let mut out = Vec::with_capacity(5 + data.len());
    out.push(kind);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&data);
    w.write_all(&out)?;
    w.flush()
}

/// Reads a frame; `None` at the end of the stream.
pub fn read_frame(r: &mut impl Read) -> io::Result<Option<Frame>> {
    let mut head = [0u8; 5];
    let mut got = 0;
    while got < head.len() {
        match r.read(&mut head[got..])? {
            0 if got == 0 => return Ok(None),
            0 => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            n => got += n,
        }
    }
    let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if len > WIRE_MAX {
        return Err(io::Error::other("frame too long"));
    }
    let mut data = vec![0u8; len];
    r.read_exact(&mut data)?;
    Ok(Some(match head[0] {
        KIND_STDOUT => Frame::Stdout(data),
        KIND_STDERR => Frame::Stderr(data),
        KIND_END => Frame::End(serde_json::from_slice(&data).map_err(io::Error::other)?),
        k => return Err(io::Error::other(format!("unknown frame kind {k}"))),
    }))
}

/// One rendered target/reference line under a step of a pre-approval, passed from the declaring process to the holder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldStepLink {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Trailing emphasis text (e.g. `"— not found"` / `"— 見つかりません"`) styled bold in the caution color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caution_suffix: Option<String>,
}

/// The rendered target/reference lines of one step of a pre-approval in English and Japanese (`HoldPlan.steps`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldStepLinks {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub en: Vec<HoldStepLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub en_more: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ja: Vec<HoldStepLink>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ja_more: Option<String>,
}

/// The holder's plan in `OPREASON_HOLD`: what the declaring call hands the holder it starts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HoldPlan {
    /// The pre-approval's id (the declaring call's).
    pub id: String,
    /// The pipe the holder serves ([`PIPE_PREFIX`] and a random part).
    pub pipe: String,
    /// The process allowed to send the first request (the declaring `op-reason.exe`).
    pub declarer: u32,
    /// Who declared, and where ([`Request::who`], [`Request::cwd`]).
    pub who: String,
    pub cwd: String,
    /// The end (UNIX seconds).
    pub until: i64,
    /// The language of its windows and texts (`en`, `ja`), unless one is chosen in the window.
    pub lang: String,
    /// `op.exe`'s Windows path.
    pub op: String,
    /// The calls, as a batch's payload carries them, and the facts of the window (the pre-approval's reason).
    pub calls: Vec<crate::contract::BatchCall>,
    pub facts: crate::contract::Facts,
    /// Where the holder writes the `pre-approval` record of the end: the log directory of the declaring side (a
    /// Windows path; for a call from WSL, its state directory through `\\wsl.localhost\…`).
    pub log_dir: String,
    /// The declaring caller and session, for that record.
    #[serde(default)]
    pub caller: Option<crate::log::Caller>,
    #[serde(default)]
    pub session: Option<String>,
    /// Pre-computed per-step target/reference links from the declaring process (after any pre-stage resolution).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<HoldStepLinks>,
}

/// `hold.json`: the holder while it lives.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldFile {
    pub pid: u32,
    /// The holder's start time (the system's creation time of its process), so that a reused PID is not taken for it.
    #[serde(default)]
    pub created: u64,
    pub pipe: String,
    pub id: String,
    pub until: i64,
}

/// What `minutes` and the tests' override give, in seconds.
pub fn seconds(minutes: u64, env: &dyn Fn(&str) -> Option<String>) -> i64 {
    let max = (MAX_MINUTES * 60) as i64;
    env(ENV_SECONDS)
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|s| (1..=max).contains(s))
        .unwrap_or((minutes.min(MAX_MINUTES) * 60) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|a| a.to_string()).collect()
    }

    fn file(calls: &str, extra: &str) -> String {
        format!(r#"{{"reason":"tidy up the tokens","calls":[{calls}]{extra}}}"#)
    }

    const TWO: &str =
        r#"{"args":["item","get","a","--vault","v"]},{"args":["item","delete","b","--vault","v"]}"#;

    #[test]
    fn reads_a_pre_approval() {
        let p = parse(&file(TWO, "")).unwrap();
        assert_eq!(p.minutes, DEFAULT_MINUTES);
        assert_eq!(p.batch.calls.len(), 2);
        assert_eq!(parse(&file(TWO, r#","minutes":10"#)).unwrap().minutes, 10);
        assert_eq!(parse(&file(TWO, r#","minutes":1"#)).unwrap().minutes, 1);
    }

    #[test]
    fn refuses_what_cannot_be_approved_ahead() {
        assert_eq!(
            parse(&file(r#"{"args":["whoami"]}"#, "")),
            Err(Problem::OneCall)
        );
        for bad in ["0", "11", "2.5", "\"5\"", "-1"] {
            assert_eq!(
                parse(&file(TWO, &format!(r#","minutes":{bad}"#))),
                Err(Problem::Minutes(bad.to_string())),
                "{bad}"
            );
        }
        assert_eq!(
            parse(&file(
                r#"{"args":["item","get","a"]},{"args":["run","--","env"]}"#,
                ""
            )),
            Err(Problem::Command(2, "run".into()))
        );
        assert_eq!(
            parse(&file(
                r#"{"args":["inject","-i","t.tpl"]},{"args":["whoami"]}"#,
                ""
            )),
            Err(Problem::Command(1, "inject".into()))
        );
        assert_eq!(
            parse(&file(
                r#"{"args":["plugin","run","--","gh"]},{"args":["whoami"]}"#,
                ""
            )),
            Err(Problem::Command(1, "plugin".into()))
        );
        assert_eq!(
            parse(&file(r#"{"args":["whoami"]},{"args":["signout"]}"#, "")),
            Err(Problem::Command(2, "signout".into()))
        );
        assert_eq!(
            parse(&file(
                r#"{"args":["item","get","a","--account","x"]},{"args":["item","get","b"]}"#,
                ""
            )),
            Err(Problem::Accounts)
        );
        assert!(
            parse(&file(
                r#"{"args":["--account","x","items","get","a"]},{"args":["read","op://v/i/f","--account=x"]}"#,
                ""
            ))
            .is_ok(),
            "one account, plural aliases"
        );
        assert!(matches!(
            parse(&file(TWO, r#","more":1"#)),
            Err(Problem::Batch(batch::Problem::NotJson(_)))
        ));
    }

    #[test]
    fn the_same_call_from_the_same_caller_in_the_same_place() {
        let mut b = Book::new(
            vec![
                s(&["item", "get", "a"]),
                s(&["item", "delete", "b"]),
                s(&["item", "delete", "b"]),
            ],
            who_claude(10, 77, Some("sess")),
            "~/src/r".into(),
            1000,
        );
        b.take(0);
        let me = who_claude(10, 77, Some("sess"));
        assert_eq!(
            b.decide(&me, "~/src/r", &s(&["item", "get", "a"]), 10),
            Decision::NotDeclared,
            "used"
        );
        assert_eq!(
            b.decide(&me, "~/src/r", &s(&["item", "delete", "b"]), 10),
            Decision::Pass(1)
        );
        b.take(1);
        assert_eq!(
            b.decide(&me, "~/src/r", &s(&["item", "delete", "b"]), 10),
            Decision::Pass(2),
            "declared twice: twice"
        );
        assert_eq!(
            b.decide(
                &me,
                "~/src/r",
                &s(&["item", "delete", "b", "--vault", "v"]),
                10
            ),
            Decision::NotDeclared,
            "one more argument"
        );
        assert_eq!(
            b.decide(&me, "~/src/r", &s(&["item", "delete", "B"]), 10),
            Decision::NotDeclared,
            "case counts"
        );
        assert_eq!(
            b.decide(
                &who_claude(10, 78, Some("sess")),
                "~/src/r",
                &s(&["item", "delete", "b"]),
                10
            ),
            Decision::OtherCaller,
            "a reused PID"
        );
        assert_eq!(
            b.decide(
                &who_claude(10, 77, Some("other")),
                "~/src/r",
                &s(&["item", "delete", "b"]),
                10
            ),
            Decision::OtherCaller,
            "another session"
        );
        assert_eq!(
            b.decide(
                &who_parent(10, 77),
                "~/src/r",
                &s(&["item", "delete", "b"]),
                10
            ),
            Decision::OtherCaller
        );
        assert_eq!(
            b.decide(&me, "~/src/other", &s(&["item", "delete", "b"]), 10),
            Decision::OtherPlace
        );
        assert_eq!(
            b.decide(&me, "~/src/r", &s(&["item", "delete", "b"]), 1000),
            Decision::Expired
        );
        assert_eq!(b.left(), 1);
        b.take(2);
        assert_eq!(b.left(), 0);
    }

    #[test]
    fn the_wire_keeps_lines_and_frames_apart() {
        let mut buf = Vec::new();
        let req = Request {
            op: "pass".into(),
            who: who_parent(1, 2),
            cwd: "/w".into(),
            args64: vec!["aXRlbQ==".into()],
            reason: "読む".into(),
            command: "op item".into(),
        };
        write_line(&mut buf, &req).unwrap();
        write_frame(&mut buf, &Frame::Stdout(b"value\n".to_vec())).unwrap();
        write_frame(&mut buf, &Frame::Stderr(Vec::new())).unwrap();
        let end = Ended {
            exit: 3,
            stderr_match: Some("denied".into()),
            held: true,
            until: 99,
            left: 1,
            ..Ended::default()
        };
        write_frame(&mut buf, &Frame::End(end.clone())).unwrap();
        let mut r = buf.as_slice();
        let back: Request = read_line(&mut r).unwrap();
        assert_eq!(back, req);
        assert_eq!(
            read_frame(&mut r).unwrap(),
            Some(Frame::Stdout(b"value\n".to_vec()))
        );
        assert_eq!(read_frame(&mut r).unwrap(), Some(Frame::Stderr(Vec::new())));
        assert_eq!(read_frame(&mut r).unwrap(), Some(Frame::End(end)));
        assert_eq!(read_frame(&mut r).unwrap(), None);
        assert!(read_line::<Request>(&mut &b"{\"op\":"[..]).is_err());
        assert!(read_frame(&mut &[1u8, 9, 0][..]).is_err(), "a cut head");
        assert!(
            read_frame(&mut &[7u8, 0, 0, 0, 0][..]).is_err(),
            "an unknown kind"
        );
    }

    #[test]
    fn calls_that_read_stdin() {
        for args in [
            &["item", "create", "--vault", "v"][..],
            &["items", "edit", "x"],
            &["document", "create", "-", "--title", "t"],
            &["documents", "edit", "doc"],
            &["--account", "a", "document", "create"],
            &["inject"],
        ] {
            assert!(reads_stdin(&s(args)), "{args:?}");
        }
        for args in [
            &["item", "get", "x"][..],
            &["document", "get", "doc"],
            &["document", "delete", "doc"],
            &["read", "op://v/i/f"],
            &["inject", "-i", "t.tpl"],
            &["whoami"],
        ] {
            assert!(!reads_stdin(&s(args)), "{args:?}");
        }
    }

    #[test]
    fn the_end_is_never_more_than_ten_minutes_ahead() {
        assert_eq!(clamp_until(1_000 + 60, 1_000), 1_060);
        assert_eq!(clamp_until(1_000 + 86_400, 1_000), 1_600);
        assert_eq!(clamp_until(10, 1_000), 10, "an end in the past stays");
    }

    #[test]
    fn the_tests_may_shorten_it_never_lengthen_it() {
        let none = |_: &str| None;
        assert_eq!(seconds(5, &none), 300);
        let three = |_: &str| Some("3".to_string());
        assert_eq!(seconds(5, &three), 3);
        let long = |_: &str| Some("6000".to_string());
        assert_eq!(seconds(5, &long), 300);
        let junk = |_: &str| Some("x".to_string());
        assert_eq!(seconds(2, &junk), 120);
    }

    #[test]
    fn hold_plan_steps_default_empty_and_round_trip() {
        let old: HoldPlan = serde_json::from_str(
            r#"{"id":"h","pipe":"p","declarer":1,"who":"w","cwd":"/w","until":10,"lang":"en","op":"op.exe","calls":[],"facts":{"time":"","caller":{"type":"human","pid":null,"session":null,"detail":null},"herdr":null,"place":{"repo":null,"branch":null,"cwd":"/w"},"reason":"r","command":"op x","notes":[]},"log_dir":""}"#,
        )
        .unwrap();
        assert!(old.steps.is_empty());
        let mut plan = old;
        plan.steps.push(HoldStepLinks {
            en: vec![
                HoldStepLink {
                    text: "deploy token · Private (kv2xr7c3fy6bqpuxl5ttm4wa3e)".into(),
                    url: Some("onepassword://view-item?a=ABCDEFGHIJKLMNOPQRSTUVWXYZ&v=abcdefghijklmnopqrstuvwxyz&i=kv2xr7c3fy6bqpuxl5ttm4wa3e".into()),
                    caution_suffix: None,
                },
                HoldStepLink {
                    text: "missing-item (vault Private) — not found".into(),
                    url: None,
                    caution_suffix: Some("— not found".into()),
                },
            ],
            en_more: None,
            ja: vec![
                HoldStepLink {
                    text: "deploy token · Private (kv2xr7c3fy6bqpuxl5ttm4wa3e)".into(),
                    url: Some("onepassword://view-item?a=ABCDEFGHIJKLMNOPQRSTUVWXYZ&v=abcdefghijklmnopqrstuvwxyz&i=kv2xr7c3fy6bqpuxl5ttm4wa3e".into()),
                    caution_suffix: None,
                },
                HoldStepLink {
                    text: "missing-item (保管庫 Private) — 見つかりません".into(),
                    url: None,
                    caution_suffix: Some("— 見つかりません".into()),
                },
            ],
            ja_more: None,
        });
        let json = serde_json::to_string(&plan).unwrap();
        let back: HoldPlan = serde_json::from_str(&json).unwrap();
        assert_eq!(back, plan);
        // Legacy HoldStepLink JSON without `caution_suffix` still deserializes cleanly with `None`.
        let legacy: HoldStepLink =
            serde_json::from_str(r#"{"text":"op://$ENV/db/password"}"#).unwrap();
        assert_eq!(
            legacy,
            HoldStepLink {
                text: "op://$ENV/db/password".into(),
                url: None,
                caution_suffix: None,
            }
        );
        assert!(
            !serde_json::to_string(&legacy)
                .unwrap()
                .contains("caution_suffix"),
            "None caution_suffix is omitted from JSON"
        );
    }
}
