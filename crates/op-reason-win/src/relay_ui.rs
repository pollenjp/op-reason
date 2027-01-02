//! The texts of the SSH relay's window and toasts (design `2026-11-17-ssh-relay-design.md` §6), in English and
//! Japanese. The window is `op-reason.exe`'s ([`crate::ui::Texts`] with buttons), and draws the [`View`] built here
//! (design `2026-11-26-modern-window-design.md` §4.3): the reason first, chips for who and where, the root command in
//! the box, what the signature is for, and the band.
//!
//! - [`Phase::Ask`] (per-call): "SSH key: allow this call?" with who, what and why, the seconds left to answer, how long
//!   an answer lasts (tied to the root command, §4.8), and the buttons.
//! - [`Phase::Asking`]: the same facts without buttons while 1Password's prompt may be open (show-only, after a click on
//!   Allow, or a request that 1Password is slow to answer), with a band that says where 1Password keeps a prompt it did
//!   not show (design `2026-11-22-front-after-allow-design.md` §6).
//! - After a click that allows, the relay watches for 1Password's prompt (design `2026-11-26-prompt-guide-design.md`):
//!   [`Phase::Seen`] when it came ("Approve in 1Password's window", with a sketch of its question), [`Phase::Hidden`]
//!   when it has not come within two seconds (the band in the alert colors, the seconds until 1Password closes the
//!   request), with the pointer to the tray ([`pointer_texts`]).
//!
//! And the toast of a signature that an earlier answer let through without a window ([`pass_texts`]; design
//! `2026-11-18-pass-toasts-design.md` §4.3).

use op_reason_core::contract::{Herdr, Place};
use op_reason_core::lang::Lang;
use op_reason_core::ssh::call::{self, CMD_MAX, FULL_MAX};
use op_reason_core::ssh::decide::Answer;
use op_reason_core::ssh::wire::Purpose;
use op_reason_core::{args, invisible};

use crate::look::{
    self, Band, Chip, ChipKind, Fact, FactKind, Frame, Icon, Reason, Row, RowTone, Sketch, Under,
    View, Whole,
};
use crate::relay_opts::Mode;
use crate::ui::{self, Both, Button, Texts};

/// Who asks, as the relay found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// Claude Code (rule 1), with its PID when known.
    Claude { pid: Option<u32> },
    /// A person in a terminal (rule 2): the shell's name.
    Person { shell: String },
    /// A program that runs ssh itself (rule 3): its name.
    Program { name: String },
    /// Nobody the relay can see.
    Unknown(Unknown),
}

/// Why the caller is unknown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unknown {
    /// The connection carries requests forwarded from a remote host.
    Forwarded,
    /// A WSL `ssh.exe` that was not started through `op-reason-ssh`.
    WslDirect,
    /// The client's process could not be read.
    Unreadable,
}

/// A forwarded connection: the remote host (the local ssh's destination) and the two host keys (design §15, C4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forwarded {
    pub from: String,
    pub from_key: Option<String>,
    pub onward_key: Option<String>,
}

/// What is asked of the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// A signature: what for, and the key (its comment in 1Password, and its fingerprint).
    Sign {
        purpose: Purpose,
        comment: Option<String>,
        fingerprint: String,
    },
    /// The key list.
    List,
    /// Another request, by its message number.
    Other(u8),
}

/// The root process of a call: its name, PID and command line (masked, at most 1000 characters, as the record keeps
/// it: the command that Claude Code's wrapper runs comes after some 300 characters of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Root {
    pub name: String,
    pub pid: u32,
    pub cmd: String,
    /// The launcher of Claude Code's PowerShell tool, which holds no command (design §4.7, rule 3): the relay tells it
    /// from the root's own arguments (`look::claude_powershell`), for a root under Claude Code only.
    pub claude_powershell: bool,
}

/// A process of the tree: its image (empty when it is not known: Claude Code in a WSL call) and its PID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeProc {
    pub name: String,
    pub pid: Option<u32>,
}

/// The processes of a call besides its root, from the caller to the client (design
/// `2026-11-27-relay-process-tree-design.md` §3.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    /// The caller's process above the root (Claude Code's, a person's shell); `None`: the root is the caller (a
    /// program).
    pub head: Option<TreeProc>,
    /// The processes between the root and the client, the root's child first.
    pub between: Vec<TreeProc>,
    /// A WSL call: the processes between the root and the client are on Linux, where the relay cannot look.
    pub unseen: bool,
    /// The client, `None` when it is the root.
    pub client: Option<TreeProc>,
}

/// How much of a root's command line the window shows when it shows the line itself.
const ROOT_SHOWN: usize = 200;
/// How much of the client's command line the window shows ([`Facts::command`]).
pub const COMMAND_SHOWN: usize = 300;

/// A command line in full, as the relay holds it for its window's full text (design
/// `2026-12-06-relay-full-command-design.md` §4): masked, at most [`FULL_MAX`] characters of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The masked line, ending with `…` when the relay holds it cut.
    pub text: String,
    /// How many characters of the line the relay holds (that `…` not counted).
    pub held: usize,
    /// The line's length in characters; `None` when it is not known (a WSL root's line that an older `op-reason-ssh`
    /// cut at 1000 characters).
    pub chars: Option<usize>,
}

impl Line {
    /// The line of a process the relay reads on Windows, from its masked line whole ([`cmdline::masked`]).
    ///
    /// [`cmdline::masked`]: op_reason_core::ssh::cmdline::masked
    pub fn whole(masked: &str) -> Line {
        let chars = masked.chars().count();
        Line {
            text: args::clip(masked, FULL_MAX, "…"),
            held: chars.min(FULL_MAX),
            chars: Some(chars),
        }
    }

    /// A WSL root's line as `op-reason-ssh` sent it: `cmd`, cut with `…` when it did not fit, and `cmd_chars`, its
    /// length. Without the length (an older `op-reason-ssh`), a line that ends with `…` was cut, its length not known
    /// (design §4.3).
    pub fn sent(cmd: &str, cmd_chars: Option<usize>) -> Line {
        let given = cmd.chars().count();
        if given > FULL_MAX {
            return Line {
                text: args::clip(cmd, FULL_MAX, "…"),
                held: FULL_MAX,
                chars: Some(cmd_chars.unwrap_or(given).max(given)),
            };
        }
        let marked = usize::from(cmd.ends_with('…'));
        match cmd_chars {
            Some(n) if n > given => Line {
                text: cmd.to_owned(),
                held: given - marked,
                chars: Some(n),
            },
            Some(_) => Line {
                text: cmd.to_owned(),
                held: given,
                chars: Some(given),
            },
            None => Line {
                text: cmd.to_owned(),
                held: given - marked,
                chars: (marked == 0).then_some(given),
            },
        }
    }

    /// The window shows no more than `shown` characters of the line, and the line is longer (or of unknown length).
    fn longer_than(&self, shown: usize) -> bool {
        self.chars.is_none_or(|n| n > shown)
    }

    /// The line as one line that shows what it holds ([`invisible::line`]), its counts longer by the characters that
    /// adds. The lines the relay makes hold none to change ([`cmdline::masked`] and `call::decode` show them already):
    /// this is for a line that came in with the characters as they were.
    ///
    /// [`cmdline::masked`]: op_reason_core::ssh::cmdline::masked
    fn shown(&self) -> Line {
        let text = invisible::line(&self.text);
        let added = text
            .chars()
            .count()
            .saturating_sub(self.text.chars().count());
        Line {
            text,
            held: self.held.saturating_add(added),
            chars: self.chars.map(|n| n.saturating_add(added)),
        }
    }
}

/// A number with its thousands apart: `1,234`.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl Root {
    /// The command line as the window shows it when nothing comes off it: at most 200 characters.
    pub fn shown(&self) -> String {
        args::clip(&self.cmd, ROOT_SHOWN, "…")
    }

    /// `<name> (pid <n>)`.
    pub fn process(&self) -> String {
        format!("{} (pid {})", self.name, self.pid)
    }
}

/// What the window shows of one request (masked and clipped already).
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    /// `YYYY-MM-DD HH:MM:SS`
    pub time: String,
    pub mode: Mode,
    pub caller: Caller,
    /// The root process.
    pub root: Option<Root>,
    pub herdr: Option<Herdr>,
    /// WSL calls: the distribution.
    pub distro: Option<String>,
    pub place: Option<Place>,
    /// The reason; empty when none was given.
    pub reason: String,
    /// Where the reason came from (`OPREASON_SSH_REASON_SOURCE`), with a reason only: the label above it says so for a
    /// tool call's description (design `2026-12-06-ssh-reason-hook-design.md` §7).
    pub reason_source: Option<String>,
    /// The client's command line (masked, at most 300 characters).
    pub command: String,
    /// Where the client connects (from its command line).
    pub destination: Option<String>,
    /// The host key's fingerprint (from `session-bind@openssh.com`).
    pub host_key: Option<String>,
    pub forwarded: Option<Forwarded>,
    pub request: Request,
    /// How long an answer covers the call, in minutes.
    pub limit_minutes: u64,
    /// How many other calls wait for a window.
    pub waiting: usize,
    /// Offer the answer that allows the terminal (a person's command).
    pub terminal: bool,
    /// The answer covers this signature only (a connection that cannot be tied to a call).
    pub single: bool,
    /// The processes of the call besides its root (with a root).
    pub tree: Option<Tree>,
    /// A call of Claude Code's PowerShell tool in per-call mode that can be tied to its call: the window asks for this
    /// ssh, and offers this call too (design `2026-11-27-relay-process-tree-design.md` §4).
    pub per_ssh: bool,
    /// The root's and the client's command lines in full, for the window's full text (design
    /// `2026-12-06-relay-full-command-design.md` §4).
    pub root_line: Option<Line>,
    pub command_line: Option<Line>,
}

impl Facts {
    /// The facts with every text as one line that shows what it holds: line breaks as spaces, the characters that
    /// change the direction of text or are not drawn as their code points, `<U+202E>` ([`invisible::line`]). The
    /// windows, the toasts and the notifications are built from these ([`build`], [`pass_texts`]), whatever the client's
    /// process, `op-reason-ssh` or the agent put in them.
    pub fn shown(&self) -> Facts {
        let line = |s: &str| invisible::line(s);
        let opt = |s: &Option<String>| s.as_deref().map(line);
        let proc = |p: &TreeProc| TreeProc {
            name: line(&p.name),
            pid: p.pid,
        };
        // every field named, so that a new one is not left out
        let Facts {
            time,
            mode,
            caller,
            root,
            herdr,
            distro,
            place,
            reason,
            reason_source,
            command,
            destination,
            host_key,
            forwarded,
            request,
            limit_minutes,
            waiting,
            terminal,
            single,
            tree,
            per_ssh,
            root_line,
            command_line,
        } = self;
        Facts {
            time: line(time),
            mode: *mode,
            caller: match caller {
                Caller::Person { shell } => Caller::Person { shell: line(shell) },
                Caller::Program { name } => Caller::Program { name: line(name) },
                other => other.clone(),
            },
            root: root.as_ref().map(|r| Root {
                name: line(&r.name),
                pid: r.pid,
                cmd: line(&r.cmd),
                claude_powershell: r.claude_powershell,
            }),
            herdr: herdr.as_ref().map(Herdr::shown),
            distro: opt(distro),
            place: place.as_ref().map(Place::shown),
            reason: line(reason),
            reason_source: opt(reason_source),
            command: line(command),
            destination: opt(destination),
            host_key: opt(host_key),
            forwarded: forwarded.as_ref().map(|f| Forwarded {
                from: line(&f.from),
                from_key: opt(&f.from_key),
                onward_key: opt(&f.onward_key),
            }),
            request: match request {
                Request::Sign {
                    purpose,
                    comment,
                    fingerprint,
                } => Request::Sign {
                    purpose: match purpose {
                        Purpose::UserAuth { user } => Purpose::UserAuth { user: line(user) },
                        Purpose::Sshsig { namespace } => Purpose::Sshsig {
                            namespace: line(namespace),
                        },
                        Purpose::Other => Purpose::Other,
                    },
                    comment: opt(comment),
                    fingerprint: line(fingerprint),
                },
                other => other.clone(),
            },
            limit_minutes: *limit_minutes,
            waiting: *waiting,
            terminal: *terminal,
            single: *single,
            tree: tree.as_ref().map(|t| Tree {
                head: t.head.as_ref().map(proc),
                between: t.between.iter().map(proc).collect(),
                unseen: t.unseen,
                client: t.client.as_ref().map(proc),
            }),
            per_ssh: *per_ssh,
            root_line: root_line.as_ref().map(Line::shown),
            command_line: command_line.as_ref().map(Line::shown),
        }
    }
}

/// Which window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// per-call: the relay asks.
    Ask,
    /// 1Password asks (or may): no buttons.
    Asking,
    /// After a click that allows: 1Password's prompt came.
    Seen,
    /// After a click that allows: 1Password's prompt has not come to the front.
    Hidden,
}

