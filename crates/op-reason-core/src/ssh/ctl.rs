//! The relay's control pipe (design `2026-12-10-forget-answers-design.md` §4): the settings list the answers that the
//! relay remembers and forget them, one request per connection, a line of JSON each way. The pipe is for the current
//! user only and SSH never reaches it; the agent's pipe gets no new message.

use serde::{Deserialize, Serialize};

use crate::ssh::decide::{Answer, Book, Named, ProcId, Remembered};

/// The longest request the relay reads.
pub const MAX_LINE: usize = 64 * 1024;

/// The control pipe of the relay with process ID `pid`.
pub fn pipe_name(pid: u32) -> String {
    format!(r"\\.\pipe\op-reason-ssh-relay-ctl-{pid}")
}

/// Which answers to forget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Which {
    /// These record IDs.
    Ids(Vec<String>),
    /// Every answer.
    All,
}

/// A request of the settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// The answers remembered now.
    List,
    /// Forget answers. `from`: `cli`, `window` or `tray`; `caller`: `human` or `claude` (for the record).
    Forget {
        which: Which,
        from: String,
        caller: String,
    },
}

/// The request's JSON.
#[derive(Debug, Default, Serialize, Deserialize)]
struct RequestJson {
    v: u32,
    op: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ids: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    all: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    from: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    caller: String,
}

impl Request {
    /// The line the settings send (without its newline).
    pub fn render(&self) -> String {
        let j = match self {
            Request::List => RequestJson {
                v: 1,
                op: "list".into(),
                ..RequestJson::default()
            },
            Request::Forget {
                which,
                from,
                caller,
            } => RequestJson {
                v: 1,
                op: "forget".into(),
                ids: match which {
                    Which::Ids(ids) => ids.clone(),
                    Which::All => Vec::new(),
                },
                all: *which == Which::All,
                from: from.clone(),
                caller: caller.clone(),
            },
        };
        serde_json::to_string(&j).unwrap_or_default()
    }

    /// A request line; the reason why not.
    pub fn parse(line: &str) -> Result<Request, String> {
        let j: RequestJson =
            serde_json::from_str(line.trim()).map_err(|e| format!("not a request: {e}"))?;
        if j.v != 1 {
            return Err(format!("version {} is not known", j.v));
        }
        match j.op.as_str() {
            "list" => Ok(Request::List),
            "forget" => {
                let which = match (j.all, j.ids.is_empty()) {
                    (true, true) => Which::All,
                    (false, false) => Which::Ids(j.ids),
                    (true, false) => return Err("forget takes ids or all, not both".into()),
                    (false, true) => return Err("forget needs ids or all".into()),
                };
                Ok(Request::Forget {
                    which,
                    from: word(&j.from),
                    caller: word(&j.caller),
                })
            }
            other => Err(format!("{other:?} is not a request")),
        }
    }
}

/// A short word for the record: at most 16 letters, digits or `-`.
fn word(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(16)
        .collect()
}

/// The key of an answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyJson {
    pub fp: String,
    #[serde(default)]
    pub comment: Option<String>,
}

/// A process of an answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcJson {
    pub pid: u32,
    pub name: String,
}

/// An answer in a reply.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The record ID of the click.
    pub id: String,
    /// `allow`, `allow-ssh`, `allow-terminal` or `deny`.
    pub answer: String,
    /// `call`, `ssh`, `terminal`.
    pub covers: Vec<String>,
    /// When it was given (UNIX seconds).
    pub at: i64,
    /// Seconds left before the time limit.
    pub left: i64,
    pub key: KeyJson,
    pub rule: String,
    #[serde(default)]
    pub root: Option<ProcJson>,
    #[serde(default)]
    pub client: Option<ProcJson>,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub distro: Option<String>,
}

impl Entry {
    fn of(r: &Remembered) -> Entry {
        let proc = |p: &Option<Named>| {
            p.as_ref().map(|p| ProcJson {
                pid: p.pid,
                name: p.name.clone(),
            })
        };
        Entry {
            id: r.decision.id.clone(),
            answer: r.decision.answer.as_str().to_owned(),
            covers: r.covers.iter().map(|c| c.as_str().to_owned()).collect(),
            at: r.decision.at,
            left: r.left,
            key: KeyJson {
                fp: r.about.key.clone(),
                comment: r.about.comment.clone(),
            },
            rule: r.about.rule.clone(),
            root: proc(&r.about.root),
            client: proc(&r.about.client),
            reason: r.about.reason.clone(),
            distro: r.about.distro.clone(),
        }
    }

