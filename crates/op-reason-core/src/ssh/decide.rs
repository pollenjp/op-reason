//! What per-call mode remembers (design §5.1, §5.4) and the order of the windows (§5.5), as plain data: the relay
//! wraps them in a lock, a clock and process checks.
//!
//! A request belongs to a call, identified by its mark: the root process (PID and start time), the key and the reason.
//! An answer covers the whole call until the root ends, the time limit passes or the relay exits. A person's command may
//! instead be covered by the terminal it was typed in (the interactive shell and the key). For a call of Claude Code's
//! PowerShell tool, an answer may cover one ssh only: the requests of the call from one client process, until it ends
//! (design `2026-11-27-relay-process-tree-design.md` §4).

use std::collections::{HashMap, VecDeque};

/// A process the relay can name: where it runs (`""` for Windows, `wsl:<distro>` for Linux), its PID and its start
/// time, so that a reused PID never matches.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProcId {
    pub scope: String,
    pub pid: u32,
    pub start: u64,
}

/// Who a request belongs to: a root process, or nobody the relay can see (a forwarded request, a WSL `ssh.exe` run
/// without `op-reason-ssh`), and then every request is a call of its own.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Origin {
    Root(ProcId),
    Alone(u64),
}

/// The mark of a call.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Mark {
    pub origin: Origin,
    /// The key's fingerprint.
    pub key: String,
    /// The normalized reason; empty when none was given.
    pub reason: String,
}

/// A click in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The call.
    Allow,
    /// One ssh of the call: the requests from its client process.
    AllowSsh,
    /// The terminal (a person's commands with the key).
    AllowTerminal,
    Deny,
}

impl Answer {
    /// The word of the records.
    pub fn as_str(self) -> &'static str {
        match self {
            Answer::Allow => "allow",
            Answer::AllowSsh => "allow-ssh",
            Answer::AllowTerminal => "allow-terminal",
            Answer::Deny => "deny",
        }
    }

    /// Whether the request may go on.
    pub fn allows(self) -> bool {
        self != Answer::Deny
    }
}

/// A remembered answer: the record of the request it was given for, the answer and when (UNIX seconds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub id: String,
    pub answer: Answer,
    pub at: i64,
}

/// A process as the settings show it: its PID and name (design `2026-12-10-forget-answers-design.md` §5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Named {
    pub pid: u32,
    pub name: String,
}

/// What the settings show of a remembered answer, from the request whose window got the click (the facts of its
/// `ssh-sign` record).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct About {
    /// The key's fingerprint.
    pub key: String,
    /// The key's comment (its name in 1Password), when the key list gave one.
    pub comment: Option<String>,
    /// The rule that found the root (`claude`, `shell`, `parent`).
    pub rule: String,
    pub root: Option<Named>,
    /// The process that asked.
    pub client: Option<Named>,
    pub reason: String,
    /// A WSL call's distribution.
    pub distro: Option<String>,
}

/// What an answer covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cover {
    Call,
    Ssh,
    Terminal,
}

impl Cover {
    /// The word of the settings and the records.
    pub fn as_str(self) -> &'static str {
        match self {
            Cover::Call => "call",
            Cover::Ssh => "ssh",
            Cover::Terminal => "terminal",
        }
    }
}

/// A remembered answer as the settings list it: one per record ID, with every place that holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remembered {
    pub decision: Decision,
    /// Seconds left before the time limit.
    pub left: i64,
    /// What it covers, in this order: the call, one ssh, the terminal.
    pub covers: Vec<Cover>,
    pub about: About,
}

/// An answer in the book, with what the settings show of it.
#[derive(Debug, Clone)]
struct Kept {
    d: Decision,
    about: About,
}

/// The answers the relay remembers, in memory only.
#[derive(Debug)]
pub struct Book {
    calls: HashMap<Mark, Kept>,
    /// One ssh of a call: the call's mark and the client process.
    ssh: HashMap<(Mark, ProcId), Kept>,
    terminals: HashMap<(ProcId, String), Kept>,
    limit: i64,
}