/// The words of the window and the toasts.
struct Table {
    title_ask: &'static str,
    /// The title of a window that asks for one ssh (design `2026-11-27-relay-process-tree-design.md` §4.4).
    title_ask_ssh: &'static str,
    title_asking: &'static str,
    wsl: &'static str,
    reason: &'static str,
    /// The label of a reason that op-reason's hook took from the description of a call of Claude Code's Bash tool.
    reason_bash: &'static str,
    /// The same for the PowerShell tool.
    reason_powershell: &'static str,
    /// The same for the summary of a command of Antigravity CLI.
    reason_agy: &'static str,
    no_reason: &'static str,
    command: &'static str,
    destination: &'static str,
    host_key: &'static str,
    forwarded_from: &'static str,
    onward: &'static str,
    userauth: &'static str,
    sshsig: &'static str,
    other_signature: &'static str,
    list: &'static str,
    other_request: &'static str,
    key: &'static str,
    claude_pid: &'static str,
    claude: &'static str,
    person: &'static str,
    program: &'static str,
    unknown_forwarded: &'static str,
    unknown_wsl: &'static str,
    unknown_unreadable: &'static str,
    allow: &'static str,
    allow_ssh: &'static str,
    allow_terminal: &'static str,
    deny: &'static str,
    subtitle_per_call: &'static str,
    subtitle_show_only: &'static str,
    root_command: &'static str,
    /// What the root of a call of Claude Code's PowerShell tool is (its launcher, which carries no command).
    claude_powershell: &'static str,
    /// The seconds left to answer (`{0}`).
    countdown: &'static str,
    /// How long an answer lasts (design `2026-11-26-modern-window-design.md` §4.8): the root command's program
    /// (`{0}`) and the time limit (`{1}`); without one program; a request that cannot be tied to a call.
    covers_name: &'static str,
    covers_call: &'static str,
    covers_alone: &'static str,
    /// How long an answer lasts in a window that asks for one ssh (`{1}`: the time limit).
    covers_frame: &'static str,
    waiting: &'static str,
    /// The process tree (design `2026-11-27-relay-process-tree-design.md` §5): its label, the root's mark, the rows
    /// of processes not shown (`{0}`: how many), the frames' names.
    tree_label: &'static str,
    root_mark: &'static str,
    unseen: &'static str,
    more: &'static str,
    frame_ssh: &'static str,
    frame_call: &'static str,
    frame_terminal: &'static str,
    band_ask_title: &'static str,
    band_ask_line: &'static str,
    /// The band while 1Password asks: per-call after Allow, per-call while 1Password is slow, show-only.
    asking_per_call: &'static str,
    asking_slow: &'static str,
    asking_show_only: &'static str,
    footer_asking: &'static str,
    /// The band's last line while 1Password asks: where it keeps a prompt that it did not show (its label and value).
    tray: &'static str,
    tray_how: &'static str,
    /// The band when 1Password's prompt came (`{0}`: the key) and when it did not; the seconds until 1Password closes the
    /// request (`{0}`).
    seen_title: &'static str,
    seen_line: &'static str,
    hidden_title: &'static str,
    hidden_line: &'static str,
    closes: &'static str,
    /// The pointer to the tray: its title, its line, its seconds (`{0}`) and the item of 1Password's menu in its picture.
    pointer_title: &'static str,
    pointer_line: &'static str,
    pointer_closes: &'static str,
    pointer_item: &'static str,
    pass_word: &'static str,
    pass_call: &'static str,
    pass_ssh: &'static str,
    pass_terminal: &'static str,
    /// A command line that the window shows in part (design `2026-12-06-relay-full-command-design.md` §6): the count
    /// (`{0}`: the characters), when its length is not known (`{0}`: the characters held), the button; the full-text
    /// window's caption for the root's line (`{0}`: the root process) and the client's; the line above its text when the
    /// relay holds the line cut (`{0}`: the line's characters, `{1}`: those held) or does not know its length; the label
    /// of the root's whole line.
    whole_count: &'static str,
    whole_over: &'static str,
    whole_button: &'static str,
    whole_title_root: &'static str,
    whole_title_command: &'static str,
    whole_part: &'static str,
    whole_unknown: &'static str,
    whole_label: &'static str,
}

const EN: Table = Table {
    title_ask: "SSH key: allow this call?",
    title_ask_ssh: "SSH key: allow this ssh?",
    title_asking: "SSH key: 1Password is asking",
    wsl: "WSL",
    reason: "Reason",
    reason_bash: "Reason (from the Bash tool's description)",
    reason_powershell: "Reason (from the PowerShell tool's description)",
    reason_agy: "Reason (from Antigravity's summary of the command)",
    no_reason: "no reason given",
    command: "Command",
    destination: "Destination",
    host_key: "host key {0}",
    forwarded_from: "forwarded from {0}",
    onward: "onward to the host with key {0}",
    userauth: "logging in as {0}",
    sshsig: "a signature (SSHSIG, namespace {0})",
    other_signature: "a signature of another kind",
    list: "listing the keys",
    other_request: "agent request {0}",
    key: "Key",
    claude_pid: "Claude Code (pid {0})",
    claude: "Claude Code",
    person: "Human (terminal)",
    program: "Program: {0}",
    unknown_forwarded: "unknown (forwarded from a remote host)",
    unknown_wsl: "unknown (a WSL ssh.exe not started through op-reason-ssh)",
    unknown_unreadable: "unknown (its process could not be read)",
    allow: "Allow this call",
    allow_ssh: "Allow this ssh",
    allow_terminal: "Allow this terminal for {0} minutes",
    deny: "Deny",
    subtitle_per_call: "op-reason's relay · per-call mode",
    subtitle_show_only: "op-reason's relay · show-only mode",
    root_command: "Root command",
    claude_powershell: "Claude Code's PowerShell tool",
    countdown: "{0} s left to answer",
    covers_name: "Allowing covers this {0} until it ends (at most {1} minutes)",
    covers_call: "Allowing covers this call until it ends (at most {1} minutes)",
    covers_alone: "This answer covers this signature only",
    covers_frame: "Allowing covers the frame you choose (this ssh or this call) until it ends (at most {1} minutes)",
    waiting: " · {0} more waiting",
    tree_label: "Process tree",
    root_mark: "Root",
    unseen: "in WSL, not seen",
    more: "{0} more processes",
    frame_ssh: "this ssh",
    frame_call: "this call",
    frame_terminal: "this terminal",
    band_ask_title: "Allowing brings up 1Password's prompt",
    band_ask_line: "Usually in the ⟦middle of the screen⟧; if not, from the ⟪tray at the bottom right⟫",
    asking_per_call: "Allowed here; 1Password itself may ask now",
    asking_slow: "1Password itself may ask now (to unlock it, for example)",
    asking_show_only: "Decide in 1Password's prompt",
    footer_asking: "Deny any 1Password prompt that comes without this window",
    tray: "If 1Password's prompt does not come",
    tray_how: "the ⟪1Password icon at the right of the taskbar⟫ (under ^ when hidden) → SSH request waiting",
    seen_title: "Approve in 1Password's window",
    seen_line: "It asks whether the SSH key ⟦{0}⟧ may be used. If it went behind other windows: the ⟪tray at the bottom right⟫",
    hidden_title: "1Password's prompt did not come to the front",
    hidden_line: "Open it from the ⟪1Password icon at the right of the taskbar⟫ (under ^ when hidden) → SSH request waiting",
    closes: "1Password closes the request in about {0} s",
    pointer_title: "1Password's prompt is waiting in the tray",
    pointer_line: "1Password icon (under ^ when hidden) → SSH request waiting",
    pointer_closes: "closes in about {0} s",
    pointer_item: "SSH request waiting",
    pass_word: "Passed",
    pass_call: "allowed for this call",
    pass_ssh: "allowed for this ssh",
    pass_terminal: "allowed for this terminal",
    whole_count: "{0} chars",
    whole_over: "over {0} chars",
    whole_button: "Show full text",
    whole_title_root: "Root command in full · {0}",
    whole_title_command: "ssh command in full",
    whole_part: "The first {1} of {0} chars",
    whole_unknown: "The first {1} chars (op-reason-ssh in WSL sent no more)",
    whole_label: "The root's whole command line:",
};

const JA: Table = Table {
    title_ask: "SSH の鍵: この呼び出しを許可しますか",
    title_ask_ssh: "SSH の鍵: この ssh を許可しますか",
    title_asking: "SSH の鍵: 1Password が確認しています",
    wsl: "WSL",
    reason: "理由",
    reason_bash: "理由 (Bash の説明から)",
    reason_powershell: "理由 (PowerShell の説明から)",
    reason_agy: "理由 (Antigravity のコマンドの要約から)",
    no_reason: "理由なし",
    command: "コマンド",
    destination: "接続先",
    host_key: "ホストの鍵 {0}",
    forwarded_from: "{0} から転送",
    onward: "行き先のホストの鍵 {0}",
    userauth: "{0} としてログイン",
    sshsig: "署名 (SSHSIG、namespace {0})",
    other_signature: "その他の署名",
    list: "鍵の一覧",
    other_request: "agent への依頼 {0}",
    key: "鍵",
    claude_pid: "Claude Code (pid {0})",
    claude: "Claude Code",
    person: "人 (端末)",
    program: "プログラム: {0}",
    unknown_forwarded: "分からない (リモートのホストから転送)",
    unknown_wsl: "分からない (op-reason-ssh を通さずに起きた WSL の ssh.exe)",
    unknown_unreadable: "分からない (process を読めなかった)",
    allow: "この呼び出しを許可",
    allow_ssh: "この ssh を許可",
    allow_terminal: "このターミナルを {0} 分許可",
    deny: "拒否",
    subtitle_per_call: "op-reason の中継 · 呼び出しごとに決めるモード",
    subtitle_show_only: "op-reason の中継 · 表示だけのモード",
    root_command: "起点のコマンド",
    claude_powershell: "Claude Code の PowerShell",
    countdown: "答えを待つ残り {0} 秒",
    covers_name: "許可は、この {0} が終わるまで効きます (長くても {1} 分)",
    covers_call: "許可は、この呼び出しが終わるまで効きます (長くても {1} 分)",
    covers_alone: "この答えはこの署名だけに効きます",
    covers_frame: "許可は、選んだ枠 (この ssh か、この呼び出し) が終わるまで効きます (長くても {1} 分)",
    waiting: " · ほかに {0} 件待っています",
    tree_label: "プロセスの木",
    root_mark: "起点",
    unseen: "WSL の中は見えない",
    more: "ほかに {0} 個のプロセス",
    frame_ssh: "この ssh",
    frame_call: "この呼び出し",
    frame_terminal: "このターミナル",
    band_ask_title: "許可すると 1Password の画面が出ます",
    band_ask_line: "ふつうは⟦画面の中央⟧。出ないときは⟪右下のトレイ⟫から",
    asking_per_call: "ここでは許可済み。いまは 1Password 自身が確認することがあります",
    asking_slow: "いまは 1Password 自身が確認することがあります (ロックの解除など)",
    asking_show_only: "決めるのは 1Password の画面です",
    footer_asking: "このウィンドウが出ていない 1Password の確認は拒否してください",
    tray: "1Password の画面が出ないとき",
    tray_how: "⟪タスクバーの右の 1Password のアイコン⟫ (隠れていれば ^ の中) →「SSHリクエストを待機中」",
    seen_title: "1Password の画面で承認してください",
    seen_line: "SSH の鍵 ⟦{0}⟧ を使ってよいかを聞いています。ほかのウィンドウの後ろに隠れたら⟪右下のトレイ⟫から",
    hidden_title: "1Password の画面が前に出ていません",
    hidden_line: "⟪タスクバーの右の 1Password のアイコン⟫ (隠れていれば ^ の中) →「SSHリクエストを待機中」から開いてください",
    closes: "1Password が依頼を閉じるまで 約 {0} 秒",
    pointer_title: "1Password の画面はトレイで待っています",
    pointer_line: "1Password のアイコン (隠れていれば ^ の中) →「SSHリクエストを待機中」",
    pointer_closes: "約 {0} 秒で閉じます",
    pointer_item: "SSHリクエストを待機中",
    pass_word: "通過",
    pass_call: "この呼び出しの許可",
    pass_ssh: "この ssh の許可",
    pass_terminal: "ターミナルの許可",
    whole_count: "全 {0} 字",
    whole_over: "{0} 字より長い",
    whole_button: "全文を表示",
    whole_title_root: "起点のコマンドの全文 · {0}",
    whole_title_command: "ssh のコマンドの全文",
    whole_part: "全 {0} 字のうち先頭 {1} 字",
    whole_unknown: "先頭 {1} 字 (WSL の op-reason-ssh はこれより先を送っていません)",
    whole_label: "起点のコマンド行の全体:",
};

fn table(lang: Lang) -> &'static Table {
    match lang {
        Lang::En => &EN,
        Lang::Ja => &JA,
    }
}

fn fill(template: &str, value: &str) -> String {
    template.replace("{0}", value)
}

/// The texts of one window and its toast in `lang`: the [`View`] the window draws (design
/// `2026-11-26-modern-window-design.md` §4.3), the buttons and the toast. The relay reports no status, so its texts
/// keep no "label: value" lines. They come from the facts as one line each that shows what it holds ([`Facts::shown`]).
pub fn build(f: &Facts, phase: Phase, lang: Lang) -> Texts {
    let f = &f.shown();
    let t = table(lang);
    let title = match phase {
        Phase::Ask if f.per_ssh => t.title_ask_ssh,
        Phase::Ask => t.title_ask,
        Phase::Asking | Phase::Seen | Phase::Hidden => t.title_asking,
    };
    let reason = if f.reason.is_empty() {
        t.no_reason.to_owned()
    } else {
        f.reason.clone()
    };
    let view = view(f, phase, lang);
    let footer = match phase {
        Phase::Ask => view.status.clone(),
        Phase::Asking | Phase::Seen | Phase::Hidden => view.footer.clone(),
    };
    let buttons = match phase {
        Phase::Asking | Phase::Seen | Phase::Hidden => Vec::new(),
        // this ssh first (the default), then the call (design `2026-11-27-relay-process-tree-design.md` §4.2)
        Phase::Ask if f.per_ssh => vec![
            (Button::AllowSsh, t.allow_ssh.to_owned()),
            (Button::Allow, t.allow.to_owned()),
            (Button::Deny, t.deny.to_owned()),
        ],
        Phase::Ask => {
            let mut b = vec![(Button::Allow, t.allow.to_owned())];
            if f.terminal {
                b.push((
                    Button::AllowTerminal,
                    fill(t.allow_terminal, &f.limit_minutes.to_string()),
                ));
            }
            b.push((Button::Deny, t.deny.to_owned()));
            b
        }
    };
    let toast = vec![
        title.to_owned(),
        ui::table(lang)
            .toast_reason
            .replace("{0}", &ui::clip_utf16(&reason, 100)),
        format!(
            "{} · {}",
            caller_short(&f.caller, lang),
            ui::clip_utf16(&f.command, 80)
        ),
    ];
    Texts {
        title: title.to_owned(),
        lines: Vec::new(),
        target: None,
        refs: None,
        refs_at: 0,
        footer,
        others: String::new(),
        toast,
        buttons,
        view,
    }
}

