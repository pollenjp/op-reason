//! `OPREASON_SSH_CALL`: the facts of a call from WSL (design §7). `op-reason-ssh` collects them on Linux, puts them
//! into the environment of `ssh.exe` (through `WSLENV`), and the relay reads them from that process. ASCII JSON, at
//! most [`CALL_MAX`] characters.

use serde::{Deserialize, Serialize};

use crate::args::clip;
use crate::json;
use crate::log::Caller;

/// The facts of a call from WSL.
pub const ENV_CALL: &str = "OPREASON_SSH_CALL";
/// The reason a caller gives (read by `op-reason-ssh` on WSL, and by the relay from a Windows client).
pub const ENV_REASON: &str = "OPREASON_SSH_REASON";
/// The `ssh.exe` that `op-reason-ssh` runs (else `ssh.exe` in `PATH`).
pub const ENV_SSH_EXE: &str = "OPREASON_SSH_EXE";
/// The longest `OPREASON_SSH_CALL`, in characters (the JSON is ASCII): `OPREASON_PAYLOAD` of `op` calls passes as much
/// through `WSLENV`, and a Windows environment variable holds 32,767 (design `2026-12-06-relay-full-command-design.md`
/// §4.2).
pub const CALL_MAX: usize = 32_000;
/// The longest reason kept.
pub const REASON_MAX: usize = 500;
/// The longest command line the records keep (and the root's line the window reads a wrapper from).
pub const CMD_MAX: usize = 1_000;
/// The longest command line the relay holds for the full text of its window (design
/// `2026-12-06-relay-full-command-design.md` §3.3).
pub const FULL_MAX: usize = 32_000;

/// A process on Linux: its PID, its start time (clock ticks since boot, `/proc/<pid>/stat` field 22), its `comm` and
/// its masked command line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proc {
    pub pid: u32,
    pub start: u64,
    pub name: String,
    #[serde(default)]
    pub cmd: String,
    /// The masked command line's length in characters before it was cut ([`encode`] sends it for the root). An older
    /// `op-reason-ssh` sends none, and cuts the root's line at [`CMD_MAX`] characters; an older relay reads past it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cmd_chars: Option<usize>,
}

/// What `op-reason-ssh` found.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WslCall {
    /// 1.
    pub v: u32,
    /// `WSL_DISTRO_NAME`.
    pub distro: String,
    /// `claude`, `shell` or `parent` (the rules of [`super::roots`]).
    pub rule: String,
    /// The root of the call.
    pub root: Proc,
    /// Rule 2: the interactive shell (for the answer that allows a terminal).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<Proc>,
    /// The caller, as the `op` wrapper collects it.
    pub caller: Caller,
    /// `CLAUDE_CODE_SESSION_ID`.
    #[serde(default)]
    pub session: Option<String>,
    /// The normalized reason (`OPREASON_SSH_REASON`), empty when none was given.
    #[serde(default)]
    pub reason: String,
}

