//! What the hook does to one command (design `2026-12-06-ssh-reason-hook-design.md` §4 to §6): deny it, rewrite it,
//! or leave it as it is.

use super::config::{self, Config};
use super::ps::SINGLE_QUOTES;
use super::{
    Dialect, ENV_CLOUD_REASON, ENV_CLOUD_SOURCE, ENV_REASON, ENV_SOURCE, Simple, Word, detect, git,
};
use crate::args;
use crate::ssh::call::{self, REASON_MAX};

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

/// The outcome for `command` of a tool of `dialect`, whose call says `description`: a reason taken from it is marked
/// with `source` (`OPREASON_SSH_REASON_SOURCE`, such as `bash-description`). `place`: where the command runs, to tell a
/// git command that stays off SSH (§5.5); without it every counted git command counts.
pub fn rewrite(
    dialect: Dialect,
    command: &str,
    description: &str,
    source: &str,
    cfg: &Config,
    place: Option<&git::Place>,
) -> Outcome {
    if command.trim().is_empty() {
        return Outcome::Pass;
    }
    let given = mentions_reason(command, dialect);
    let given_cloud = mentions_cloud_reason(command, dialect);
    let simples = dialect.parse(command);
    if cfg.require
        && !given
        && let Some(simples) = &simples
        && let Some(seen) = find(dialect, command, simples, cfg, place)
    {
        return Outcome::Deny { seen };
    }
    let reason = reason_of(description);
    let can_lead = !(dialect == Dialect::Ps && must_lead(command));
    let fill = cfg.describe && !given && !reason.is_empty() && can_lead;
    let has_cloud = simples
        .as_ref()
        .is_some_and(|s| detect::find_cloud(s, cfg).is_some());
    let fill_cloud =
        cfg.cloud_reason && !given_cloud && !reason.is_empty() && can_lead && has_cloud;
    let mut inserts: Vec<(usize, String)> = Vec::new();
    if (fill || given || fill_cloud || given_cloud)
        && !cfg.forward.is_empty()
        && let Some(simples) = &simples
    {
        // what the command has set the reasons to so far, in the order the lexer ended its commands
        let mut known_ssh = Known::Unset;
        let mut known_cloud = Known::Unset;
        for s in simples {
            if let Some(k) = sets_var(dialect, s, ENV_REASON) {
                known_ssh = k;
            }
            if let Some(k) = sets_var(dialect, s, ENV_CLOUD_REASON) {
                known_cloud = k;
            }
            let filled_ssh = fill.then_some(reason.as_str());
            let filled_cloud = fill_cloud.then_some(reason.as_str());
            if let Some(insert) = forward_insert(
                dialect,
                s,
                cfg,
                filled_ssh,
                filled_cloud,
                source,
                &known_ssh,
                &known_cloud,
            ) {
                inserts.push(insert);
            }
        }
    }
    if !fill && !fill_cloud && inserts.is_empty() {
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
    let mut head = String::new();
    if fill {
        head.push_str(&prefix(dialect, &reason, source));
    }
    if fill_cloud {
        head.push_str(&cloud_prefix(
            dialect,
            &call::encode_reason(&reason),
            source,
        ));
    }
    if !head.is_empty() {
        out.insert_str(0, &head);
    }
    Outcome::Rewrite(out)
}

/// The first command of `simples` that visibly runs ssh, leaving out git commands that `place` shows to stay off SSH.
fn find(
    dialect: Dialect,
    command: &str,
    simples: &[Simple],
    cfg: &Config,
    place: Option<&git::Place>,
) -> Option<String> {
    let Some(place) = place.filter(|_| !git::mentions_config(command)) else {
        return detect::find(simples, cfg);
    };
    let dirs = git::dirs_before(simples, dialect);
    detect::find_except(simples, cfg, &mut |n, args| {
        let Some(Some(dirs)) = dirs.get(n) else {
            return false;
        };
        git::plan(args).is_some_and(|mut plan| {
            // Git Bash turns `/c/…` into `C:/…` for git.exe; the probe runs git without it
            for d in &mut plan.dirs {
                *d = git::windows_path(d, dialect);
            }
            git::stays_off_ssh(&plan, dirs, place)
        })
    })
}

/// A text as a reason: normalized as reasons are (control characters to spaces, runs of spaces folded, trimmed) and cut
/// to 500 characters.
pub fn reason_of(text: &str) -> String {
    args::clip(&args::normalize(text), REASON_MAX, "…")
}

/// The command mentions `OPREASON_SSH_REASON` as a whole word (any case in PowerShell): the agent gave a reason, or
/// does something with the variable.
pub fn mentions_reason(command: &str, dialect: Dialect) -> bool {
    mentions_var(command, dialect, ENV_REASON)
}

/// The command mentions `OPREASON_CLOUD_REASON` as a whole word (any case in PowerShell).
pub fn mentions_cloud_reason(command: &str, dialect: Dialect) -> bool {
    mentions_var(command, dialect, ENV_CLOUD_REASON)
}

fn mentions_var(command: &str, dialect: Dialect, var: &str) -> bool {
    let (hay, needle) = match dialect {
        Dialect::Sh => (command.to_owned(), var.to_owned()),
        Dialect::Ps => (command.to_ascii_lowercase(), var.to_ascii_lowercase()),
    };
    let mut from = 0;
    while let Some(at) = hay.get(from..).and_then(|h| h.find(&needle)) {
        let start = from + at;
        let end = start + needle.len();
        let prev = if start > 0 {
            hay.as_bytes()[start - 1]
        } else {
            b' '
        };
        let next = hay.as_bytes().get(end).copied().unwrap_or(b' ');
        if !(prev.is_ascii_alphanumeric() || prev == b'_')
            && !(next.is_ascii_alphanumeric() || next == b'_')
        {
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

/// The words put in front of the command: at its very start, outside anything, so that the quoting is the only thing
/// that keeps the description a string.
fn prefix(dialect: Dialect, reason: &str, source: &str) -> String {
    // the sources are op-reason's own words (`bash-description`): nothing to quote
    debug_assert!(
        source.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
        "{source}"
    );
    match dialect {
        Dialect::Sh => format!(
            "export {ENV_REASON}={} {ENV_SOURCE}={source}; ",
            sh_single(reason)
        ),
        Dialect::Ps => format!(
            "$env:{ENV_REASON} = {}; $env:{ENV_SOURCE} = '{source}'; ",
            ps_single(reason)
        ),
    }
}

/// The words put in front of a cloud command: `OPREASON_CLOUD_REASON` is already `pct:`-encoded UTF-8.
fn cloud_prefix(dialect: Dialect, encoded_reason: &str, source: &str) -> String {
    debug_assert!(
        source.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
        "{source}"
    );
    debug_assert!(config::inert_word(encoded_reason), "{encoded_reason}");
    match dialect {
        Dialect::Sh => {
            format!("export {ENV_CLOUD_REASON}='{encoded_reason}' {ENV_CLOUD_SOURCE}={source}; ")
        }
        Dialect::Ps => format!(
            "$env:{ENV_CLOUD_REASON} = '{encoded_reason}'; $env:{ENV_CLOUD_SOURCE} = '{source}'; "
        ),
    }
}

/// `s` in single quotes for a POSIX shell (bash, zsh): every `'` becomes `'\''`.
pub fn sh_single(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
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

/// What the command has set the reason to, as far as the hook can read it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Known {
    /// Nothing set it (or it was unset).
    Unset,
    /// A literal string.
    Literal(String),
    /// Something the hook cannot read: an expansion, an append.
    Unknown,
}

/// A Bash word that assigns `var` (`VAR=…`): its value when it is literal.
fn assigns_var(w: &Word, var: &str) -> Option<Known> {
    let n = w.assign?;
    let head = w.raw.get(..n)?;
    let (name, append) = match head.strip_suffix("+=") {
        Some(name) => (name, true),
        None => (head.strip_suffix('=')?, false),
    };
    if name != var {
        return None;
    }
    if append || !w.literal {
        return Some(Known::Unknown);
    }
    Some(Known::Literal(
        w.value.get(name.len() + 1..).unwrap_or("").to_owned(),
    ))
}

/// What a simple command leaves `var` at for the commands after it: an assignment without a command, `export`
/// and its kin, `unset` (Bash); `$env:<VAR> = '…'` (PowerShell). `None`: it does not touch it (a prefix
/// assignment applies to its own command only).
fn sets_var(dialect: Dialect, s: &Simple, var: &str) -> Option<Known> {
    let words = &s.words;
    match dialect {
        Dialect::Sh => {
            let program = words.iter().position(|w| w.assign.is_none());
            match program.map(|p| (p, words[p].value.as_str())) {
                None => words.iter().rev().find_map(|w| assigns_var(w, var)),
                Some((p, "export" | "declare" | "typeset" | "readonly" | "local")) => words
                    [p + 1..]
                    .iter()
                    .rev()
                    .find_map(|w| assigns_var(w, var)),
                Some((p, "unset")) => words[p + 1..]
                    .iter()
                    .any(|w| w.value == var)
                    .then_some(Known::Unset),
                Some(_) => None,
            }
        }
        Dialect::Ps => {
            let name = words.first()?.raw.get(5..)?;
            let marker = words.first()?.raw.to_ascii_lowercase().starts_with("$env:")
                && words.get(1).is_some_and(|w| w.raw == "=");
            if !marker || !name.eq_ignore_ascii_case(var) {
                return None;
            }
            Some(match words.get(2) {
                Some(v) if words.len() == 3 && v.literal => Known::Literal(v.value.clone()),
                _ => Known::Unknown,
            })
        }
    }
}

/// For a command of a tool of `forward`: where to write and what (§6.1). The reason goes as a literal, encoded so that
/// every character of what is written means nothing to a shell: `--env OPREASON_SSH_REASON=pct:Deploy%20it`; the
/// source, filled by part 1, as its plain value. Nothing when the hook cannot read the reason as a literal, or when
/// the tool's own words already pass it.
#[allow(clippy::too_many_arguments)]
fn forward_insert(
    dialect: Dialect,
    s: &Simple,
    cfg: &Config,
    filled_ssh: Option<&str>,
    filled_cloud: Option<&str>,
    source: &str,
    known_ssh: &Known,
    known_cloud: &Known,
) -> Option<(usize, String)> {
    let words = &s.words;
    let detect::Resolved::At(i) = detect::resolve(words, 0, cfg) else {
        return None;
    };
    let f = detect::forwarder(words, i, cfg)?;
    let last = words.get(i + f.command.len() - 1)?;
    let (_, at) = last.span?;
    let mut vars: Vec<(&str, String)> = Vec::new();
    let collect = |var: &'static str,
                   source_var: &'static str,
                   filled: Option<&str>,
                   known: &Known,
                   decode_first: bool,
                   vars: &mut Vec<(&str, String)>| {
        let own = words[i..]
            .iter()
            .take_while(|w| !(w.literal && w.value == "--"))
            .any(|w| mentions_var(&w.raw, dialect, var));
        if own {
            return;
        }
        let resolved = match filled {
            Some(description) => Some((description.to_owned(), Some(source))),
            None => {
                // a prefix assignment of this very command (`VAR='…' hc exec …`) comes first
                let prefixed = match dialect {
                    Dialect::Sh => words[..i].iter().rev().find_map(|w| assigns_var(w, var)),
                    Dialect::Ps => None,
                };
                match prefixed.unwrap_or_else(|| known.clone()) {
                    Known::Literal(v) => {
                        let plain = if decode_first {
                            call::decode_reason(&v)
                        } else {
                            v
                        };
                        Some((reason_of(&plain), None))
                    }
                    Known::Unset | Known::Unknown => None,
                }
            }
        };
        if let Some((reason, src)) = resolved
            && !reason.is_empty()
        {
            vars.push((var, call::encode_reason(&reason)));
            if let Some(src) = src {
                vars.push((source_var, src.to_owned()));
            }
        }
    };
    collect(
        ENV_REASON, ENV_SOURCE, filled_ssh, known_ssh, false, &mut vars,
    );
    collect(
        ENV_CLOUD_REASON,
        ENV_CLOUD_SOURCE,
        filled_cloud,
        known_cloud,
        true,
        &mut vars,
    );
    if vars.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (name, value) in vars {
        for template in &f.env {
            let arg = template.replace("{name}", name).replace("{value}", &value);
            // never anything a shell would read as more than text
            if !config::inert_word(&arg) {
                return None;
            }
            out.push(' ');
            out.push_str(&arg);
        }
    }
    Some((at, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`super::rewrite`] for Claude Code's tools: a reason from the description is marked as the tool's source.
    fn rewrite(dialect: Dialect, command: &str, description: &str, cfg: &Config) -> Outcome {
        super::rewrite(dialect, command, description, dialect.source(), cfg, None)
    }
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
        assert!(
            sh.starts_with(
                "export OPREASON_SSH_REASON='it'\\''s \"$HOME\" `id` $(id) \\ ; & | > ‘’ 日本 next' "
            ),
            "{sh}"
        );
        let Outcome::Rewrite(ps) = rewrite(Dialect::Ps, "true", nasty, &Config::default()) else {
            panic!()
        };
        assert!(
            ps.starts_with(
                "$env:OPREASON_SSH_REASON = 'it''s \"$HOME\" `id` $(id) \\ ; & | > ‘‘’’ 日本 next'; "
            ),
            "{ps}"
        );
        assert_eq!(ps_single("a’b"), "'a’’b'");
        assert_eq!(sh_single("a'b"), r"'a'\''b'");
    }

    #[test]
    fn long_descriptions_are_cut() {
        let Outcome::Rewrite(sh) = rw("true", &"x".repeat(2_000)) else {
            panic!()
        };
        assert!(sh.contains(&format!("'{}…'", "x".repeat(REASON_MAX))));
    }

    /// A description or a summary that holds characters that change the direction of text or are not drawn (design
    /// `2026-12-06-shown-text-and-ssh-facts-design.md` §2) gives a reason that shows their code points, as every reason
    /// does: in front of the command, and in what a forward tool gets.
    #[test]
    fn characters_that_hide_text_show_as_code_points() {
        assert_eq!(
            rewrite(
                Dialect::Sh,
                "hc exec --on m -- make deploy",
                "Deploy \u{202E}gnp.exe\u{200B}",
                &hc()
            ),
            Outcome::Rewrite(
                "export OPREASON_SSH_REASON='Deploy <U+202E>gnp.exe<U+200B>' \
                 OPREASON_SSH_REASON_SOURCE=bash-description; hc exec --env \
                 OPREASON_SSH_REASON=pct:Deploy%20%3CU%2B202E%3Egnp.exe%3CU%2B200B%3E --env \
                 OPREASON_SSH_REASON_SOURCE=bash-description --on m -- make deploy"
                    .into()
            )
        );
        assert_eq!(
            rewrite(
                Dialect::Ps,
                "./deploy.ps1",
                "Deploy \u{2066}it",
                &Config::default()
            ),
            Outcome::Rewrite(
                "$env:OPREASON_SSH_REASON = 'Deploy <U+2066>it'; $env:OPREASON_SSH_REASON_SOURCE = \
                 'powershell-description'; ./deploy.ps1"
                    .into()
            )
        );
        // Antigravity's summary of the command
        assert_eq!(
            super::rewrite(
                Dialect::Sh,
                "make deploy",
                "Build \u{202E}it",
                crate::hook::SOURCE_AGY,
                &Config::default(),
                None
            ),
            Outcome::Rewrite(
                "export OPREASON_SSH_REASON='Build <U+202E>it' OPREASON_SSH_REASON_SOURCE=agy-summary; make deploy"
                    .into()
            )
        );
    }

    #[test]
    fn forward_tools_get_the_reason_as_inert_text() {
        let cfg = hc();
        let run = |c: &str, d: &str| rewrite(Dialect::Sh, c, d, &cfg);
        assert_eq!(
            run("hc exec --on m -- make deploy", "Deploy it"),
            Outcome::Rewrite(
                "export OPREASON_SSH_REASON='Deploy it' OPREASON_SSH_REASON_SOURCE=bash-description; hc exec --env \
                 OPREASON_SSH_REASON=pct:Deploy%20it --env OPREASON_SSH_REASON_SOURCE=bash-description --on m -- make \
                 deploy"
                    .into()
            )
        );
        // a literal reason given in front of the tool, or earlier in the command
        assert_eq!(
            run("OPREASON_SSH_REASON='push the fix' hc exec --on m -- git push", "Push"),
            Outcome::Rewrite(
                "OPREASON_SSH_REASON='push the fix' hc exec --env OPREASON_SSH_REASON=pct:push%20the%20fix --on m -- \
                 git push"
                    .into()
            )
        );
        assert_eq!(
            run("export OPREASON_SSH_REASON=x; hc run --on m -- ls", "List"),
            Outcome::Rewrite(
                "export OPREASON_SSH_REASON=x; hc run --env OPREASON_SSH_REASON=pct:x --on m -- ls"
                    .into()
            )
        );
        assert_eq!(
            run("OPREASON_SSH_REASON=a; env OPREASON_SSH_REASON=b hc exec -- ls", "x"),
            Outcome::Rewrite(
                "OPREASON_SSH_REASON=a; env OPREASON_SSH_REASON=b hc exec --env OPREASON_SSH_REASON=pct:b -- ls"
                    .into()
            )
        );
        // a reason the hook cannot read as a literal is not passed on (rather than an empty one)
        for c in [
            "OPREASON_SSH_REASON=\"deploy to $HOST\" hc exec --on m -- git push",
            "hc exec --on m -- ls; echo $OPREASON_SSH_REASON",
            "export OPREASON_SSH_REASON=x; unset OPREASON_SSH_REASON; hc exec -- ls",
            "OPREASON_SSH_REASON+=x hc exec -- ls",
        ] {
            assert_eq!(run(c, "Deploy"), Outcome::Pass, "{c}");
        }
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
            two.matches("--env OPREASON_SSH_REASON=pct:List").count(),
            2,
            "{two}"
        );
        // inside a -c string: not written into
        let Outcome::Rewrite(inner) = run("bash -c 'hc exec --on a -- ls'", "List") else {
            panic!()
        };
        assert!(!inner.contains("--env"), "{inner}");
    }

    /// Whatever the description, what the hook adds after the words in front is made only of characters that no
    /// shell reads as more than text, so that a place the lexer misjudged can only get text.
    #[test]
    fn what_is_added_to_a_forward_tool_is_inert() {
        let cfg = hc();
        let nasty = "Deploy;echo${IFS}INJECTED \"$(touch MARK)\" `id` 'q' ‘q’ \\ 日本";
        for (dialect, command) in [
            (
                Dialect::Sh,
                "out=\"$( (cd /repo); bash -c \"true; hc exec --on m -- ls\" )\"; hc exec -- ls",
            ),
            (
                Dialect::Sh,
                "bash <<$EOF\necho start\n\nhc exec --on m -- ls\n$EOF\nhc run -- ls",
            ),
            (Dialect::Sh, "[[ $x =~ ^(a|b)$ ]] && hc exec -- ls"),
            (
                Dialect::Ps,
                "switch ($x) { a { hc exec -- ls } }; hc exec -- ls",
            ),
        ] {
            let Outcome::Rewrite(new) = rewrite(dialect, command, nasty, &cfg) else {
                panic!("{command}")
            };
            let after_prefix = &new[prefix(dialect, &reason_of(nasty), dialect.source()).len()..];
            // the original with only whole inert words added
            let mut rest = after_prefix;
            let mut original = command;
            while let Some(c) = original.chars().next() {
                if rest.starts_with(c) {
                    rest = &rest[c.len_utf8()..];
                    original = &original[c.len_utf8()..];
                } else {
                    let added = rest.find(c).map_or(rest, |k| &rest[..k]);
                    assert!(
                        added
                            .split(' ')
                            .all(|w| w.is_empty() || config::inert_word(w)),
                        "{command}: {added}"
                    );
                    rest = &rest[added.len()..];
                }
            }
            assert!(
                rest.split(' ')
                    .all(|w| w.is_empty() || config::inert_word(w)),
                "{new}"
            );
        }
    }

    #[test]
    fn forward_tools_in_powershell() {
        let cfg = hc();
        assert_eq!(
            rewrite(Dialect::Ps, "hc exec --on wsl -- make deploy", "Deploy \"it\"", &cfg),
            Outcome::Rewrite(
                "$env:OPREASON_SSH_REASON = 'Deploy \"it\"'; $env:OPREASON_SSH_REASON_SOURCE = \
                 'powershell-description'; hc exec --env OPREASON_SSH_REASON=pct:Deploy%20%22it%22 --env \
                 OPREASON_SSH_REASON_SOURCE=powershell-description --on wsl -- make deploy"
                    .into()
            )
        );
        assert_eq!(
            rewrite(Dialect::Ps, "$env:OPREASON_SSH_REASON = 'x y'; hc exec --on wsl -- ls", "List", &cfg),
            Outcome::Rewrite(
                "$env:OPREASON_SSH_REASON = 'x y'; hc exec --env OPREASON_SSH_REASON=pct:x%20y --on wsl -- ls".into()
            )
        );
        assert_eq!(
            rewrite(
                Dialect::Ps,
                "$env:OPREASON_SSH_REASON = $r; hc exec --on wsl -- ls",
                "List",
                &cfg
            ),
            Outcome::Pass,
            "not a literal: not passed on"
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
        assert!(mentions_cloud_reason(
            "OPREASON_CLOUD_REASON='pct:a' aws s3 ls",
            Dialect::Sh
        ));
        assert!(!mentions_cloud_reason(
            "OPREASON_CLOUD_REASON_SOURCE=x aws s3 ls",
            Dialect::Sh
        ));
        assert!(mentions_cloud_reason(
            "$Env:OpReason_Cloud_Reason = 'pct:x'",
            Dialect::Ps
        ));
    }

    #[test]
    fn cloud_commands_get_percent_encoded_cloud_reason_and_never_deny() {
        let cfg = Config::default();
        assert_eq!(
            rewrite(Dialect::Sh, "aws s3 ls", "List staging buckets", &cfg),
            Outcome::Rewrite(
                "export OPREASON_SSH_REASON='List staging buckets' OPREASON_SSH_REASON_SOURCE=bash-description; \
                 export OPREASON_CLOUD_REASON='pct:List%20staging%20buckets' OPREASON_CLOUD_REASON_SOURCE=bash-description; \
                 aws s3 ls"
                    .into()
            )
        );
        assert_eq!(
            rewrite(Dialect::Ps, "gcloud auth list", "Check GCP auth", &cfg),
            Outcome::Rewrite(
                "$env:OPREASON_SSH_REASON = 'Check GCP auth'; $env:OPREASON_SSH_REASON_SOURCE = 'powershell-description'; \
                 $env:OPREASON_CLOUD_REASON = 'pct:Check%20GCP%20auth'; $env:OPREASON_CLOUD_REASON_SOURCE = 'powershell-description'; \
                 gcloud auth list"
                    .into()
            )
        );
        // Japanese / special characters are percent-encoded cleanly
        let Outcome::Rewrite(ja) = rewrite(Dialect::Sh, "terraform plan", "本番の差分を確認", &cfg)
        else {
            panic!()
        };
        let want_pct = call::encode_reason("本番の差分を確認");
        assert!(
            ja.contains(&format!(
                "export OPREASON_CLOUD_REASON='{want_pct}' OPREASON_CLOUD_REASON_SOURCE=bash-description; terraform plan"
            )),
            "{ja}"
        );
        // No description: Pass, never Deny
        assert_eq!(rewrite(Dialect::Sh, "aws s3 ls", "", &cfg), Outcome::Pass);
        assert_eq!(
            rewrite(Dialect::Ps, "terraform apply", "", &cfg),
            Outcome::Pass
        );
        // describe: false still injects cloud reason for cloud commands, and leaves non-cloud alone
        let cloud_only = Config {
            describe: false,
            ..Config::default()
        };
        assert_eq!(
            rewrite(Dialect::Sh, "tofu plan", "Check plan", &cloud_only),
            Outcome::Rewrite(
                "export OPREASON_CLOUD_REASON='pct:Check%20plan' OPREASON_CLOUD_REASON_SOURCE=bash-description; tofu plan"
                    .into()
            )
        );
        assert_eq!(
            rewrite(Dialect::Sh, "ls -la", "List files", &cloud_only),
            Outcome::Pass
        );
        // cloud-reason: false disables cloud injection while keeping SSH description injection
        let no_cloud = Config {
            cloud_reason: false,
            ..Config::default()
        };
        assert_eq!(
            rewrite(Dialect::Sh, "aws s3 ls", "List buckets", &no_cloud),
            Outcome::Rewrite(
                "export OPREASON_SSH_REASON='List buckets' OPREASON_SSH_REASON_SOURCE=bash-description; aws s3 ls"
                    .into()
            )
        );
        // Already mentions OPREASON_CLOUD_REASON: do not overwrite it
        assert_eq!(
            rewrite(
                Dialect::Sh,
                "OPREASON_CLOUD_REASON='pct:custom' aws s3 ls",
                "List buckets",
                &cloud_only
            ),
            Outcome::Pass
        );
        assert_eq!(
            rewrite(
                Dialect::Ps,
                "$env:opreason_cloud_reason = 'pct:custom'; aws s3 ls",
                "List buckets",
                &cloud_only
            ),
            Outcome::Pass
        );
        // Extra cloud-commands
        let custom = Config {
            describe: false,
            cloud_commands: vec!["my-cloud".into()],
            ..Config::default()
        };
        assert_eq!(
            rewrite(Dialect::Sh, "my-cloud deploy", "Deploy app", &custom),
            Outcome::Rewrite(
                "export OPREASON_CLOUD_REASON='pct:Deploy%20app' OPREASON_CLOUD_REASON_SOURCE=bash-description; my-cloud deploy"
                    .into()
            )
        );
    }

    #[test]
    fn mixed_ssh_and_cloud_commands_and_forwarding() {
        let cfg = Config::default();
        // Visible SSH without OPREASON_SSH_REASON still denies even when cloud command is present
        assert_eq!(
            rewrite(
                Dialect::Sh,
                "git push && terraform apply",
                "Push and apply",
                &cfg
            ),
            Outcome::Deny {
                seen: "git push".into()
            }
        );
        // With OPREASON_SSH_REASON given, SSH passes and cloud reason is still injected
        assert_eq!(
            rewrite(
                Dialect::Sh,
                "export OPREASON_SSH_REASON='push repo'; git push && terraform apply",
                "Push and apply",
                &cfg
            ),
            Outcome::Rewrite(
                "export OPREASON_CLOUD_REASON='pct:Push%20and%20apply' OPREASON_CLOUD_REASON_SOURCE=bash-description; \
                 export OPREASON_SSH_REASON='push repo'; git push && terraform apply"
                    .into()
            )
        );
        // With both OPREASON_SSH_REASON and OPREASON_CLOUD_REASON given, Pass
        assert_eq!(
            rewrite(
                Dialect::Sh,
                "export OPREASON_SSH_REASON='push'; export OPREASON_CLOUD_REASON='pct:apply'; git push && terraform apply",
                "Push and apply",
                &cfg
            ),
            Outcome::Pass
        );
        // forward tool with cloud command gets both SSH and cloud env args
        let fwd = hc();
        let Outcome::Rewrite(r) = rewrite(
            Dialect::Sh,
            "hc exec --on m -- aws s3 ls",
            "List buckets",
            &fwd,
        ) else {
            panic!()
        };
        assert!(
            r.contains(
                "hc exec --env OPREASON_SSH_REASON=pct:List%20buckets --env OPREASON_SSH_REASON_SOURCE=bash-description \
                 --env OPREASON_CLOUD_REASON=pct:List%20buckets --env OPREASON_CLOUD_REASON_SOURCE=bash-description --on m -- aws s3 ls"
            ),
            "{r}"
        );
        // explicit pct:-encoded cloud reason is forwarded without double-encoding
        let Outcome::Rewrite(r) = rewrite(
            Dialect::Sh,
            "OPREASON_SSH_REASON='s' OPREASON_CLOUD_REASON='pct:Check%20S3' hc exec --on m -- aws s3 ls",
            "List",
            &fwd,
        ) else {
            panic!()
        };
        assert!(
            r.contains(
                "hc exec --env OPREASON_SSH_REASON=pct:s --env OPREASON_CLOUD_REASON=pct:Check%20S3 --on m"
            ),
            "{r}"
        );
    }

    #[test]
    fn a_git_command_that_stays_off_ssh_needs_no_reason() {
        use crate::hook::git::tests::{git, isolated, temp_repo};
        let root = temp_repo("rewrite");
        let Some(place) = isolated(&root) else {
            eprintln!("no git: skipped");
            return;
        };
        let https = root.join("https");
        let ssh = root.join("ssh");
        for (dir, url) in [
            (&https, "https://example.org/me/r.git"),
            (&ssh, "git@example.org:me/r.git"),
        ] {
            std::fs::create_dir_all(dir).unwrap();
            git(&place, dir, &["init", "-q"]);
            git(&place, dir, &["remote", "add", "origin", url]);
        }
        let run = |d: Dialect, c: &str| {
            super::rewrite(d, c, "Fetch", d.source(), &Config::default(), Some(&place))
        };
        let denied = |d: Dialect, c: &str| matches!(run(d, c), Outcome::Deny { .. });
        for c in [
            "git -C https fetch",
            "cd https && git push origin HEAD",
            "cd https && git pull && git -C ../https ls-remote origin",
            "git ls-remote https://example.org/other.git",
            "git clone https://example.org/me/r.git copy",
        ] {
            assert!(
                matches!(run(Dialect::Sh, c), Outcome::Rewrite(_)),
                "{c}: the description still fills the reason"
            );
        }
        for c in [
            "git -C ssh fetch",
            "git -C https fetch && git -C ssh push",
            "cd ssh && git push",
            "git fetch",
            "cd \"$D\" && git -C https fetch",
            "bash -c 'git -C https fetch'",
            "sudo git -C https fetch",
            "env -i git -C https fetch",
            "GIT_CONFIG_COUNT=0 git -C https fetch",
            "git -C https remote set-url origin git@example.org:r.git && git -C https push",
            "git -C https -c url.git@example.org:.insteadOf=https://example.org/ fetch",
            "git clone git@example.org:me/r.git",
        ] {
            assert!(denied(Dialect::Sh, c), "{c}");
        }
        assert!(!denied(Dialect::Ps, "Set-Location https; git fetch"));
        assert!(!denied(Dialect::Ps, "$out = git -C https fetch 2>&1"));
        assert!(denied(Dialect::Ps, "Set-Location ssh; git fetch"));
        if cfg!(windows) {
            // Git Bash's paths: /c/Users/…
            let p = https.to_string_lossy().replace('\\', "/");
            let msys = format!("/{}{}", p[..1].to_ascii_lowercase(), &p[2..]);
            assert!(
                !denied(Dialect::Sh, &format!("git -C '{msys}' fetch")),
                "{msys}"
            );
            assert!(
                !denied(Dialect::Sh, &format!("cd '{msys}' && git fetch")),
                "{msys}"
            );
        }
        assert!(denied(
            Dialect::Ps,
            "$env:GIT_CONFIG_COUNT = 0; git -C https fetch"
        ));
        // without a place, as before
        assert!(matches!(
            super::rewrite(
                Dialect::Sh,
                "git -C https fetch",
                "x",
                "bash-description",
                &Config::default(),
                None
            ),
            Outcome::Deny { .. }
        ));
        let _ = std::fs::remove_dir_all(&root);
    }
}