/// The window's view of a request.
fn view(f: &Facts, phase: Phase, lang: Lang) -> View {
    let t = table(lang);
    let (time, date) = look::split_time(&f.time);
    let alone = f.single || matches!(f.caller, Caller::Unknown(_)) || f.forwarded.is_some();
    // the launcher of Claude Code's PowerShell tool carries no command (its script comes through the environment)
    let powershell = matches!(f.caller, Caller::Claude { .. })
        && f.root.as_ref().is_some_and(|r| r.claude_powershell);
    // the processes of the call, as a tree that carries its own box (design `2026-11-27-relay-process-tree-design.md`
    // §3.2); the window draws it in the place of the command section and of the ssh command's small line
    let with_tree = f.root.as_ref().zip(f.tree.as_ref());
    // without it (and on a screen too short for it, §3.6): the root command in the box, and under it the root process
    // and the rest of its line: the two show all of it; for the PowerShell tool, the ssh command, and under it the
    // root process and what it is
    let (code_label, code, code_note) = match &f.root {
        Some(root) if powershell => (
            t.command,
            f.command.clone(),
            Some(format!("{} · {}", root.process(), t.claude_powershell)),
        ),
        Some(root) => match look::root_command(&root.cmd) {
            Some(u) => (
                t.root_command,
                u.command,
                Some(format!("{} · {}", root.process(), u.frame)),
            ),
            None => (t.root_command, root.shown(), Some(root.process())),
        },
        None => (t.command, f.command.clone(), None),
    };
    let mut facts = vec![Fact {
        kind: FactKind::Purpose,
        text: purpose_line(t, &f.request),
    }];
    let mut detail = Vec::new();
    if let Some(d) = destination_line(t, f) {
        detail.push(format!("{} {d}", t.destination));
    }
    if let Some(k) = key_line(&f.request) {
        detail.push(format!("{} {k}", t.key));
    }
    if !detail.is_empty() {
        facts.push(Fact {
            kind: FactKind::Detail,
            text: detail.join(" · "),
        });
    }
    // the ssh command, small (with a tree, the window shows it under the client's row instead)
    if f.root.is_some() && !powershell {
        facts.push(Fact {
            kind: FactKind::Mono,
            text: format!("{}: {}", t.command, f.command),
        });
    }
    let waiting = if f.waiting > 0 {
        fill(t.waiting, &f.waiting.to_string())
    } else {
        String::new()
    };
    let limit = f.limit_minutes.to_string();
    let (countdown, status, band, footer) = match phase {
        Phase::Ask => {
            let covers = if f.per_ssh {
                t.covers_frame.replace("{1}", &limit)
            } else if alone {
                t.covers_alone.to_owned()
            } else {
                // the PowerShell tool's script is not seen: its call may run more than the ssh command
                let named = f.root.is_some() && !powershell;
                match named.then(|| look::program_name(&code)).flatten() {
                    Some(name) => t.covers_name.replace("{0}", &name).replace("{1}", &limit),
                    None => t.covers_call.replace("{1}", &limit),
                }
            };
            (
                Some(t.countdown.to_owned()),
                format!("{covers}{waiting}"),
                Band {
                    title: t.band_ask_title.to_owned(),
                    line: t.band_ask_line.to_owned(),
                    sketch: Sketch::Ask,
                    keep: false,
                    alert: false,
                },
                String::new(),
            )
        }
        Phase::Asking => {
            let now = match f.mode {
                Mode::PerCall if matches!(f.request, Request::Sign { .. }) => t.asking_per_call,
                Mode::PerCall => t.asking_slow,
                Mode::ShowOnly => t.asking_show_only,
            };
            (
                None,
                String::new(),
                // 1Password keeps the prompt of an application that is not in front behind its icon (design
                // `2026-11-22-front-after-allow-design.md` §6)
                Band {
                    title: now.to_owned(),
                    line: format!("{}: {}", t.tray, t.tray_how),
                    sketch: Sketch::Asking,
                    keep: true,
                    alert: false,
                },
                format!("{}{waiting}", t.footer_asking),
            )
        }
        // after a click that allows (design `2026-11-26-prompt-guide-design.md` §6)
        Phase::Seen => (
            None,
            String::new(),
            Band {
                title: t.seen_title.to_owned(),
                line: t.seen_line.replace("{0}", &key_name(&f.request)),
                sketch: Sketch::Prompt,
                keep: true,
                alert: false,
            },
            format!("{}{waiting}", t.footer_asking),
        ),
        Phase::Hidden => (
            Some(t.closes.to_owned()),
            String::new(),
            Band {
                title: t.hidden_title.to_owned(),
                line: t.hidden_line.to_owned(),
                sketch: Sketch::Tray,
                keep: true,
                alert: true,
            },
            format!("{}{waiting}", t.footer_asking),
        ),
    };
    // the frames explain the buttons (design `2026-11-27-relay-process-tree-design.md` §3.4)
    let frames = phase == Phase::Ask && !alone;
    let tree = with_tree.map(|(root, tr)| tree_view(t, f, root, tr, powershell, frames, false));
    let tree_short = with_tree
        .filter(|(_, tr)| tr.between.len() >= 2)
        .map(|(root, tr)| tree_view(t, f, root, tr, powershell, frames, true));
    View {
        icon: Icon::Key,
        subtitle: match f.mode {
            Mode::PerCall => t.subtitle_per_call,
            Mode::ShowOnly => t.subtitle_show_only,
        }
        .to_owned(),
        time,
        date,
        reason_label: reason_label(t, f).to_owned(),
        reason: if f.reason.is_empty() {
            Reason::Missing(t.no_reason.to_owned())
        } else {
            Reason::Given(f.reason.clone())
        },
        chips: chips(t, f, lang),
        code_label: code_label.to_owned(),
        code,
        code_note,
        tree,
        tree_short,
        steps: None,
        facts,
        // the full text opens in the window that asks only: in the others 1Password's prompt is up or comes, and the
        // full-text window, above the approval window, could cover it (design `2026-12-06-relay-full-command-design.md`
        // §3.2)
        wholes: wholes(t, f, powershell, phase == Phase::Ask),
        notes: Vec::new(),
        countdown,
        status,
        band,
        footer,
        pre_stage: None,
    }
}

/// The rows of the command lines that the window shows in part, the root's first (design
/// `2026-12-06-relay-full-command-design.md` §3): where each goes and whether the window cuts it; `offer`: with the
/// button. When the root is the client itself (`ssh` typed in a terminal) the two are one line, with one row under its
/// small line.
fn wholes(t: &Table, f: &Facts, powershell: bool, offer: bool) -> Vec<Whole> {
    let one = f.tree.as_ref().is_some_and(|tr| tr.client.is_none());
    let mut out = Vec::new();
    let mut root_shown = false;
    if let (Some(root), Some(line)) = (&f.root, &f.root_line)
        && !powershell
    {
        // what the box (with the note), or the small line of one line, shows of it
        let (under, shown) = if one {
            (Under::Small, COMMAND_SHOWN)
        } else if look::root_command(&root.cmd).is_some() {
            (Under::Box, CMD_MAX)
        } else {
            (Under::Box, ROOT_SHOWN)
        };
        out.push(whole(
            t,
            line,
            under,
            line.longer_than(shown),
            offer,
            Some(root),
        ));
        root_shown = one;
    }
    if let Some(line) = f.command_line.as_ref().filter(|_| !root_shown) {
        // the box shows the ssh command for the PowerShell tool and a request without a root
        let under = if f.root.is_none() || powershell {
            Under::Box
        } else {
            Under::Small
        };
        out.push(whole(
            t,
            line,
            under,
            line.longer_than(COMMAND_SHOWN),
            offer,
            None,
        ));
    }
    out
}

/// One row and its full-text window's texts: the root's line with its process (`root`), or the client's; `offer`: with
/// the button.
fn whole(
    t: &Table,
    line: &Line,
    under: Under,
    cut: bool,
    offer: bool,
    root: Option<&Root>,
) -> Whole {
    let held = grouped(line.held);
    let count = match line.chars {
        Some(n) => fill(t.whole_count, &grouped(n)),
        None => fill(t.whole_over, &held),
    };
    // the line above the full text: how much of the line it holds, when not all of it
    let header = match line.chars {
        Some(n) if n <= line.held => count.clone(),
        Some(n) => t
            .whole_part
            .replace("{0}", &grouped(n))
            .replace("{1}", &held),
        None => t.whole_unknown.replace("{1}", &held),
    };
    Whole {
        under,
        cut,
        count,
        button: offer.then(|| t.whole_button.to_owned()),
        title: match root {
            Some(r) => fill(t.whole_title_root, &r.process()),
            None => t.whole_title_command.to_owned(),
        },
        header,
        line: line.text.clone(),
        label: root.map(|_| t.whole_label.to_owned()),
    }
}

/// The label above the reason: where a reason from a tool call's description came from; a reason given as such keeps
/// the plain label.
fn reason_label<'t>(t: &'t Table, f: &Facts) -> &'t str {
    match f.reason_source.as_deref() {
        _ if f.reason.is_empty() => t.reason,
        Some(call::SOURCE_BASH) => t.reason_bash,
        Some(call::SOURCE_POWERSHELL) => t.reason_powershell,
        Some(call::SOURCE_AGY) => t.reason_agy,
        _ => t.reason,
    }
}

/// The process tree of a call (design `2026-11-27-relay-process-tree-design.md` §3): the caller, the root, the processes
/// between (`short`: in one row), the client; the box under the root's row, or the client's for the PowerShell tool
/// (`powershell`); `frames`: what each button that allows covers.
fn tree_view(
    t: &Table,
    f: &Facts,
    root: &Root,
    tree: &Tree,
    powershell: bool,
    frames: bool,
    short: bool,
) -> look::Tree {
    let dot = match f.caller {
        Caller::Claude { .. } => ChipKind::Claude,
        Caller::Person { .. } => ChipKind::Person,
        Caller::Program { .. } | Caller::Unknown(_) => ChipKind::Other,
    };
    let pid_of = |p: Option<u32>| p.map(|n| format!("pid {n}")).unwrap_or_default();
    let plain = |depth: usize, name: &str, detail: String, tone: RowTone| Row {
        depth,
        dot: None,
        name: name.to_owned(),
        detail,
        pill: None,
        mark: None,
        tone,
    };
    let mut rows = Vec::new();
    if let Some(h) = &tree.head {
        let name = match &f.caller {
            Caller::Claude { .. } => t.claude,
            Caller::Person { .. } => t.person,
            Caller::Program { .. } | Caller::Unknown(_) => h.name.as_str(),
        };
        let detail = [h.name.clone(), pid_of(h.pid)]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        rows.push(Row {
            dot: Some(dot),
            ..plain(0, name, detail, RowTone::Strong)
        });
    }
    let root_at = rows.len();
    rows.push(Row {
        dot: tree.head.is_none().then_some(dot),
        pill: powershell.then(|| t.claude_powershell.to_owned()),
        mark: Some(t.root_mark.to_owned()),
        ..plain(root_at, &root.name, pid_of(Some(root.pid)), RowTone::Strong)
    });
    for k in look::between(tree.between.len(), short) {
        let depth = rows.len();
        rows.push(match k {
            Ok(i) => plain(
                depth,
                &tree.between[i].name,
                pid_of(tree.between[i].pid),
                RowTone::Plain,
            ),
            Err(n) => plain(depth, "…", fill(t.more, &n.to_string()), RowTone::Faint),
        });
    }
    if tree.unseen {
        rows.push(plain(rows.len(), "…", t.unseen.to_owned(), RowTone::Faint));
    }
    let client_at = tree.client.as_ref().map(|c| {
        rows.push(plain(rows.len(), &c.name, pid_of(c.pid), RowTone::Strong));
        rows.len() - 1
    });
    let last = rows.len() - 1;
    // the box: the ssh command under the client's row for the PowerShell tool, else the root command under the root's
    // row with the rest of the root's line under it; the ssh command small under the client's row, or under the root's
    // when the root is the client (its box shows only the first 200 characters of the line)
    let (boxed, code, note) = if powershell {
        (client_at.unwrap_or(root_at), f.command.clone(), None)
    } else {
        match look::root_command(&root.cmd) {
            Some(u) => (root_at, u.command, Some(u.frame)),
            None => (root_at, root.shown(), None),
        }
    };
    let small = (!powershell && !f.command.is_empty())
        .then(|| (client_at.unwrap_or(root_at), f.command.clone()));
    let frame = |first: usize, label: &str, solid: bool| Frame {
        first,
        last,
        label: label.to_owned(),
        solid,
    };
    let mut out = Vec::new();
    if frames {
        if f.per_ssh {
            out.push(frame(root_at, t.frame_call, false));
            if let Some(c) = client_at {
                out.push(frame(c, t.frame_ssh, true));
            }
        } else {
            if f.terminal && tree.head.is_some() {
                out.push(frame(0, t.frame_terminal, false));
            }
            out.push(frame(root_at, t.frame_call, true));
        }
    }
    look::Tree {
        label: t.tree_label.to_owned(),
        rows,
        boxed,
        code,
        note,
        small,
        frames: out,
    }
}

/// The chips: the caller, the WSL distribution, herdr, the repository and its branch, the directory.
fn chips(t: &Table, f: &Facts, lang: Lang) -> Vec<Chip> {
    let kind = match f.caller {
        Caller::Claude { .. } => ChipKind::Claude,
        Caller::Person { .. } => ChipKind::Person,
        Caller::Program { .. } | Caller::Unknown(_) => ChipKind::Other,
    };
    let mut out = vec![Chip {
        kind,
        text: caller_line(t, &f.caller),
    }];
    if let Some(d) = &f.distro {
        out.push(Chip {
            kind: ChipKind::Wsl,
            text: format!("{} · {d}", t.wsl),
        });
    }
    if let Some(h) = &f.herdr {
        let label = if h.label.is_empty() { "?" } else { &h.label };
        let pane = if h.pane.is_empty() { "?" } else { &h.pane };
        out.push(Chip {
            kind: ChipKind::Herdr,
            text: format!("{} · {label} · {pane}", ui::table(lang).herdr),
        });
    }
    if let Some(p) = &f.place {
        if let Some(repo) = p.repo.as_deref().filter(|r| !r.is_empty()) {
            let branch = p.branch.as_deref().filter(|b| !b.is_empty()).unwrap_or("?");
            out.push(Chip {
                kind: ChipKind::Repo,
                text: format!("{repo} · {branch}"),
            });
        }
        if !p.cwd.is_empty() {
            out.push(Chip {
                kind: ChipKind::Folder,
                text: p.cwd.clone(),
            });
        }
    }
    out
}

