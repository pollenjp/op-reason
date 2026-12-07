//! A batch: several op calls under one approval (design `2026-12-06-batch-approval-design.md` §3). The file that lists
//! them ([`parse`]), what each call does ([`effect`]: the window marks deletions and changes), the line printed on
//! stdout before each call's output ([`header`]) and what the batch did, for the line after it ([`Ran`]).

use serde::Deserialize;

use crate::args::{Mode, normalize};
use crate::contract::{CallStatus, Status};
use crate::refs::{self, Collected, GLOBAL_VALUE_FLAGS};

/// The most calls one batch may hold: the window lists every call it asks for (nothing folded into "and N more"), and
/// the payload of a call from WSL stays below its limit.
pub const MAX_CALLS: usize = 10;
/// The largest batch file read.
pub const FILE_MAX: u64 = 1024 * 1024;

/// A batch, read and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    /// What the calls are for, together (normalized, not empty).
    pub reason: String,
    /// The calls, in the order they run.
    pub calls: Vec<Call>,
}

/// One call of a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    /// op's arguments.
    pub args: Vec<String>,
    /// The call's own reason (normalized, not empty), when it gave one.
    pub own: Option<String>,
}

impl Batch {
    /// The reason of call `i`: its own, else the batch's.
    pub fn reason_of(&self, i: usize) -> &str {
        self.calls[i].own.as_deref().unwrap_or(&self.reason)
    }
}

/// Why a batch file is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// The file could not be read (the error's text).
    Unreadable(String),
    /// Over [`FILE_MAX`] bytes.
    TooBig,
    /// Not the JSON of a batch: the parser's message (unknown fields and wrong types included).
    NotJson(String),
    /// No `reason`, or one that is empty after normalization.
    NoReason,
    /// No `calls`, or an empty list.
    NoCalls,
    /// More than [`MAX_CALLS`] calls.
    TooMany(usize),
    /// Call `n` (from 1) has no arguments.
    NoArgs(usize),
    /// Call `n` gives a `reason` that is empty after normalization.
    EmptyReason(usize),
    /// Call `n` has `--reason` among its arguments (before `--`): op would get it.
    ReasonInArgs(usize),
    /// Call `n` is `op inject` without `-i`: its template would come from stdin, which a batch does not give.
    InjectStdin(usize),
    /// `minutes` belongs to a pre-approval (`--pre-approve`), not to a batch.
    Minutes,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileJson {
    reason: Option<String>,
    calls: Option<Vec<CallJson>>,
    minutes: Option<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallJson {
    args: Option<Vec<String>>,
    reason: Option<String>,
}

/// Reads a batch from the text of its file.
pub fn parse(text: &str) -> Result<Batch, Problem> {
    match parse_file(text)? {
        (_, Some(_)) => Err(Problem::Minutes),
        (b, None) => Ok(b),
    }
}

/// Reads the file of a batch or of a pre-approval: the batch, and the pre-approval's `minutes` as written (checked by
/// [`crate::hold::parse`]).
pub fn parse_file(text: &str) -> Result<(Batch, Option<serde_json::Value>), Problem> {
    let file: FileJson = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| Problem::NotJson(e.to_string()))?;
    let reason = normalize(file.reason.as_deref().unwrap_or(""));
    if reason.is_empty() {
        return Err(Problem::NoReason);
    }
    let raw = file.calls.unwrap_or_default();
    if raw.is_empty() {
        return Err(Problem::NoCalls);
    }
    if raw.len() > MAX_CALLS {
        return Err(Problem::TooMany(raw.len()));
    }
    let mut calls = Vec::with_capacity(raw.len());
    for (i, c) in raw.into_iter().enumerate() {
        let n = i + 1;
        let args = c.args.unwrap_or_default();
        if args.is_empty() {
            return Err(Problem::NoArgs(n));
        }
        let own = match c.reason {
            None => None,
            Some(r) => {
                let r = normalize(&r);
                if r.is_empty() {
                    return Err(Problem::EmptyReason(n));
                }
                Some(r)
            }
        };
        let before: Vec<&String> = args.iter().take_while(|a| a.as_str() != "--").collect();
        if before
            .iter()
            .any(|a| a.as_str() == "--reason" || a.starts_with("--reason="))
        {
            return Err(Problem::ReasonInArgs(n));
        }
        if refs::plan(&args).stdin {
            return Err(Problem::InjectStdin(n));
        }
        calls.push(Call { args, own });
    }
    Ok((Batch { reason, calls }, file.minutes))
}

