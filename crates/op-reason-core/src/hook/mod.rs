//! `op-reason --hook claude|codex|agy`: the hook that runs before each shell command of Claude Code, Codex CLI and
//! Antigravity CLI (design `2026-12-06-ssh-reason-hook-design.md`). Before each shell command it
//!
//! 1. fills `OPREASON_SSH_REASON` from the call's description when the command does not mention it ([`rewrite`]; not
//!    for Codex, whose calls have no description),
//! 2. denies a command that visibly runs ssh without mentioning it ([`detect`]),
//! 3. passes the reason through the tools that run a command on another machine (`forward` in [`config`]).
//!
//! On Windows, where `op` is the 1Password CLI itself (on WSL and Linux it is op-reason's wrapper), it first denies a
//! command that runs the 1Password CLI directly ([`detect::find_op`]): such a call shows 1Password's approval without
//! op-reason's window and its reason.
//!
//! It never approves a call (in Claude Code no `permissionDecision: "allow"`; Codex and agy need an `allow` that
//! approves nothing there), never exits 2, and says nothing it does not need to (agy needs a decision in every answer).
//! The lexers ([`sh`], [`ps`]) know just enough of each shell for that.

pub mod config;
pub mod detect;
pub mod git;
pub mod ps;
pub mod rewrite;
pub mod sh;

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::Path;

use serde_json::{Value, json};

use crate::json;
use crate::lang::Lang;

/// The deepest nesting the lexers and the detection follow (substitutions, `-c` strings, wrappers).
pub const DEPTH_MAX: usize = 64;

/// The longest call read from stdin; a longer one is left as it is.
pub const INPUT_MAX: u64 = 4 * 1024 * 1024;

/// Permission modes in which the hook leaves every call as it is: in them nobody can approve a call that a changed
/// command or a denial would make ask (`plan` runs read-only commands only, `dontAsk` denies what is not allowed).
pub const QUIET_MODES: [&str; 2] = ["plan", "dontAsk"];

/// The variable of the reason (as the relay reads it).
pub const ENV_REASON: &str = crate::ssh::call::ENV_REASON;
/// Where the reason came from: unset (given as such), [`SOURCE_BASH`] or [`SOURCE_POWERSHELL`].
pub const ENV_SOURCE: &str = crate::ssh::call::ENV_REASON_SOURCE;
/// The variable of the cloud reason (read by `op-reason-cloud`, percent-encoded with `pct:` prefix).
pub const ENV_CLOUD_REASON: &str = "OPREASON_CLOUD_REASON";
/// Where the cloud reason came from: unset (given as such), [`SOURCE_BASH`], [`SOURCE_POWERSHELL`] or [`SOURCE_AGY`].
pub const ENV_CLOUD_SOURCE: &str = "OPREASON_CLOUD_REASON_SOURCE";
/// Built-in cloud commands that receive `OPREASON_CLOUD_REASON` when a description or summary is available.
pub const DEFAULT_CLOUD_COMMANDS: [&str; 6] = [
    "aws",
    "gcloud",
    "terraform",
    "tofu",
    "terragrunt",
    "op-reason-cloud",
];
/// The description of a call of Claude Code's Bash tool.
pub const SOURCE_BASH: &str = crate::ssh::call::SOURCE_BASH;
/// The description of a call of Claude Code's PowerShell tool.
pub const SOURCE_POWERSHELL: &str = crate::ssh::call::SOURCE_POWERSHELL;
/// The value of `OPREASON_SSH_REASON_SOURCE` for a reason from agy's summary of a command.
pub const SOURCE_AGY: &str = crate::ssh::call::SOURCE_AGY;

/// A word of a simple command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    /// The word with its quotes and escapes taken off (an expansion leaves nothing).
    pub value: String,
    /// No expansion in it: `value` is what the program gets.
    pub literal: bool,
    /// The word as written.
    pub raw: String,
    /// Bash: the length of `NAME=` (or `NAME+=`) when the word starts with an assignment.
    pub assign: Option<usize>,
    /// Its bytes in the command, when the hook may write right after it (not inside a string parsed as a command of
    /// its own, nor inside backquotes).
    pub span: Option<(usize, usize)>,
}

/// A simple command: its words, redirections taken out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Simple {
    pub words: Vec<Word>,
}

/// The shell of a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// The Bash tool (bash or zsh; Git Bash on Windows).
    Sh,
    /// The PowerShell tool.
    Ps,
}

impl Dialect {
    /// The simple commands of `command` in this shell (`None`: the lexer cannot follow it).
    pub fn parse(self, command: &str) -> Option<Vec<Simple>> {
        match self {
            Dialect::Sh => sh::parse(command),
            Dialect::Ps => ps::parse(command),
        }
    }

    /// The value of `OPREASON_SSH_REASON_SOURCE` for a description of this tool.
    pub fn source(self) -> &'static str {
        match self {
            Dialect::Sh => SOURCE_BASH,
            Dialect::Ps => SOURCE_POWERSHELL,
        }
    }
}