/// The ASCII JSON of `call`, within [`CALL_MAX`]: the root's command line whole when it fits (the full text of the
/// relay's window), else the longest that fits, not shorter than [`CMD_MAX`]; then the command lines, the reason and the
/// directory cut shorter until it fits. The root's `cmd_chars` is its line's whole length, sent with every call (design
/// `2026-12-06-relay-full-command-design.md` §4.2).
pub fn encode(call: &WslCall) -> String {
    let mut call = call.clone();
    call.root.cmd_chars = Some(
        call.root
            .cmd_chars
            .unwrap_or_else(|| call.root.cmd.chars().count()),
    );
    let fits = |root: usize, step: Step| {
        let text = to_json(&shortened(&call, root, step));
        (text.len() <= CALL_MAX).then_some(text)
    };
    // The root's line whole, then the longest that fits, with the other values at their first step
    let first = (CMD_MAX, REASON_MAX, 1_000, 200);
    if let Some(text) = fits(usize::MAX, first) {
        return text;
    }
    let given = call.root.cmd.chars().count();
    if given > CMD_MAX
        && let Some(mut best) = fits(CMD_MAX, first)
    {
        // the JSON grows with every character kept: the longest that fits lies in [lo, hi)
        let (mut lo, mut hi) = (CMD_MAX, given);
        while lo + 1 < hi {
            let mid = lo + (hi - lo) / 2;
            match fits(mid, first) {
                Some(text) => {
                    best = text;
                    lo = mid;
                }
                None => hi = mid,
            }
        }
        return best;
    }
    // Shorter command lines, reason, directory and herdr label, tried in turn until the JSON fits
    const STEPS: [Step; 3] = [
        (300, REASON_MAX, 300, 100),
        (100, 200, 100, 50),
        (0, 100, 0, 0),
    ];
    for step in STEPS {
        if let Some(text) = fits(step.0, step) {
            return text;
        }
    }
    // Names longer than anyone uses: what identifies the call, and a short reason
    let c = WslCall {
        v: call.v,
        distro: cut(&call.distro, 50),
        rule: cut(&call.rule, 10),
        root: Proc {
            name: cut(&call.root.name, 50),
            cmd: String::new(),
            ..call.root.clone()
        },
        shell: call.shell.as_ref().map(|s| Proc {
            pid: s.pid,
            start: s.start,
            ..Proc::default()
        }),
        caller: Caller {
            kind: cut(&call.caller.kind, 10),
            claude_pid: call.caller.claude_pid,
            ..Caller::default()
        },
        session: None,
        reason: cut(&call.reason, 50),
    };
    to_json(&c)
}

/// The longest command line of the shell (and of the root, in the steps after its line whole), reason, directory and
/// herdr label.
type Step = (usize, usize, usize, usize);

/// `call` with the root's line cut after `root` characters ([`usize::MAX`]: whole) and the other values after those of
/// `step`.
fn shortened(call: &WslCall, root: usize, (cmd, reason, cwd, label): Step) -> WslCall {
    let mut c = call.clone();
    c.root.cmd = cut(&c.root.cmd, root);
    if let Some(shell) = &mut c.shell {
        shell.cmd = cut(&shell.cmd, cmd);
    }
    c.reason = cut(&c.reason, reason);
    c.caller.cwd = cut(&c.caller.cwd, cwd);
    if let Some(h) = &mut c.caller.herdr {
        h.label = cut(&h.label, label);
    }
    c
}

fn to_json(call: &WslCall) -> String {
    json::to_ascii(&serde_json::to_string(call).expect("a call serializes"))
}

/// `text` cut after `n` characters (with `…`), or nothing for `n` = 0.
fn cut(text: &str, n: usize) -> String {
    if n == 0 {
        String::new()
    } else {
        clip(text, n, "…")
    }
}

/// The call in an `OPREASON_SSH_CALL` value (`None` when it is not one of version 1), its texts as one line that shows
/// what they hold ([`WslCall::shown`]): what the relay shows and records of it never holds a character that changes the
/// direction of text or is not drawn, whichever `op-reason-ssh` sent it (one of an older release too).
pub fn decode(text: &str) -> Option<WslCall> {
    serde_json::from_str::<WslCall>(text)
        .ok()
        .filter(|c| c.v == 1)
        .map(|c| c.shown())
}

impl Proc {
    /// Its name and command line as one line that shows what they hold ([`crate::invisible::line`]), and the line's
    /// length longer by the characters that adds: a line sent with the characters as they were still counts as cut when
    /// it was (each code point shown takes more characters than the character did).
    pub fn shown(&self) -> Proc {
        let Proc {
            pid,
            start,
            name,
            cmd,
            cmd_chars,
        } = self;
        let line = crate::invisible::line(cmd);
        let added = line.chars().count().saturating_sub(cmd.chars().count());
        Proc {
            pid: *pid,
            start: *start,
            name: crate::invisible::line(name),
            cmd: line,
            cmd_chars: cmd_chars.map(|n| n.saturating_add(added)),
        }
    }
}