/// What the request is for.
fn purpose_line(t: &Table, r: &Request) -> String {
    match r {
        Request::Sign { purpose, .. } => match purpose {
            Purpose::UserAuth { user } => fill(t.userauth, user),
            Purpose::Sshsig { namespace } => fill(t.sshsig, namespace),
            Purpose::Other => t.other_signature.to_owned(),
        },
        Request::List => t.list.to_owned(),
        Request::Other(n) => fill(t.other_request, &n.to_string()),
    }
}

/// The key's name in the band of a prompt that came: its comment in 1Password, else its fingerprint.
fn key_name(r: &Request) -> String {
    match r {
        Request::Sign {
            comment,
            fingerprint,
            ..
        } => comment
            .as_deref()
            .filter(|c| !c.is_empty())
            .unwrap_or(fingerprint)
            .to_owned(),
        _ => "?".to_owned(),
    }
}

/// The texts of the pointer to the tray (design `2026-11-26-prompt-guide-design.md` §6): `closes` has `{0}` for the
/// seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerTexts {
    pub title: String,
    pub line: String,
    pub closes: String,
    /// The item of 1Password's menu in the pointer's picture.
    pub item: String,
}

pub fn pointer_texts(lang: Lang) -> PointerTexts {
    let t = table(lang);
    PointerTexts {
        title: t.pointer_title.to_owned(),
        line: t.pointer_line.to_owned(),
        closes: t.pointer_closes.to_owned(),
        item: t.pointer_item.to_owned(),
    }
}

/// The key of a signature: its comment in 1Password and its fingerprint.
fn key_line(r: &Request) -> Option<String> {
    match r {
        Request::Sign {
            comment,
            fingerprint,
            ..
        } => Some(match comment.as_deref().filter(|c| !c.is_empty()) {
            Some(c) => format!("{c} · {fingerprint}"),
            None => fingerprint.clone(),
        }),
        _ => None,
    }
}

fn caller_line(t: &Table, c: &Caller) -> String {
    match c {
        Caller::Claude { pid: Some(pid) } => fill(t.claude_pid, &pid.to_string()),
        Caller::Claude { pid: None } => t.claude.to_owned(),
        Caller::Person { shell } if shell.is_empty() => t.person.to_owned(),
        Caller::Person { shell } => format!("{} · {shell}", t.person),
        Caller::Program { name } => fill(t.program, name),
        Caller::Unknown(Unknown::Forwarded) => t.unknown_forwarded.to_owned(),
        Caller::Unknown(Unknown::WslDirect) => t.unknown_wsl.to_owned(),
        Caller::Unknown(Unknown::Unreadable) => t.unknown_unreadable.to_owned(),
    }
}

/// Where the request goes: the destination and its host key, or, forwarded, the remote host (with its host key) and
/// the host key of the remote client's destination.
fn destination_line(t: &Table, f: &Facts) -> Option<String> {
    if let Some(fw) = &f.forwarded {
        let from = match &fw.from_key {
            Some(k) => format!("{} ({})", fw.from, fill(t.host_key, k)),
            None => fw.from.clone(),
        };
        let mut line = fill(t.forwarded_from, &from);
        if let Some(k) = &fw.onward_key {
            line.push_str(" · ");
            line.push_str(&fill(t.onward, k));
        }
        return Some(line);
    }
    match (&f.destination, &f.host_key) {
        (Some(d), Some(k)) => Some(format!("{d} · {}", fill(t.host_key, k))),
        (Some(d), None) => Some(d.clone()),
        (None, Some(k)) => Some(fill(t.host_key, k)),
        (None, None) => None,
    }
}

/// [`build`] in both languages, for the window's switch.
pub fn both(f: &Facts, phase: Phase) -> Both {
    Both {
        en: build(f, phase, Lang::En),
        ja: build(f, phase, Lang::Ja),
    }
}

/// The caller in a few words (the holder file, the toast).
pub fn caller_short(c: &Caller, lang: Lang) -> String {
    match c {
        Caller::Claude { .. } => table(lang).claude.to_owned(),
        Caller::Person { .. } => ui::table(lang).human_short.to_owned(),
        Caller::Program { name } => invisible::line(name),
        Caller::Unknown(_) => "?".to_owned(),
    }
}

/// The toast of a signature that passed without a window: three lines (design `2026-11-18-pass-toasts-design.md` §4.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassTexts {
    /// "Passed": the first word of line 1.
    pub word: String,
    /// The caller in a few words ([`caller_short`]).
    pub caller: String,
    /// The client's command line, as the window's Command line shows it.
    pub command: String,
    /// Where the client connects, when its command line says.
    pub destination: Option<String>,
    /// Line 3: why it passed (the answer that covers it), then the reason.
    pub why: String,
}

impl PassTexts {
    /// Line 1: `Passed · <caller>`, then ` ×N` for a card of `count` signatures (two or more).
    pub fn head(&self, count: u32) -> String {
        let mut out = format!("{} · {}", self.word, self.caller);
        if count >= 2 {
            out.push_str(&format!(" ×{count}"));
        }
        out
    }

    /// Line 2: `<command> → <destination>`, the command alone without a destination.
    pub fn line2(&self) -> String {
        match &self.destination {
            Some(d) => format!("{} → {d}", self.command),
            None => self.command.clone(),
        }
    }
}

/// The toast's texts for a signature of the call of `f` that the earlier `answer` let through (from the facts as one
/// line each that shows what it holds, [`Facts::shown`]).
pub fn pass_texts(f: &Facts, answer: Answer, lang: Lang) -> PassTexts {
    let f = &f.shown();
    let t = table(lang);
    let how = match answer {
        Answer::AllowTerminal => t.pass_terminal,
        Answer::AllowSsh => t.pass_ssh,
        Answer::Allow | Answer::Deny => t.pass_call,
    };
    let reason = if f.reason.is_empty() {
        t.no_reason
    } else {
        &f.reason
    };
    PassTexts {
        word: t.pass_word.to_owned(),
        caller: caller_short(&f.caller, lang),
        command: f.command.clone(),
        destination: f.destination.clone().filter(|d| !d.is_empty()),
        why: format!("{how} · {reason}"),
    }
}

/// show-only: a signature passed in under half a second, so 1Password most likely did not ask (§6).
pub fn no_prompt_toast(lang: Lang) -> Vec<String> {
    let lines: [&str; 2] = match lang {
        Lang::En => [
            "SSH key: 1Password did not ask",
            "A signature through the relay passed in under half a second, so 1Password's setting is most likely not \"request\": one approval lets every call through. Use per-call mode, or set 1Password to ask for every request.",
        ],
        Lang::Ja => [
            "SSH の鍵: 1Password が確認しませんでした",
            "中継を通った署名が 0.5 秒もかからずに通りました。1Password の設定がおそらく「リクエストごと」ではなく、1 度の承認ですべての呼び出しが通ります。per-call モードを使うか、1Password をリクエストごとに確認する設定にしてください。",
        ],
    };
    lines.map(str::to_owned).to_vec()
}

/// The relay's parent process is missing at start (`ended` false) or has ended (true) (§8). 1Password then most likely
/// takes the relay itself for the application that asks, which it sees in front only while op-reason's window is (design
/// `2026-11-22-front-after-allow-design.md` §6).
pub fn parent_toast(lang: Lang, ended: bool) -> Vec<String> {
    let (title, body) = match (lang, ended) {
        (Lang::En, false) => (
            "op-reason's SSH relay has no parent process",
            PARENT_BODY_EN,
        ),
        (Lang::En, true) => (
            "op-reason's SSH relay lost its parent process",
            PARENT_BODY_EN,
        ),
        (Lang::Ja, false) => (
            "op-reason の SSH の中継に親の process がありません",
            PARENT_BODY_JA,
        ),
        (Lang::Ja, true) => (
            "op-reason の SSH の中継の親の process が終わりました",
            PARENT_BODY_JA,
        ),
    };
    vec![title.to_owned(), body.to_owned()]
}

const PARENT_BODY_EN: &str = "1Password now most likely takes the relay itself for the application that asks: its prompt comes while op-reason's window is in front (after Allow), and otherwise waits behind the 1Password icon at the right of the taskbar (SSH request waiting).";
const PARENT_BODY_JA: &str = "1Password はこれから、おそらく中継そのものを求めたアプリと見ます。確認の画面は op-reason のウィンドウが前面にある間 (許可を押した後) に出て、そうでないときはタスクバーの右の 1Password のアイコン (SSHリクエストを待機中) で待ちます。";