/// What a call does, as the window marks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Reads, lists, injects, runs: no mark.
    Read,
    /// Creates, edits, moves, shares, grants or revokes something.
    Change,
    /// Deletes or removes something.
    Delete,
}

/// Verbs that delete.
const DELETE: [&str; 3] = ["delete", "remove", "rm"];
/// Verbs that change something.
const CHANGE: [&str; 20] = [
    "add",
    "archive",
    "confirm",
    "create",
    "edit",
    "forget",
    "grant",
    "import",
    "move",
    "provision",
    "reactivate",
    "rename",
    "restore",
    "revoke",
    "rotate",
    "set",
    "share",
    "signout",
    "suspend",
    "update",
];

/// The first three arguments that are not flags, before `--`, skipping the values of op's global flags (pflag reads
/// them so; see [`refs::plan`]). op's plural aliases (`items`, …) are read as their singular.
pub(crate) fn words(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(3);
    let mut i = 0;
    while i < args.len() && out.len() < 3 {
        let a = args[i].as_str();
        if a == "--" {
            break;
        }
        if a == "--account" || GLOBAL_VALUE_FLAGS.contains(&a) {
            i += 2;
            continue;
        }
        if !a.starts_with('-') {
            let w = a.to_ascii_lowercase();
            let w = match w.as_str() {
                "items" | "documents" | "vaults" | "users" | "groups" | "accounts" => {
                    w[..w.len() - 1].to_string()
                }
                _ => w,
            };
            out.push(w);
        }
        i += 1;
    }
    out
}

/// What a call does, from its verb: the second word (`op item delete`), or the third under a group of commands (`op
/// vault user revoke`, `op connect token delete`, `op item template get`). A word in another place, such as an item
/// named "delete", is not a verb.
pub fn effect(args: &[String]) -> Effect {
    let w = words(args);
    let at = match (w.first().map(String::as_str), w.get(1).map(String::as_str)) {
        (Some("connect"), Some("server" | "token" | "group" | "vault"))
        | (Some("vault"), Some("user" | "group"))
        | (Some("group"), Some("user"))
        | (Some("item"), Some("template")) => 2,
        _ => 1,
    };
    match w.get(at).map(String::as_str) {
        Some(v) if DELETE.contains(&v) => Effect::Delete,
        Some(v) if CHANGE.contains(&v) => Effect::Change,
        _ => Effect::Read,
    }
}

/// The line printed on stdout before call `n` of `of`: `==> [n/of] <command> <==` (the masked command, as the window
/// shows it), so that the output of each call stays apart, in order, in one stream (as `head` does for several files).
pub fn header(n: usize, of: usize, command: &str) -> String {
    format!("==> [{n}/{of}] {command} <==\n")
}

/// What a batch did, for the line after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ran {
    /// Every call ran and exited 0.
    All { of: usize },
    /// Call `n` (from 1) failed with `exit`; the calls after it were not run.
    Failed { n: usize, of: usize, exit: i32 },
    /// The batch was stopped (Ctrl+C, a signal, the console closed) during or before call `n`.
    Interrupted { n: usize, of: usize },
}

impl Ran {
    /// From the exit codes of the calls that ran, in order (`None` for a call that was stopped). A batch stops at the
    /// first call that fails, so only the last one can be other than 0.
    pub fn from_exits(exits: &[Option<i32>], of: usize) -> Ran {
        match exits.iter().enumerate().find(|(_, e)| **e != Some(0)) {
            None if exits.len() == of => Ran::All { of },
            None => Ran::Interrupted {
                n: exits.len() + 1,
                of,
            },
            Some((i, None)) => Ran::Interrupted { n: i + 1, of },
            Some((i, Some(exit))) => Ran::Failed {
                n: i + 1,
                of,
                exit: *exit,
            },
        }
    }
}

/// The references of every call together, for the window: each reference once, in the order first seen; each source
/// once; the first `--account` given.
pub fn merge_refs(each: &[Collected]) -> Collected {
    let mut out = Collected::default();
    for c in each {
        for r in &c.list {
            if !out.list.contains(r) {
                out.list.push(r.clone());
            }
        }
        for f in &c.from {
            if !out.from.contains(f) {
                out.from.push(f.clone());
            }
        }
        if out.account.is_none() {
            out.account = c.account.clone();
        }
    }
    out
}