impl Book {
    /// An empty book whose answers last `limit_secs` seconds.
    pub fn new(limit_secs: i64) -> Book {
        Book {
            calls: HashMap::new(),
            ssh: HashMap::new(),
            terminals: HashMap::new(),
            limit: limit_secs,
        }
    }

    fn current(&self, d: &Decision, now: i64) -> bool {
        now - d.at < self.limit
    }

    /// The answer that covers a request: its call's, else the answer for its ssh (`client` is the process that asks),
    /// else (for a person's command: `shell` is the interactive shell it was typed in) its terminal's. What has run out
    /// is forgotten first: past the time limit, or a root, client or shell that `alive` says has ended.
    pub fn lookup(
        &mut self,
        mark: &Mark,
        client: Option<&ProcId>,
        shell: Option<&ProcId>,
        now: i64,
        alive: &dyn Fn(&ProcId) -> bool,
    ) -> Option<Decision> {
        if let Some(k) = self.calls.get(mark) {
            let root_alive = match &mark.origin {
                Origin::Root(p) => alive(p),
                Origin::Alone(_) => true,
            };
            if self.current(&k.d, now) && root_alive {
                return Some(k.d.clone());
            }
            self.calls.remove(mark);
        }
        if let Some(client) = client {
            let key = (mark.clone(), client.clone());
            if let Some(k) = self.ssh.get(&key) {
                if self.current(&k.d, now) && alive(client) {
                    return Some(k.d.clone());
                }
                self.ssh.remove(&key);
            }
        }
        let shell = shell?;
        let key = (shell.clone(), mark.key.clone());
        let k = self.terminals.get(&key)?;
        if self.current(&k.d, now) && alive(shell) {
            return Some(k.d.clone());
        }
        self.terminals.remove(&key);
        None
    }

    /// Remembers an answer for the call (never for an [`Origin::Alone`] request); `AllowSsh` for the client process
    /// only (nothing without one); `AllowTerminal` also for the terminal (`shell` and the key). `about`: what the
    /// settings show of it.
    #[allow(clippy::too_many_arguments)]
    pub fn remember(
        &mut self,
        mark: &Mark,
        client: Option<&ProcId>,
        shell: Option<&ProcId>,
        answer: Answer,
        id: &str,
        now: i64,
        about: &About,
    ) {
        if matches!(mark.origin, Origin::Alone(_)) {
            return;
        }
        let d = Kept {
            d: Decision {
                id: id.to_owned(),
                answer,
                at: now,
            },
            about: about.clone(),
        };
        if answer == Answer::AllowSsh {
            if let Some(client) = client {
                self.ssh.insert((mark.clone(), client.clone()), d);
            }
            return;
        }
        if answer == Answer::AllowTerminal
            && let Some(shell) = shell
        {
            self.terminals
                .insert((shell.clone(), mark.key.clone()), d.clone());
        }
        self.calls.insert(mark.clone(), d);
    }

    /// Forgets every answer past the time limit or whose root (or client, or shell) has ended.
    pub fn sweep(&mut self, now: i64, alive: &dyn Fn(&ProcId) -> bool) {
        let limit = self.limit;
        self.calls.retain(|m, k| {
            now - k.d.at < limit
                && match &m.origin {
                    Origin::Root(p) => alive(p),
                    Origin::Alone(_) => true,
                }
        });
        self.ssh
            .retain(|(_, client), k| now - k.d.at < limit && alive(client));
        self.terminals
            .retain(|(shell, _), k| now - k.d.at < limit && alive(shell));
    }

