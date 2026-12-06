//! What the hook does to one command (design `2026-12-06-ssh-reason-hook-design.md` §4 to §6): deny it, rewrite it,
//! or leave it as it is.

use super::config::Config;
use super::ps::SINGLE_QUOTES;
use super::{Dialect, ENV_REASON, ENV_SOURCE, Simple, detect, ps};
use crate::args;
use crate::ssh::call::REASON_MAX;

/// The hook's answer for a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Leave it as it is.
    Pass,
    /// Deny it: it visibly runs ssh (`seen`, such as `git push`) and gives no reason.
    Deny { seen: String },
    /// Run this command instead.
    Rewrite(String),
}

/// The outcome for `command` of a tool of `dialect`, whose call says `description`.
pub fn rewrite(dialect: Dialect, command: &str, description: &str, cfg: &Config) -> Outcome {
    let given = mentions_reason(command, dialect);
    let simples = dialect.parse(command);
    if cfg.require
        && !given
        && let Some(simples) = &simples
        && let Some(seen) = detect::find(simples, cfg)
    {
        return Outcome::Deny { seen };
    }
    let reason = reason_of(description, dialect);
    let fill = cfg.describe
        && !given
        && !reason.is_empty()
        && !(dialect == Dialect::Ps && must_lead(command));
    let mut inserts: Vec<(usize, String)> = Vec::new();
    if (fill || given)
        && let Some(simples) = &simples
    {
        inserts = simples
            .iter()
            .filter_map(|s| forward_insert(dialect, s, cfg, fill))
            .collect();
    }
    if !fill && inserts.is_empty() {
        return Outcome::Pass;
    }
    let mut out = command.to_owned();
    inserts.sort_by_key(|x| std::cmp::Reverse(x.0));
    inserts.dedup_by_key(|x| x.0);
    for (at, text) in inserts {
        if out.is_char_boundary(at) {
            out.insert_str(at, &text);
        }
    }
    if fill {
        out.insert_str(0, &prefix(dialect, &reason));
    }
    Outcome::Rewrite(out)
}

/// The description as a reason: normalized as reasons are (control characters to spaces, runs of spaces folded,
/// trimmed) and cut to 500 characters. For PowerShell, `"` becomes `'` and trailing backslashes go: Windows PowerShell
/// 5.1 passes such values to programs without escaping them (`hc exec --env …`).
pub fn reason_of(description: &str, dialect: Dialect) -> String {
    let mut r = args::clip(&args::normalize(description), REASON_MAX, "…");
    if dialect == Dialect::Ps {
        r = r.replace('"', "'");
        while r.ends_with('\\') {
            r.pop();
        }
        r = r.trim_end().to_owned();
    }
    r
}

/// The command mentions `OPREASON_SSH_REASON` as a whole word (any case in PowerShell): the agent gave a reason, or
/// does something with the variable.
pub fn mentions_reason(command: &str, dialect: Dialect) -> bool {
    let (hay, needle) = match dialect {
        Dialect::Sh => (command.to_owned(), ENV_REASON.to_owned()),
        Dialect::Ps => (
            command.to_ascii_lowercase(),
            ENV_REASON.to_ascii_lowercase(),
        ),
    };
    let mut from = 0;
    while let Some(at) = hay.get(from..).and_then(|h| h.find(&needle)) {
        let end = from + at + needle.len();
        let next = hay.as_bytes().get(end).copied().unwrap_or(b' ');
        if !(next.is_ascii_alphanumeric() || next == b'_') {
            return true;
        }
        from = end;
    }
    false
}

/// A PowerShell script that starts with `using` or `param`, which must come first.
fn must_lead(command: &str) -> bool {
    let mut rest = command;
    loop {
        rest = rest.trim_start();
        if let Some(r) = rest.strip_prefix("<#") {
            rest = r.find("#>").map_or("", |e| &r[e + 2..]);
        } else if rest.starts_with('#') {
            rest = rest.find('\n').map_or("", |e| &rest[e..]);
        } else {
            break;
        }
    }
    let head: String = rest
        .chars()
        .take(6)
        .collect::<String>()
        .to_ascii_lowercase();
    let word_then = |w: &str| {
        head.strip_prefix(w).is_some_and(|after| {
            after.is_empty() || after.starts_with(|c: char| c.is_whitespace() || c == '(')
        })
    };
    word_then("using") || word_then("param")
}