/// The `result` of the `end` record of a call that started, from what the runner said about it: as for one call
/// (`approved`, `denied`, `timeout`, `failed`), and `interrupted` when it has no exit code.
pub fn call_result(cs: &CallStatus) -> &'static str {
    let Some(exit) = cs.exit else {
        return "interrupted";
    };
    let status = Status {
        started: true,
        stderr_match: cs.stderr_match.clone(),
        ..Status::default()
    };
    crate::result::classify(Some(&status), exit as i32, Mode::Desktop, b"")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn reads_a_batch_with_its_reasons() {
        let b = parse(
            "\u{feff}{\"reason\":\"  clean   up\\tthe tokens \",\"calls\":[{\"args\":[\"item\",\"get\",\"a b\"]},{\"args\":[\"item\",\"delete\",\"x\"],\"reason\":\"delete\\nthe old one\"}]}",
        )
        .unwrap();
        assert_eq!(b.reason, "clean up the tokens");
        assert_eq!(b.calls.len(), 2);
        assert_eq!(b.calls[0].args, s(&["item", "get", "a b"]));
        assert_eq!(b.calls[0].own, None);
        assert_eq!(b.reason_of(0), "clean up the tokens");
        assert_eq!(b.calls[1].own.as_deref(), Some("delete the old one"));
        assert_eq!(b.reason_of(1), "delete the old one");
    }

    #[test]
    fn refuses_what_is_not_a_batch() {
        assert!(matches!(parse("nope"), Err(Problem::NotJson(_))));
        assert!(matches!(parse("[1]"), Err(Problem::NotJson(_))));
        let typo = parse(r#"{"reason":"r","calls":[{"arg":["x"]}]}"#);
        match typo {
            Err(Problem::NotJson(m)) => assert!(m.contains("arg"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            parse(r#"{"reason":"r","calls":[],"more":1}"#),
            Err(Problem::NotJson(_))
        ));
        assert_eq!(
            parse(r#"{"reason":"r","calls":[{"args":["whoami"]}],"minutes":5}"#),
            Err(Problem::Minutes),
            "minutes belong to a pre-approval"
        );
        assert!(matches!(
            parse(r#"{"reason":"r","calls":[{"args":[1]}]}"#),
            Err(Problem::NotJson(_))
        ));
    }

    #[test]
    fn refuses_a_batch_without_its_parts() {
        assert_eq!(
            parse(r#"{"calls":[{"args":["x"]}]}"#),
            Err(Problem::NoReason)
        );
        assert_eq!(
            parse(r#"{"reason":" \t ","calls":[{"args":["x"]}]}"#),
            Err(Problem::NoReason)
        );
        assert_eq!(parse(r#"{"reason":"r"}"#), Err(Problem::NoCalls));
        assert_eq!(parse(r#"{"reason":"r","calls":[]}"#), Err(Problem::NoCalls));
        assert_eq!(
            parse(r#"{"reason":"r","calls":[{"args":["x"]},{}]}"#),
            Err(Problem::NoArgs(2))
        );
        assert_eq!(
            parse(r#"{"reason":"r","calls":[{"args":[]}]}"#),
            Err(Problem::NoArgs(1))
        );
        assert_eq!(
            parse(r#"{"reason":"r","calls":[{"args":["x"],"reason":"  "}]}"#),
            Err(Problem::EmptyReason(1))
        );
    }

    #[test]
    fn at_most_ten_calls() {
        let calls = |n: usize| {
            let one = r#"{"args":["whoami"]}"#;
            format!(r#"{{"reason":"r","calls":[{}]}}"#, vec![one; n].join(","))
        };
        assert_eq!(parse(&calls(MAX_CALLS)).unwrap().calls.len(), MAX_CALLS);
        assert_eq!(parse(&calls(MAX_CALLS + 1)), Err(Problem::TooMany(11)));
    }

    #[test]
    fn refuses_a_reason_in_the_arguments_and_inject_from_stdin() {
        assert_eq!(
            parse(r#"{"reason":"r","calls":[{"args":["read","--reason","x","op://v/i/f"]}]}"#),
            Err(Problem::ReasonInArgs(1))
        );
        assert_eq!(
            parse(r#"{"reason":"r","calls":[{"args":["whoami"]},{"args":["read","--reason=x"]}]}"#),
            Err(Problem::ReasonInArgs(2))
        );
        // after --, the arguments belong to the command of op run
        assert!(
            parse(r#"{"reason":"r","calls":[{"args":["run","--","tool","--reason","x"]}]}"#)
                .is_ok()
        );
        assert_eq!(
            parse(r#"{"reason":"r","calls":[{"args":["inject","-o",".env"]}]}"#),
            Err(Problem::InjectStdin(1))
        );
        assert!(
            parse(r#"{"reason":"r","calls":[{"args":["inject","-i","t.tpl","-o",".env"]}]}"#)
                .is_ok()
        );
    }

    #[test]
    fn effects_follow_the_verb() {
        assert_eq!(effect(&s(&["read", "op://v/i/f"])), Effect::Read);
        assert_eq!(effect(&s(&["item", "get", "delete"])), Effect::Read);
        assert_eq!(effect(&s(&["item", "list"])), Effect::Read);
        assert_eq!(effect(&s(&["item", "delete", "x"])), Effect::Delete);
        assert_eq!(effect(&s(&["items", "delete", "x"])), Effect::Delete);
        assert_eq!(
            effect(&s(&["item", "delete", "x", "--archive"])),
            Effect::Delete
        );
        assert_eq!(
            effect(&s(&["--account", "my", "document", "delete", "d"])),
            Effect::Delete
        );
        assert_eq!(effect(&s(&["item", "edit", "x", "a=b"])), Effect::Change);
        assert_eq!(
            effect(&s(&["item", "create", "--vault", "v"])),
            Effect::Change
        );
        assert_eq!(
            effect(&s(&["item", "move", "x", "--current-vault", "a"])),
            Effect::Change
        );
        assert_eq!(
            effect(&s(&["vault", "user", "revoke", "--vault", "v"])),
            Effect::Change
        );
        assert_eq!(effect(&s(&["vault", "user", "list", "v"])), Effect::Read);
        assert_eq!(
            effect(&s(&["connect", "token", "delete", "t"])),
            Effect::Delete
        );
        assert_eq!(
            effect(&s(&["group", "user", "grant", "--group", "g"])),
            Effect::Change
        );
        assert_eq!(
            effect(&s(&["item", "template", "get", "Login"])),
            Effect::Read
        );
        assert_eq!(
            effect(&s(&["--format", "json", "vault", "delete", "v"])),
            Effect::Delete
        );
        assert_eq!(effect(&s(&["run", "--", "rm", "-rf", "x"])), Effect::Read);
        assert_eq!(effect(&s(&["whoami"])), Effect::Read);
        assert_eq!(effect(&s(&["ITEM", "DELETE", "x"])), Effect::Delete);
    }

    #[test]
    fn the_header_names_the_call() {
        assert_eq!(
            header(2, 3, "op item get x --vault Private"),
            "==> [2/3] op item get x --vault Private <==\n"
        );
    }

    #[test]
    fn references_of_every_call_together() {
        use crate::refs::Source;
        let a = Collected {
            list: vec!["op://v/a/f".into(), "op://v/b/f".into()],
            from: vec![Source::Args],
            account: None,
        };
        let b = Collected {
            list: vec!["op://v/b/f".into(), "op://v/c/f".into()],
            from: vec![Source::Args, Source::File("t.tpl".into())],
            account: Some("my".into()),
        };
        let m = merge_refs(&[a, Collected::default(), b]);
        assert_eq!(m.list, vec!["op://v/a/f", "op://v/b/f", "op://v/c/f"]);
        assert_eq!(m.from, vec![Source::Args, Source::File("t.tpl".into())]);
        assert_eq!(m.account.as_deref(), Some("my"));
    }

    #[test]
    fn the_result_of_a_call_of_a_batch() {
        let cs = |exit: Option<i64>, m: Option<&str>| CallStatus {
            started: true,
            exit,
            stderr_match: m.map(String::from),
            ..CallStatus::default()
        };
        assert_eq!(call_result(&cs(Some(0), None)), "approved");
        assert_eq!(call_result(&cs(Some(1), Some("denied"))), "denied");
        assert_eq!(call_result(&cs(Some(1), Some("timeout"))), "timeout");
        assert_eq!(call_result(&cs(Some(1), None)), "failed");
        assert_eq!(call_result(&cs(None, None)), "interrupted");
    }

    #[test]
    fn what_the_batch_did() {
        assert_eq!(Ran::from_exits(&[Some(0), Some(0)], 2), Ran::All { of: 2 });
        assert_eq!(
            Ran::from_exits(&[Some(0), Some(1)], 3),
            Ran::Failed {
                n: 2,
                of: 3,
                exit: 1
            }
        );
        assert_eq!(
            Ran::from_exits(&[Some(0), None], 3),
            Ran::Interrupted { n: 2, of: 3 }
        );
        assert_eq!(
            Ran::from_exits(&[Some(0)], 3),
            Ran::Interrupted { n: 2, of: 3 }
        );
        assert_eq!(Ran::from_exits(&[], 2), Ran::Interrupted { n: 1, of: 2 });
    }
}