    /// The answers remembered now, one per record ID, newest first, after forgetting what ran out (as [`Book::sweep`]).
    pub fn answers(&mut self, now: i64, alive: &dyn Fn(&ProcId) -> bool) -> Vec<Remembered> {
        self.sweep(now, alive);
        let mut out: Vec<Remembered> = Vec::new();
        let places = self
            .calls
            .values()
            .map(|k| (Cover::Call, k))
            .chain(self.ssh.values().map(|k| (Cover::Ssh, k)))
            .chain(self.terminals.values().map(|k| (Cover::Terminal, k)));
        for (cover, k) in places {
            match out.iter_mut().find(|r| r.decision.id == k.d.id) {
                Some(r) => {
                    if !r.covers.contains(&cover) {
                        r.covers.push(cover);
                        r.covers.sort();
                    }
                }
                None => out.push(Remembered {
                    decision: k.d.clone(),
                    left: (k.d.at + self.limit - now).max(0),
                    covers: vec![cover],
                    about: k.about.clone(),
                }),
            }
        }
        out.sort_by(|a, b| {
            b.decision
                .at
                .cmp(&a.decision.at)
                .then_with(|| b.decision.id.cmp(&a.decision.id))
        });
        out
    }

    /// Forgets the answer of record `id` everywhere it is kept (the call and the terminal of an "allow this
    /// terminal"); what it was, when it was remembered.
    pub fn forget(&mut self, id: &str, now: i64) -> Option<Remembered> {
        let mut found: Option<Remembered> = None;
        let limit = self.limit;
        let mut note = |cover: Cover, k: &Kept| {
            let r = found.get_or_insert_with(|| Remembered {
                decision: k.d.clone(),
                left: (k.d.at + limit - now).max(0),
                covers: Vec::new(),
                about: k.about.clone(),
            });
            if !r.covers.contains(&cover) {
                r.covers.push(cover);
            }
        };
        self.calls.retain(|_, k| {
            let hit = k.d.id == id;
            if hit {
                note(Cover::Call, k);
            }
            !hit
        });
        self.ssh.retain(|_, k| {
            let hit = k.d.id == id;
            if hit {
                note(Cover::Ssh, k);
            }
            !hit
        });
        self.terminals.retain(|_, k| {
            let hit = k.d.id == id;
            if hit {
                note(Cover::Terminal, k);
            }
            !hit
        });
        if let Some(r) = found.as_mut() {
            r.covers.sort();
        }
        found
    }

    /// Forgets every answer; what they were, newest first.
    pub fn forget_all(&mut self, now: i64) -> Vec<Remembered> {
        let all = self.answers(now, &|_| true);
        self.calls.clear();
        self.ssh.clear();
        self.terminals.clear();
        all
    }

    /// How long an answer lasts, in seconds.
    pub fn limit(&self) -> i64 {
        self.limit
    }

    /// How many answers are remembered.
    pub fn len(&self) -> usize {
        self.calls.len() + self.ssh.len() + self.terminals.len()
    }

    /// Whether nothing is remembered.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// How a request joins the queue of windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    /// It asks itself: wait for this ticket's turn.
    Ask(u64),
    /// A request of the same call asks already: wait until that ticket is done, then look again.
    Follow(u64),
}

/// The windows waiting to be shown, one at a time, first come first asked. A ticket without a mark is a window that
/// asks nothing (show-only, or 1Password slow to answer).
#[derive(Debug, Default)]
pub struct Queue {
    next: u64,
    waiting: VecDeque<(u64, Option<Mark>)>,
    current: Option<(u64, Option<Mark>)>,
}

impl Queue {
    /// Joins the queue: follows a waiting or current ticket of the same mark, else takes a new ticket at the end.
    pub fn join(&mut self, mark: Option<&Mark>) -> Join {
        if let Some(m) = mark
            && let Some((t, _)) = self
                .current
                .iter()
                .chain(self.waiting.iter())
                .find(|(_, other)| other.as_ref() == Some(m))
        {
            return Join::Follow(*t);
        }
        self.next += 1;
        self.waiting.push_back((self.next, mark.cloned()));
        Join::Ask(self.next)
    }

