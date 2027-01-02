//! Texts printed by the wrapper, in English and Japanese. The window and toast texts live in the launcher (and in
//! `op-reason.exe`'s copy of its table).

use crate::batch::{MAX_CALLS, Problem, Ran};
use crate::hold;
use crate::lang::Lang;

/// The prefix of every stderr line.
pub const PREFIX: &str = "op-reason: ";

/// The wrapper's usage, printed on stdout for `op` without arguments and `op-reason --help`.
pub fn usage_full(lang: Lang, version: &str) -> String {
    match lang {
        Lang::En => format!(
            r#"Usage: op --reason "<why you call op>" <op arguments...>

op is op-reason, a wrapper for the 1Password CLI that requires a reason. Every
call starts a fresh op-reason.exe on Windows that starts op.exe, so a 1Password
approval covers that one call only. The reason appears in a window next to the
approval prompt and in the log (op-reason-log).

Reason (--reason)
  One sentence: what for, and what you read or write. People need it too;
  without it the call is refused (exit 2). --reason "<reason>" and
  --reason=<reason> both work, anywhere before -- (after --, the arguments
  belong to op).
  Example: op --reason "read the Proxmox API token to create the staging VM" read "op://Private/proxmox/token"

Without a reason (no approval prompt)
  op               this usage (op.exe is not started)
  op --version     op's version
  op --help        op's own help; op <command> --help for a command

Wrapper options (first argument only)
  op-reason --help                       this usage
  op-reason --version                    op-reason's version
  op-reason --skill                      a guide for AI agents (SKILL.md)
  op-reason --completion fish [<name>]   the fish completion for op (or <name>)
  op-reason-log (or op-reason --log)     who called op and why: the last hour
                                         by default; --since 1d, --all, --json
  op-reason --settings [<word> …]        op-reason's settings, through op-reason.exe:
                                         list, get, set, check (--settings help)
  op-reason --hook claude|codex|agy      a hook for Claude Code, Codex CLI and
                                         Antigravity CLI: a reason for each SSH call
                                         (README)
  op-reason --batch <file>               up to 10 op calls with one approval: they run
                                         in order and stop at the first that fails
                                         (the file's format: op-reason --skill)
  op-reason --pre-approve <file> | end   run the first call now and allow the others
                                         for a few minutes (each once, as written)

AI agents: run `op-reason --skill` once to learn how to call op here.

Deny any 1Password CLI approval prompt that comes without the op-reason window.
op-reason {version} is unofficial: it is not made or supported by 1Password.
"#
        ),
        Lang::Ja => format!(
            r#"使い方: op --reason "<なぜ op を呼ぶか>" <op の引数…>

この op は、呼ぶ理由を必須にした 1Password CLI の wrapper (op-reason) です。
呼び出しごとに Windows で新しい op-reason.exe を起こして op.exe を起こさせ、
1Password の承認をその 1 回に閉じます。理由は、承認の画面と一緒に出るウィンドウと、
記録 (op-reason-log) に残ります。

理由 (--reason)
  何のために何を読む・書くかを 1 文で書きます。人が打つときも要り、無ければ 2 で
  断ります。--reason "<理由>" でも --reason=<理由> でもよく、-- より前なら op の
  引数のどこに置いてもかまいません (-- より後ろは op の引数です)。
  例: op --reason "infra の VM を作るのに Proxmox の API の token を読む" read "op://Private/proxmox/token"

理由なしで通るもの (承認の画面は出ません)
  op               この使い方 (op.exe は起こしません)
  op --version     op の版
  op --help        op 本体の使い方。コマンドごとは op <コマンド> --help

wrapper の option (最初の引数のときだけ)
  op-reason --help                       この使い方
  op-reason --version                    op-reason の版
  op-reason --skill                      AI エージェント向けの手引き (SKILL.md)
  op-reason --completion fish [<名前>]   op (か <名前>) の fish の補完
  op-reason-log (か op-reason --log)     誰が何の理由で op を呼んだか。既定は直近
                                         1 時間 (--since 1d・--all・--json)
  op-reason --settings [<語> …]          op-reason の設定 (op-reason.exe が扱う):
                                         list・get・set・check (--settings help)
  op-reason --hook claude|codex|agy      Claude Code・Codex CLI・Antigravity CLI の
                                         hook: SSH の呼び出しごとに理由を渡す (README)
  op-reason --batch <ファイル>           10 件までの op を 1 回の承認で順に打つ
                                         (失敗したらそこで止める。書き方は op-reason --skill)
  op-reason --pre-approve <ファイル>|end 最初の 1 件をすぐ打ち、残りを数分だけ前もって許す
                                         (それぞれ 1 回、書いたとおりの引数で)

AI エージェントは、最初に `op-reason --skill` を打って呼び方を読んでください。

op-reason のウィンドウが出ていない 1Password CLI の承認の画面は、拒否してください。
op-reason {version} は非公式の道具です (1Password の製品ではありません)。
"#
        ),
    }
}

/// The short usage printed on stderr with a refusal.
pub fn usage_short(lang: Lang) -> String {
    match lang {
        Lang::En => r#"Usage: op --reason "<why you call op>" <op arguments...>
  op is op-reason, a wrapper for the 1Password CLI: every call needs a reason. The reason appears in the window
  next to the 1Password approval prompt and in the log (op-reason-log). Write what for and what you read or write,
  in one sentence.
  Example: op --reason "read the Proxmox API token to create the staging VM" read "op://Private/proxmox/token"
  Only --version and help (--help, -h, help) work without a reason. Run op without arguments for the full usage.
  AI agents: run `op-reason --skill` for the full guide.
"#
        .to_string(),
        Lang::Ja => r#"使い方: op --reason "<なぜ op を呼ぶか>" <op の引数…>
  この op は、呼ぶ理由を必須にした wrapper (op-reason) です。理由は 1Password の承認の画面と一緒に出るウィンドウと、
  記録 (op-reason-log) に残ります。何のために何を読む・書くかを 1 文で書いてください。
  例: op --reason "infra の VM を作るのに Proxmox の API の token を読む" read "op://Private/proxmox/token"
  理由なしで通るのは --version と help (--help・-h・help) だけです。詳しい使い方は引数なしの op で出ます。
  AI エージェントは `op-reason --skill` で手引きを読んでください。
"#
        .to_string(),
    }
}

/// `--reason` was given but is empty.
pub fn empty_reason(lang: Lang) -> String {
    match lang {
        Lang::En => "The reason (--reason) is empty. Write in one sentence why you call op.".into(),
        Lang::Ja => "理由 (--reason) が空です。なぜ op を呼ぶかを 1 文で書いてください。".into(),
    }
}

/// No `--reason`.
pub fn no_reason(lang: Lang) -> String {
    match lang {
        Lang::En => "There is no reason (--reason). People need it too.".into(),
        Lang::Ja => "理由 (--reason) がありません。人が打つときも要ります。".into(),
    }
}

/// `op.exe` was not found.
pub fn no_op_exe(lang: Lang, path: &str) -> String {
    let at = if path.is_empty() {
        String::new()
    } else {
        format!(" ({path})")
    };
    match lang {
        Lang::En => format!(
            "op.exe was not found{at}. Install the 1Password CLI on Windows and check that the PATH of WSL includes the PATH of Windows."
        ),
        Lang::Ja => format!(
            "op.exe が見つかりません{at}。Windows に 1Password CLI を入れ、WSL の PATH に Windows の PATH が入っているかを確かめてください。"
        ),
    }
}

/// `op-reason-ssh` found no `ssh.exe` (`tried`: `OPREASON_SSH_EXE`, or `ssh.exe`).
pub fn no_ssh_exe(lang: Lang, tried: &str) -> String {
    match lang {
        Lang::En => format!(
            "ssh.exe was not found ({tried}). op-reason-ssh runs Windows OpenSSH's ssh.exe: keep the Windows PATH in WSL's PATH, or set OPREASON_SSH_EXE to it."
        ),
        Lang::Ja => format!(
            "ssh.exe が見つかりません ({tried})。op-reason-ssh は Windows の OpenSSH の ssh.exe を起こします。WSL の PATH に Windows の PATH を残すか、OPREASON_SSH_EXE にそのパスを入れてください。"
        ),
    }
}

/// `powershell.exe` was not found.
pub fn no_powershell(lang: Lang, cmd: &str) -> String {
    match lang {
        Lang::En => {
            format!("{cmd} was not found (the PATH of WSL may not include the PATH of Windows).")
        }
        Lang::Ja => format!(
            "{cmd} が見つかりません (WSL の PATH に Windows の PATH が入っていないかもしれません)。"
        ),
    }
}

/// `op-reason.exe` was not found (and, in `auto` mode, no fallback either).
pub fn no_exe(lang: Lang, tried: &str) -> String {
    let at = if tried.is_empty() {
        String::new()
    } else {
        format!(" ({tried})")
    };
    match lang {
        Lang::En => format!(
            "op-reason.exe was not found{at}. Unpack op-reason-windows.zip of the same release on Windows and add its folder to the Windows PATH, or set OPREASON_EXE to the WSL path of op-reason.exe."
        ),
        Lang::Ja => format!(
            "op-reason.exe が見つかりません{at}。同じ版の op-reason-windows.zip を Windows に展開してそのフォルダを Windows の PATH に足すか、OPREASON_EXE に op-reason.exe の WSL のパスを入れてください。"
        ),
    }
}

/// `launcher.ps1` was not found next to `op-reason.exe` (`path` is empty when no folder was known).
pub fn no_launcher(lang: Lang, path: &str) -> String {
    let at = if path.is_empty() {
        String::new()
    } else {
        format!(" ({path})")
    };
    match lang {
        Lang::En => format!(
            "launcher.ps1 was not found{at}. It is looked for next to op-reason.exe (OPREASON_EXE, or op-reason.exe in PATH), where op-reason-windows.zip puts it."
        ),
        Lang::Ja => format!(
            "launcher.ps1 が見つかりません{at}。op-reason.exe と同じフォルダ (OPREASON_EXE か、PATH の op-reason.exe のフォルダ) を探します。op-reason-windows.zip はそこに入れています。"
        ),
    }
}

/// Why `auto` moves from `op-reason.exe` to the launcher.
#[derive(Debug, Clone, Copy)]
pub enum FallbackWhy<'a> {
    /// No `op-reason.exe` where `OPREASON_EXE` points (the folder still has `launcher.ps1`).
    NotFound(&'a str),
    /// Starting `op-reason.exe` failed on the Linux side (the error).
    NotStarted(&'a str),
    /// `op-reason.exe` exited without writing the status file (its exit code).
    NoStatus(i32),
}

/// The one stderr line when a call moves to the launcher.
pub fn runner_fallback(lang: Lang, why: FallbackWhy) -> String {
    match (lang, why) {
        (Lang::En, FallbackWhy::NotFound(path)) => format!(
            "op-reason.exe was not found ({path}), so this call runs through launcher.ps1. Set OPREASON_RUNNER=launcher to make that the rule."
        ),
        (Lang::En, FallbackWhy::NotStarted(err)) => format!(
            "op-reason.exe could not be started ({err}), so this call runs through launcher.ps1 instead. If Smart App Control blocks op-reason.exe, set OPREASON_RUNNER=launcher."
        ),
        (Lang::En, FallbackWhy::NoStatus(code)) => format!(
            "op-reason.exe ended without starting the call (exit {code}), so it runs through launcher.ps1 instead. If Smart App Control blocks op-reason.exe, set OPREASON_RUNNER=launcher."
        ),
        (Lang::Ja, FallbackWhy::NotFound(path)) => format!(
            "op-reason.exe が見つからない ({path}) ので、launcher.ps1 で打ちます。いつもそうするなら OPREASON_RUNNER=launcher を入れてください。"
        ),
        (Lang::Ja, FallbackWhy::NotStarted(err)) => format!(
            "op-reason.exe を起こせなかった ({err}) ので、launcher.ps1 で打ち直します。Smart App Control が op-reason.exe を止めているなら、OPREASON_RUNNER=launcher を入れてください。"
        ),
        (Lang::Ja, FallbackWhy::NoStatus(code)) => format!(
            "op-reason.exe が呼び出しを始めずに終わった (終了コード {code}) ので、launcher.ps1 で打ち直します。Smart App Control が op-reason.exe を止めているなら、OPREASON_RUNNER=launcher を入れてください。"
        ),
    }
}

/// The first of two lines when the fallback is needed but cannot run (the second names the missing part).
pub fn no_fallback(lang: Lang, why: FallbackWhy) -> String {
    match (lang, why) {
        (Lang::En, FallbackWhy::NoStatus(code)) => format!(
            "op-reason.exe ended without starting the call (exit {code}), and its fallback cannot run:"
        ),
        (Lang::En, FallbackWhy::NotStarted(err) | FallbackWhy::NotFound(err)) => {
            format!("op-reason.exe could not be started ({err}), and its fallback cannot run:")
        }
        (Lang::Ja, FallbackWhy::NoStatus(code)) => format!(
            "op-reason.exe が呼び出しを始めずに終わり (終了コード {code})、回避経路も使えません:"
        ),
        (Lang::Ja, FallbackWhy::NotStarted(err) | FallbackWhy::NotFound(err)) => {
            format!("op-reason.exe を起こせず ({err})、回避経路も使えません:")
        }
    }
}

/// `OPREASON_RUNNER=exe` and `op-reason.exe` exited without writing the status file (no fallback).
pub fn exe_no_status(lang: Lang, code: i32) -> String {
    match lang {
        Lang::En => format!(
            "op-reason.exe ended without starting the call (exit {code}); with OPREASON_RUNNER=exe there is no fallback to launcher.ps1."
        ),
        Lang::Ja => format!(
            "op-reason.exe が呼び出しを始めずに終わりました (終了コード {code})。OPREASON_RUNNER=exe なので launcher.ps1 には回しません。"
        ),
    }
}

/// A runner (`op-reason.exe` or `powershell.exe`) was found but could not be started (for example, WSL interop is
/// broken).
pub fn cannot_start(lang: Lang, cmd: &str, error: &str) -> String {
    match lang {
        Lang::En => format!(
            "Could not start {cmd}: {error}. Check that WSL can run Windows programs (interop)."
        ),
        Lang::Ja => format!(
            "{cmd} を起こせません: {error}。WSL から Windows のプログラムを起こせるか (interop) を確かめてください。"
        ),
    }
}

/// `--completion` with a shell other than fish.
pub fn completion_usage(lang: Lang, got: &str) -> String {
    match lang {
        Lang::En => {
            format!("--completion supports only fish: --completion fish [<command>] (got: {got})")
        }
        Lang::Ja => format!(
            "--completion は fish だけです: --completion fish [<コマンド>] (渡されたもの: {got})"
        ),
    }
}

/// `wslpath -w` gave nothing for a path (it failed or timed out).
pub fn wslpath_failed(lang: Lang, path: &str) -> String {
    match lang {
        Lang::En => format!(
            "wslpath -w could not convert {path} (it failed or took longer than 10 seconds), so this call was not run."
        ),
        Lang::Ja => format!(
            "wslpath -w で {path} を変換できなかった (失敗したか 10 秒を超えた) ので、打たずに終えます。"
        ),
    }
}

/// `wslpath` was not found.
pub fn no_wslpath(lang: Lang) -> String {
    match lang {
        Lang::En => "wslpath was not found (op-reason works only inside WSL).".into(),
        Lang::Ja => "wslpath が見つかりません (WSL の外では使えません)。".into(),
    }
}

/// The arguments are too long for a Windows environment variable.
pub fn too_long(lang: Lang, b64_len: usize) -> Vec<String> {
    match lang {
        Lang::En => vec![
            format!(
                "The arguments of op are too long ({b64_len} characters of base64; a Windows environment variable holds at most 32767)."
            ),
            "Pass long values with op's --template or a file (op document create <path>, for example).".into(),
        ],
        Lang::Ja => vec![
            format!(
                "op の引数が長すぎます (base64 で {b64_len} 字。Windows の環境変数に載るのは 32767 字まで)。"
            ),
            "長い値は op の --template やファイル (op document create <パス> など) で渡してください。".into(),
        ],
    }
}

/// The payload is too large for a Windows environment variable.
pub fn payload_too_long(lang: Lang, len: usize) -> Vec<String> {
    match lang {
        Lang::En => vec![
            format!("The call is too large to pass to Windows ({len} characters; the limit is 32000)."),
            "Pass long values with op's --template or a file (op document create <path>, for example).".into(),
        ],
        Lang::Ja => vec![
            format!("呼び出しが大きすぎて Windows に渡せません ({len} 字。上限は 32000 字)。"),
            "長い値は op の --template やファイル (op document create <パス> など) で渡してください。".into(),
        ],
    }
}

/// Printed (to a terminal only) when the lock is busy.
pub fn lock_waiting(lang: Lang, secs: u64) -> String {
    match lang {
        Lang::En => {
            format!("Waiting for another op call to finish its approval (up to {secs} seconds).")
        }
        Lang::Ja => format!("ほかの op の承認待ちが終わるのを待っています (最大 {secs} 秒)。"),
    }
}

/// The holder of the lock as one line, from `current.json`'s fields (each as one line that shows what it holds,
/// [`crate::invisible::line`]: the file is another call's, maybe of an older release).
pub fn holder_line(lang: Lang, time: &str, caller: &str, reason: &str, command: &str) -> String {
    use crate::invisible::line;
    let (time, caller, reason, command) = (line(time), line(caller), line(reason), line(command));
    match lang {
        Lang::En => format!("{time} {caller} reason \"{reason}\" {command}"),
        Lang::Ja => format!("{time} {caller} 理由「{reason}」 {command}"),
    }
}

/// Used when the holder is unknown.
pub fn unknown(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "(unknown)",
        Lang::Ja => "(分からない)",
    }
}

/// The lock wait timed out.
pub fn lock_timeout(lang: Lang, secs: u64, holder: &str) -> Vec<String> {
    match lang {
        Lang::En => vec![
            format!(
                "Another op call is still waiting for its approval after {secs} seconds, so this call was not run."
            ),
            format!("Waiting for: {holder}"),
            "Answer that approval prompt first (deny it if it came without the window), then run this again.".into(),
        ],
        Lang::Ja => vec![
            format!("ほかの op の承認待ちが {secs} 秒たっても終わらないので、打たずに終えます。"),
            format!("待たせている呼び出し: {holder}"),
            "その承認の画面に応えてから (ウィンドウの出ていない画面なら拒否してから)、打ち直してください。".into(),
        ],
    }
}

/// The launcher's mutex wait timed out (PR 2: calls from Windows and WSL share the mutex).
pub fn mutex_timeout(lang: Lang, holder: &str) -> Vec<String> {
    match lang {
        Lang::En => vec![
            "Another op-reason call (from Windows or WSL) is still waiting for its approval, so this call was not run."
                .into(),
            format!("Waiting for: {holder}"),
            "Answer that approval prompt first (deny it if it came without the window), then run this again.".into(),
        ],
        Lang::Ja => vec![
            "ほかの op-reason の呼び出し (Windows か WSL) の承認待ちが終わらないので、打たずに終えました。".into(),
            format!("待たせている呼び出し: {holder}"),
            "その承認の画面に応えてから (ウィンドウの出ていない画面なら拒否してから)、打ち直してください。".into(),
        ],
    }
}

/// The short caller for `current.json`, the toast and the holder line.
pub fn caller_short(lang: Lang, is_claude: bool, herdr_label: &str) -> String {
    let base = match (is_claude, lang) {
        (true, _) => "Claude Code",
        (false, Lang::En) => "Human",
        (false, Lang::Ja) => "人",
    };
    if herdr_label.is_empty() {
        base.to_string()
    } else {
        format!("{base} · {herdr_label}")
    }
}

/// `--batch` without exactly one file after it.
pub fn batch_usage(lang: Lang) -> String {
    match lang {
        Lang::En => "--batch takes one file (or - for stdin): op-reason --batch <file>. AI agents: run `op-reason --skill` for its format.".into(),
        Lang::Ja => "--batch にはファイルを 1 つ渡します (標準入力なら -): op-reason --batch <ファイル>。書き方は `op-reason --skill` にあります。".into(),
    }
}

/// Why a batch file is refused, and where its format is described.
pub fn batch_problem(lang: Lang, file: &str, problem: &Problem) -> Vec<String> {
    let max = MAX_CALLS;
    let line = match (lang, problem) {
        (Lang::En, Problem::Unreadable(e)) => format!("Cannot read the batch file {file}: {e}"),
        (Lang::En, Problem::TooBig) => format!("The batch file {file} is larger than 1 MiB."),
        (Lang::En, Problem::NotJson(e)) => format!("The batch file {file} is not a batch: {e}"),
        (Lang::En, Problem::NoReason) => {
            "The batch has no reason: give \"reason\", one sentence on what the calls are for together.".into()
        }
        (Lang::En, Problem::NoCalls) => {
            format!("The batch has no calls: give \"calls\", a list of 1 to {max} calls.")
        }
        (Lang::En, Problem::TooMany(n)) => format!(
            "The batch has {n} calls; at most {max} run with one approval. Split it into batches of {max}."
        ),
        (Lang::En, Problem::NoArgs(n)) => {
            format!("Call {n} has no arguments: give \"args\", op's arguments as a list of strings.")
        }
        (Lang::En, Problem::EmptyReason(n)) => {
            format!("Call {n} has an empty reason: leave \"reason\" out to use the batch's.")
        }
        (Lang::En, Problem::ReasonInArgs(n)) => {
            format!("Call {n} has --reason among its arguments: put the reason in \"reason\".")
        }
        (Lang::En, Problem::InjectStdin(n)) => format!(
            "Call {n} is op inject without -i: a batch gives op no stdin, so give the template with -i <file>."
        ),
        (Lang::En, Problem::Minutes) => {
            "\"minutes\" belongs to op-reason --pre-approve; a batch runs at once.".into()
        }
        (Lang::Ja, Problem::Unreadable(e)) => {
            format!("まとめる呼び出しのファイル {file} を読めません: {e}")
        }
        (Lang::Ja, Problem::TooBig) => {
            format!("まとめる呼び出しのファイル {file} が 1 MiB より大きいです。")
        }
        (Lang::Ja, Problem::NotJson(e)) => {
            format!("まとめる呼び出しのファイル {file} の形が違います: {e}")
        }
        (Lang::Ja, Problem::NoReason) => {
            "理由がありません: \"reason\" に、まとめた呼び出しが何のためかを 1 文で書いてください。".into()
        }
        (Lang::Ja, Problem::NoCalls) => {
            format!("呼び出しがありません: \"calls\" に 1〜{max} 件の呼び出しを並べてください。")
        }
        (Lang::Ja, Problem::TooMany(n)) => format!(
            "呼び出しが {n} 件あります。1 回の承認で打てるのは {max} 件までです。{max} 件ずつに分けてください。"
        ),
        (Lang::Ja, Problem::NoArgs(n)) => format!(
            "{n} 件目に引数がありません: \"args\" に op の引数を文字列の並びで書いてください。"
        ),
        (Lang::Ja, Problem::EmptyReason(n)) => format!(
            "{n} 件目の理由が空です: まとめた理由を使うなら \"reason\" を書かないでください。"
        ),
        (Lang::Ja, Problem::ReasonInArgs(n)) => format!(
            "{n} 件目の引数に --reason があります: 理由は \"reason\" に書いてください。"
        ),
        (Lang::Ja, Problem::InjectStdin(n)) => format!(
            "{n} 件目が -i の無い op inject です: まとめた呼び出しは op に標準入力を渡さないので、雛形は -i <ファイル> で渡してください。"
        ),
        (Lang::Ja, Problem::Minutes) => {
            "\"minutes\" は op-reason --pre-approve のものです。まとめた呼び出しはすぐに打ちます。".into()
        }
    };
    let hint = match lang {
        Lang::En => "AI agents: run `op-reason --skill` for the format of a batch.",
        Lang::Ja => "AI エージェントは `op-reason --skill` で書き方を読んでください。",
    };
    vec![line, hint.into()]
}

/// A batch with a service account or Connect token in the environment.
pub fn batch_service(lang: Lang) -> String {
    match lang {
        Lang::En => "A batch is for calls that the 1Password app approves: with OP_SERVICE_ACCOUNT_TOKEN or a Connect token set, run the calls one by one.".into(),
        Lang::Ja => "まとめた呼び出しは 1Password のアプリが承認する呼び出しのためのものです。OP_SERVICE_ACCOUNT_TOKEN か Connect の token があるときは、1 件ずつ打ってください。".into(),
    }
}

/// A batch from WSL without `op-reason.exe` to run it (the launcher runs one call at a time).
pub fn batch_no_exe(lang: Lang) -> String {
    match lang {
        Lang::En => "A batch needs op-reason.exe: the PowerShell launcher (launcher.ps1) runs one call at a time. Run the calls one by one, or let op-reason.exe run (OPREASON_RUNNER).".into(),
        Lang::Ja => "まとめた呼び出しには op-reason.exe が要ります。PowerShell の launcher (launcher.ps1) は 1 件ずつしか打てません。1 件ずつ打つか、op-reason.exe を使えるようにしてください (OPREASON_RUNNER)。".into(),
    }
}

/// The line after a batch: what ran.
pub fn batch_ran(lang: Lang, ran: Ran) -> String {
    match (lang, ran) {
        (Lang::En, Ran::All { of }) => format!("the batch ran all {of} calls."),
        (Lang::En, Ran::Failed { n, of, exit }) if n == of => {
            format!("call {n} of {of} failed (exit {exit}).")
        }
        (Lang::En, Ran::Failed { n, of, exit }) => {
            format!("call {n} of {of} failed (exit {exit}); the calls after it were not run.")
        }
        (Lang::En, Ran::Interrupted { n, of }) => {
            format!("the batch was stopped at call {n} of {of}; the calls after it were not run.")
        }
        (Lang::Ja, Ran::All { of }) => {
            format!("まとめた {of} 件の呼び出しをすべて打ちました。")
        }
        (Lang::Ja, Ran::Failed { n, of, exit }) if n == of => {
            format!("{of} 件中 {n} 件目が失敗しました (exit {exit})。")
        }
        (Lang::Ja, Ran::Failed { n, of, exit }) => format!(
            "{of} 件中 {n} 件目が失敗しました (exit {exit})。その後の呼び出しは打っていません。"
        ),
        (Lang::Ja, Ran::Interrupted { n, of }) => {
            format!("{of} 件中 {n} 件目で止められました。その後の呼び出しは打っていません。")
        }
    }
}

/// `--pre-approve` without exactly one file (or `end`) after it.
pub fn pre_approve_usage(lang: Lang) -> String {
    match lang {
        Lang::En => "--pre-approve takes one file (or - for stdin), or end: op-reason --pre-approve <file> | end. AI agents: run `op-reason --skill` for its format.".into(),
        Lang::Ja => "--pre-approve にはファイルを 1 つ (標準入力なら -) か end を渡します: op-reason --pre-approve <ファイル> | end。書き方は `op-reason --skill` にあります。".into(),
    }
}

/// Why a pre-approval's file is refused, and where its format is described.
pub fn hold_problem(lang: Lang, file: &str, problem: &hold::Problem) -> Vec<String> {
    let max = hold::MAX_MINUTES;
    let line = match (lang, problem) {
        (_, hold::Problem::Batch(p)) => return batch_problem(lang, file, p),
        (Lang::En, hold::Problem::OneCall) => "A pre-approval needs two calls or more (the first runs now); for one call, run it as usual.".to_string(),
        (Lang::En, hold::Problem::Minutes(m)) => format!("\"minutes\" must be a whole number from 1 to {max} (got {m})."),
        (Lang::En, hold::Problem::Command(n, c)) => format!(
            "Call {n} runs op {c}, which cannot be approved ahead: only read, item, document, vault, user, group, account and whoami can. Run it on its own, or in a batch (op-reason --batch)."
        ),
        (Lang::En, hold::Problem::Accounts) => "The calls use different accounts (--account): another account would bring 1Password's prompt without op-reason's window. Give every call the same --account, or none.".to_string(),
        (Lang::Ja, hold::Problem::OneCall) => "前もって許すには呼び出しが 2 件以上要ります (最初の 1 件はすぐ打ちます)。1 件ならふつうに打ってください。".to_string(),
        (Lang::Ja, hold::Problem::Minutes(m)) => format!("\"minutes\" は 1〜{max} の整数で書いてください (書かれていたもの: {m})。"),
        (Lang::Ja, hold::Problem::Command(n, c)) => format!(
            "{n} 件目は op {c} で、前もって許せません。許せるのは read・item・document・vault・user・group・account・whoami だけです。それだけで打つか、まとめた呼び出し (op-reason --batch) で打ってください。"
        ),
        (Lang::Ja, hold::Problem::Accounts) => "呼び出しごとにアカウント (--account) が違います。別のアカウントには op-reason のウィンドウの無い 1Password の承認の画面が出てしまいます。どの呼び出しにも同じ --account を付けるか、どれにも付けないでください。".to_string(),
    };
    let hint = match lang {
        Lang::En => "AI agents: run `op-reason --skill` for the format of a pre-approval.",
        Lang::Ja => "AI エージェントは `op-reason --skill` で書き方を読んでください。",
    };
    vec![line, hint.into()]
}

/// A pre-approval with a service account or Connect token in the environment.
pub fn hold_service(lang: Lang) -> String {
    match lang {
        Lang::En => "Calls approved ahead are for the 1Password app's approval: with OP_SERVICE_ACCOUNT_TOKEN or a Connect token set, run the calls one by one.".into(),
        Lang::Ja => "前もって許す呼び出しは 1Password のアプリの承認のためのものです。OP_SERVICE_ACCOUNT_TOKEN か Connect の token があるときは、1 件ずつ打ってください。".into(),
    }
}

/// A pre-approval from WSL without `op-reason.exe` (the launcher runs one call at a time).
pub fn hold_no_exe(lang: Lang) -> String {
    match lang {
        Lang::En => "Calls approved ahead need op-reason.exe: the PowerShell launcher (launcher.ps1) runs one call at a time. Run the calls one by one, or let op-reason.exe run (OPREASON_RUNNER).".into(),
        Lang::Ja => "前もって許す呼び出しには op-reason.exe が要ります。PowerShell の launcher (launcher.ps1) は 1 件ずつしか打てません。1 件ずつ打つか、op-reason.exe を使えるようにしてください (OPREASON_RUNNER)。".into(),
    }
}

/// After the first call of a pre-approval: the others may run until `until` (`HH:MM:SS`).
pub fn held(lang: Lang, of: usize, until: &str) -> String {
    let rest = if of == 2 {
        "2".to_string()
    } else {
        format!("2–{of}")
    };
    match lang {
        Lang::En => format!(
            "calls {rest} of the pre-approval may run until {until} without a window: each once, exactly as written, from this caller in this directory. Any other op call ends it; op-reason --pre-approve end ends it now."
        ),
        Lang::Ja => format!(
            "前もって許した呼び出しの {rest} 件目は、{until} までウィンドウなしで打てます (それぞれ 1 回、書いたとおりの引数で、この呼び手がこのディレクトリから)。ほかの op を打つと終わります。今終えるなら op-reason --pre-approve end。"
        ),
    }
}

/// The first call ran, but the pre-approval did not start (`why`: denied, timeout, no session, …).
pub fn not_held(lang: Lang, why: &str) -> String {
    match lang {
        Lang::En => format!(
            "the pre-approval did not start ({why}): the other calls show the window and ask as usual."
        ),
        Lang::Ja => format!(
            "前もって許すのは始まりませんでした ({why})。残りの呼び出しはふつうどおりウィンドウを出して確認します。"
        ),
    }
}

/// A call that ran in the holder, without a window.
pub fn passed(lang: Lang, n: usize, of: usize, until: &str) -> String {
    match lang {
        Lang::En => {
            format!("ran without a window: call {n} of {of} of the pre-approval (until {until}).")
        }
        Lang::Ja => format!(
            "ウィンドウなしで打ちました: 前もって許した {of} 件中 {n} 件目 ({until} まで)。"
        ),
    }
}

/// The pre-approval could not start: the holder could not be started or reached, or its window could not be shown.
pub fn hold_cannot_start(lang: Lang, error: &str) -> String {
    match lang {
        Lang::En => format!("the pre-approval cannot start ({error}); nothing was run."),
        Lang::Ja => format!("前もって許すのを始められません ({error})。何も打っていません。"),
    }
}

/// `--pre-approve end`: the holder ended it, but its sign-out did not succeed (`detail`).
pub fn hold_end_unsigned(lang: Lang, detail: &str) -> String {
    match lang {
        Lang::En => format!(
            "ended the pre-approval, but did not sign out ({detail}): the next op call signs out what it left."
        ),
        Lang::Ja => format!(
            "前もって許したものを終えましたが、sign out できていません ({detail})。次の op の呼び出しが残ったものを sign out します。"
        ),
    }
}

/// `--pre-approve end`: the holder of the running pre-approval could not be reached or did not end it.
pub fn hold_unreachable(lang: Lang, error: &str) -> String {
    match lang {
        Lang::En => format!("cannot end the pre-approval ({error})."),
        Lang::Ja => format!("前もって許したものを終えられません ({error})。"),
    }
}

/// `--pre-approve end`: whether one was running.
pub fn hold_end(lang: Lang, ended: bool) -> String {
    match (lang, ended) {
        (Lang::En, true) => "ended the pre-approval and signed out.".into(),
        (Lang::En, false) => "no pre-approval runs.".into(),
        (Lang::Ja, true) => "前もって許したものを終え、sign out しました。".into(),
        (Lang::Ja, false) => "前もって許したものはありません。".into(),
    }
}

/// Pre-stage metadata resolution succeeded, but `op signout --all` did not return `"ok"`: stop before the main call so
/// the pre-stage session cannot leak into it.
pub fn resolve_signout_failed(lang: Lang, signout: &str) -> String {
    match lang {
        Lang::En => format!(
            "could not close the metadata session ({signout}); the call was not run so the approval cannot carry over."
        ),
        Lang::Ja => format!(
            "項目 ID 取得のセッションを閉じられなかった ({signout}) ため、承認が引き継がれないよう本命の呼び出しは打たずに終えました。"
        ),
    }
}

/// The herdr notification for a shared approval found by the watchdog: (title, body).
pub fn shared_notice(lang: Lang, when: &str, cleared: bool) -> (String, String) {
    let at_start = when == "start";
    match lang {
        Lang::En => {
            let when_desc = if at_start {
                "before the call"
            } else {
                "after the call"
            };
            if cleared {
                (
                    "Cleared a shared 1Password CLI approval".into(),
                    format!(
                        "An approval reusable by later calls in this WSL session was left, so op-reason ran op.exe signout --all ({when_desc}). Someone may have allowed a prompt without the op-reason window, or a tool ran op.exe directly."
                    ),
                )
            } else {
                (
                    "Could not clear a shared 1Password CLI approval".into(),
                    format!(
                        "An approval reusable by later calls in this WSL session is left ({when_desc}). Run op.exe signout --all in WSL, or lock 1Password."
                    ),
                )
            }
        }
        Lang::Ja => {
            let when_desc = if at_start {
                "op を打つ前"
            } else {
                "op を打った後"
            };
            if cleared {
                (
                    "共有の 1Password CLI の承認を消しました".into(),
                    format!(
                        "この WSL セッションの後の呼び出しでも使える承認が残っていたので、op.exe signout --all で消しました ({when_desc})。ウィンドウの出ていない承認の画面を許可したか、道具が op.exe を直に打ったのかもしれません。"
                    ),
                )
            } else {
                (
                    "共有の 1Password CLI の承認を消せませんでした".into(),
                    format!(
                        "この WSL セッションの後の呼び出しでも使える承認が残っています ({when_desc})。WSL で op.exe signout --all を打つか、1Password をロックしてください。"
                    ),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usages_mention_the_settings() {
        for lang in [Lang::En, Lang::Ja] {
            assert!(usage_full(lang, "9.9.9").contains("op-reason --settings"));
            assert!(usage_full(lang, "9.9.9").contains("op-reason --hook claude"));
        }
    }

    #[test]
    fn usages_mention_the_essentials() {
        for lang in [Lang::En, Lang::Ja] {
            let full = usage_full(lang, "9.9.9");
            assert!(full.contains("op --reason \""), "{full}");
            assert!(full.contains("--version"));
            assert!(full.contains("op-reason-log"));
            assert!(full.contains("op --help"));
            assert!(full.contains("op-reason --skill"));
            assert!(full.contains("9.9.9"));
            let short = usage_short(lang);
            assert!(short.contains("--reason"));
            assert!(short.contains("op-reason --skill"));
        }
    }

    #[test]
    fn usage_no_longer_speaks_of_a_powershell_per_call() {
        for lang in [Lang::En, Lang::Ja] {
            let full = usage_full(lang, "9.9.9");
            assert!(full.contains("op-reason.exe"), "{full}");
            assert!(!full.contains("powershell.exe"), "{full}");
        }
    }

    #[test]
    fn fallback_lines_say_how_to_skip_the_exe() {
        for lang in [Lang::En, Lang::Ja] {
            for why in [
                FallbackWhy::NotStarted("Exec format error"),
                FallbackWhy::NoStatus(1),
                FallbackWhy::NotFound("/mnt/c/x/op-reason.exe"),
            ] {
                let line = runner_fallback(lang, why);
                assert!(line.contains("launcher.ps1"), "{line}");
                assert!(line.contains("OPREASON_RUNNER=launcher"), "{line}");
                assert!(!line.contains('\n'), "{line}");
            }
        }
        assert!(no_fallback(Lang::En, FallbackWhy::NoStatus(3)).contains("exit 3"));
        assert!(no_exe(Lang::En, "").contains("OPREASON_EXE"));
        assert!(no_launcher(Lang::Ja, "/w/launcher.ps1").contains("/w/launcher.ps1"));
    }

    #[test]
    fn shared_notice_scopes_the_approval_to_this_wsl_session() {
        for (when, en_when, ja_when) in [
            ("start", "before the call", "op を打つ前"),
            ("end", "after the call", "op を打った後"),
        ] {
            for cleared in [true, false] {
                let (_, en_body) = shared_notice(Lang::En, when, cleared);
                assert!(en_body.contains("this WSL session"), "{en_body}");
                assert!(en_body.contains(en_when), "{en_body}");
                assert!(!en_body.contains("every WSL pane"), "{en_body}");

                let (_, ja_body) = shared_notice(Lang::Ja, when, cleared);
                assert!(ja_body.contains("この WSL セッション"), "{ja_body}");
                assert!(ja_body.contains(ja_when), "{ja_body}");
                assert!(!ja_body.contains("どの pane"), "{ja_body}");
            }
        }
    }

    #[test]
    fn caller_short_forms() {
        assert_eq!(caller_short(Lang::Ja, false, ""), "人");
        assert_eq!(caller_short(Lang::En, true, "ws"), "Claude Code · ws");
    }
}