/// 1Password closed a request without an answer: most likely its prompt waited behind its icon, unseen, because the
/// application it sees was not in front (design `2026-11-22-front-after-allow-design.md` §3); `parent_gone` adds why that
/// application is the relay itself.
pub fn no_answer_toast(lang: Lang, parent_gone: bool) -> Vec<String> {
    let (title, body, cause) = match lang {
        Lang::En => (
            "SSH key: 1Password did not answer",
            "1Password closed the request without an answer. While the application that asks is not in front, 1Password keeps its prompt behind its icon at the right of the taskbar (SSH request waiting) and closes it after about 60 seconds.",
            " The relay's parent process has ended, so 1Password most likely takes the relay itself for that application.",
        ),
        Lang::Ja => (
            "SSH の鍵: 1Password が答えませんでした",
            "1Password が答えずに依頼を閉じました。求めたアプリが前面にないと、1Password は確認の画面をタスクバーの右のアイコン (SSHリクエストを待機中) に伏せ、約 60 秒で閉じます。",
            "中継の親の process が終わったので、1Password はおそらく中継そのものをそのアプリと見ています。",
        ),
    };
    let mut text = body.to_owned();
    if parent_gone {
        text.push_str(cause);
    }
    vec![title.to_owned(), text]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            time: "2026-11-18 09:00:00".into(),
            mode: Mode::PerCall,
            caller: Caller::Claude { pid: Some(4242) },
            root: Some(Root {
                name: "bash".into(),
                pid: 31337,
                cmd: r#"bash -c -l "git push origin fix/login""#.into(),
                claude_powershell: false,
            }),
            herdr: None,
            distro: None,
            place: Some(Place {
                repo: Some("me/r".into()),
                branch: Some("main".into()),
                cwd: r"~\src\r".into(),
            }),
            reason: "push the fix".into(),
            reason_source: None,
            command: r#"ssh.exe git@github.com "git-receive-pack 'me/r.git'""#.into(),
            destination: Some("git@github.com".into()),
            host_key: Some("SHA256:h".into()),
            forwarded: None,
            request: Request::Sign {
                purpose: Purpose::UserAuth { user: "git".into() },
                comment: Some("GitHub".into()),
                fingerprint: "SHA256:k".into(),
            },
            limit_minutes: 60,
            waiting: 0,
            terminal: false,
            single: false,
            tree: None,
            per_ssh: false,
            root_line: None,
            command_line: None,
        }
    }

    fn view(f: &Facts, phase: Phase, lang: Lang) -> View {
        build(f, phase, lang).view
    }

    #[test]
    fn the_windows_and_the_toasts_show_invisible_characters() {
        let rlo = '\u{202E}';
        let f = Facts {
            caller: Caller::Program {
                name: format!("evil{rlo}hs.png"),
            },
            root: Some(Root {
                name: format!("bash{rlo}"),
                pid: 31337,
                cmd: format!("bash -c -l \"git push origin fix/{rlo}login\""),
                claude_powershell: false,
            }),
            herdr: Some(Herdr {
                workspace: "w1".into(),
                label: format!("de{rlo}ploy"),
                pane: "w1:p2".into(),
            }),
            distro: Some("Ubuntu\u{200B}".into()),
            reason: format!("push {rlo}the fix"),
            command: format!("ssh.exe host \"echo {rlo}x\""),
            destination: Some(format!("host{rlo}")),
            request: Request::Sign {
                purpose: Purpose::UserAuth {
                    user: format!("git{rlo}"),
                },
                comment: Some(format!("Git{rlo}Hub")),
                fingerprint: "SHA256:k".into(),
            },
            tree: Some(Tree {
                head: None,
                between: vec![pid(&format!("make{rlo}"), 7)],
                unseen: false,
                client: Some(pid("ssh.exe", 8)),
            }),
            ..facts()
        };
        let pass = pass_texts(&f, Answer::Allow, Lang::En);
        for phase in [Phase::Ask, Phase::Asking, Phase::Seen, Phase::Hidden] {
            for lang in [Lang::En, Lang::Ja] {
                // Debug writes such a character as its escape, or as it is
                let all = format!("{:?} {pass:?}", build(&f, phase, lang));
                for c in [rlo, '\u{200B}'] {
                    let escaped = c.escape_unicode().to_string();
                    assert!(!all.contains(c) && !all.contains(&escaped), "{all}");
                }
                assert!(all.contains("fix/<U+202E>login"), "{all}");
            }
        }
        assert_eq!(pass.command, "ssh.exe host \"echo <U+202E>x\"");
        assert_eq!(pass.destination.as_deref(), Some("host<U+202E>"));
        assert_eq!(pass.caller, "evil<U+202E>hs.png");
        assert!(pass.why.ends_with("push <U+202E>the fix"), "{}", pass.why);
        assert_eq!(f.shown().shown(), f.shown(), "shown twice: the same");
        assert_eq!(facts().shown(), facts(), "nothing to show: the same facts");
    }

    /// The full text (design `2026-12-06-relay-full-command-design.md`) shows what the lines hold, as the box does: the
    /// lines the relay makes show code points and mask the values inside a shell's string, and a line that came in with
    /// the characters as they were (an older `op-reason-ssh`) shows their code points too, its counts with them.
    #[test]
    fn the_full_text_shows_code_points_and_masks_values_inside_a_shells_string() {
        use op_reason_core::ssh::cmdline;
        let rlo = '\u{202E}';
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let root = words(&[
            "/bin/bash",
            "-c",
            &format!(
                "op read --session s3cret op://v/i/f && git push origin fix/{rlo}gnp.exe {}",
                "-v ".repeat(150)
            ),
        ]);
        let client = words(&[
            r"C:\Windows\System32\OpenSSH\ssh.exe",
            "-T",
            "git@github.com",
            &format!("sh -c \"eval 'op read --session k3y'\" {}", "x".repeat(400)),
        ]);
        let f = with_lines(
            Facts {
                root: Some(Root {
                    name: "bash".into(),
                    pid: 9,
                    cmd: String::new(),
                    claude_powershell: false,
                }),
                ..bash_call()
            },
            Some(&cmdline::masked(&root)),
            &cmdline::masked(&client),
        );
        for lang in [Lang::En, Lang::Ja] {
            let texts: Vec<String> = view(&f, Phase::Ask, lang)
                .wholes
                .iter()
                .map(Whole::text)
                .collect();
            assert_eq!(texts.len(), 2);
            for t in &texts {
                assert!(
                    !t.contains("s3cret") && !t.contains("k3y") && !t.contains(rlo),
                    "{t}"
                );
            }
            assert!(
                texts[0].contains(
                    "op read --session *** op://v/i/f && git push origin fix/<U+202E>gnp.exe"
                ),
                "{}",
                texts[0]
            );
            assert!(
                texts[1].contains("eval 'op read --session ***'"),
                "{}",
                texts[1]
            );
        }
        // lines that came in with the characters as they were: code points, the counts 7 longer for each
        let sent = format!(
            "bash -c \"git push origin fix/{rlo}x {}\"…",
            "y".repeat(1_000)
        );
        let raw = format!("ssh.exe host \"echo {rlo}{}\"", "z".repeat(400));
        let f = Facts {
            root_line: Some(Line::sent(&sent, Some(5_000))),
            command_line: Some(Line::whole(&raw)),
            ..f
        };
        let v = view(&f, Phase::Ask, Lang::En);
        let (r, c) = (&v.wholes[0], &v.wholes[1]);
        assert!(
            r.line.contains("fix/<U+202E>x") && !r.line.contains(rlo),
            "{}",
            r.line
        );
        assert_eq!(r.count, "5,007 chars");
        let held = sent.chars().count() - 1 + 7;
        assert_eq!(
            r.header,
            format!("The first {} of 5,007 chars", grouped(held))
        );
        assert!(
            c.line.contains("echo <U+202E>zzz") && !c.line.contains(rlo),
            "{}",
            c.line
        );
        assert_eq!(c.count, format!("{} chars", raw.chars().count() + 7));
    }

    fn pid(name: &str, pid: u32) -> TreeProc {
        TreeProc {
            name: name.into(),
            pid: Some(pid),
        }
    }

    /// A row of the tree without a dot, a pill or a mark.
    fn row(depth: usize, name: &str, detail: &str, tone: RowTone) -> Row {
        Row {
            depth,
            dot: None,
            name: name.into(),
            detail: detail.into(),
            pill: None,
            mark: None,
            tone,
        }
    }

    fn frame(first: usize, last: usize, label: &str, solid: bool) -> Frame {
        Frame {
            first,
            last,
            label: label.into(),
            solid,
        }
    }

    /// Claude Code's Bash tool on Windows: `claude.exe` → `bash.exe` (the root) → `git.exe` → `ssh.exe`.
    fn bash_call() -> Facts {
        Facts {
            root: Some(Root {
                name: "bash.exe".into(),
                pid: 31337,
                cmd: r#"bash -c -l "git push origin fix/login""#.into(),
                claude_powershell: false,
            }),
            tree: Some(Tree {
                head: Some(pid("claude.exe", 4242)),
                between: vec![pid("git.exe", 31400)],
                unseen: false,
                client: Some(pid("ssh.exe", 31500)),
            }),
            ..facts()
        }
    }

    /// A call of Claude Code's PowerShell tool: `claude.exe` → `cmd.exe` (the root, the launcher) → `pwsh.exe` →
    /// `ssh.exe`, each ssh asking on its own.
    fn powershell_call() -> Facts {
        Facts {
            caller: Caller::Claude { pid: Some(1000) },
            root: Some(Root {
                name: "cmd.exe".into(),
                pid: 2024,
                cmd: r#"C:\Windows\System32\cmd.exe /d /s /c "…""#.into(),
                claude_powershell: true,
            }),
            tree: Some(Tree {
                head: Some(pid("claude.exe", 1000)),
                between: vec![pid("pwsh.exe", 2100)],
                unseen: false,
                client: Some(pid("ssh.exe", 2200)),
            }),
            command: "ssh.exe -T git@github.com".into(),
            destination: Some("git@github.com".into()),
            per_ssh: true,
            ..facts()
        }
    }

    #[test]
    fn the_tree_of_a_call_of_claude_codes_bash_tool() {
        let f = bash_call();
        let v = view(&f, Phase::Ask, Lang::En);
        let tree = v.tree.clone().expect("a tree");
        assert_eq!(tree.label, "Process tree");
        assert_eq!(
            tree.code, "git push origin fix/login",
            "the box keeps the root command"
        );
        assert_eq!(
            tree.note.as_deref(),
            Some(r#"bash -c -l "…""#),
            "under the box, the rest of the root's line (the root process is on its row)"
        );
        // what a window too short for the tree shows instead: the command section as before the tree (§3.6)
        assert_eq!(v.code_label, "Root command");
        assert_eq!(v.code, tree.code);
        assert_eq!(
            v.code_note.as_deref(),
            Some(r#"bash.exe (pid 31337) · bash -c -l "…""#)
        );
        assert_eq!(
            tree.rows,
            vec![
                Row {
                    dot: Some(ChipKind::Claude),
                    ..row(0, "Claude Code", "claude.exe · pid 4242", RowTone::Strong)
                },
                Row {
                    mark: Some("Root".into()),
                    ..row(1, "bash.exe", "pid 31337", RowTone::Strong)
                },
                row(2, "git.exe", "pid 31400", RowTone::Plain),
                row(3, "ssh.exe", "pid 31500", RowTone::Strong),
            ]
        );
        assert_eq!(tree.boxed, 1, "the box under the root's row");
        assert_eq!(
            tree.small,
            Some((3, f.command.clone())),
            "the ssh command under the client's row"
        );
        assert_eq!(tree.frames, vec![frame(1, 3, "this call", true)]);
        assert!(
            v.facts.iter().any(|x| x.kind == FactKind::Mono),
            "the ssh command's small line, which the window leaves out when it draws the tree: {:?}",
            v.facts
        );
        assert_eq!(v.tree_short, None, "one process between: nothing to fold");
        let asking = view(&f, Phase::Asking, Lang::En).tree.unwrap();
        assert!(asking.frames.is_empty(), "no buttons, no frames");
        assert_eq!(asking.rows, tree.rows);
        let ja = view(&f, Phase::Ask, Lang::Ja).tree.unwrap();
        assert_eq!(ja.label, "プロセスの木");
        assert_eq!(ja.rows[1].mark.as_deref(), Some("起点"));
        assert_eq!(ja.frames, vec![frame(1, 3, "この呼び出し", true)]);
    }

    #[test]
    fn a_call_of_the_powershell_tool_asks_for_each_ssh() {
        let f = powershell_call();
        let en = build(&f, Phase::Ask, Lang::En);
        assert_eq!(en.title, "SSH key: allow this ssh?");
        assert_eq!(
            en.buttons,
            vec![
                (Button::AllowSsh, "Allow this ssh".to_owned()),
                (Button::Allow, "Allow this call".to_owned()),
                (Button::Deny, "Deny".to_owned()),
            ]
        );
        assert_eq!(
            en.view.status,
            "Allowing covers the frame you choose (this ssh or this call) until it ends (at most 60 minutes)"
        );
        assert_eq!(
            (en.view.code.as_str(), en.view.code_note.as_deref()),
            (
                "ssh.exe -T git@github.com",
                Some("cmd.exe (pid 2024) · Claude Code's PowerShell tool")
            ),
            "without the tree, as before"
        );
        let t = en.view.tree.as_ref().unwrap();
        assert_eq!(
            (t.code.as_str(), t.note.as_deref()),
            ("ssh.exe -T git@github.com", None)
        );
        let tree = en.view.tree.clone().expect("a tree");
        assert_eq!(
            tree.rows[1],
            Row {
                pill: Some("Claude Code's PowerShell tool".into()),
                mark: Some("Root".into()),
                ..row(1, "cmd.exe", "pid 2024", RowTone::Strong)
            }
        );
        assert_eq!(tree.rows[2], row(2, "pwsh.exe", "pid 2100", RowTone::Plain));
        assert_eq!(tree.rows[3], row(3, "ssh.exe", "pid 2200", RowTone::Strong));
        assert_eq!(tree.boxed, 3, "the box with the ssh command under the leaf");
        assert_eq!(tree.small, None);
        assert_eq!(
            tree.frames,
            vec![
                frame(1, 3, "this call", false),
                frame(3, 3, "this ssh", true)
            ],
            "the outer frame first; the default answer's frame is solid"
        );
        let ja = build(&f, Phase::Ask, Lang::Ja);
        assert_eq!(ja.title, "SSH の鍵: この ssh を許可しますか");
        assert_eq!(
            ja.buttons,
            vec![
                (Button::AllowSsh, "この ssh を許可".to_owned()),
                (Button::Allow, "この呼び出しを許可".to_owned()),
                (Button::Deny, "拒否".to_owned()),
            ]
        );
        assert_eq!(
            ja.view.status,
            "許可は、選んだ枠 (この ssh か、この呼び出し) が終わるまで効きます (長くても 60 分)"
        );
        let ja = ja.view.tree.unwrap();
        assert_eq!(
            ja.rows[1].pill.as_deref(),
            Some("Claude Code の PowerShell")
        );
        assert_eq!(
            ja.frames,
            vec![
                frame(1, 3, "この呼び出し", false),
                frame(3, 3, "この ssh", true)
            ]
        );
        let asking = build(&f, Phase::Asking, Lang::En);
        assert_eq!(asking.title, "SSH key: 1Password is asking");
        assert!(asking.buttons.is_empty());
        assert!(asking.view.tree.unwrap().frames.is_empty());
        // the launcher without the questions for each ssh (an answer that covers its signature only)
        let single = Facts {
            per_ssh: false,
            single: true,
            ..powershell_call()
        };
        let s = build(&single, Phase::Ask, Lang::En);
        assert_eq!(s.title, "SSH key: allow this call?");
        assert_eq!(s.buttons.len(), 2);
        assert_eq!(
            s.view.tree.as_ref().unwrap().boxed,
            3,
            "the box stays on the leaf"
        );
        assert!(s.view.tree.unwrap().frames.is_empty(), "nothing to frame");
    }

    #[test]
    fn when_the_root_is_the_client_its_ssh_command_stays_whole_under_the_box() {
        // `ssh` typed in a terminal: the root is the client itself, whose box shows its line's first 200 characters
        let long = format!("ssh.exe -T git@github.com {}", "-o SendEnv=X ".repeat(16));
        assert!(long.chars().count() > 200);
        let f = Facts {
            caller: Caller::Person {
                shell: "pwsh.exe".into(),
            },
            root: Some(Root {
                name: "ssh.exe".into(),
                pid: 6100,
                cmd: long.clone(),
                claude_powershell: false,
            }),
            tree: Some(Tree {
                head: Some(pid("pwsh.exe", 5120)),
                between: Vec::new(),
                unseen: false,
                client: None,
            }),
            command: long.clone(),
            terminal: true,
            ..facts()
        };
        let tree = view(&f, Phase::Ask, Lang::En).tree.unwrap();
        assert_eq!(
            tree.rows.len(),
            2,
            "the shell and the root, which is the client"
        );
        assert!(tree.code.ends_with('…'), "the box: {}", tree.code);
        assert_eq!(
            tree.small,
            Some((1, long)),
            "the whole ssh command under the root's row, as the small line showed it before the tree"
        );
        assert_eq!(
            tree.frames,
            vec![
                frame(0, 1, "this terminal", false),
                frame(1, 1, "this call", true)
            ]
        );
    }

    #[test]
    fn a_persons_command_frames_the_terminal_too() {
        let f = Facts {
            caller: Caller::Person {
                shell: "pwsh.exe".into(),
            },
            root: Some(Root {
                name: "git.exe".into(),
                pid: 6000,
                cmd: "git push".into(),
                claude_powershell: false,
            }),
            tree: Some(Tree {
                head: Some(pid("pwsh.exe", 5120)),
                between: Vec::new(),
                unseen: false,
                client: Some(pid("ssh.exe", 6100)),
            }),
            terminal: true,
            ..facts()
        };
        let v = view(&f, Phase::Ask, Lang::En);
        let tree = v.tree.clone().unwrap();
        assert_eq!(
            tree.rows[0],
            Row {
                dot: Some(ChipKind::Person),
                ..row(
                    0,
                    "Human (terminal)",
                    "pwsh.exe · pid 5120",
                    RowTone::Strong
                )
            }
        );
        assert_eq!(tree.code, "git push");
        assert_eq!(
            v.tree.as_ref().unwrap().note,
            None,
            "nothing came off the root's line"
        );
        assert_eq!(
            tree.frames,
            vec![
                frame(0, 2, "this terminal", false),
                frame(1, 2, "this call", true)
            ]
        );
    }

    #[test]
    fn a_program_heads_its_tree_and_wsl_shows_what_it_carries() {
        let program = Facts {
            caller: Caller::Program {
                name: "app.exe".into(),
            },
            root: Some(Root {
                name: "app.exe".into(),
                pid: 700,
                cmd: "app.exe --sync".into(),
                claude_powershell: false,
            }),
            tree: Some(Tree {
                head: None,
                between: Vec::new(),
                unseen: false,
                client: Some(pid("ssh.exe", 701)),
            }),
            ..facts()
        };
        let tree = view(&program, Phase::Ask, Lang::En).tree.unwrap();
        assert_eq!(
            tree.rows,
            vec![
                Row {
                    dot: Some(ChipKind::Other),
                    mark: Some("Root".into()),
                    ..row(0, "app.exe", "pid 700", RowTone::Strong)
                },
                row(1, "ssh.exe", "pid 701", RowTone::Strong),
            ]
        );
        assert_eq!(tree.frames, vec![frame(0, 1, "this call", true)]);
        let wsl = Facts {
            caller: Caller::Claude { pid: Some(4100) },
            distro: Some("Ubuntu".into()),
            root: Some(Root {
                name: "bash".into(),
                pid: 4200,
                cmd: r#"bash -c "git fetch""#.into(),
                claude_powershell: false,
            }),
            tree: Some(Tree {
                head: Some(TreeProc {
                    name: String::new(),
                    pid: Some(4100),
                }),
                between: Vec::new(),
                unseen: true,
                client: Some(pid("ssh.exe", 9100)),
            }),
            ..facts()
        };
        let en = view(&wsl, Phase::Ask, Lang::En).tree.unwrap();
        assert_eq!(en.rows[0].detail, "pid 4100", "no image travels from WSL");
        assert_eq!(en.rows[2], row(2, "…", "in WSL, not seen", RowTone::Faint));
        assert_eq!(en.rows[3], row(3, "ssh.exe", "pid 9100", RowTone::Strong));
        let ja = view(&wsl, Phase::Ask, Lang::Ja).tree.unwrap();
        assert_eq!(ja.rows[2].detail, "WSL の中は見えない");
    }

    #[test]
    fn a_deep_tree_folds_and_a_request_without_a_root_has_none() {
        let f = Facts {
            tree: Some(Tree {
                between: (1..=6)
                    .map(|i| pid(&format!("p{i}.exe"), 100 + i))
                    .collect(),
                ..bash_call().tree.unwrap()
            }),
            ..bash_call()
        };
        let v = view(&f, Phase::Ask, Lang::En);
        let names: Vec<(String, String)> = v
            .tree
            .unwrap()
            .rows
            .iter()
            .map(|r| (r.name.clone(), r.detail.clone()))
            .collect();
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            names,
            vec![
                pair("Claude Code", "claude.exe · pid 4242"),
                pair("bash.exe", "pid 31337"),
                pair("p1.exe", "pid 101"),
                pair("…", "3 more processes"),
                pair("p5.exe", "pid 105"),
                pair("p6.exe", "pid 106"),
                pair("ssh.exe", "pid 31500"),
            ]
        );
        let short = v.tree_short.expect("folded for a short screen");
        assert_eq!(short.rows.len(), 4);
        assert_eq!(
            short.rows[2],
            row(2, "…", "6 more processes", RowTone::Faint)
        );
        assert_eq!(short.rows[3].depth, 3);
        assert_eq!(short.small.as_ref().map(|s| s.0), Some(3));
        assert_eq!(short.frames, vec![frame(1, 3, "this call", true)]);
        let ja = view(&f, Phase::Ask, Lang::Ja).tree.unwrap();
        assert_eq!(ja.rows[3].detail, "ほかに 3 個のプロセス");
        let forwarded = Facts {
            root: None,
            tree: None,
            ..facts()
        };
        let v = view(&forwarded, Phase::Ask, Lang::En);
        assert_eq!((v.code_label.as_str(), v.tree), ("Command", None));
    }

    #[test]
    fn the_toast_of_a_signature_that_an_answer_for_its_ssh_let_through() {
        let f = powershell_call();
        assert!(
            pass_texts(&f, Answer::AllowSsh, Lang::En)
                .why
                .starts_with("allowed for this ssh · ")
        );
        assert!(
            pass_texts(&f, Answer::AllowSsh, Lang::Ja)
                .why
                .starts_with("この ssh の許可 · ")
        );
    }

    fn chip(kind: ChipKind, text: &str) -> Chip {
        Chip {
            kind,
            text: text.to_owned(),
        }
    }

    fn fact(kind: FactKind, text: &str) -> Fact {
        Fact {
            kind,
            text: text.to_owned(),
        }
    }

    #[test]
    fn the_heads_and_buttons_of_both_phases() {
        let en = build(&facts(), Phase::Ask, Lang::En);
        assert_eq!(en.title, "SSH key: allow this call?");
        assert_eq!(
            en.buttons,
            vec![
                (Button::Allow, "Allow this call".to_owned()),
                (Button::Deny, "Deny".to_owned())
            ]
        );
        let ja = build(&facts(), Phase::Ask, Lang::Ja);
        assert_eq!(ja.title, "SSH の鍵: この呼び出しを許可しますか");
        assert_eq!(
            ja.buttons,
            vec![
                (Button::Allow, "この呼び出しを許可".to_owned()),
                (Button::Deny, "拒否".to_owned())
            ]
        );
        let asking = build(&facts(), Phase::Asking, Lang::En);
        assert_eq!(asking.title, "SSH key: 1Password is asking");
        assert!(asking.buttons.is_empty());
        assert_eq!(
            build(&facts(), Phase::Asking, Lang::Ja).title,
            "SSH の鍵: 1Password が確認しています"
        );
        assert_eq!(both(&facts(), Phase::Ask).ja, ja);
    }

    #[test]
    fn the_label_says_where_a_description_came_from() {
        let mut f = facts();
        f.reason_source = Some("bash-description".into());
        assert_eq!(
            view(&f, Phase::Ask, Lang::En).reason_label,
            "Reason (from the Bash tool's description)"
        );
        assert_eq!(
            view(&f, Phase::Asking, Lang::Ja).reason_label,
            "理由 (Bash の説明から)"
        );
        f.reason_source = Some("powershell-description".into());
        assert_eq!(
            view(&f, Phase::Ask, Lang::En).reason_label,
            "Reason (from the PowerShell tool's description)"
        );
        assert_eq!(
            view(&f, Phase::Ask, Lang::Ja).reason_label,
            "理由 (PowerShell の説明から)"
        );
        f.reason_source = Some("agy-summary".into());
        assert_eq!(
            view(&f, Phase::Ask, Lang::En).reason_label,
            "Reason (from Antigravity's summary of the command)"
        );
        assert_eq!(
            view(&f, Phase::Ask, Lang::Ja).reason_label,
            "理由 (Antigravity のコマンドの要約から)"
        );
        f.reason_source = Some("something else".into());
        assert_eq!(view(&f, Phase::Ask, Lang::En).reason_label, "Reason");
        f.reason_source = Some("bash-description".into());
        f.reason = String::new();
        assert_eq!(
            view(&f, Phase::Ask, Lang::En).reason_label,
            "Reason",
            "no reason: nothing to tell"
        );
    }

    #[test]
    fn the_view_of_a_call_that_asks() {
        let v = view(&facts(), Phase::Ask, Lang::En);
        assert_eq!(v.icon, Icon::Key);
        assert_eq!(v.subtitle, "op-reason's relay · per-call mode");
        assert_eq!(
            (v.time.as_str(), v.date.as_str()),
            ("09:00:00", "2026-11-18")
        );
        assert_eq!(v.reason_label, "Reason");
        assert_eq!(v.reason, Reason::Given("push the fix".into()));
        assert_eq!(
            v.chips,
            vec![
                chip(ChipKind::Claude, "Claude Code (pid 4242)"),
                chip(ChipKind::Repo, "me/r · main"),
                chip(ChipKind::Folder, r"~\src\r"),
            ]
        );
        assert_eq!(v.code_label, "Root command");
        assert_eq!(v.code, "git push origin fix/login");
        assert_eq!(
            v.code_note.as_deref(),
            Some(r#"bash (pid 31337) · bash -c -l "…""#),
            "the root process, and its line with the box's command as …"
        );
        assert_eq!(
            v.facts,
            vec![
                fact(FactKind::Purpose, "logging in as git"),
                fact(
                    FactKind::Detail,
                    "Destination git@github.com · host key SHA256:h · Key GitHub · SHA256:k"
                ),
                fact(
                    FactKind::Mono,
                    r#"Command: ssh.exe git@github.com "git-receive-pack 'me/r.git'""#
                ),
            ]
        );
        assert_eq!(v.countdown.as_deref(), Some("{0} s left to answer"));
        assert_eq!(
            v.status,
            "Allowing covers this git push until it ends (at most 60 minutes)"
        );
        assert_eq!(v.band.sketch, Sketch::Ask);
        assert!(!v.band.keep);
        assert_eq!(v.band.title, "Allowing brings up 1Password's prompt");
        assert_eq!(
            look::marked(&v.band.line).text,
            "Usually in the middle of the screen; if not, from the tray at the bottom right"
        );
        assert_eq!(v.footer, "");
        assert!(v.notes.is_empty());
        let t = build(&facts(), Phase::Ask, Lang::En);
        assert!(t.lines.is_empty(), "the relay keeps no label-value lines");
        assert_eq!(t.footer, v.status);
        assert_eq!(t.toast[0], "SSH key: allow this call?");
        assert_eq!(t.toast[1], "Reason: push the fix");
        assert!(
            t.toast[2].starts_with("Claude Code · ssh.exe git@github.com"),
            "{:?}",
            t.toast
        );
        let ja = view(&facts(), Phase::Ask, Lang::Ja);
        assert_eq!(ja.subtitle, "op-reason の中継 · 呼び出しごとに決めるモード");
        assert_eq!(ja.reason_label, "理由");
        assert_eq!(ja.code_label, "起点のコマンド");
        assert_eq!(ja.countdown.as_deref(), Some("答えを待つ残り {0} 秒"));
        assert_eq!(
            ja.status,
            "許可は、この git push が終わるまで効きます (長くても 60 分)"
        );
        assert_eq!(ja.facts[0].text, "git としてログイン");
        assert_eq!(
            ja.facts[1].text,
            "接続先 git@github.com · ホストの鍵 SHA256:h · 鍵 GitHub · SHA256:k"
        );
        assert_eq!(ja.band.title, "許可すると 1Password の画面が出ます");
        assert_eq!(
            look::marked(&ja.band.line).text,
            "ふつうは画面の中央。出ないときは右下のトレイから"
        );
    }

    #[test]
    fn the_root_as_it_is_when_nothing_wraps_it() {
        let mut f = facts();
        f.root = Some(Root {
            name: "git".into(),
            pid: 2718,
            cmd: "git pull --rebase".into(),
            claude_powershell: false,
        });
        let v = view(&f, Phase::Ask, Lang::En);
        assert_eq!(v.code, "git pull --rebase");
        assert_eq!(
            v.code_note.as_deref(),
            Some("git (pid 2718)"),
            "the box shows the whole line; its process under it"
        );
        assert_eq!(
            v.status,
            "Allowing covers this git pull until it ends (at most 60 minutes)"
        );
    }

    /// `f` whose root's line is `root` and whose client's line is `command` (both masked already), with what the relay
    /// makes of them: the record's line and the 300 characters of the ssh command, and the lines in full.
    fn with_lines(f: Facts, root: Option<&str>, command: &str) -> Facts {
        Facts {
            root: match (f.root, root) {
                (Some(r), Some(line)) => Some(Root {
                    cmd: args::clip(line, CMD_MAX, "…"),
                    ..r
                }),
                (r, _) => r,
            },
            root_line: root.map(Line::whole),
            command: args::clip(command, COMMAND_SHOWN, "…"),
            command_line: Some(Line::whole(command)),
            ..f
        }
    }

    fn rows(v: &View) -> Vec<(Under, bool)> {
        v.wholes.iter().map(|w| (w.under, w.cut)).collect()
    }

    #[test]
    fn a_long_root_line_and_a_long_ssh_command_have_their_rows() {
        let root = format!("someprog --sync {}", "x".repeat(400));
        let command = format!("ssh.exe -T git@github.com {}", "-o SendEnv=*** ".repeat(30));
        let f = with_lines(
            Facts {
                root: Some(Root {
                    name: "someprog.exe".into(),
                    pid: 700,
                    cmd: String::new(),
                    claude_powershell: false,
                }),
                ..bash_call()
            },
            Some(&root),
            &command,
        );
        let v = view(&f, Phase::Ask, Lang::En);
        assert_eq!(rows(&v), [(Under::Box, true), (Under::Small, true)]);
        let (r, c) = (&v.wholes[0], &v.wholes[1]);
        assert_eq!(
            (r.count.as_str(), r.button.as_deref()),
            ("416 chars", Some("Show full text"))
        );
        assert_eq!(r.title, "Root command in full · someprog.exe (pid 700)");
        assert_eq!(r.header, "416 chars");
        assert_eq!(r.line, root, "the line in full");
        assert_eq!(r.text(), root, "nothing comes off it: the line alone");
        assert_eq!(c.count, "476 chars");
        assert_eq!(c.title, "ssh command in full");
        assert_eq!(
            (c.line.as_str(), c.label.as_deref()),
            (command.as_str(), None)
        );
        assert_eq!(c.text(), command);
        let ja = view(&f, Phase::Ask, Lang::Ja);
        assert_eq!(
            (ja.wholes[0].count.as_str(), ja.wholes[0].button.as_deref()),
            ("全 416 字", Some("全文を表示"))
        );
        assert_eq!(
            ja.wholes[0].title,
            "起点のコマンドの全文 · someprog.exe (pid 700)"
        );
        assert_eq!(ja.wholes[1].title, "ssh のコマンドの全文");
        assert_eq!(ja.wholes[1].header, "全 476 字");
        // after the answer and in show-only, while 1Password asks: the count without the button
        let show = Facts {
            mode: Mode::ShowOnly,
            ..f.clone()
        };
        for (facts, phase) in [
            (&f, Phase::Asking),
            (&f, Phase::Seen),
            (&f, Phase::Hidden),
            (&show, Phase::Asking),
        ] {
            let after = view(facts, phase, Lang::En).wholes;
            assert_eq!(after.len(), 2);
            assert!(after.iter().all(|w| w.button.is_none()), "{phase:?}");
            assert_eq!(after[0].count, v.wholes[0].count);
        }
        // the window shows only the cut parts: 200 characters of the root's line in its box, 300 of the ssh command
        assert_eq!(v.code.chars().count(), 201);
        assert_eq!(v.tree.unwrap().small.unwrap().1.chars().count(), 301);
    }

    #[test]
    fn short_lines_have_rows_that_the_window_draws_only_when_it_cuts_the_box() {
        let f = facts();
        let root = f.root.clone().unwrap().cmd;
        let command = f.command.clone();
        let v = view(&with_lines(f, Some(&root), &command), Phase::Ask, Lang::En);
        assert_eq!(rows(&v), [(Under::Box, false), (Under::Small, false)]);
        assert!(
            view(&facts(), Phase::Ask, Lang::En).wholes.is_empty(),
            "no lines, no rows"
        );
    }

    #[test]
    fn a_wrappers_line_counts_from_the_records_1000_characters() {
        let line = |eval: &str| {
            format!(
                r#"bash -c "source /home/u/.claude/shell-snapshots/snapshot-bash-1-x.sh 2>/dev/null || true && eval '{eval}' && pwd -P >| /tmp/claude-f37c-cwd""#
            )
        };
        let eval = format!("ssh host sudo tee /etc/app.env {}", "-v ".repeat(400));
        let long = line(&eval);
        assert!(long.chars().count() > CMD_MAX);
        let f = with_lines(facts(), Some(&long), &facts().command);
        let v = view(&f, Phase::Ask, Lang::En);
        assert!(
            v.code.ends_with('…'),
            "the box: the command up to the record's cut: {}",
            v.code
        );
        assert_eq!(rows(&v), [(Under::Box, true), (Under::Small, false)]);
        assert_eq!(
            v.wholes[0].text(),
            format!("{eval}\r\n\r\nThe root's whole command line:\r\n{long}"),
            "the command whole first, then the line"
        );
        assert!(
            view(&f, Phase::Ask, Lang::Ja).wholes[0]
                .text()
                .contains("\r\n\r\n起点のコマンド行の全体:\r\n")
        );
        // longer than the box's 200 characters, but the box and the note show all of the record's line
        let mid = line(&format!("git push {}", "-v ".repeat(150)));
        assert!((ROOT_SHOWN..CMD_MAX).contains(&mid.chars().count()));
        let v = view(
            &with_lines(facts(), Some(&mid), &facts().command),
            Phase::Ask,
            Lang::En,
        );
        assert_eq!(rows(&v)[0], (Under::Box, false));
    }

    #[test]
    fn the_powershell_tool_and_a_request_without_a_root_have_the_ssh_commands_row_under_the_box() {
        let command = format!("ssh.exe -T git@github.com {}", "x".repeat(400));
        let f = Facts {
            root_line: Some(Line::whole(&powershell_root().cmd)),
            ..with_lines(powershell_call(), None, &command)
        };
        let v = view(&f, Phase::Ask, Lang::En);
        assert_eq!(rows(&v), [(Under::Box, true)], "no row for the launcher");
        assert_eq!(v.wholes[0].title, "ssh command in full");
        let forwarded = with_lines(
            Facts {
                caller: Caller::Unknown(Unknown::Forwarded),
                root: None,
                tree: None,
                ..facts()
            },
            None,
            &command,
        );
        assert_eq!(
            rows(&view(&forwarded, Phase::Ask, Lang::En)),
            [(Under::Box, true)]
        );
    }

    #[test]
    fn when_the_root_is_the_client_its_one_line_has_one_row_under_the_small_line() {
        let person = |line: &str| {
            with_lines(
                Facts {
                    caller: Caller::Person {
                        shell: "pwsh.exe".into(),
                    },
                    root: Some(Root {
                        name: "ssh.exe".into(),
                        pid: 6100,
                        cmd: String::new(),
                        claude_powershell: false,
                    }),
                    tree: Some(Tree {
                        head: Some(pid("pwsh.exe", 5120)),
                        between: Vec::new(),
                        unseen: false,
                        client: None,
                    }),
                    terminal: true,
                    ..facts()
                },
                Some(line),
                line,
            )
        };
        let long = format!("ssh.exe -T git@github.com {}", "-o SendEnv=X ".repeat(30));
        let v = view(&person(&long), Phase::Ask, Lang::En);
        assert_eq!(rows(&v), [(Under::Small, true)], "one line, one row");
        assert_eq!(
            v.wholes[0].title,
            "Root command in full · ssh.exe (pid 6100)"
        );
        // the box shows 200 characters, the small line 300: a line of 260 needs no row
        let mid = format!("ssh.exe -T git@github.com {}", "-o SendEnv=X ".repeat(18));
        assert_eq!(
            rows(&view(&person(&mid), Phase::Ask, Lang::En)),
            [(Under::Small, false)]
        );
    }

    #[test]
    fn a_line_of_unknown_length_and_a_line_held_cut() {
        // an older op-reason-ssh: the root's line cut at 1000 characters, no length
        let sent = format!("bash -c \"{}…", "y".repeat(991));
        let f = Facts {
            root_line: Some(Line::sent(&sent, None)),
            ..with_lines(facts(), Some(&sent), &facts().command)
        };
        let v = view(&f, Phase::Ask, Lang::En);
        assert_eq!(rows(&v)[0], (Under::Box, true));
        assert_eq!(v.wholes[0].count, "over 1,000 chars");
        assert_eq!(
            v.wholes[0].header,
            "The first 1,000 chars (op-reason-ssh in WSL sent no more)"
        );
        let ja = view(&f, Phase::Ask, Lang::Ja);
        assert_eq!(ja.wholes[0].count, "1,000 字より長い");
        assert_eq!(
            ja.wholes[0].header,
            "先頭 1,000 字 (WSL の op-reason-ssh はこれより先を送っていません)"
        );
        // a line longer than the relay holds
        let huge = format!("someprog {}", "z".repeat(40_000));
        let f = with_lines(facts(), Some(&huge), &facts().command);
        let w = &view(&f, Phase::Ask, Lang::En).wholes[0];
        assert_eq!(
            (w.count.as_str(), w.header.as_str()),
            ("40,009 chars", "The first 32,000 of 40,009 chars")
        );
        assert_eq!(w.line.chars().count(), FULL_MAX + 1, "32,000 and …");
        assert!(w.line.ends_with('…'));
        assert_eq!(
            view(&f, Phase::Ask, Lang::Ja).wholes[0].header,
            "全 40,009 字のうち先頭 32,000 字"
        );
    }

    #[test]
    fn the_line_a_wsl_call_sends() {
        let line = |cmd: &str, chars| {
            let l = Line::sent(cmd, chars);
            (l.text, l.held, l.chars)
        };
        assert_eq!(line("abc", Some(3)), ("abc".into(), 3, Some(3)));
        assert_eq!(
            line("ab…", Some(10)),
            ("ab…".into(), 2, Some(10)),
            "cut to fit"
        );
        assert_eq!(
            line("ab…", Some(3)),
            ("ab…".into(), 3, Some(3)),
            "a line that ends with … itself"
        );
        assert_eq!(
            line("ab…", None),
            ("ab…".into(), 2, None),
            "an older op-reason-ssh"
        );
        assert_eq!(line("abc", None), ("abc".into(), 3, Some(3)));
        assert_eq!(
            line("", Some(50)),
            (String::new(), 0, Some(50)),
            "no room for it"
        );
        let huge = "q".repeat(40_000);
        let (text, held, chars) = line(&huge, Some(40_000));
        assert_eq!((held, chars), (FULL_MAX, Some(40_000)));
        assert!(text.ends_with('…'));
    }

    #[test]
    fn the_counts_are_grouped_by_thousands() {
        for (n, s) in [
            (0, "0"),
            (7, "7"),
            (999, "999"),
            (1_000, "1,000"),
            (12_345, "12,345"),
            (1_234_567, "1,234,567"),
        ] {
            assert_eq!(grouped(n), s);
        }
    }

    #[test]
    fn the_full_text_is_masked_as_the_box_is() {
        use op_reason_core::ssh::cmdline;
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut root = words(&[
            "ansible-playbook",
            "--session",
            "s3cret",
            "-e",
            "db_password=pw1",
            "site.yml",
        ]);
        root.extend(std::iter::repeat_n("-v".to_owned(), 100));
        let client = words(&[
            r"C:\Windows\System32\OpenSSH\ssh.exe",
            "-o",
            "SetEnv=TOKEN=abc",
            "host",
            &format!("env KEY=k3y deploy {}", "x".repeat(400)),
        ]);
        let f = with_lines(
            Facts {
                root: Some(Root {
                    name: "ansible-playboo".into(),
                    pid: 9,
                    cmd: String::new(),
                    claude_powershell: false,
                }),
                ..bash_call()
            },
            Some(&cmdline::masked(&root)),
            &cmdline::masked(&client),
        );
        for lang in [Lang::En, Lang::Ja] {
            let v = view(&f, Phase::Ask, lang).wholes;
            let texts: Vec<String> = v.iter().map(Whole::text).collect();
            assert_eq!(texts.len(), 2);
            for t in &texts {
                for secret in ["s3cret", "pw1", "abc", "k3y"] {
                    assert!(!t.contains(secret), "{secret} in {t}");
                }
            }
            assert!(
                texts[0].starts_with("ansible-playbook --session *** -e db_password=*** site.yml")
            );
            assert!(texts[1].starts_with(r#"ssh.exe -o SetEnv=*** host "env KEY=*** deploy xxx"#));
        }
    }

    #[test]
    fn a_long_root_line() {
        let mut f = facts();
        let eval = "git push origin main";
        let cmd = format!(
            r#"bash -c "source /home/u/.claude/shell-snapshots/snapshot-bash-1-x.sh 2>/dev/null || true && {pad} && eval '{eval}' && pwd -P >| /tmp/claude-f37c-cwd""#,
            pad = [r"\builtin shopt -u extglob 2>/dev/null || true"; 8].join(" && ")
        );
        assert!(
            cmd.chars().count() > 300,
            "the command comes late in the line"
        );
        f.root = Some(Root {
            name: "bash".into(),
            pid: 7,
            cmd: cmd.clone(),
            claude_powershell: false,
        });
        let v = view(&f, Phase::Ask, Lang::En);
        assert_eq!(
            v.code, eval,
            "taken from the record's line, past 200 characters"
        );
        let note = v.code_note.unwrap();
        assert_eq!(
            note,
            format!("bash (pid 7) · {}", cmd.replace(eval, "…")),
            "the whole rest of the line, not cut at 200 characters"
        );
        // a line that nothing comes off is shown cut at 200 characters, as before
        let long = format!("someprog {}", "x".repeat(400));
        f.root = Some(Root {
            name: "someprog".into(),
            pid: 8,
            cmd: long,
            claude_powershell: false,
        });
        let v = view(&f, Phase::Ask, Lang::En);
        assert_eq!(v.code.chars().count(), 201);
        assert!(v.code.ends_with('…'));
        assert_eq!(v.code_note.as_deref(), Some("someprog (pid 8)"));
    }

    #[test]
    fn a_shell_line_says_this_call() {
        let mut f = facts();
        f.root = Some(Root {
            name: "bash".into(),
            pid: 9,
            cmd: r#"bash -c "cd a && git push""#.into(),
            claude_powershell: false,
        });
        let v = view(&f, Phase::Ask, Lang::En);
        assert_eq!(v.code, "cd a && git push");
        assert_eq!(
            v.status,
            "Allowing covers this call until it ends (at most 60 minutes)"
        );
        assert_eq!(
            view(&f, Phase::Ask, Lang::Ja).status,
            "許可は、この呼び出しが終わるまで効きます (長くても 60 分)"
        );
        f.limit_minutes = 15;
        assert!(
            view(&f, Phase::Ask, Lang::En)
                .status
                .contains("(at most 15 minutes)")
        );
    }

    /// The root of a call of Claude Code's PowerShell tool: its launcher, with the line the record keeps of it (look.rs
    /// has how it comes about), told by the relay from its arguments.
    fn powershell_root() -> Root {
        Root {
            name: "cmd.exe".into(),
            pid: 2024,
            cmd: r#"cmd.exe /d /s /c "C:\WINDOWS\System32\chcp.com 65001 >nul & C:\Users\me\AppData\Local\Microsoft\WindowsApps\pwsh.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command $__claudeCodeScript" =*** "$env:CLAUDE_CODE_SHELL_LAUNCHER_SCRIPT;" "$env:CLAUDE_CODE_SHELL_LAUNCHER_SCRIPT" =*** "$null;" Invoke-Expression -Command "$__claudeCodeScript > C:\Users\me\AppData\Local\Temp\claude\shell-out-1.txt 2>&1""#.into(),
            claude_powershell: true,
        }
    }

    #[test]
    fn a_call_of_claude_codes_powershell_tool_shows_its_ssh_command() {
        let mut f = facts();
        f.root = Some(powershell_root());
        let v = view(&f, Phase::Ask, Lang::En);
        assert_eq!(v.code_label, "Command");
        assert_eq!(
            v.code, r#"ssh.exe git@github.com "git-receive-pack 'me/r.git'""#,
            "the script is not on the launcher's line: the box shows the ssh command"
        );
        assert_eq!(
            v.code_note.as_deref(),
            Some("cmd.exe (pid 2024) · Claude Code's PowerShell tool")
        );
        assert_eq!(
            v.facts,
            vec![
                fact(FactKind::Purpose, "logging in as git"),
                fact(
                    FactKind::Detail,
                    "Destination git@github.com · host key SHA256:h · Key GitHub · SHA256:k"
                ),
            ],
            "no second line of the ssh command"
        );
        assert_eq!(
            v.status, "Allowing covers this call until it ends (at most 60 minutes)",
            "the answer covers the tool's call, whose script is not seen"
        );
        let ja = view(&f, Phase::Ask, Lang::Ja);
        assert_eq!(ja.code_label, "コマンド");
        assert_eq!(
            ja.code_note.as_deref(),
            Some("cmd.exe (pid 2024) · Claude Code の PowerShell")
        );
        assert_eq!(
            ja.status,
            "許可は、この呼び出しが終わるまで効きます (長くても 60 分)"
        );
        let asking = view(&f, Phase::Asking, Lang::En);
        assert_eq!(
            (asking.code_label.as_str(), asking.code.as_str()),
            ("Command", v.code.as_str()),
            "after Allow, the same box"
        );
    }

    #[test]
    fn only_claude_codes_call_is_its_powershell_tool() {
        // a person or a program whose root has the launcher's line is shown as any root: never as Claude Code's tool
        for caller in [
            Caller::Person {
                shell: "pwsh.exe".into(),
            },
            Caller::Program {
                name: "cmd.exe".into(),
            },
        ] {
            let mut f = facts();
            f.caller = caller.clone();
            f.root = Some(powershell_root());
            let v = view(&f, Phase::Ask, Lang::En);
            assert_eq!(v.code_label, "Root command", "{caller:?}");
            assert_eq!(
                v.code_note
                    .as_deref()
                    .map(|n| n.contains("PowerShell tool")),
                Some(false)
            );
        }
    }

    #[test]
    fn no_reason_given() {
        let mut f = facts();
        f.reason = String::new();
        assert_eq!(
            view(&f, Phase::Ask, Lang::En).reason,
            Reason::Missing("no reason given".into())
        );
        assert_eq!(
            view(&f, Phase::Asking, Lang::Ja).reason,
            Reason::Missing("理由なし".into())
        );
    }

    #[test]
    fn while_1password_asks() {
        let mut show = facts();
        show.mode = Mode::ShowOnly;
        let mut list = facts();
        list.request = Request::List;
        assert_eq!(
            view(&show, Phase::Asking, Lang::En).subtitle,
            "op-reason's relay · show-only mode"
        );
        assert_eq!(
            view(&show, Phase::Asking, Lang::Ja).subtitle,
            "op-reason の中継 · 表示だけのモード"
        );
        for (f, en_title, ja_title) in [
            (
                facts(),
                "Allowed here; 1Password itself may ask now",
                "ここでは許可済み。いまは 1Password 自身が確認することがあります",
            ),
            (
                list,
                "1Password itself may ask now (to unlock it, for example)",
                "いまは 1Password 自身が確認することがあります (ロックの解除など)",
            ),
            (
                show,
                "Decide in 1Password's prompt",
                "決めるのは 1Password の画面です",
            ),
        ] {
            let en = view(&f, Phase::Asking, Lang::En);
            assert_eq!(en.band.title, en_title);
            assert_eq!(
                look::marked(&en.band.line).text,
                "If 1Password's prompt does not come: the 1Password icon at the right of the taskbar (under ^ when hidden) → SSH request waiting"
            );
            assert_eq!(en.band.sketch, Sketch::Asking);
            assert!(
                en.band.keep,
                "today's last line and the mode's words stay on a small screen"
            );
            assert_eq!(
                en.footer,
                "Deny any 1Password prompt that comes without this window"
            );
            assert_eq!(en.countdown, None);
            assert_eq!(en.status, "");
            let ja = view(&f, Phase::Asking, Lang::Ja);
            assert_eq!(ja.band.title, ja_title);
            assert_eq!(
                look::marked(&ja.band.line).text,
                "1Password の画面が出ないとき: タスクバーの右の 1Password のアイコン (隠れていれば ^ の中) →「SSHリクエストを待機中」"
            );
            assert_eq!(
                ja.footer,
                "このウィンドウが出ていない 1Password の確認は拒否してください"
            );
            assert_eq!(build(&f, Phase::Asking, Lang::Ja).footer, ja.footer);
        }
    }

    #[test]
    fn after_a_click_that_allows() {
        let seen = build(&facts(), Phase::Seen, Lang::En);
        assert_eq!(
            seen.title, "SSH key: 1Password is asking",
            "the window keeps its title"
        );
        assert!(seen.buttons.is_empty());
        let v = &seen.view;
        assert_eq!(v.band.title, "Approve in 1Password's window");
        assert_eq!(
            look::marked(&v.band.line).text,
            "It asks whether the SSH key GitHub may be used. If it went behind other windows: the tray at the bottom right"
        );
        assert_eq!(
            (v.band.sketch, v.band.keep, v.band.alert),
            (Sketch::Prompt, true, false)
        );
        assert_eq!(v.countdown, None);
        assert_eq!(
            v.footer,
            "Deny any 1Password prompt that comes without this window"
        );
        let ja = view(&facts(), Phase::Seen, Lang::Ja);
        assert_eq!(ja.band.title, "1Password の画面で承認してください");
        assert_eq!(
            look::marked(&ja.band.line).text,
            "SSH の鍵 GitHub を使ってよいかを聞いています。ほかのウィンドウの後ろに隠れたら右下のトレイから"
        );
        let mut nameless = facts();
        nameless.request = Request::Sign {
            purpose: Purpose::UserAuth { user: "git".into() },
            comment: None,
            fingerprint: "SHA256:k".into(),
        };
        assert!(
            view(&nameless, Phase::Seen, Lang::En)
                .band
                .line
                .contains("⟦SHA256:k⟧")
        );

        let hidden = view(&facts(), Phase::Hidden, Lang::En);
        assert_eq!(
            hidden.band.title,
            "1Password's prompt did not come to the front"
        );
        assert_eq!(
            look::marked(&hidden.band.line).text,
            "Open it from the 1Password icon at the right of the taskbar (under ^ when hidden) → SSH request waiting"
        );
        assert_eq!(
            (hidden.band.sketch, hidden.band.keep, hidden.band.alert),
            (Sketch::Tray, true, true)
        );
        assert_eq!(
            hidden.countdown.as_deref(),
            Some("1Password closes the request in about {0} s")
        );
        assert_eq!(hidden.status, "");
        let ja = view(&facts(), Phase::Hidden, Lang::Ja);
        assert_eq!(ja.band.title, "1Password の画面が前に出ていません");
        assert_eq!(
            ja.countdown.as_deref(),
            Some("1Password が依頼を閉じるまで 約 {0} 秒")
        );
        let mut waiting = facts();
        waiting.waiting = 1;
        assert!(
            view(&waiting, Phase::Hidden, Lang::En)
                .footer
                .ends_with(" · 1 more waiting")
        );
    }

    #[test]
    fn the_pointer_to_the_tray() {
        let en = pointer_texts(Lang::En);
        assert_eq!(en.title, "1Password's prompt is waiting in the tray");
        assert_eq!(
            en.line,
            "1Password icon (under ^ when hidden) → SSH request waiting"
        );
        assert_eq!(en.closes, "closes in about {0} s");
        assert_eq!(en.item, "SSH request waiting");
        let ja = pointer_texts(Lang::Ja);
        assert_eq!(ja.title, "1Password の画面はトレイで待っています");
        assert_eq!(
            ja.line,
            "1Password のアイコン (隠れていれば ^ の中) →「SSHリクエストを待機中」"
        );
        assert_eq!(ja.closes, "約 {0} 秒で閉じます");
        assert_eq!(
            ja.item, "SSHリクエストを待機中",
            "the words of 1Password's menu"
        );
    }

    #[test]
    fn the_terminal_button_only_when_offered() {
        let mut f = facts();
        f.caller = Caller::Person {
            shell: "pwsh.exe".into(),
        };
        f.terminal = true;
        let en = build(&f, Phase::Ask, Lang::En);
        assert_eq!(
            en.buttons.iter().map(|(b, _)| *b).collect::<Vec<_>>(),
            [Button::Allow, Button::AllowTerminal, Button::Deny]
        );
        assert_eq!(en.buttons[1].1, "Allow this terminal for 60 minutes");
        assert_eq!(
            build(&f, Phase::Ask, Lang::Ja).buttons[1].1,
            "このターミナルを 60 分許可"
        );
        assert_eq!(
            en.view.chips[0],
            chip(ChipKind::Person, "Human (terminal) · pwsh.exe")
        );
        assert!(build(&f, Phase::Asking, Lang::En).buttons.is_empty());
    }

    #[test]
    fn waiting_calls_and_a_signature_alone() {
        let mut f = facts();
        f.waiting = 2;
        assert!(
            view(&f, Phase::Ask, Lang::En)
                .status
                .ends_with(" · 2 more waiting")
        );
        assert!(
            view(&f, Phase::Ask, Lang::Ja)
                .status
                .ends_with(" · ほかに 2 件待っています")
        );
        assert!(
            view(&f, Phase::Asking, Lang::En)
                .footer
                .ends_with(" · 2 more waiting")
        );
        assert!(
            !view(&facts(), Phase::Ask, Lang::En)
                .status
                .contains("waiting")
        );
        let mut single = facts();
        single.single = true;
        assert_eq!(
            view(&single, Phase::Ask, Lang::En).status,
            "This answer covers this signature only"
        );
        assert_eq!(
            view(&single, Phase::Ask, Lang::Ja).status,
            "この答えはこの署名だけに効きます"
        );
    }

    #[test]
    fn a_request_without_a_root_shows_the_ssh_command() {
        let mut f = facts();
        f.caller = Caller::Unknown(Unknown::Forwarded);
        f.root = None;
        f.forwarded = Some(Forwarded {
            from: "jumphost".into(),
            from_key: Some("SHA256:a".into()),
            onward_key: Some("SHA256:b".into()),
        });
        let en = view(&f, Phase::Ask, Lang::En);
        assert_eq!(
            en.chips[0],
            chip(ChipKind::Other, "unknown (forwarded from a remote host)")
        );
        assert_eq!(en.code_label, "Command");
        assert_eq!(en.code, f.command);
        assert_eq!(en.code_note, None);
        assert!(en.facts.iter().all(|x| x.kind != FactKind::Mono));
        assert_eq!(
            en.facts[1].text,
            "Destination forwarded from jumphost (host key SHA256:a) · onward to the host with key SHA256:b · Key GitHub · SHA256:k"
        );
        assert_eq!(en.status, "This answer covers this signature only");
        let ja = view(&f, Phase::Ask, Lang::Ja);
        assert_eq!(ja.code_label, "コマンド");
        assert_eq!(
            ja.facts[1].text,
            "接続先 jumphost (ホストの鍵 SHA256:a) から転送 · 行き先のホストの鍵 SHA256:b · 鍵 GitHub · SHA256:k"
        );
    }

    #[test]
    fn wsl_calls_name_herdr_and_the_distribution() {
        let mut f = facts();
        f.herdr = Some(Herdr {
            workspace: "w1".into(),
            label: "デプロイ".into(),
            pane: "w1:p2".into(),
        });
        f.distro = Some("Ubuntu".into());
        let en = view(&f, Phase::Ask, Lang::En);
        assert_eq!(
            en.chips[1..3],
            [
                chip(ChipKind::Wsl, "WSL · Ubuntu"),
                chip(ChipKind::Herdr, "herdr · デプロイ · w1:p2"),
            ]
        );
        let mut direct = facts();
        direct.caller = Caller::Unknown(Unknown::WslDirect);
        assert_eq!(
            view(&direct, Phase::Ask, Lang::En).chips[0].text,
            "unknown (a WSL ssh.exe not started through op-reason-ssh)"
        );
    }

    #[test]
    fn other_purposes_and_requests() {
        let mut f = facts();
        f.request = Request::Sign {
            purpose: Purpose::Sshsig {
                namespace: "git".into(),
            },
            comment: None,
            fingerprint: "SHA256:k".into(),
        };
        let v = view(&f, Phase::Asking, Lang::En);
        assert_eq!(v.facts[0].text, "a signature (SSHSIG, namespace git)");
        assert!(
            v.facts[1].text.ends_with(" · Key SHA256:k"),
            "{:?}",
            v.facts
        );
        f.request = Request::List;
        let v = view(&f, Phase::Asking, Lang::Ja);
        assert_eq!(v.facts[0].text, "鍵の一覧");
        assert_eq!(
            v.facts[1].text, "接続先 git@github.com · ホストの鍵 SHA256:h",
            "no key for the key list"
        );
        f.request = Request::Other(17);
        assert_eq!(
            view(&f, Phase::Asking, Lang::En).facts[0].text,
            "agent request 17"
        );
    }

    #[test]
    fn the_pass_toast_says_who_what_and_why() {
        let en = pass_texts(&facts(), Answer::Allow, Lang::En);
        assert_eq!(en.word, "Passed");
        assert_eq!(en.caller, "Claude Code");
        assert_eq!(
            en.command,
            r#"ssh.exe git@github.com "git-receive-pack 'me/r.git'""#
        );
        assert_eq!(en.destination.as_deref(), Some("git@github.com"));
        assert_eq!(en.why, "allowed for this call · push the fix");
        assert_eq!(en.head(1), "Passed · Claude Code");
        assert_eq!(en.head(3), "Passed · Claude Code ×3");
        assert_eq!(
            en.line2(),
            r#"ssh.exe git@github.com "git-receive-pack 'me/r.git'" → git@github.com"#
        );
        let ja = pass_texts(&facts(), Answer::Allow, Lang::Ja);
        assert_eq!(ja.word, "通過");
        assert_eq!(ja.head(2), "通過 · Claude Code ×2");
        assert_eq!(ja.why, "この呼び出しの許可 · push the fix");
    }

    #[test]
    fn the_terminal_answer_and_no_reason() {
        let mut f = facts();
        f.caller = Caller::Person {
            shell: "pwsh.exe".into(),
        };
        f.reason = String::new();
        f.destination = None;
        let en = pass_texts(&f, Answer::AllowTerminal, Lang::En);
        assert_eq!(en.why, "allowed for this terminal · no reason given");
        assert_eq!(en.caller, "Human");
        assert_eq!(en.destination, None);
        assert_eq!(en.line2(), f.command, "the command alone");
        let ja = pass_texts(&f, Answer::AllowTerminal, Lang::Ja);
        assert_eq!(ja.why, "ターミナルの許可 · 理由なし");
        assert_eq!(ja.caller, "人");
        f.destination = Some(String::new());
        assert_eq!(pass_texts(&f, Answer::Allow, Lang::En).destination, None);
    }

    #[test]
    fn the_other_toasts() {
        for lang in [Lang::En, Lang::Ja] {
            assert_eq!(no_prompt_toast(lang).len(), 2);
            assert_ne!(parent_toast(lang, false), parent_toast(lang, true));
            assert_ne!(no_answer_toast(lang, false), no_answer_toast(lang, true));
        }
        assert!(no_prompt_toast(Lang::En)[1].contains("request"));
        assert!(no_answer_toast(Lang::En, true)[1].contains("parent"));
        assert!(!no_answer_toast(Lang::En, false)[1].contains("parent"));
        assert!(parent_toast(Lang::Ja, true)[0].contains("親"));
        // where 1Password keeps a prompt it did not show, not "start it from a task" (a task's relay is in the same
        // place: M1b in design 2026-11-22 §3)
        for parent_gone in [false, true] {
            let en = &no_answer_toast(Lang::En, parent_gone)[1];
            assert!(en.contains("(SSH request waiting)"), "{en}");
            assert!(!en.contains("scheduled task"), "{en}");
            let ja = &no_answer_toast(Lang::Ja, parent_gone)[1];
            assert!(ja.contains("(SSHリクエストを待機中)"), "{ja}");
            assert!(!ja.contains("タスク スケジューラー"), "{ja}");
        }
        for ended in [false, true] {
            assert!(parent_toast(Lang::En, ended)[1].contains("(SSH request waiting)"));
            assert!(parent_toast(Lang::Ja, ended)[1].contains("(SSHリクエストを待機中)"));
        }
        assert_eq!(
            caller_short(&Caller::Claude { pid: None }, Lang::En),
            "Claude Code"
        );
        assert_eq!(
            caller_short(
                &Caller::Person {
                    shell: "fish".into()
                },
                Lang::Ja
            ),
            "人"
        );
    }
}