impl WslCall {
    /// Every text as one line that shows what it holds: line breaks as spaces, the characters that change the
    /// direction of text or are not drawn as their code points, `<U+202E>` ([`crate::invisible::line`]).
    pub fn shown(&self) -> WslCall {
        use crate::invisible::line;
        // every field named, so that a new one is not left out
        let WslCall {
            v,
            distro,
            rule,
            root,
            shell,
            caller,
            session,
            reason,
        } = self;
        WslCall {
            v: *v,
            distro: line(distro),
            rule: line(rule),
            root: root.shown(),
            shell: shell.as_ref().map(Proc::shown),
            caller: caller.shown(),
            session: session.as_deref().map(line),
            reason: line(reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::Herdr;

    fn call() -> WslCall {
        WslCall {
            v: 1,
            distro: "Ubuntu".into(),
            rule: "shell".into(),
            root: Proc {
                pid: 4242,
                start: 123_456,
                name: "ansible-playboo".into(),
                cmd: "ansible-playbook site.yml".into(),
                cmd_chars: None,
            },
            shell: Some(Proc {
                pid: 4000,
                start: 100_000,
                name: "fish".into(),
                cmd: String::new(),
                cmd_chars: None,
            }),
            caller: Caller {
                kind: "human".into(),
                claude_pid: None,
                herdr: Some(Herdr {
                    workspace: "w1".into(),
                    label: "デプロイ".into(),
                    pane: "w1:p2".into(),
                }),
                cwd: "~/src/infra".into(),
                repo: Some("me/infra".into()),
                branch: Some("main".into()),
            },
            session: None,
            reason: "staging の DB を入れ替える".into(),
        }
    }

    #[test]
    fn round_trips_as_ascii() {
        let text = encode(&call());
        assert!(text.is_ascii(), "{text}");
        assert!(text.len() <= CALL_MAX);
        let mut want = call();
        want.root.cmd_chars = Some("ansible-playbook site.yml".len());
        assert_eq!(
            decode(&text),
            Some(want),
            "with the root line's length, none for the shell"
        );
    }

    #[test]
    fn the_roots_line_goes_whole_with_its_length() {
        let mut c = call();
        c.root.name = "bash".into();
        c.root.cmd = format!(
            r#"bash -c "eval 'ssh host sudo tee /etc/app.env <<EOF {} EOF'""#,
            "KEY=*** ".repeat(1_000)
        );
        let total = c.root.cmd.chars().count();
        assert!(
            total > 8_000,
            "longer than the call of an older op-reason-ssh"
        );
        let text = encode(&c);
        assert!(text.is_ascii() && text.len() <= CALL_MAX, "{}", text.len());
        let back = decode(&text).unwrap();
        assert_eq!(back.root.cmd, c.root.cmd, "whole: the window's full text");
        assert_eq!(back.root.cmd_chars, Some(total));
        assert_eq!(back.reason, c.reason);
        // a length given with the line (op-reason-ssh cut it at FULL_MAX) is kept
        c.root.cmd_chars = Some(50_000);
        assert_eq!(decode(&encode(&c)).unwrap().root.cmd_chars, Some(50_000));
    }

    #[test]
    fn a_root_line_too_long_for_the_call_is_cut_to_fit() {
        let mut c = call();
        // every character but the spaces takes six of the JSON (\uXXXX)
        c.root.cmd = "ルート ".repeat(8_000);
        let total = c.root.cmd.chars().count();
        let text = encode(&c);
        assert!(text.is_ascii());
        assert!(text.len() <= CALL_MAX, "{}", text.len());
        let back = decode(&text).unwrap();
        assert!(back.root.cmd.ends_with('…'), "cut: {}", back.root.cmd);
        let kept = back.root.cmd.chars().count() - 1;
        assert!(
            kept > CMD_MAX,
            "longer than the records' line: {kept} characters"
        );
        assert!(c.root.cmd.starts_with(back.root.cmd.trim_end_matches('…')));
        assert_eq!(back.root.cmd_chars, Some(total), "the whole length");
        assert_eq!(
            (back.reason.as_str(), back.caller.cwd.as_str()),
            (c.reason.as_str(), c.caller.cwd.as_str()),
            "the other values stay at their first step"
        );
        let one_more = WslCall {
            root: Proc {
                cmd: cut(&c.root.cmd, kept + 1),
                ..back.root.clone()
            },
            ..back.clone()
        };
        assert!(
            to_json(&one_more).len() > CALL_MAX,
            "the longest line that fits"
        );
    }

    #[test]
    fn long_values_are_cut_to_fit() {
        let mut c = call();
        c.reason = "理由".repeat(10_000);
        c.root.cmd = "コマンド ".repeat(5_000);
        c.caller.cwd = format!("/{}", "ディレクトリ/".repeat(2_000));
        let text = encode(&c);
        assert!(text.is_ascii());
        assert!(text.len() <= CALL_MAX, "{}", text.len());
        let back = decode(&text).unwrap();
        assert!(!back.reason.is_empty() && c.reason.starts_with(back.reason.trim_end_matches('…')));
        assert!(back.reason.chars().count() <= REASON_MAX + 1);
        assert_eq!(back.root.pid, 4242, "the root survives");
        assert_eq!(back.shell.map(|s| s.pid), Some(4000));
    }

    #[test]
    fn a_call_of_an_older_op_reason_ssh_reads_without_the_length() {
        let older = r#"{"v":1,"distro":"Ubuntu","rule":"claude","root":{"pid":7,"start":8,"name":"bash","cmd":"bash -c x"},"caller":{"type":"claude","claude_pid":6,"herdr":null,"cwd":"~","repo":null,"branch":null},"session":null,"reason":""}"#;
        let c = decode(older).expect("a call of version 1");
        assert_eq!((c.root.cmd.as_str(), c.root.cmd_chars), ("bash -c x", None));
    }

    #[test]
    fn a_decoded_call_shows_what_its_texts_hold() {
        // as an older op-reason-ssh could send it: the characters as they were
        let rlo = '\u{202E}';
        let sent = WslCall {
            v: 1,
            distro: format!("Ubuntu{rlo}"),
            rule: "shell".into(),
            root: Proc {
                pid: 1,
                name: format!("evil{rlo}hs.png"),
                cmd: format!("git push origin fix/{rlo}x\u{200B}"),
                // the line was longer, and cut to fit
                cmd_chars: Some(100),
                ..Proc::default()
            },
            caller: Caller {
                kind: "human".into(),
                cwd: format!("~/src/{rlo}r"),
                branch: Some(format!("main{rlo}")),
                ..Caller::default()
            },
            session: Some(format!("s{rlo}")),
            reason: format!("deploy{rlo}"),
            ..WslCall::default()
        };
        let back = decode(&to_json(&sent)).unwrap();
        assert_eq!(back.root.name, "evil<U+202E>hs.png");
        assert_eq!(back.root.cmd, "git push origin fix/<U+202E>x<U+200B>");
        assert_eq!(back.caller.cwd, "~/src/<U+202E>r");
        assert_eq!(back.caller.branch.as_deref(), Some("main<U+202E>"));
        assert_eq!(back.distro, "Ubuntu<U+202E>");
        assert_eq!(back.session.as_deref(), Some("s<U+202E>"));
        assert_eq!(back.reason, "deploy<U+202E>");
        assert_eq!(back.root.pid, 1);
        // each of the two takes 7 characters more: the line still counts as cut, and a line sent whole stays whole
        assert_eq!(back.root.cmd_chars, Some(114));
        let whole = Proc {
            cmd_chars: Some(sent.root.cmd.chars().count()),
            ..sent.root.clone()
        }
        .shown();
        assert_eq!(whole.cmd_chars, Some(whole.cmd.chars().count()));
        let mut plain = call();
        plain.root.cmd_chars = Some(plain.root.cmd.chars().count());
        assert_eq!(decode(&encode(&call())), Some(plain), "plain texts stay");
    }

    #[test]
    fn other_versions_and_garbage_are_not_calls() {
        let mut c = call();
        c.v = 2;
        assert_eq!(decode(&encode(&c)), None);
        assert_eq!(decode("not json"), None);
        assert_eq!(decode("{}"), None);
    }
}