/// The coding agent whose hook calls `--hook <agent>` answers (design §3.1): each reads the call and writes the
/// answer in its own form, and all of them run the same rules ([`rewrite::rewrite`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    /// Claude Code: `PreToolUse` for the Bash and PowerShell tools.
    Claude,
    /// Codex CLI: `PreToolUse` for its shell tool (`tool_name` `Bash`).
    Codex,
    /// Antigravity CLI (`agy`): `PreToolUse` for `run_command`.
    Agy,
}

impl Agent {
    /// Every agent, in the order of the usage.
    pub const ALL: [Agent; 3] = [Agent::Claude, Agent::Codex, Agent::Agy];

    /// The word after `--hook`.
    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Agy => "agy",
        }
    }

    /// The agent named `word`.
    pub fn named(word: &std::ffi::OsStr) -> Option<Agent> {
        Agent::ALL.into_iter().find(|a| word == a.name())
    }
}

/// Runs the hook: `args` after `--hook`, the call on `input`, the answer on `out`. Returns the exit code: 0, or 1 for
/// a wrong option (never 2, which would block the call).
pub fn run(
    args: &[OsString],
    input: &mut dyn Read,
    out: &mut dyn Write,
    err: &mut dyn Write,
    config_path: Option<&Path>,
    lang: Lang,
) -> i32 {
    let agent = match args {
        [word] => Agent::named(word),
        _ => None,
    };
    let Some(agent) = agent else {
        let _ = err.write_all(usage(lang).as_bytes());
        return 1;
    };
    let mut text = String::new();
    let mut limited = input.take(INPUT_MAX + 1);
    if limited.read_to_string(&mut text).is_err() || text.len() as u64 > INPUT_MAX {
        // not a call: the answer to nothing
        text.clear();
    }
    let (cfg, warning) = config::load(config_path);
    if let Some(w) = warning {
        let _ = writeln!(err, "{}{w}", crate::messages::PREFIX);
    }
    if let Some(answer) = answer(agent, &text, &cfg, lang, cfg!(windows)) {
        let _ = out.write_all(answer.as_bytes());
        let _ = out.write_all(b"\n");
        let _ = out.flush();
    }
    0
}

/// The answer of `agent`'s hook to one call (`input`, the JSON the agent sends), `None` to write nothing. `windows`: the
/// agent runs on Windows, where Codex's and agy's shell tools run PowerShell.
pub fn answer(
    agent: Agent,
    input: &str,
    cfg: &config::Config,
    lang: Lang,
    windows: bool,
) -> Option<String> {
    let call: Option<Value> = serde_json::from_str(input).ok();
    let output = match agent {
        Agent::Claude => claude(call.as_ref()?, cfg, lang, windows)?,
        Agent::Codex => codex(call.as_ref()?, cfg, lang, windows)?,
        Agent::Agy => agy(call.as_ref(), cfg, lang, windows),
    };
    Some(json::to_ascii(&output.to_string()))
}

/// Claude Code (design §3.2): `PreToolUse` for the Bash and PowerShell tools, the command and its description in
/// `tool_input`. Nothing to write leaves the call as it is; a rewrite gives the whole input with the new command and
/// decides nothing.
fn claude(call: &Value, cfg: &config::Config, lang: Lang, windows: bool) -> Option<Value> {
    if !pre_tool_use(call) {
        return None;
    }
    let dialect = match call.get("tool_name")?.as_str()? {
        "Bash" => Dialect::Sh,
        "PowerShell" => Dialect::Ps,
        _ => return None,
    };
    let tool_input = call.get("tool_input")?.as_object()?;
    let command = tool_input.get("command")?.as_str()?;
    let description = tool_input
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    if let Some(seen) = raw_op(dialect, command, cfg, windows) {
        return Some(deny(op_deny_message(lang, &seen)));
    }
    let place = git::cwd_of(call).map(git::Place::new);
    Some(
        match rewrite::rewrite(
            dialect,
            command,
            description,
            dialect.source(),
            cfg,
            place.as_ref(),
        ) {
            rewrite::Outcome::Pass => return None,
            rewrite::Outcome::Deny { seen } => denial(lang, dialect, &seen, cfg),
            rewrite::Outcome::Rewrite(new) => {
                let mut updated = tool_input.clone();
                updated.insert("command".to_owned(), Value::String(new));
                json!({
                    "hookSpecificOutput": {
                        "hookEventName": "PreToolUse",
                        "updatedInput": updated,
                    }
                })
            }
        },
    )
}

