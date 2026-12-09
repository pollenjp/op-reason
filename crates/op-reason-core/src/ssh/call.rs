//! `OPREASON_SSH_CALL`: the facts of a call from WSL (design §7). `op-reason-ssh` collects them on Linux and puts them
//! first on the command line of `ssh.exe`, as an option that OpenSSH reads as a comment ([`ARG_PREFIX`]); the relay
//! reads them from that process's command line, or from its environment when an older `op-reason-ssh` put them there.
//! ASCII JSON, at most [`CALL_MAX`] characters.
//!
//! Not the environment (design `2026-12-06-shown-text-and-ssh-facts-design.md` §4): `SendEnv` in an ssh configuration
//! sends the variables it names to the server, and a pattern such as `*` would send these too. Nothing on the command
//! line can take them out of it: OpenSSH reads `-o` before its configuration files, and `SendEnv -<pattern>` removes
//! the patterns that match, never a name from a pattern (checked with OpenSSH 10.5 and the sources of Windows OpenSSH
//! 8.1, 9.5 and 10.4).

use serde::{Deserialize, Serialize};

use crate::args::clip;
use crate::log::Caller;
use crate::{base64, json};

/// The facts of a call from WSL: the name of the argument ([`ARG_PREFIX`]), and of the variable an older
/// `op-reason-ssh` set.
pub const ENV_CALL: &str = "OPREASON_SSH_CALL";
/// The first argument of `ssh.exe` that carries the facts (base64 of their JSON follows): `-o` with a configuration
/// line that starts with `#`, which OpenSSH skips as a comment (every version: `process_config_line` in `readconf.c`).
pub const ARG_PREFIX: &str = "-o#OPREASON_SSH_CALL=";
/// The longest command line of `ssh.exe` that `op-reason-ssh` makes with the facts, in UTF-16 units: `CreateProcessW`
/// takes 32,767 with the NUL, and the rest leaves room for how WSL writes the path of `ssh.exe`.
pub const LINE_MAX: usize = 32_000;
/// The reason a caller gives (read by `op-reason-ssh` on WSL, and by the relay from a Windows client).
pub const ENV_REASON: &str = "OPREASON_SSH_REASON";
/// Where the reason came from (design `2026-12-06-ssh-reason-hook-design.md` §4.3): unset when it was given as such,
/// `bash-description` or `powershell-description` when op-reason's hook took it from a Claude Code tool call's
/// description, `agy-summary` when it took it from Antigravity's summary of a command.
pub const ENV_REASON_SOURCE: &str = "OPREASON_SSH_REASON_SOURCE";
/// The source of a reason taken from the description of a call of Claude Code's Bash tool.
pub const SOURCE_BASH: &str = "bash-description";
/// The same for Claude Code's PowerShell tool.
pub const SOURCE_POWERSHELL: &str = "powershell-description";
/// The source of a reason taken from the summary (`toolSummary`) of a call of Antigravity CLI's `run_command`.
pub const SOURCE_AGY: &str = "agy-summary";
/// The `ssh.exe` that `op-reason-ssh` runs (else `ssh.exe` in `PATH`).
pub const ENV_SSH_EXE: &str = "OPREASON_SSH_EXE";
/// The longest call, in characters (the JSON is ASCII): what its base64 leaves within a command line of [`LINE_MAX`],
/// 24,000. [`arg`] fits it to the room that `ssh.exe`'s arguments leave, about 23,900 characters for a short command
/// (design `2026-12-06-shown-text-and-ssh-facts-design.md` §4.2).
pub const CALL_MAX: usize = LINE_MAX / 4 * 3;
/// The longest reason kept.
pub const REASON_MAX: usize = 500;
/// The longest command line the records keep (and the root's line the window reads a wrapper from).
pub const CMD_MAX: usize = 1_000;
/// The longest command line the relay holds for the full text of its window (design
/// `2026-12-06-relay-full-command-design.md` §3.3).
pub const FULL_MAX: usize = 32_000;
/// The longest source of a reason kept.
pub const SOURCE_MAX: usize = 50;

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
    /// `claude`, `shell`, `client` or `parent` (the rules of [`super::roots`]).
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
    /// Where the reason came from (`OPREASON_SSH_REASON_SOURCE`), with a reason only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_source: Option<String>,
}