    /// Whether it is the ticket's turn: it is current, or nothing is and it is first (then it becomes current).
    pub fn turn(&mut self, ticket: u64) -> bool {
        if let Some((t, _)) = &self.current {
            return *t == ticket;
        }
        if self.waiting.front().is_some_and(|(t, _)| *t == ticket) {
            self.current = self.waiting.pop_front();
            return true;
        }
        false
    }

    /// The ticket is done (current), or leaves the queue (waiting).
    pub fn done(&mut self, ticket: u64) {
        if self.current.as_ref().is_some_and(|(t, _)| *t == ticket) {
            self.current = None;
        } else {
            self.waiting.retain(|(t, _)| *t != ticket);
        }
    }

    /// The ticket that asks for `mark` now (waiting or current), if any: a request of that call follows it.
    pub fn asking(&self, mark: &Mark) -> Option<u64> {
        self.current
            .iter()
            .chain(self.waiting.iter())
            .find(|(_, m)| m.as_ref() == Some(mark))
            .map(|(t, _)| *t)
    }

    /// Whether the ticket is waiting or current.
    pub fn active(&self, ticket: u64) -> bool {
        self.current
            .iter()
            .chain(self.waiting.iter())
            .any(|(t, _)| *t == ticket)
    }

    /// How many tickets wait behind the current one.
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3600;

    fn proc(pid: u32) -> ProcId {
        ProcId {
            scope: String::new(),
            pid,
            start: 1000 + u64::from(pid),
        }
    }

    fn mark(pid: u32, key: &str, reason: &str) -> Mark {
        Mark {
            origin: Origin::Root(proc(pid)),
            key: key.into(),
            reason: reason.into(),
        }
    }

    fn everyone(_: &ProcId) -> bool {
        true
    }

    #[test]
    fn an_answer_covers_its_call_and_nothing_else() {
        let mut b = Book::new(HOUR);
        let m = mark(10, "K", "deploy");
        assert_eq!(b.lookup(&m, None, None, 0, &everyone), None);
        b.remember(&m, None, None, Answer::Allow, "r1", 0, &About::default());
        let d = b.lookup(&m, None, None, 5, &everyone).unwrap();
        assert_eq!((d.id.as_str(), d.answer), ("r1", Answer::Allow));
        assert_eq!(
            b.lookup(&mark(10, "K", "other reason"), None, None, 5, &everyone),
            None
        );
        assert_eq!(
            b.lookup(&mark(10, "K2", "deploy"), None, None, 5, &everyone),
            None
        );
        assert_eq!(
            b.lookup(&mark(11, "K", "deploy"), None, None, 5, &everyone),
            None
        );
        let reused = Mark {
            origin: Origin::Root(ProcId {
                start: 9,
                ..proc(10)
            }),
            ..m.clone()
        };
        assert_eq!(
            b.lookup(&reused, None, None, 5, &everyone),
            None,
            "a reused PID"
        );
        b.remember(
            &mark(12, "K", ""),
            None,
            None,
            Answer::Deny,
            "r2",
            7,
            &About::default(),
        );
        assert_eq!(
            b.lookup(&mark(12, "K", ""), None, None, 8, &everyone)
                .map(|d| d.answer),
            Some(Answer::Deny),
            "a denial covers the call too"
        );
        assert_eq!(b.len(), 2);
    }

    #[test]
    fn forgotten_at_the_time_limit_or_when_the_root_ends() {
        let mut b = Book::new(HOUR);
        let m = mark(10, "K", "r");
        b.remember(&m, None, None, Answer::Allow, "r1", 100, &About::default());
        assert!(
            b.lookup(&m, None, None, 100 + HOUR - 1, &everyone)
                .is_some()
        );
        assert!(b.lookup(&m, None, None, 100 + HOUR, &everyone).is_none());
        assert!(b.is_empty(), "forgotten, not only hidden");
        b.remember(&m, None, None, Answer::Allow, "r2", 200, &About::default());
        let ended = |p: &ProcId| p.pid != 10;
        assert!(b.lookup(&m, None, None, 201, &ended).is_none());
        assert!(b.is_empty());
    }