    /// Whether it is a denial.
    pub fn is_deny(&self) -> bool {
        self.answer == Answer::Deny.as_str()
    }
}

/// The relay's reply (a list, what it forgot, or why not).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub v: u32,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<i64>,
    /// The time limit of an answer, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answers: Option<Vec<Entry>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forgot: Option<Vec<Entry>>,
    /// IDs that were asked to be forgotten and are not remembered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Reply {
    /// The reply's line (without its newline).
    pub fn render(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// A reply line of version 1.
    pub fn parse(line: &str) -> Result<Reply, String> {
        let r: Reply =
            serde_json::from_str(line.trim()).map_err(|e| format!("not a reply: {e}"))?;
        if r.v != 1 {
            return Err(format!("version {} is not known", r.v));
        }
        Ok(r)
    }

    fn failed(error: String) -> Reply {
        Reply {
            v: 1,
            ok: false,
            error: Some(error),
            ..Reply::default()
        }
    }
}

/// What the relay did for one request: the reply, and for a forget the answers it forgot (one `ssh-forget` record
/// each).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    pub reply: Reply,
    pub forgot: Vec<Remembered>,
    /// The request asked for every answer.
    pub all: bool,
    pub from: String,
    pub caller: String,
}

/// Serves a request line on the book of the relay `pid` at `now`.
pub fn serve(
    book: &mut Book,
    line: &str,
    pid: u32,
    now: i64,
    alive: &dyn Fn(&ProcId) -> bool,
) -> Served {
    let mut served = Served {
        reply: Reply::default(),
        forgot: Vec::new(),
        all: false,
        from: String::new(),
        caller: String::new(),
    };
    let request = match Request::parse(line) {
        Ok(r) => r,
        Err(e) => {
            served.reply = Reply::failed(e);
            return served;
        }
    };
    let mut reply = Reply {
        v: 1,
        ok: true,
        pid: Some(pid),
        ..Reply::default()
    };
    match request {
        Request::List => {
            let answers = book.answers(now, alive);
            reply.now = Some(now);
            reply.limit = Some(book.limit());
            reply.answers = Some(answers.iter().map(Entry::of).collect());
        }
        Request::Forget {
            which,
            from,
            caller,
        } => {
            book.sweep(now, alive);
            let mut missing = Vec::new();
            match which {
                Which::All => {
                    served.all = true;
                    served.forgot = book.forget_all(now);
                }
                Which::Ids(ids) => {
                    for id in ids {
                        match book.forget(&id, now) {
                            Some(r) => served.forgot.push(r),
                            None if !missing.contains(&id) => missing.push(id),
                            None => {}
                        }
                    }
                }
            }
            reply.forgot = Some(served.forgot.iter().map(Entry::of).collect());
            reply.missing = Some(missing);
            served.from = from;
            served.caller = caller;
        }
    }
    served.reply = reply;
    served
}

/// Why the settings got no reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CtlError {
    /// No relay answers on the agent's pipe.
    NotRunning,
    /// The relay `pid` has no control pipe (older than this op-reason, or its name was taken).
    Old(u32),
    /// Anything else, with its message.
    Failed(String),
}