/// Codex CLI (design §3.3): `PreToolUse` with `tool_name` `Bash` for every shell command, on Windows too, where the
/// command runs in PowerShell (unless the model picks another shell, which the hook cannot see). Its input has no
/// description, so the hook only denies and passes a reason on. A rewrite needs `permissionDecision` `allow` with
/// `updatedInput.command` (Codex refuses one without the other); in Codex `allow` approves nothing: the new command
/// still meets Codex's rules, approval and sandbox.
fn codex(call: &Value, cfg: &config::Config, lang: Lang, windows: bool) -> Option<Value> {
    if !pre_tool_use(call) || call.get("tool_name")?.as_str()? != "Bash" {
        return None;
    }
    let command = call.get("tool_input")?.get("command")?.as_str()?;
    let dialect = if windows { Dialect::Ps } else { Dialect::Sh };
    if let Some(seen) = raw_op(dialect, command, cfg, windows) {
        return Some(deny(op_deny_message(lang, &seen)));
    }
    let place = git::cwd_of(call).map(git::Place::new);
    // no description: nothing to fill, so no source either
    Some(
        match rewrite::rewrite(dialect, command, "", "", cfg, place.as_ref()) {
            rewrite::Outcome::Pass => return None,
            rewrite::Outcome::Deny { seen } => denial(lang, dialect, &seen, cfg),
            rewrite::Outcome::Rewrite(new) => json!({
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "allow",
                    "updatedInput": { "command": new },
                }
            }),
        },
    )
}

/// A `PreToolUse` call of Claude Code or Codex that the hook answers: not another event, not a quiet mode.
fn pre_tool_use(call: &Value) -> bool {
    call.get("hook_event_name")
        .is_none_or(|e| e == "PreToolUse")
        && !call
            .get("permission_mode")
            .and_then(Value::as_str)
            .is_some_and(|m| QUIET_MODES.contains(&m))
}

/// The denial of Claude Code and Codex.
fn denial(lang: Lang, dialect: Dialect, seen: &str, cfg: &config::Config) -> Value {
    deny(deny_message(lang, dialect, seen, !cfg.forward.is_empty()))
}

/// A denial of Claude Code and Codex with `reason`.
fn deny(reason: String) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }
    })
}

/// On Windows (`windows`), where `op` is the 1Password CLI itself, the label of the command in `command` that runs it
/// directly (`op item create`), unless `deny-op` is off in `hook.json`. On WSL and Linux `op` is op-reason's wrapper.
fn raw_op(dialect: Dialect, command: &str, cfg: &config::Config, windows: bool) -> Option<String> {
    if !windows || !cfg.deny_op {
        return None;
    }
    detect::find_op(&dialect.parse(command)?, cfg)
}