/// The mark of a reason written as percent-encoded UTF-8: how op-reason's hook passes a reason on through a tool that
/// runs a command on another machine (design `2026-12-06-ssh-reason-hook-design.md` §6.1). Its characters
/// (`[A-Za-z0-9_.%-]`) mean nothing to bash, zsh or PowerShell, inside quotes or out.
pub const ENCODED: &str = "pct:";

/// `reason` as [`ENCODED`] and percent-encoded UTF-8: letters, digits, `_`, `.` and `-` stay, every other byte is `%XX`.
pub fn encode_reason(reason: &str) -> String {
    let mut out = String::from(ENCODED);
    for b in reason.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The reason in a value of `OPREASON_SSH_REASON`: an [`ENCODED`] value decoded (when it decodes to UTF-8), any other
/// value as it is.
pub fn decode_reason(value: &str) -> String {
    let Some(rest) = value.strip_prefix(ENCODED) else {
        return value.to_owned();
    };
    let b = rest.as_bytes();
    let mut bytes = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (
            b[i],
            b.get(i + 1).copied().and_then(hex),
            b.get(i + 2).copied().and_then(hex),
        ) {
            (b'%', Some(hi), Some(lo)) => {
                bytes.push((hi * 16 + lo) as u8);
                i += 3;
            }
            (c, _, _) => {
                bytes.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| value.to_owned())
}

/// The source of a reason as it is kept: `None` without a reason or a source, else the normalized source, at most
/// [`SOURCE_MAX`] characters.
pub fn source_of(reason: &str, source: Option<&str>) -> Option<String> {
    if reason.is_empty() {
        return None;
    }
    let s = crate::args::normalize(source?);
    (!s.is_empty()).then(|| clip(&s, SOURCE_MAX, "…"))
}

/// The ASCII JSON of `call`, within [`CALL_MAX`]: the root's command line whole when it fits (the full text of the
/// relay's window), else the longest that fits, not shorter than [`CMD_MAX`]; then the command lines, the reason and the
/// directory cut shorter until it fits. The root's `cmd_chars` is its line's whole length, sent with every call (design
/// `2026-12-06-relay-full-command-design.md` §4.2).
pub fn encode(call: &WslCall) -> String {
    encode_within(call, CALL_MAX)
}

/// [`encode`] within `max` characters (the last form, which only names the call, may still be longer).
pub fn encode_within(call: &WslCall, max: usize) -> String {
    let mut call = call.clone();
    call.root.cmd_chars = Some(
        call.root
            .cmd_chars
            .unwrap_or_else(|| call.root.cmd.chars().count()),
    );
    let fits = |root: usize, step: Step| {
        let text = to_json(&shortened(&call, root, step));
        (text.len() <= max).then_some(text)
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
        reason_source: call.reason_source.clone(),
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

/// The length in UTF-16 units of `arg` on a Windows command line: in double quotes when it is empty or holds a blank,
/// with a backslash before each quote and the backslashes before it doubled (and the trailing ones inside quotes).
fn windows_arg_len(arg: &str) -> usize {
    let quote = arg.is_empty() || arg.contains([' ', '\t', '\n', '\u{b}']);
    let mut len = arg.encode_utf16().count();
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                len += backslashes + 1;
                backslashes = 0;
            }
            _ => backslashes = 0,
        }
    }
    if quote {
        len += 2 + backslashes;
    }
    len
}

/// The facts as the first argument of `ssh.exe` ([`ARG_PREFIX`] and base64 of the JSON), as long as the command line of
/// `program` (the path that WSL starts) with the facts and `args` stays within [`LINE_MAX`]: the JSON is cut shorter to
/// fit ([`encode_within`]), and `None` when even its shortest form does not (the call goes on without them, as when
/// they cannot be collected). Base64 needs no quotes on a Windows command line, and WSL passes it as it is.
pub fn arg(call: &WslCall, program: &str, args: &[String]) -> Option<String> {
    let line = windows_arg_len(program)
        + args.iter().map(|a| 1 + windows_arg_len(a)).sum::<usize>()
        + 1
        + ARG_PREFIX.len();
    let room = LINE_MAX.checked_sub(line)?;
    let max = (room / 4 * 3).min(CALL_MAX);
    let json = encode_within(call, max);
    (json.len() <= max).then(|| format!("{ARG_PREFIX}{}", base64::encode(json.as_bytes())))
}

/// Takes the facts that `op-reason-ssh` put first on `ssh.exe`'s command line out of its arguments (`args[0]` is the
/// program): the text after [`ARG_PREFIX`], read with [`from_arg`]. Only the first argument after the program is theirs;
/// anywhere else such a text is the caller's (a remote command may hold it), and stays.
pub fn take_arg(args: &mut Vec<String>) -> Option<String> {
    let value = args.get(1)?.strip_prefix(ARG_PREFIX)?.to_owned();
    args.remove(1);
    Some(value)
}

/// The call in the text that follows [`ARG_PREFIX`] (base64 of the JSON, read with [`decode`]).
pub fn from_arg(value: &str) -> Option<WslCall> {
    let bytes = base64::decode(value)?;
    decode(std::str::from_utf8(&bytes).ok()?)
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
            reason_source,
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
            reason_source: reason_source.as_deref().map(line),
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
            reason_source: Some("bash-description".into()),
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
        assert_eq!(back.reason_source.as_deref(), Some("bash-description"));
    }

    #[test]
    fn a_call_without_a_source_is_read_as_before() {
        let mut c = call();
        c.reason_source = None;
        let text = encode(&c);
        assert!(!text.contains("reason_source"), "{text}");
        let old = text.clone();
        assert_eq!(decode(&old).unwrap().reason_source, None);
    }

    #[test]
    fn encoded_reasons_round_trip_through_inert_characters() {
        for reason in [
            "Deploy the site",
            "it's \"$(id)\" `x` \\ ; 日本語 ‘q’ %20 pct:",
            "",
        ] {
            let e = encode_reason(reason);
            assert!(e.starts_with(ENCODED));
            assert!(
                e[ENCODED.len()..]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.%-".contains(&b)),
                "{e}"
            );
            assert_eq!(decode_reason(&e), reason);
        }
        assert_eq!(encode_reason("a b/c"), "pct:a%20b%2Fc");
        assert_eq!(decode_reason("plain reason"), "plain reason");
        assert_eq!(
            decode_reason("pct:100%"),
            "100%",
            "a % without two hex digits stays"
        );
        assert_eq!(
            decode_reason("pct:%FF%FE"),
            "pct:%FF%FE",
            "not UTF-8: as it is"
        );
    }

    #[test]
    fn sources_are_kept_with_a_reason_only() {
        assert_eq!(source_of("", Some("bash-description")), None);
        assert_eq!(source_of("r", None), None);
        assert_eq!(source_of("r", Some(" \t")), None);
        assert_eq!(
            source_of("r", Some("bash-description")).as_deref(),
            Some("bash-description")
        );
        assert_eq!(
            source_of("r", Some(&"x".repeat(80))).map(|s| s.chars().count()),
            Some(SOURCE_MAX + 1)
        );
    }

    #[test]
    fn a_call_of_an_older_op_reason_ssh_reads_without_the_length() {
        let older = r#"{"v":1,"distro":"Ubuntu","rule":"claude","root":{"pid":7,"start":8,"name":"bash","cmd":"bash -c x"},"caller":{"type":"claude","claude_pid":6,"herdr":null,"cwd":"~","repo":null,"branch":null},"session":null,"reason":""}"#;
        let c = decode(older).expect("a call of version 1");
        assert_eq!((c.root.cmd.as_str(), c.root.cmd_chars), ("bash -c x", None));
    }

    #[test]
    fn the_facts_go_first_on_the_command_line_and_come_back() {
        let ssh = "/mnt/c/Windows/System32/OpenSSH/ssh.exe";
        let args: Vec<String> = [
            "-o",
            "SendEnv=GIT_PROTOCOL",
            "git@github.com",
            "git-upload-pack 'me/r.git'",
        ]
        .map(String::from)
        .to_vec();
        let a = arg(&call(), ssh, &args).unwrap();
        assert!(a.starts_with(ARG_PREFIX), "{a}");
        assert!(
            !a.contains([' ', '\t', '"', '\\']),
            "nothing a Windows command line would quote: {a}"
        );
        let mut line = vec!["ssh.exe".to_owned(), a];
        line.extend(args.iter().cloned());
        let value = take_arg(&mut line).unwrap();
        assert_eq!(line[1..], args[..], "the caller's arguments, unchanged");
        let mut want = call();
        want.root.cmd_chars = Some(want.root.cmd.chars().count());
        assert_eq!(from_arg(&value), Some(want));
        assert_eq!(
            from_arg(&value).and_then(|c| c.reason_source).as_deref(),
            Some("bash-description"),
            "where the reason came from goes with it"
        );
        // only right after the program: elsewhere it is the caller's word
        let mut other = vec![
            "ssh.exe".to_owned(),
            "host".to_owned(),
            format!("{ARG_PREFIX}x"),
        ];
        assert_eq!(take_arg(&mut other), None);
        assert_eq!(other.len(), 3);
        assert_eq!(take_arg(&mut vec!["ssh.exe".to_owned()]), None);
        assert_eq!(from_arg("not base64"), None);
        assert_eq!(from_arg(&base64::encode(b"{\"v\":2}")), None);
    }

    #[test]
    fn the_facts_fit_in_the_command_line_or_stay_off_it() {
        let ssh = "/mnt/c/Windows/System32/OpenSSH/ssh.exe";
        let mut c = call();
        c.root.cmd = "x".repeat(CMD_MAX);
        c.reason = "r".repeat(REASON_MAX);
        // a long remote command: the facts are cut to the room that is left
        let long = vec!["host".to_owned(), "y".repeat(30_000)];
        let a = arg(&c, ssh, &long).unwrap();
        let used =
            windows_arg_len(ssh) + long.iter().map(|a| 1 + windows_arg_len(a)).sum::<usize>();
        assert!(
            used + 1 + a.len() <= LINE_MAX,
            "{} over",
            used + 1 + a.len()
        );
        let back = from_arg(a.strip_prefix(ARG_PREFIX).unwrap()).unwrap();
        assert!(back.root.cmd.len() < CMD_MAX, "cut to fit");
        assert_eq!(back.root.pid, 4242);
        // no room at all: left out
        let full = vec!["host".to_owned(), "y".repeat(31_950)];
        assert_eq!(arg(&c, ssh, &full), None);
        assert_eq!(windows_arg_len("a"), 1);
        assert_eq!(windows_arg_len("b c"), 5);
        assert_eq!(windows_arg_len(""), 2);
        assert_eq!(windows_arg_len("x\"y"), 4);
        assert_eq!(windows_arg_len("a b\\"), 7);
        assert_eq!(windows_arg_len("日本"), 2);
    }

    #[test]
    fn the_roots_long_line_goes_as_far_as_the_command_line_has_room() {
        let ssh = "/mnt/c/Windows/System32/OpenSSH/ssh.exe";
        let args = vec!["host".to_owned()];
        let used = windows_arg_len(ssh) + 1 + windows_arg_len("host");
        let back = |a: &str| from_arg(a.strip_prefix(ARG_PREFIX).unwrap()).unwrap();
        let mut c = call();
        // 20,000 characters fit whole in a short command line
        c.root.cmd = format!("bash -c \"{}\"", "y".repeat(20_000));
        let whole = back(&arg(&c, ssh, &args).unwrap());
        assert_eq!(whole.root.cmd, c.root.cmd);
        assert_eq!(whole.root.cmd_chars, Some(c.root.cmd.chars().count()));
        // 31,000 do not: the longest part that fits, its length whole, the command line within LINE_MAX
        c.root.cmd = format!("bash -c \"{}\"", "y".repeat(31_000));
        let a = arg(&c, ssh, &args).unwrap();
        assert!(used + 1 + a.len() <= LINE_MAX, "{}", used + 1 + a.len());
        let json = base64::decode(a.strip_prefix(ARG_PREFIX).unwrap()).unwrap();
        assert!(
            (23_500..=CALL_MAX).contains(&json.len()),
            "about 23,900: {}",
            json.len()
        );
        let cut = back(&a);
        assert!(cut.root.cmd.ends_with('…'));
        assert!(c.root.cmd.starts_with(cut.root.cmd.trim_end_matches('…')));
        assert!(cut.root.cmd.chars().count() > 23_000);
        assert_eq!(cut.root.cmd_chars, Some(c.root.cmd.chars().count()));
        assert_eq!(CALL_MAX, 24_000);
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
            reason_source: Some(format!("bash-description{rlo}")),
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
        assert_eq!(
            back.reason_source.as_deref(),
            Some("bash-description<U+202E>")
        );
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