    #[test]
    fn alone_requests_are_never_remembered() {
        let mut b = Book::new(HOUR);
        let m = Mark {
            origin: Origin::Alone(7),
            key: "K".into(),
            reason: String::new(),
        };
        b.remember(&m, None, None, Answer::Allow, "r1", 0, &About::default());
        assert!(b.is_empty());
        assert_eq!(b.lookup(&m, None, None, 1, &everyone), None);
    }

    #[test]
    fn the_terminal_answer_covers_the_commands_of_that_shell_and_key() {
        let mut b = Book::new(HOUR);
        let shell = proc(50);
        b.remember(
            &mark(60, "K", "pull"),
            None,
            Some(&shell),
            Answer::AllowTerminal,
            "r1",
            0,
            &About::default(),
        );
        let later = mark(61, "K", "");
        let d = b.lookup(&later, None, Some(&shell), 10, &everyone).unwrap();
        assert_eq!((d.id.as_str(), d.answer), ("r1", Answer::AllowTerminal));
        assert_eq!(
            b.lookup(&later, None, Some(&proc(51)), 10, &everyone),
            None,
            "another terminal"
        );
        assert_eq!(
            b.lookup(&mark(61, "K2", ""), None, Some(&shell), 10, &everyone),
            None,
            "another key"
        );
        assert_eq!(
            b.lookup(&later, None, None, 10, &everyone),
            None,
            "not a person's command"
        );
        b.remember(
            &mark(70, "K", ""),
            None,
            Some(&shell),
            Answer::Allow,
            "r2",
            20,
            &About::default(),
        );
        assert_eq!(
            b.lookup(&mark(71, "K", ""), None, Some(&shell), 21, &everyone)
                .map(|d| d.id),
            Some("r1".to_owned()),
            "a plain Allow covers its call only"
        );
        let shell_gone = |p: &ProcId| p.pid != 50;
        assert_eq!(b.lookup(&later, None, Some(&shell), 30, &shell_gone), None);
    }

    #[test]
    fn a_sweep_forgets_what_ran_out() {
        let mut b = Book::new(HOUR);
        b.remember(
            &mark(1, "K", ""),
            None,
            None,
            Answer::Allow,
            "a",
            0,
            &About::default(),
        );
        b.remember(
            &mark(2, "K", ""),
            None,
            None,
            Answer::Allow,
            "b",
            HOUR / 2,
            &About::default(),
        );
        b.remember(
            &mark(3, "K", ""),
            None,
            Some(&proc(9)),
            Answer::AllowTerminal,
            "c",
            HOUR / 2,
            &About::default(),
        );
        assert_eq!(b.len(), 4, "two calls, a terminal and its call");
        b.sweep(HOUR, &|p| p.pid != 2);
        assert_eq!(b.len(), 2, "1 timed out, 2 ended; 3 and its terminal stay");
        b.sweep(HOUR, &|p| p.pid != 9);
        assert_eq!(b.len(), 1, "the terminal's shell ended");
    }