/// The words put in front of the command.
fn prefix(dialect: Dialect, reason: &str) -> String {
    match dialect {
        Dialect::Sh => format!(
            "export {ENV_REASON}={} {ENV_SOURCE}={}; ",
            sh_single(reason),
            dialect.source()
        ),
        Dialect::Ps => format!(
            "$env:{ENV_REASON} = {}; $env:{ENV_SOURCE} = '{}'; ",
            ps_single(reason),
            dialect.source()
        ),
    }
}

/// `s` in single quotes for a POSIX shell (bash, zsh): every `'` becomes `'\''`.
pub fn sh_single(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// `s` as one word for a POSIX shell: as it is when it is made only of `[A-Za-z0-9_./:=@%+,-]` (and does not start
/// with `=`, which zsh expands), otherwise in single quotes.
pub fn sh_word(s: &str) -> String {
    let plain = !s.is_empty()
        && !s.starts_with('=')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_./:=@%+,-".contains(&b));
    if plain { s.to_owned() } else { sh_single(s) }
}

/// `s` in single quotes for PowerShell: every single-quote character (`'` and the typographic `‘ ’ ‚ ‛`, which
/// PowerShell reads as quotes too) is doubled.
pub fn ps_single(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if SINGLE_QUOTES.contains(&c) {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// Text inside PowerShell's double quotes: the backquote, `$` and the double-quote characters are escaped.
fn ps_double_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c == '`' || c == '$' || ps::DOUBLE_QUOTES.contains(&c) {
            out.push('`');
        }
        out.push(c);
    }
    out
}

/// `s` as one PowerShell word: bare when it is made only of `[A-Za-z0-9_./:=-]` (and is not `--%`), otherwise in
/// single quotes.
fn ps_word(s: &str) -> String {
    let plain = !s.is_empty()
        && s != "--%"
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_./:=-".contains(&b));
    if plain { s.to_owned() } else { ps_single(s) }
}

/// For a command of a tool of `forward`: where to write and what, so that the reason (and, filled by part 1, its
/// source) goes with it (§6.1).
fn forward_insert(
    dialect: Dialect,
    s: &Simple,
    cfg: &Config,
    fill: bool,
) -> Option<(usize, String)> {
    let words = &s.words;
    let detect::Resolved::At(i) = detect::resolve(words, 0, cfg) else {
        return None;
    };
    let f = detect::forwarder(words, i, cfg)?;
    let last = words.get(i + f.command.len() - 1)?;
    let (_, at) = last.span?;
    let own = words[i..]
        .iter()
        .take_while(|w| !(w.literal && w.value == "--"))
        .any(|w| mentions_reason(&w.raw, dialect));
    if own {
        return None;
    }
    let mut vars = vec![ENV_REASON];
    if fill {
        vars.push(ENV_SOURCE);
    }
    let mut out = String::new();
    for name in vars {
        let value = value_text(dialect, name, &words[..i], fill);
        for template in &f.env {
            out.push(' ');
            out.push_str(&argument(dialect, template, name, &value));
        }
    }
    Some((at, out))
}

/// How the value of `name` is written into an argument: a reference to the variable, or (Bash) the literal value of
/// a prefix assignment of the command itself, which applies to the command's environment, not to its arguments.
fn value_text(dialect: Dialect, name: &str, before: &[super::Word], fill: bool) -> String {
    match dialect {
        Dialect::Ps => format!("${{env:{name}}}"),
        Dialect::Sh => {
            let prefix = format!("{name}=");
            let assigned = before
                .iter()
                .rev()
                .find(|w| w.assign.is_some() && w.raw.starts_with(&prefix));
            match assigned {
                Some(w) if !fill && w.literal => {
                    sh_single(w.value.get(prefix.len()..).unwrap_or(""))
                }
                _ => format!("\"${{{name}}}\""),
            }
        }
    }
}

/// One argument of a `forward` template for `name`, with `{value}` written as `value` (shell text).
fn argument(dialect: Dialect, template: &str, name: &str, value: &str) -> String {
    let parts: Vec<String> = template
        .split("{value}")
        .map(|p| p.replace("{name}", name))
        .collect();
    if parts.len() == 1 {
        return match dialect {
            Dialect::Sh => sh_word(&parts[0]),
            Dialect::Ps => ps_word(&parts[0]),
        };
    }
    match dialect {
        Dialect::Sh => parts
            .iter()
            .map(|p| {
                if p.is_empty() {
                    String::new()
                } else {
                    sh_word(p)
                }
            })
            .collect::<Vec<_>>()
            .join(value),
        Dialect::Ps => {
            let inner = parts
                .iter()
                .map(|p| ps_double_text(p))
                .collect::<Vec<_>>()
                .join(value);
            format!("\"{inner}\"")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook::config::Forward;

    fn hc() -> Config {
        Config {
            forward: vec![
                Forward {
                    command: vec!["hc".into(), "exec".into()],
                    env: vec!["--env".into(), "{name}={value}".into()],
                },
                Forward {
                    command: vec!["hc".into(), "run".into()],
                    env: vec!["--env".into(), "{name}={value}".into()],
                },
            ],
            ..Config::default()
        }
    }

    fn rw(command: &str, description: &str) -> Outcome {
        rewrite(Dialect::Sh, command, description, &Config::default())
    }

    #[test]
    fn fills_the_reason_from_the_description() {
        assert_eq!(
            rw("make deploy", "Deploy the staging site"),
            Outcome::Rewrite(
                "export OPREASON_SSH_REASON='Deploy the staging site' OPREASON_SSH_REASON_SOURCE=bash-description; make deploy"
                    .into()
            )
        );
        assert_eq!(
            rewrite(Dialect::Ps, "./deploy.ps1", "Deploy it", &Config::default()),
            Outcome::Rewrite(
                "$env:OPREASON_SSH_REASON = 'Deploy it'; $env:OPREASON_SSH_REASON_SOURCE = 'powershell-description'; ./deploy.ps1"
                    .into()
            )
        );
    }

    #[test]
    fn leaves_commands_that_mention_the_reason_or_have_no_description() {
        assert_eq!(
            rw("OPREASON_SSH_REASON='push it' git push", "Push"),
            Outcome::Pass
        );
        assert_eq!(
            rw("export OPREASON_SSH_REASON=x; make", "Make"),
            Outcome::Pass
        );
        assert_eq!(rw("make", ""), Outcome::Pass);
        assert_eq!(rw("make", " \n\t "), Outcome::Pass);
        assert_eq!(
            rewrite(
                Dialect::Ps,
                "$env:opreason_ssh_reason = 'x'; git push",
                "Push",
                &Config::default()
            ),
            Outcome::Pass
        );
        // the source variable alone is not the reason
        assert!(matches!(
            rw("echo $OPREASON_SSH_REASON_SOURCE", "Show"),
            Outcome::Rewrite(_)
        ));
        // using and param must come first in a script
        assert_eq!(
            rewrite(
                Dialect::Ps,
                "# setup\nusing namespace System.IO\nls",
                "List",
                &Config::default()
            ),
            Outcome::Pass
        );
        assert_eq!(
            rewrite(Dialect::Ps, "param($x)\nls", "List", &Config::default()),
            Outcome::Pass
        );
        // describe off
        let off = Config {
            describe: false,
            ..Config::default()
        };
        assert_eq!(rewrite(Dialect::Sh, "make", "Make", &off), Outcome::Pass);
    }

    #[test]
    fn denies_a_visible_ssh_without_a_reason() {
        assert_eq!(
            rw("cd repo && git push origin main", "Push the fix"),
            Outcome::Deny {
                seen: "git push".into()
            }
        );
        assert_eq!(
            rw(
                "OPREASON_SSH_REASON='push the fix to github.com' git push",
                "Push"
            ),
            Outcome::Pass
        );
        let off = Config {
            require: false,
            ..Config::default()
        };
        assert!(matches!(
            rewrite(Dialect::Sh, "ssh host", "Check", &off),
            Outcome::Rewrite(_)
        ));
        // a command the lexer cannot follow is not denied (and still gets the reason)
        assert!(matches!(
            rw("ssh host 'unterminated", "x"),
            Outcome::Rewrite(_)
        ));
    }

    #[test]
    fn quotes_survive() {
        let nasty = "it's \"$HOME\" `id` $(id) \\ ; & | > ‘’ 日本\nnext";
        let Outcome::Rewrite(sh) = rw("true", nasty) else {
            panic!()
        };
        assert!(sh.starts_with(
            "export OPREASON_SSH_REASON='it'\\''s \"$HOME\" `id` $(id) \\ ; & | > ‘’ 日本 next' "
        ), "{sh}");
        let Outcome::Rewrite(ps) = rewrite(Dialect::Ps, "true", nasty, &Config::default()) else {
            panic!()
        };
        assert!(ps.starts_with(
            "$env:OPREASON_SSH_REASON = 'it''s ''$HOME'' `id` $(id) \\ ; & | > ‘‘’’ 日本 next'; "
        ), "{ps}");
        assert_eq!(ps_single("a’b"), "'a’’b'");
        assert_eq!(sh_word("--env"), "--env");
        assert_eq!(sh_word("=x"), "'=x'");
        assert_eq!(sh_word("a b"), "'a b'");
    }

    #[test]
    fn long_descriptions_are_cut() {
        let Outcome::Rewrite(sh) = rw("true", &"x".repeat(2_000)) else {
            panic!()
        };
        assert!(sh.contains(&format!("'{}…'", "x".repeat(REASON_MAX))));
    }

    #[test]
    fn forward_tools_get_the_reason() {
        let cfg = hc();
        let run = |c: &str, d: &str| rewrite(Dialect::Sh, c, d, &cfg);
        assert_eq!(
            run("hc exec --on m -- make deploy", "Deploy"),
            Outcome::Rewrite(
                "export OPREASON_SSH_REASON='Deploy' OPREASON_SSH_REASON_SOURCE=bash-description; hc exec --env \
                 OPREASON_SSH_REASON=\"${OPREASON_SSH_REASON}\" --env \
                 OPREASON_SSH_REASON_SOURCE=\"${OPREASON_SSH_REASON_SOURCE}\" --on m -- make deploy"
                    .into()
            )
        );
        // a reason given in front of the tool is copied as written
        assert_eq!(
            run("OPREASON_SSH_REASON='push the fix' hc exec --on m -- git push", "Push"),
            Outcome::Rewrite(
                "OPREASON_SSH_REASON='push the fix' hc exec --env OPREASON_SSH_REASON='push the fix' --on m -- git push"
                    .into()
            )
        );
        // a reason given earlier is referred to
        assert_eq!(
            run("export OPREASON_SSH_REASON=x; hc run --on m -- ls", "List"),
            Outcome::Rewrite(
                "export OPREASON_SSH_REASON=x; hc run --env OPREASON_SSH_REASON=\"${OPREASON_SSH_REASON}\" --on m -- ls"
                    .into()
            )
        );
        // the tool already passes it
        assert_eq!(
            run(
                "hc exec --env OPREASON_SSH_REASON=x --on m -- git push",
                "Push"
            ),
            Outcome::Pass
        );
        // visible ssh through the tool, without a reason: denied
        assert_eq!(
            run("hc exec --on m -- git push", "Push"),
            Outcome::Deny {
                seen: "git push".into()
            }
        );
        // inside $( … ), and two tools in one command
        let Outcome::Rewrite(two) = run("x=$(hc exec --on a -- ls) && hc run --on b -- ls", "List")
        else {
            panic!()
        };
        assert_eq!(
            two.matches("--env OPREASON_SSH_REASON=").count(),
            2,
            "{two}"
        );
        // inside a -c string: not written into
        let Outcome::Rewrite(inner) = run("bash -c 'hc exec --on a -- ls'", "List") else {
            panic!()
        };
        assert!(!inner.contains("--env"), "{inner}");
    }

    #[test]
    fn forward_tools_in_powershell() {
        let cfg = hc();
        assert_eq!(
            rewrite(Dialect::Ps, "hc exec --on wsl -- make deploy", "Deploy \"it\"", &cfg),
            Outcome::Rewrite(
                "$env:OPREASON_SSH_REASON = 'Deploy ''it'''; $env:OPREASON_SSH_REASON_SOURCE = 'powershell-description'; \
                 hc exec --env \"OPREASON_SSH_REASON=${env:OPREASON_SSH_REASON}\" --env \
                 \"OPREASON_SSH_REASON_SOURCE=${env:OPREASON_SSH_REASON_SOURCE}\" --on wsl -- make deploy"
                    .into()
            )
        );
        assert_eq!(
            rewrite(Dialect::Ps, "$env:OPREASON_SSH_REASON = 'x'; hc exec --on wsl -- ls", "List", &cfg),
            Outcome::Rewrite(
                "$env:OPREASON_SSH_REASON = 'x'; hc exec --env \"OPREASON_SSH_REASON=${env:OPREASON_SSH_REASON}\" --on wsl -- ls"
                    .into()
            )
        );
    }

    #[test]
    fn mentions() {
        assert!(mentions_reason("OPREASON_SSH_REASON=x ssh h", Dialect::Sh));
        assert!(!mentions_reason(
            "OPREASON_SSH_REASON_SOURCE=x ssh h",
            Dialect::Sh
        ));
        assert!(!mentions_reason("opreason_ssh_reason=x ssh h", Dialect::Sh));
        assert!(mentions_reason(
            "$Env:OpReason_Ssh_Reason = 'x'",
            Dialect::Ps
        ));
        assert!(mentions_reason(
            "a OPREASON_SSH_REASON_X OPREASON_SSH_REASON",
            Dialect::Sh
        ));
    }
}