impl CtlError {
    /// The code of `--json`.
    pub fn code(&self) -> &'static str {
        match self {
            CtlError::NotRunning => "not-running",
            CtlError::Old(_) => "old-relay",
            CtlError::Failed(_) => "failed",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::decide::{About, Mark, Origin};

    const HOUR: i64 = 3600;

    fn mark(pid: u32) -> Mark {
        Mark {
            origin: Origin::Root(ProcId {
                scope: String::new(),
                pid,
                start: 1,
            }),
            key: "K".into(),
            reason: String::new(),
        }
    }

    fn book() -> Book {
        let mut b = Book::new(HOUR);
        let about = About {
            key: "SHA256:k".into(),
            comment: Some("GitHub".into()),
            rule: "parent".into(),
            root: Some(Named {
                pid: 4321,
                name: "explorer.exe".into(),
            }),
            client: Some(Named {
                pid: 25568,
                name: r"C:\Orca\Orca.exe".into(),
            }),
            reason: String::new(),
            distro: None,
        };
        b.remember(&mark(1), None, None, Answer::Deny, "d1", 100, &about);
        b.remember(
            &mark(2),
            None,
            None,
            Answer::Allow,
            "a1",
            50,
            &About::default(),
        );
        b
    }

    #[test]
    fn requests_go_both_ways() {
        for r in [
            Request::List,
            Request::Forget {
                which: Which::Ids(vec!["d1".into(), "a1".into()]),
                from: "cli".into(),
                caller: "human".into(),
            },
            Request::Forget {
                which: Which::All,
                from: "window".into(),
                caller: "claude".into(),
            },
        ] {
            assert_eq!(Request::parse(&r.render()), Ok(r.clone()), "{}", r.render());
        }
        assert_eq!(Request::List.render(), r#"{"v":1,"op":"list"}"#);
        assert!(Request::parse("junk").is_err());
        assert!(Request::parse(r#"{"v":2,"op":"list"}"#).is_err());
        assert!(Request::parse(r#"{"v":1,"op":"stop"}"#).is_err());
        assert!(
            Request::parse(r#"{"v":1,"op":"forget"}"#).is_err(),
            "nothing named"
        );
        assert!(Request::parse(r#"{"v":1,"op":"forget","ids":["x"],"all":true}"#).is_err());
        assert_eq!(
            Request::parse(
                r#"{"v":1,"op":"forget","all":true,"from":"cli\n\u001b[2J","caller":"human"}"#
            ),
            Ok(Request::Forget {
                which: Which::All,
                from: "cli2J".into(),
                caller: "human".into()
            }),
            "the words for the record are kept short and plain"
        );
        assert_eq!(pipe_name(42), r"\\.\pipe\op-reason-ssh-relay-ctl-42");
    }

    #[test]
    fn the_list_and_forgetting() {
        let mut b = book();
        let s = serve(&mut b, r#"{"v":1,"op":"list"}"#, 7, 160, &|_| true);
        assert!(s.forgot.is_empty());
        let r = Reply::parse(&s.reply.render()).unwrap();
        assert_eq!(
            (r.ok, r.pid, r.now, r.limit),
            (true, Some(7), Some(160), Some(HOUR))
        );
        let answers = r.answers.unwrap();
        assert_eq!(
            answers.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["d1", "a1"]
        );
        let d = &answers[0];
        assert!(d.is_deny());
        assert_eq!(d.covers, ["call"]);
        assert_eq!(d.left, HOUR - 60);
        assert_eq!(d.key.comment.as_deref(), Some("GitHub"));
        assert_eq!(
            d.root.as_ref().map(|p| p.name.as_str()),
            Some("explorer.exe")
        );
        assert_eq!(d.client.as_ref().map(|p| p.pid), Some(25568));
        let line = Request::Forget {
            which: Which::Ids(vec!["d1".into(), "zz".into(), "zz".into()]),
            from: "cli".into(),
            caller: "human".into(),
        }
        .render();
        let s = serve(&mut b, &line, 7, 170, &|_| true);
        assert_eq!(s.forgot.len(), 1);
        assert_eq!(
            (s.from.as_str(), s.caller.as_str(), s.all),
            ("cli", "human", false)
        );
        assert_eq!(s.reply.missing, Some(vec!["zz".to_owned()]));
        assert_eq!(
            s.reply.forgot.as_ref().map(|f| f[0].id.clone()),
            Some("d1".into())
        );
        assert_eq!(
            b.lookup(&mark(1), None, None, 171, &|_| true),
            None,
            "it asks again"
        );
        let all = Request::Forget {
            which: Which::All,
            from: "window".into(),
            caller: "human".into(),
        };
        let s = serve(&mut b, &all.render(), 7, 180, &|_| true);
        assert!(s.all);
        assert_eq!(s.forgot.len(), 1);
        assert!(b.is_empty());
        let s = serve(&mut b, "nonsense", 7, 190, &|_| true);
        assert!(!s.reply.ok);
        assert!(s.reply.error.is_some());
        assert_eq!(CtlError::Old(3).code(), "old-relay");
    }
}