    #[test]
    fn an_answer_for_an_ssh_covers_that_process_only() {
        let mut b = Book::new(HOUR);
        let m = mark(10, "K", "check");
        let ssh = proc(20);
        b.remember(
            &m,
            Some(&ssh),
            None,
            Answer::AllowSsh,
            "r1",
            0,
            &About::default(),
        );
        let d = b.lookup(&m, Some(&ssh), None, 5, &everyone).unwrap();
        assert_eq!((d.id.as_str(), d.answer), ("r1", Answer::AllowSsh));
        assert_eq!(
            b.lookup(&m, Some(&proc(21)), None, 5, &everyone),
            None,
            "another ssh of the call"
        );
        assert_eq!(
            b.lookup(&m, None, None, 5, &everyone),
            None,
            "a request whose client is not known"
        );
        let reused = ProcId {
            start: 9,
            ..proc(20)
        };
        assert_eq!(
            b.lookup(&m, Some(&reused), None, 5, &everyone),
            None,
            "a reused PID"
        );
        assert_eq!(
            b.lookup(&mark(10, "K2", "check"), Some(&ssh), None, 5, &everyone),
            None,
            "another key"
        );
        assert_eq!(
            b.lookup(&mark(10, "K", "other"), Some(&ssh), None, 5, &everyone),
            None,
            "another reason"
        );
        assert_eq!(b.len(), 1, "remembered for the ssh only, not for the call");
    }

    #[test]
    fn an_answer_for_an_ssh_ends_with_it_or_at_the_time_limit() {
        let mut b = Book::new(HOUR);
        let m = mark(10, "K", "");
        let ssh = proc(20);
        b.remember(
            &m,
            Some(&ssh),
            None,
            Answer::AllowSsh,
            "r1",
            100,
            &About::default(),
        );
        assert!(
            b.lookup(&m, Some(&ssh), None, 100 + HOUR - 1, &everyone)
                .is_some()
        );
        assert!(
            b.lookup(&m, Some(&ssh), None, 100 + HOUR, &everyone)
                .is_none()
        );
        assert!(b.is_empty(), "forgotten, not only hidden");
        b.remember(
            &m,
            Some(&ssh),
            None,
            Answer::AllowSsh,
            "r2",
            200,
            &About::default(),
        );
        let ssh_ended = |p: &ProcId| p.pid != 20;
        assert!(b.lookup(&m, Some(&ssh), None, 201, &ssh_ended).is_none());
        assert!(b.is_empty());
        b.remember(
            &m,
            Some(&ssh),
            None,
            Answer::AllowSsh,
            "r3",
            300,
            &About::default(),
        );
        b.sweep(301, &ssh_ended);
        assert!(
            b.is_empty(),
            "the sweep forgets it when its process has ended"
        );
        b.remember(
            &m,
            Some(&ssh),
            None,
            Answer::AllowSsh,
            "r4",
            400,
            &About::default(),
        );
        b.sweep(400 + HOUR, &everyone);
        assert!(b.is_empty(), "and at the time limit");
    }

    #[test]
    fn allowing_an_ssh_is_remembered_only_for_a_known_process_of_a_call() {
        let mut b = Book::new(HOUR);
        b.remember(
            &mark(10, "K", ""),
            None,
            None,
            Answer::AllowSsh,
            "r1",
            0,
            &About::default(),
        );
        assert!(b.is_empty(), "no client: this request only");
        let alone = Mark {
            origin: Origin::Alone(7),
            key: "K".into(),
            reason: String::new(),
        };
        b.remember(
            &alone,
            Some(&proc(20)),
            None,
            Answer::AllowSsh,
            "r2",
            0,
            &About::default(),
        );
        assert!(b.is_empty(), "a request that cannot be tied to a call");
    }