/// Antigravity CLI (design §3.4): `PreToolUse` for `run_command`, the command in `toolCall.args.CommandLine` and a short
/// summary of it in `toolCall.args.toolSummary`; the command runs in PowerShell on Windows. Every answer has the
/// required `decision`: `allow` hands the call on to the next hook and agy's own rules and approves nothing (unlike
/// `auto_approve`); a rewrite goes in `overwrite`, which agy merges into the arguments.
fn agy(call: Option<&Value>, cfg: &config::Config, lang: Lang, windows: bool) -> Value {
    let pass = json!({ "decision": "allow" });
    let Some(call) = call else {
        return pass;
    };
    if call.get("hookEventName").is_some_and(|e| e != "PreToolUse") {
        return pass;
    }
    let Some(tool) = call.get("toolCall") else {
        return pass;
    };
    if tool.get("name").and_then(Value::as_str) != Some("run_command") {
        return pass;
    }
    let args = tool.get("args");
    let Some(command) = args
        .and_then(|a| a.get("CommandLine"))
        .and_then(Value::as_str)
    else {
        return pass;
    };
    let summary = args
        .and_then(|a| a.get("toolSummary"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let dialect = if windows { Dialect::Ps } else { Dialect::Sh };
    if let Some(seen) = raw_op(dialect, command, cfg, windows) {
        return json!({ "decision": "deny", "reason": op_deny_message(lang, &seen) });
    }
    let place = git::cwd_of(call).map(git::Place::new);
    match rewrite::rewrite(dialect, command, summary, SOURCE_AGY, cfg, place.as_ref()) {
        rewrite::Outcome::Pass => pass,
        rewrite::Outcome::Deny { seen } => json!({
            "decision": "deny",
            "reason": deny_message(lang, dialect, &seen, !cfg.forward.is_empty()),
        }),
        rewrite::Outcome::Rewrite(new) => json!({
            "decision": "allow",
            "overwrite": { "CommandLine": new },
        }),
    }
}

/// `--hook` with other words.
pub fn usage(lang: Lang) -> String {
    match lang {
        Lang::En => "Usage: op-reason --hook claude|codex|agy\n  A hook that runs before each shell command of a coding \
                     agent (claude: Claude Code, codex: Codex CLI,\n  agy: Antigravity CLI): it reads the call on stdin \
                     and gives the reason of SSH calls (OPREASON_SSH_REASON)\n  and cloud commands \
                     (OPREASON_CLOUD_REASON).\n  See the README (Coding agents: a reason for each SSH call).\n"
            .to_owned(),
        Lang::Ja => "使い方: op-reason --hook claude|codex|agy\n  コーディングエージェント (claude: Claude Code、codex: \
                     Codex CLI、agy: Antigravity CLI) がシェルのコマンドを\n  打つ前の hook です。呼び出しを stdin から読み、\
                     SSH の呼び出しの理由 (OPREASON_SSH_REASON) と\n  クラウドコマンドの理由 (OPREASON_CLOUD_REASON) を渡します。\n  \
                     README の「コーディングエージェント: SSH の呼び出しごとの理由」を見てください。\n"
            .to_owned(),
    }
}

/// The reason of the denial of a command that runs the 1Password CLI itself (`seen`, such as `op item get`): call it
/// through op-reason with a reason, and read the guide first.
pub fn op_deny_message(lang: Lang, seen: &str) -> String {
    match lang {
        Lang::En => format!(
            "op-reason: this command runs the 1Password CLI itself ({seen}). 1Password would ask the user without \
             saying who asks or why. Run it through op-reason with a reason, one sentence on what for: the user \
             reads it in op-reason's window next to 1Password's approval. This is not a denial by the user. For \
             example:\nop-reason --reason 'read the deploy token for the staging release' item get deploy-token \
             --fields credential\nRead op-reason --skill first (how to pass a template, what to do when a call is \
             denied). op --version and op --help run as they are."
        ),
        Lang::Ja => format!(
            "op-reason: このコマンドは 1Password CLI を直に起こします ({seen})。1Password は、誰が何のために使うのかを\
             示さずにユーザーへ承認を求めることになります。op-reason を通し、理由 (何のためにか 1 文) を付けて\
             打ってください。ユーザーは 1Password の承認の横の op-reason のウィンドウで理由を読みます。これは\
             ユーザーの拒否ではありません。例:\nop-reason --reason 'staging のリリースのためにデプロイの token を\
             読む' item get deploy-token --fields credential\n先に op-reason --skill を読んでください (テンプレートの\
             渡し方・拒否されたときにすること)。op --version と op --help はそのまま打てます。"
        ),
    }
}

/// The reason of a denial: what was seen, how to give a reason in this shell, and where to read more.
pub fn deny_message(lang: Lang, dialect: Dialect, seen: &str, forward: bool) -> String {
    let example = match (lang, dialect) {
        (Lang::En, Dialect::Sh) => {
            format!("export {ENV_REASON}='push the login fix to origin on github.com'; {seen} …")
        }
        (Lang::En, Dialect::Ps) => {
            format!("$env:{ENV_REASON} = 'push the login fix to origin on github.com'; {seen} …")
        }
        (Lang::Ja, Dialect::Sh) => {
            format!(
                "export {ENV_REASON}='ログインの修正を github.com の origin に push する'; {seen} …"
            )
        }
        (Lang::Ja, Dialect::Ps) => format!(
            "$env:{ENV_REASON} = 'ログインの修正を github.com の origin に push する'; {seen} …"
        ),
    };
    match lang {
        Lang::En => {
            let mut m = format!(
                "op-reason: this command may use an SSH key ({seen}) and gives no reason. Where it uses one, the user \
                 approves it in op-reason's window, which shows the reason. Run it again with the reason in \
                 {ENV_REASON}: one sentence on what for and where to (the host or the repository). This is not a \
                 denial by the user. A remote over HTTPS opens no window; the hook could not tell that this command \
                 stays off SSH, so give the reason all the same. For example:\n{example}\n"
            );
            if forward {
                m.push_str(
                    "A command for another machine (such as hc exec) takes it the same way, as a quoted string: op-reason \
                     passes it on.\n",
                );
            }
            m.push_str("More: op-reason --skill");
            m
        }
        Lang::Ja => {
            let mut m = format!(
                "op-reason: このコマンドは SSH の鍵を使うかもしれません ({seen}) が、理由がありません。鍵を使うときは、\
                 ユーザーが理由の出る op-reason のウィンドウで承認します。{ENV_REASON} に理由を入れて打ち直して\
                 ください。何のために・どこへ (ホストか repository) を 1 文で書きます。これはユーザーの拒否では\
                 ありません。remote が HTTPS ならウィンドウは出ませんが、hook には SSH を使わないと確かめられなかった\
                 ので、それでも理由を付けます。例:\n{example}\n"
            );
            if forward {
                m.push_str(
                    "別のマシンへ送るコマンド (hc exec など) も同じ書き方 (引用符で囲んだ文字列) で、op-reason が先へ渡します。\n",
                );
            }
            m.push_str("詳しくは op-reason --skill");
            m
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`super::answer`] for Claude Code on Linux.
    fn answer(input: &str, cfg: &config::Config, lang: Lang) -> Option<String> {
        super::answer(Agent::Claude, input, cfg, lang, false)
    }

    fn call(tool: &str, command: &str, description: &str) -> String {
        json!({
            "session_id": "s",
            "hook_event_name": "PreToolUse",
            "permission_mode": "default",
            "tool_name": tool,
            "tool_input": {
                "command": command,
                "description": description,
                "timeout": 120000,
                "run_in_background": false,
                "dangerouslyDisableSandbox": true,
            },
            "tool_use_id": "t",
        })
        .to_string()
    }

    fn parsed(answer: &str) -> Value {
        assert!(answer.is_ascii(), "{answer}");
        serde_json::from_str(answer).unwrap()
    }

    #[test]
    fn a_rewrite_keeps_every_other_field_and_decides_nothing() {
        let a = answer(
            &call("Bash", "make", "Build it"),
            &config::Config::default(),
            Lang::En,
        )
        .unwrap();
        let v = parsed(&a);
        let out = &v["hookSpecificOutput"];
        assert_eq!(out["hookEventName"], "PreToolUse");
        assert!(out.get("permissionDecision").is_none(), "{a}");
        let input = &out["updatedInput"];
        assert_eq!(
            input["command"],
            "export OPREASON_SSH_REASON='Build it' OPREASON_SSH_REASON_SOURCE=bash-description; make"
        );
        assert_eq!(input["description"], "Build it");
        assert_eq!(input["timeout"], 120000);
        assert_eq!(input["run_in_background"], false);
        assert_eq!(
            input["dangerouslyDisableSandbox"], true,
            "fields the hook does not know stay"
        );
    }

    #[test]
    fn a_denial_says_what_and_how() {
        let a = answer(
            &call("Bash", "git push", "Push"),
            &config::Config::default(),
            Lang::En,
        )
        .unwrap();
        let out = &parsed(&a)["hookSpecificOutput"];
        assert_eq!(out["permissionDecision"], "deny");
        let why = out["permissionDecisionReason"].as_str().unwrap();
        assert!(
            why.contains("(git push)") && why.contains("export OPREASON_SSH_REASON='"),
            "{why}"
        );
        assert!(
            why.contains("not a denial by the user") && why.contains("HTTPS"),
            "{why}"
        );
        assert!(
            why.contains("op-reason --skill") && !why.contains("hc exec"),
            "{why}"
        );
        let a = answer(
            &call("PowerShell", "ssh web1", "Check"),
            &config::Config::default(),
            Lang::Ja,
        )
        .unwrap();
        let why = parsed(&a)["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            why.contains("$env:OPREASON_SSH_REASON = '") && why.contains("(ssh)"),
            "{why}"
        );
        let forward = config::Config {
            forward: vec![config::Forward {
                command: vec!["hc".into(), "exec".into()],
                env: vec!["--env".into(), "{name}={value}".into()],
            }],
            ..config::Config::default()
        };
        assert!(deny_message(Lang::En, Dialect::Sh, "ssh", true).contains("hc exec"));
        assert!(
            answer(&call("Bash", "git fetch", "Fetch"), &forward, Lang::En)
                .unwrap()
                .contains("hc exec")
        );
    }

    #[test]
    fn other_tools_events_modes_and_garbage_are_left_alone() {
        let cfg = config::Config::default();
        assert_eq!(answer(&call("Read", "make", "x"), &cfg, Lang::En), None);
        let post = call("Bash", "make", "x").replace("PreToolUse", "PostToolUse");
        assert_eq!(answer(&post, &cfg, Lang::En), None);
        for mode in QUIET_MODES {
            let quiet =
                call("Bash", "git push", "x").replace("\"default\"", &format!("\"{mode}\""));
            assert_eq!(answer(&quiet, &cfg, Lang::En), None, "{mode}");
        }
        let bypass = call("Bash", "make", "x").replace("\"default\"", "\"bypassPermissions\"");
        assert!(answer(&bypass, &cfg, Lang::En).is_some());
        assert_eq!(answer("not json", &cfg, Lang::En), None);
        assert_eq!(answer("{}", &cfg, Lang::En), None);
        assert_eq!(
            answer(
                r#"{"tool_name":"Bash","tool_input":{"command":5}}"#,
                &cfg,
                Lang::En
            ),
            None
        );
        // no event name: still a PreToolUse call
        assert!(
            answer(
                r#"{"tool_name":"Bash","tool_input":{"command":"ls","description":"List"}}"#,
                &cfg,
                Lang::En
            )
            .is_some()
        );
    }

    /// A call of Codex CLI's `PreToolUse` (its shape in Codex 0.174).
    fn codex_call(command: &str) -> String {
        json!({
            "session_id": "s",
            "turn_id": "t",
            "transcript_path": null,
            "cwd": "/w",
            "hook_event_name": "PreToolUse",
            "model": "m",
            "permission_mode": "default",
            "tool_name": "Bash",
            "tool_input": { "command": command },
            "tool_use_id": "call_1",
        })
        .to_string()
    }

    /// A call of Antigravity CLI's `PreToolUse` for `run_command`.
    fn agy_call(command: &str, summary: &str) -> String {
        json!({
            "toolCall": {
                "id": "toolu_01",
                "name": "run_command",
                "args": { "CommandLine": command, "WaitMsBeforeAsync": 5000, "toolSummary": summary },
            },
            "stepIdx": 3,
            "hookEventName": "PreToolUse",
            "cwd": "/w",
            "workspacePaths": ["/w"],
            "conversationId": "c",
        })
        .to_string()
    }

    fn hc_exec() -> config::Config {
        config::Config {
            forward: vec![config::Forward {
                command: vec!["hc".into(), "exec".into()],
                env: vec!["--env".into(), "{name}={value}".into()],
            }],
            ..config::Config::default()
        }
    }

    #[test]
    fn codex_denies_and_passes_a_reason_on_but_fills_nothing() {
        let codex = |input: &str, cfg: &config::Config, windows: bool| {
            super::answer(Agent::Codex, input, cfg, Lang::En, windows)
        };
        let cfg = config::Config::default();
        assert_eq!(
            codex(&codex_call("make"), &cfg, false),
            None,
            "no description to fill from"
        );
        for (windows, how) in [
            (false, "export OPREASON_SSH_REASON='"),
            (true, "$env:OPREASON_SSH_REASON = '"),
        ] {
            let v = parsed(&codex(&codex_call("git push"), &cfg, windows).unwrap());
            let out = &v["hookSpecificOutput"];
            assert_eq!(out["permissionDecision"], "deny");
            let why = out["permissionDecisionReason"].as_str().unwrap();
            assert!(why.contains("(git push)") && why.contains(how), "{why}");
        }
        let given = "export OPREASON_SSH_REASON='Deploy it'; hc exec --on m -- make deploy";
        let v = parsed(&codex(&codex_call(given), &hc_exec(), false).unwrap());
        let out = &v["hookSpecificOutput"];
        assert_eq!(
            out["permissionDecision"], "allow",
            "Codex takes a new command only with allow, which approves nothing there"
        );
        assert_eq!(
            out["updatedInput"],
            json!({ "command": given.replace("hc exec", "hc exec --env OPREASON_SSH_REASON=pct:Deploy%20it") }),
            "the command alone: Codex refuses keys it does not know"
        );
        let other = codex_call("git push").replace("\"Bash\"", "\"apply_patch\"");
        assert_eq!(codex(&other, &cfg, false), None);
        let post = codex_call("git push").replace("PreToolUse", "PostToolUse");
        assert_eq!(codex(&post, &cfg, false), None);
        assert_eq!(codex("not json", &cfg, false), None);
    }

    #[test]
    fn agy_fills_from_the_summary_denies_and_always_decides() {
        let agy = |input: &str, cfg: &config::Config, windows: bool| {
            parsed(&super::answer(Agent::Agy, input, cfg, Lang::En, windows).unwrap())
        };
        let cfg = config::Config::default();
        assert_eq!(
            agy(&agy_call("make", "Build the site"), &cfg, false),
            json!({
                "decision": "allow",
                "overwrite": {
                    "CommandLine": "export OPREASON_SSH_REASON='Build the site' OPREASON_SSH_REASON_SOURCE=agy-summary; make"
                },
            })
        );
        assert_eq!(
            agy(&agy_call("make", "Build the site"), &cfg, true)["overwrite"]["CommandLine"],
            "$env:OPREASON_SSH_REASON = 'Build the site'; $env:OPREASON_SSH_REASON_SOURCE = 'agy-summary'; make",
            "run_command runs PowerShell on Windows"
        );
        let v = agy(&agy_call("git push", "Push"), &cfg, false);
        assert_eq!(v["decision"], "deny");
        assert!(v["reason"].as_str().unwrap().contains("(git push)"), "{v}");
        let v = agy(
            &agy_call("hc exec --on m -- make deploy", "Deploy"),
            &hc_exec(),
            false,
        );
        assert!(
            v["overwrite"]["CommandLine"].as_str().unwrap().contains(
                "hc exec --env OPREASON_SSH_REASON=pct:Deploy --env OPREASON_SSH_REASON_SOURCE=agy-summary --on m"
            ),
            "{v}"
        );
        // `decision` is required: passing is `allow`, which approves nothing in agy
        for input in [
            agy_call("make", ""),
            agy_call("make", "x").replace("run_command", "view_file"),
            agy_call("make", "x").replace("PreToolUse", "PostToolUse"),
            "not json".to_owned(),
            "{}".to_owned(),
        ] {
            assert_eq!(
                agy(&input, &cfg, false),
                json!({ "decision": "allow" }),
                "{input}"
            );
        }
        let mut out = Vec::new();
        let big = "x".repeat(INPUT_MAX as usize + 10);
        let code = run(
            &[OsString::from("agy")],
            &mut big.as_bytes(),
            &mut out,
            &mut Vec::new(),
            None,
            Lang::En,
        );
        assert_eq!(
            (code, String::from_utf8(out).unwrap()),
            (0, "{\"decision\":\"allow\"}\n".to_owned())
        );
    }

    #[test]
    fn run_exits_0_or_1_and_never_2() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let input = call("Bash", "make", "Build");
        let code = run(
            &[OsString::from("claude")],
            &mut input.as_bytes(),
            &mut out,
            &mut err,
            None,
            Lang::En,
        );
        assert_eq!(code, 0);
        assert!(String::from_utf8(out).unwrap().ends_with("}\n"));
        for args in [vec![], vec!["gemini"], vec!["claude", "x"]] {
            let args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
            let mut out = Vec::new();
            let mut err = Vec::new();
            assert_eq!(
                run(
                    &args,
                    &mut "".as_bytes(),
                    &mut out,
                    &mut err,
                    None,
                    Lang::Ja
                ),
                1
            );
            assert!(out.is_empty());
            assert!(
                String::from_utf8(err)
                    .unwrap()
                    .contains("op-reason --hook claude")
            );
        }
        let big = "x".repeat(INPUT_MAX as usize + 10);
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            &[OsString::from("claude")],
            &mut big.as_bytes(),
            &mut out,
            &mut err,
            None,
            Lang::En,
        );
        assert_eq!((code, out.is_empty()), (0, true));
    }

    #[test]
    fn the_call_s_directory_tells_a_git_remote_over_https() {
        use crate::hook::git::tests::{git, isolated, temp_repo};
        let root = temp_repo("answer");
        let Some(place) = isolated(&root) else {
            eprintln!("no git: skipped");
            return;
        };
        git(&place, &root, &["init", "-q"]);
        git(
            &place,
            &root,
            &["remote", "add", "origin", "https://example.org/me/r.git"],
        );
        let cfg = config::Config::default();
        let mut with_cwd: Value =
            serde_json::from_str(&call("Bash", "git fetch origin", "Fetch")).unwrap();
        with_cwd["cwd"] = json!(root.to_string_lossy());
        let a = answer(&with_cwd.to_string(), &cfg, Lang::En).unwrap();
        let out = &parsed(&a)["hookSpecificOutput"];
        assert!(out.get("permissionDecision").is_none(), "{a}");
        assert!(
            out["updatedInput"]["command"]
                .as_str()
                .unwrap()
                .starts_with("export OPREASON_SSH_REASON='Fetch'"),
            "{a}"
        );
        // no cwd in the call: counted as before
        let a = answer(&call("Bash", "git fetch origin", "Fetch"), &cfg, Lang::En).unwrap();
        assert_eq!(
            parsed(&a)["hookSpecificOutput"]["permissionDecision"],
            "deny"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn on_windows_a_command_that_runs_op_itself_is_denied() {
        let cfg = config::Config::default();
        let claude_on = |tool: &str, command: &str, windows: bool| {
            super::answer(
                Agent::Claude,
                &call(tool, command, "Read a value"),
                &cfg,
                Lang::En,
                windows,
            )
        };
        for (tool, command, seen) in [
            ("Bash", "op item get x --fields password", "op item get"),
            ("PowerShell", "op.exe read op://v/i/f", "op read op://v/i/f"),
            (
                "PowerShell",
                r"$json | & 'C:\Users\me\AppData\Local\Microsoft\WinGet\Links\op.exe' item create --vault v -",
                "op item create",
            ),
            (
                "Bash",
                "\"/c/Program Files/1Password CLI/op.exe\" --account a item edit x",
                "op item edit",
            ),
        ] {
            let a = claude_on(tool, command, true).unwrap_or_default();
            let out = &parsed(&a)["hookSpecificOutput"];
            assert_eq!(out["permissionDecision"], "deny", "{command}: {a}");
            let why = out["permissionDecisionReason"].as_str().unwrap();
            assert!(
                why.contains(&format!("({seen})"))
                    && why.contains("op-reason --reason '")
                    && why.contains("op-reason --skill")
                    && why.contains("not a denial by the user"),
                "{why}"
            );
            // on WSL and Linux op is op-reason's wrapper
            let off = claude_on(tool, command, false).unwrap_or_default();
            assert!(!off.contains("\"deny\""), "{command}: {off}");
        }
        // what asks 1Password nothing, and op-reason itself, run (with the reason filled as before)
        for (tool, command) in [
            ("PowerShell", "op --version"),
            ("Bash", "op --help"),
            ("Bash", "op help item"),
            ("PowerShell", "op item create --help"),
            ("Bash", "op-reason --reason 'read the token' item get x"),
            (
                "PowerShell",
                "op-reason.exe --reason 'read the token' read op://v/i/f",
            ),
            ("PowerShell", "Get-Command op"),
            ("Bash", "grep -r 'op item get' docs"),
            ("Bash", "wsl.exe -- op item get x"),
        ] {
            let a = claude_on(tool, command, true).unwrap_or_default();
            assert!(!a.contains("\"deny\""), "{command}: {a}");
        }
        // deny-op off in hook.json
        let off = config::Config {
            deny_op: false,
            ..config::Config::default()
        };
        assert!(
            !super::answer(
                Agent::Claude,
                &call("Bash", "op item get x", "Read"),
                &off,
                Lang::En,
                true
            )
            .unwrap_or_default()
            .contains("\"deny\"")
        );
        // in plan and dontAsk nothing changes
        let quiet = call("Bash", "op item get x", "Read").replace("\"default\"", "\"plan\"");
        assert_eq!(
            super::answer(Agent::Claude, &quiet, &cfg, Lang::En, true),
            None
        );
        // Codex and agy (PowerShell on Windows)
        let codex = super::answer(
            Agent::Codex,
            &codex_call("op item get x"),
            &cfg,
            Lang::En,
            true,
        )
        .unwrap();
        assert_eq!(
            parsed(&codex)["hookSpecificOutput"]["permissionDecision"],
            "deny",
            "{codex}"
        );
        let agy = parsed(
            &super::answer(
                Agent::Agy,
                &agy_call("op.exe item list", "List items"),
                &cfg,
                Lang::Ja,
                true,
            )
            .unwrap(),
        );
        assert_eq!(agy["decision"], "deny", "{agy}");
        let why = agy["reason"].as_str().unwrap();
        assert!(
            why.contains("(op item list)") && why.contains("op-reason --skill"),
            "{why}"
        );
        assert_eq!(
            parsed(
                &super::answer(
                    Agent::Agy,
                    &agy_call("op.exe item list", "List items"),
                    &cfg,
                    Lang::En,
                    false
                )
                .unwrap()
            )["decision"],
            "allow"
        );
    }

    #[test]
    fn cloud_commands_across_agents() {
        let cfg = config::Config::default();
        // Claude Code Bash
        let a = answer(&call("Bash", "aws s3 ls", "List buckets"), &cfg, Lang::En).unwrap();
        let out = &parsed(&a)["hookSpecificOutput"];
        assert!(out.get("permissionDecision").is_none(), "{a}");
        assert_eq!(
            out["updatedInput"]["command"],
            "export OPREASON_SSH_REASON='List buckets' OPREASON_SSH_REASON_SOURCE=bash-description; \
             export OPREASON_CLOUD_REASON='pct:List%20buckets' OPREASON_CLOUD_REASON_SOURCE=bash-description; \
             aws s3 ls"
        );
        // Claude Code PowerShell
        let a = answer(
            &call("PowerShell", "terraform plan", "Plan infra"),
            &cfg,
            Lang::En,
        )
        .unwrap();
        let out = &parsed(&a)["hookSpecificOutput"];
        assert!(out.get("permissionDecision").is_none(), "{a}");
        assert_eq!(
            out["updatedInput"]["command"],
            "$env:OPREASON_SSH_REASON = 'Plan infra'; $env:OPREASON_SSH_REASON_SOURCE = 'powershell-description'; \
             $env:OPREASON_CLOUD_REASON = 'pct:Plan%20infra'; $env:OPREASON_CLOUD_REASON_SOURCE = 'powershell-description'; \
             terraform plan"
        );
        // Codex (no description): never denies, leaves as is
        assert_eq!(
            super::answer(
                Agent::Codex,
                &codex_call("aws s3 ls"),
                &cfg,
                Lang::En,
                false
            ),
            None
        );
        assert_eq!(
            super::answer(
                Agent::Codex,
                &codex_call("terraform apply"),
                &cfg,
                Lang::En,
                true
            ),
            None
        );
        // agy (Linux bash and Windows PowerShell)
        let agy_sh = parsed(
            &super::answer(
                Agent::Agy,
                &agy_call("gcloud projects list", "List GCP projects"),
                &cfg,
                Lang::En,
                false,
            )
            .unwrap(),
        );
        assert_eq!(agy_sh["decision"], "allow");
        assert_eq!(
            agy_sh["overwrite"]["CommandLine"],
            "export OPREASON_SSH_REASON='List GCP projects' OPREASON_SSH_REASON_SOURCE=agy-summary; \
             export OPREASON_CLOUD_REASON='pct:List%20GCP%20projects' OPREASON_CLOUD_REASON_SOURCE=agy-summary; \
             gcloud projects list"
        );
        let agy_ps = parsed(
            &super::answer(
                Agent::Agy,
                &agy_call("op-reason-cloud aws", "Get AWS creds"),
                &cfg,
                Lang::En,
                true,
            )
            .unwrap(),
        );
        assert_eq!(agy_ps["decision"], "allow");
        assert_eq!(
            agy_ps["overwrite"]["CommandLine"],
            "$env:OPREASON_SSH_REASON = 'Get AWS creds'; $env:OPREASON_SSH_REASON_SOURCE = 'agy-summary'; \
             $env:OPREASON_CLOUD_REASON = 'pct:Get%20AWS%20creds'; $env:OPREASON_CLOUD_REASON_SOURCE = 'agy-summary'; \
             op-reason-cloud aws"
        );
    }
}