    #[test]
    fn the_answers_for_the_call_still_cover_every_ssh() {
        let mut b = Book::new(HOUR);
        let m = mark(10, "K", "");
        b.remember(
            &m,
            Some(&proc(20)),
            None,
            Answer::Allow,
            "r1",
            0,
            &About::default(),
        );
        assert_eq!(
            b.lookup(&m, Some(&proc(21)), None, 1, &everyone)
                .map(|d| d.id),
            Some("r1".to_owned()),
            "allow this call"
        );
        let n = mark(11, "K", "");
        b.remember(
            &n,
            Some(&proc(30)),
            None,
            Answer::Deny,
            "r2",
            0,
            &About::default(),
        );
        assert_eq!(
            b.lookup(&n, Some(&proc(31)), None, 1, &everyone)
                .map(|d| d.answer),
            Some(Answer::Deny),
            "a denial covers the call"
        );
        // this ssh, then (in the window of another ssh of the call) this call: the call's answer first
        let o = mark(12, "K", "");
        b.remember(
            &o,
            Some(&proc(40)),
            None,
            Answer::AllowSsh,
            "r3",
            0,
            &About::default(),
        );
        b.remember(
            &o,
            Some(&proc(41)),
            None,
            Answer::Allow,
            "r4",
            1,
            &About::default(),
        );
        assert_eq!(
            b.lookup(&o, Some(&proc(40)), None, 2, &everyone)
                .map(|d| d.id),
            Some("r4".to_owned())
        );
        assert_eq!(Answer::AllowSsh.as_str(), "allow-ssh");
        assert!(Answer::AllowSsh.allows());
    }

    #[test]
    fn one_window_at_a_time_in_order_and_one_per_call() {
        let mut q = Queue::default();
        let a = mark(1, "K", "a");
        let Join::Ask(ta) = q.join(Some(&a)) else {
            panic!("the first one asks")
        };
        let Join::Ask(tb) = q.join(Some(&mark(2, "K", "b"))) else {
            panic!("another call asks too")
        };
        assert_eq!(q.join(Some(&a)), Join::Follow(ta), "the same call follows");
        let Join::Ask(tc) = q.join(None) else {
            panic!("a window that asks nothing never follows")
        };
        assert_ne!(q.join(None), Join::Ask(tc));
        assert!(!q.turn(tb), "not first");
        assert!(q.turn(ta));
        assert!(q.turn(ta), "still its turn");
        assert_eq!(q.waiting(), 3, "b, c and the second window without a mark");
        assert_eq!(
            q.join(Some(&a)),
            Join::Follow(ta),
            "following the current one"
        );
        assert!(!q.turn(tb), "a's window is open");
        q.done(ta);
        assert!(!q.active(ta));
        assert!(q.active(tc));
        q.done(tc);
        assert!(!q.active(tc), "a waiting ticket can leave");
        assert!(q.turn(tb));
        assert_eq!(q.waiting(), 1);
    }

    #[test]
    fn the_ticket_that_asks_for_a_call_is_found() {
        let mut q = Queue::default();
        let a = mark(1, "K", "a");
        assert_eq!(q.asking(&a), None);
        let Join::Ask(t) = q.join(Some(&a)) else {
            panic!("asks")
        };
        assert_eq!(q.asking(&a), Some(t), "waiting");
        assert!(q.turn(t));
        assert_eq!(q.asking(&a), Some(t), "current");
        assert_eq!(q.asking(&mark(2, "K", "a")), None);
        q.done(t);
        assert_eq!(q.asking(&a), None);
    }

    fn about(name: &str) -> About {
        About {
            key: "K".into(),
            comment: Some("GitHub".into()),
            rule: "parent".into(),
            root: Some(Named {
                pid: 10,
                name: "explorer.exe".into(),
            }),
            client: Some(Named {
                pid: 20,
                name: name.into(),
            }),
            reason: String::new(),
            distro: None,
        }
    }

    #[test]
    fn the_answers_are_listed_once_each_newest_first_after_a_sweep() {
        let mut b = Book::new(HOUR);
        b.remember(
            &mark(1, "K", ""),
            None,
            None,
            Answer::Allow,
            "a",
            0,
            &about("a.exe"),
        );
        b.remember(
            &mark(2, "K", ""),
            None,
            Some(&proc(9)),
            Answer::AllowTerminal,
            "t",
            10,
            &about("t.exe"),
        );
        b.remember(
            &mark(3, "K", ""),
            Some(&proc(30)),
            None,
            Answer::AllowSsh,
            "s",
            20,
            &about("s.exe"),
        );
        b.remember(
            &mark(4, "K", ""),
            None,
            None,
            Answer::Deny,
            "d",
            30,
            &about("Orca.exe"),
        );
        b.remember(
            &mark(5, "K", ""),
            None,
            None,
            Answer::Allow,
            "gone",
            40,
            &about("x.exe"),
        );
        let list = b.answers(100, &|p| p.pid != 5);
        let seen: Vec<(&str, Vec<Cover>, i64)> = list
            .iter()
            .map(|r| (r.decision.id.as_str(), r.covers.clone(), r.left))
            .collect();
        assert_eq!(
            seen,
            [
                ("d", vec![Cover::Call], HOUR - 70),
                ("s", vec![Cover::Ssh], HOUR - 80),
                ("t", vec![Cover::Call, Cover::Terminal], HOUR - 90),
                ("a", vec![Cover::Call], HOUR - 100),
            ],
            "one entry for the terminal answer; the ended root is swept"
        );
        assert_eq!(list[0].decision.answer, Answer::Deny);
        assert_eq!(list[0].about, about("Orca.exe"));
        assert_eq!(b.len(), 5, "the terminal answer is kept in two places");
    }

    #[test]
    fn a_forgotten_denial_no_longer_covers_its_call() {
        let mut b = Book::new(HOUR);
        let m = mark(10, "K", "");
        b.remember(&m, None, None, Answer::Deny, "d", 0, &about("Orca.exe"));
        b.remember(
            &mark(11, "K", ""),
            None,
            None,
            Answer::Allow,
            "a",
            0,
            &about("x.exe"),
        );
        assert_eq!(
            b.lookup(&m, None, None, 5, &everyone).map(|d| d.answer),
            Some(Answer::Deny)
        );
        assert_eq!(b.forget("nope", 5), None, "an ID not remembered");
        let gone = b.forget("d", 5).expect("remembered");
        assert_eq!(
            (gone.decision.answer, gone.covers.clone()),
            (Answer::Deny, vec![Cover::Call])
        );
        assert_eq!(
            gone.about.client.map(|c| c.name),
            Some("Orca.exe".to_owned())
        );
        assert_eq!(
            b.lookup(&m, None, None, 6, &everyone),
            None,
            "the next request of the call finds no answer: its window asks again"
        );
        assert_eq!(b.forget("d", 6), None, "forgotten once");
        assert_eq!(b.len(), 1, "the other answer stays");
    }

    #[test]
    fn forgetting_a_terminal_answer_forgets_its_call_and_its_terminal() {
        let mut b = Book::new(HOUR);
        let shell = proc(50);
        b.remember(
            &mark(60, "K", ""),
            None,
            Some(&shell),
            Answer::AllowTerminal,
            "t",
            0,
            &About::default(),
        );
        let r = b.forget("t", 1).expect("remembered");
        assert_eq!(r.covers, [Cover::Call, Cover::Terminal]);
        assert!(b.is_empty());
        assert_eq!(
            b.lookup(&mark(61, "K", ""), None, Some(&shell), 2, &everyone),
            None
        );
    }

    #[test]
    fn forgetting_all_empties_the_book() {
        let mut b = Book::new(HOUR);
        b.remember(
            &mark(1, "K", ""),
            None,
            None,
            Answer::Deny,
            "a",
            0,
            &About::default(),
        );
        b.remember(
            &mark(2, "K", ""),
            Some(&proc(3)),
            None,
            Answer::AllowSsh,
            "b",
            1,
            &About::default(),
        );
        let all = b.forget_all(2);
        assert_eq!(
            all.iter()
                .map(|r| r.decision.id.as_str())
                .collect::<Vec<_>>(),
            ["b", "a"]
        );
        assert!(b.is_empty());
        assert!(b.forget_all(3).is_empty());
        assert_eq!(Cover::Terminal.as_str(), "terminal");
    }
}
