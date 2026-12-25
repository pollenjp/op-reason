//! The commands that visibly run ssh (design `2026-12-06-ssh-reason-hook-design.md` §5.1), and the program a simple
//! command runs once wrappers, environment runners and shells' `-c` strings are looked through.

use super::config::{Config, Forward, cloud_program_name, program_name};
use super::{DEFAULT_CLOUD_COMMANDS, DEPTH_MAX, Dialect, Simple, Word, ps, sh};

/// The first command of `simples` that visibly runs ssh, as a short label (`ssh`, `git push`, `ansible-playbook`).
pub fn find(simples: &[Simple], cfg: &Config) -> Option<String> {
    find_except(simples, cfg, &mut |_, _| false)
}

/// Like [`find`], but a git command that runs here as a simple command of its own (not in a `-c` string, not after a
/// tool of `forward`) does not count when `off_ssh(n, args)` says that it stays off SSH: `n` is the index of its simple
/// command, `args` git's arguments (§5.5).
pub fn find_except(
    simples: &[Simple],
    cfg: &Config,
    off_ssh: &mut dyn FnMut(usize, &[Word]) -> bool,
) -> Option<String> {
    simples
        .iter()
        .enumerate()
        .find_map(|(n, s)| in_words(&s.words, 0, cfg, 0, &mut |args| off_ssh(n, args)))
}

/// The first command of `simples` that runs the 1Password CLI itself (`op`, `op.exe`, its full path), as a short label
/// (`op item create`). It is looked for as [`find`] looks for ssh: through assignments, wrappers, environment runners
/// and shells' command strings, but not into the command of a tool of `forward`, which runs on another machine (where
/// `op` may be op-reason). A call that asks 1Password nothing does not count: `op` alone, and the help and version
/// calls that op-reason runs without a reason (`op --version`, `op --help`, `op help …`, `op <command> --help`).
pub fn find_op(simples: &[Simple], cfg: &Config) -> Option<String> {
    simples
        .iter()
        .find_map(|s| op_in_words(&s.words, 0, cfg, 0))
}

fn op_in_words(words: &[Word], from: usize, cfg: &Config, depth: usize) -> Option<String> {
    if depth > DEPTH_MAX {
        return None;
    }
    match resolve(words, from, cfg) {
        Resolved::At(i) => {
            let words = words.get(i..)?;
            if program_name(&words.first()?.value) != "op" {
                return None;
            }
            let args: Vec<String> = words[1..].iter().map(|w| w.value.clone()).collect();
            if args.is_empty() || crate::args::is_help(&args) {
                return None;
            }
            // op and its command (the first two words that are not flags, nor values of op's global flags)
            let mut label = vec!["op"];
            let mut k = 1;
            while let Some(w) = words.get(k).filter(|w| w.literal && w.value != "--") {
                let v = w.value.as_str();
                if label.len() == 3 {
                    break;
                }
                if v == "--account" || crate::refs::GLOBAL_VALUE_FLAGS.contains(&v) {
                    k += 2;
                    continue;
                }
                if !v.starts_with('-') {
                    label.push(v);
                }
                k += 1;
            }
            Some(label.join(" "))
        }
        Resolved::Text(text, d) => {
            let inner = match d {
                Dialect::Sh => sh::parse_at(&text, false, depth + 1),
                Dialect::Ps => ps::parse_at(&text, false, depth + 1),
            }?;
            inner
                .iter()
                .find_map(|s| op_in_words(&s.words, 0, cfg, depth + 1))
        }
        Resolved::Nothing => None,
    }
}

/// The first command of `simples` that runs a cloud CLI (`aws`, `gcloud`, `terraform`, `tofu`, `terragrunt`,
/// `op-reason-cloud`, or an entry of `cloud-commands`), looking through assignments, wrappers, environment runners,
/// shells' `-c` strings and the command after `--` of a tool of `forward`.
pub fn find_cloud(simples: &[Simple], cfg: &Config) -> Option<String> {
    simples
        .iter()
        .find_map(|s| cloud_in_words(&s.words, 0, cfg, 0))
}

fn cloud_in_words(words: &[Word], from: usize, cfg: &Config, depth: usize) -> Option<String> {
    if depth > DEPTH_MAX {
        return None;
    }
    match resolve(words, from, cfg) {
        Resolved::At(i) => {
            let args = words.get(i..)?;
            let name = cloud_program_name(&args.first()?.value);
            if DEFAULT_CLOUD_COMMANDS.contains(&name.as_str()) || cfg.cloud_commands.contains(&name)
            {
                return Some(name);
            }
            let f = forwarder(words, i, cfg)?;
            let after = i + f.command.len();
            let dashes = words
                .get(after..)?
                .iter()
                .position(|w| w.literal && w.value == "--")?;
            cloud_in_words(words, after + dashes + 1, cfg, depth + 1)
        }
        Resolved::Text(text, d) => {
            let inner = match d {
                Dialect::Sh => sh::parse_at(&text, false, depth + 1),
                Dialect::Ps => ps::parse_at(&text, false, depth + 1),
            }?;
            inner
                .iter()
                .find_map(|s| cloud_in_words(&s.words, 0, cfg, depth + 1))
        }
        Resolved::Nothing => None,
    }
}

/// What a simple command runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// The program is the word at this index, its arguments follow.
    At(usize),
    /// A command string run by a shell (`bash -c '…'`, `eval …`, `pwsh -c '…'`, `flock … -c '…'`).
    Text(String, Dialect),
    /// Nothing the hook can see: no words, a program made of expansions.
    Nothing,
}

fn in_words(
    words: &[Word],
    from: usize,
    cfg: &Config,
    depth: usize,
    off_ssh: &mut dyn FnMut(&[Word]) -> bool,
) -> Option<String> {
    if depth > DEPTH_MAX {
        return None;
    }
    match resolve(words, from, cfg) {
        Resolved::At(i) => {
            let args = words.get(i..)?;
            if let Some(label) = ssh_label(args, cfg) {
                // git itself, after assignments only: a wrapper may change the user, the variables or the directory
                // (`sudo`, `env -i`, `nix develop`) or add arguments (`xargs`)
                let git = label.starts_with("git ")
                    && program_name(&args[0].value) == "git"
                    && words[from..i].iter().all(|w| w.assign.is_some());
                if depth == 0 && git && off_ssh(&args[1..]) {
                    return None;
                }
                return Some(label);
            }
            // a tool of `forward`: the command after `--` runs elsewhere
            let f = forwarder(words, i, cfg)?;
            let after = i + f.command.len();
            let dashes = words
                .get(after..)?
                .iter()
                .position(|w| w.literal && w.value == "--")?;
            in_words(words, after + dashes + 1, cfg, depth + 1, &mut |_| false)
        }
        Resolved::Text(text, d) => {
            let inner = match d {
                Dialect::Sh => sh::parse_at(&text, false, depth + 1),
                Dialect::Ps => ps::parse_at(&text, false, depth + 1),
            }?;
            inner
                .iter()
                .find_map(|s| in_words(&s.words, 0, cfg, depth + 1, &mut |_| false))
        }
        Resolved::Nothing => None,
    }
}

/// The tool of `forward` whose words start at `words[i]`.
pub fn forwarder<'c>(words: &[Word], i: usize, cfg: &'c Config) -> Option<&'c Forward> {
    let first = words.get(i)?;
    if !first.literal {
        return None;
    }
    let name = program_name(&first.value);
    cfg.forward.iter().find(|f| {
        f.command.first() == Some(&name)
            && f.command.iter().enumerate().skip(1).all(|(k, want)| {
                words
                    .get(i + k)
                    .is_some_and(|w| w.literal && &w.value == want)
            })
    })
}

fn is_name_value(v: &str) -> bool {
    sh::assignment(v).is_some()
}

/// The index of the first word from `i` that is not an option of a wrapper: words that start with `-` are skipped,
/// and the word after one of `valued` too; `--` ends the options.
fn skip_options(words: &[Word], mut i: usize, valued: &[&str]) -> usize {
    while let Some(w) = words.get(i) {
        let v = w.value.as_str();
        if v == "--" {
            return i + 1;
        }
        if !v.starts_with('-') || v == "-" {
            break;
        }
        i += if valued.contains(&v) { 2 } else { 1 };
    }
    i
}

/// Skips `NAME=VALUE` words (of `env` and `sudo`).
fn skip_assignments(words: &[Word], mut i: usize) -> usize {
    while words.get(i).is_some_and(|w| is_name_value(&w.value)) {
        i += 1;
    }
    i
}

/// The literal values of `words`, joined by spaces, when all are literal.
fn joined(words: &[Word]) -> Option<String> {
    words
        .iter()
        .map(|w| w.literal.then_some(w.value.as_str()))
        .collect::<Option<Vec<_>>>()
        .map(|v| v.join(" "))
}

/// What the simple command `words` runs, looking from `from` through leading assignments, wrappers, environment
/// runners and shells' command strings. A tool of `forward` is a program of its own here.
pub fn resolve(words: &[Word], from: usize, cfg: &Config) -> Resolved {
    let mut i = from;
    for _ in 0..16 {
        while words.get(i).is_some_and(|w| w.assign.is_some()) {
            i += 1;
        }
        let Some(w) = words.get(i) else {
            return Resolved::Nothing;
        };
        if !w.literal {
            return Resolved::Nothing;
        }
        if forwarder(words, i, cfg).is_some() {
            return Resolved::At(i);
        }
        let next = |k: usize| words.get(i + k).map(|w| w.value.as_str());
        let name = program_name(&w.value);
        i = match name.as_str() {
            "env" => skip_assignments(
                words,
                skip_options(
                    words,
                    i + 1,
                    &["-u", "--unset", "-C", "--chdir", "-S", "--split-string"],
                ),
            ),
            "sudo" => skip_assignments(
                words,
                skip_options(
                    words,
                    i + 1,
                    &[
                        "-u",
                        "-g",
                        "-h",
                        "-p",
                        "-C",
                        "-D",
                        "-r",
                        "-t",
                        "-U",
                        "-T",
                        "--user",
                        "--group",
                        "--host",
                        "--prompt",
                        "--chdir",
                        "--role",
                        "--type",
                        "--other-user",
                        "--close-from",
                        "--command-timeout",
                    ],
                ),
            ),
            "doas" => skip_options(words, i + 1, &["-u", "-C"]),
            "nohup" | "chronic" | "builtin" | "unbuffer" | "setsid" => {
                skip_options(words, i + 1, &[])
            }
            "command" => {
                // `-v` and `-V` (also among other letters: `-pv`) look a command up
                let lookup = words[i + 1..]
                    .iter()
                    .take_while(|w| w.value.starts_with('-') && w.value != "--")
                    .any(|w| w.value.contains(['v', 'V']));
                if lookup {
                    return Resolved::Nothing;
                }
                skip_options(words, i + 1, &[])
            }
            "exec" => skip_options(words, i + 1, &["-a"]),
            "time" => skip_options(words, i + 1, &["-f", "--format", "-o", "--output"]),
            "nice" => skip_options(words, i + 1, &["-n", "--adjustment"]),
            "ionice" => skip_options(words, i + 1, &["-c", "--class", "-n", "--classdata"]),
            "stdbuf" => skip_options(
                words,
                i + 1,
                &["-i", "-o", "-e", "--input", "--output", "--error"],
            ),
            "timeout" => skip_options(words, i + 1, &["-s", "--signal", "-k", "--kill-after"]) + 1,
            "xargs" => skip_options(
                words,
                i + 1,
                &[
                    "-I",
                    "-L",
                    "-n",
                    "-P",
                    "-s",
                    "-d",
                    "-E",
                    "-a",
                    "--arg-file",
                    "--delimiter",
                    "--max-args",
                    "--max-procs",
                    "--max-chars",
                    "--max-lines",
                    "--eof",
                    "--process-slot-var",
                ],
            ),
            "watch" => skip_options(words, i + 1, &["-n", "--interval", "-q", "--equexit"]),
            "sshpass" => skip_options(words, i + 1, &["-p", "-f", "-d", "-P"]),
            "flock" => {
                let file = skip_options(
                    words,
                    i + 1,
                    &["-w", "--timeout", "-E", "--conflict-exit-code"],
                );
                match words.get(file + 1).map(|w| w.value.as_str()) {
                    Some("-c" | "--command") => {
                        return match words.get(file + 2) {
                            Some(c) if c.literal => Resolved::Text(c.value.clone(), Dialect::Sh),
                            _ => Resolved::Nothing,
                        };
                    }
                    _ => file + 1,
                }
            }
            "nix" if matches!(next(1), Some("develop" | "shell")) => {
                match words[i..]
                    .iter()
                    .position(|w| w.value == "--command" || w.value == "-c")
                {
                    Some(k) => i + k + 1,
                    None => return Resolved::Nothing,
                }
            }
            "uv" | "poetry" | "pipenv" if next(1) == Some("run") => skip_options(
                words,
                i + 2,
                &[
                    "--with",
                    "--with-editable",
                    "--with-requirements",
                    "--python",
                    "-p",
                    "--project",
                    "--directory",
                    "--package",
                    "--extra",
                    "--group",
                    "--env-file",
                    "--index",
                    "--default-index",
                    "--index-url",
                    "--extra-index-url",
                    "--find-links",
                    "-f",
                ],
            ),
            "bundle" if next(1) == Some("exec") => i + 2,
            "mise" if matches!(next(1), Some("exec" | "x")) => {
                match words[i..].iter().position(|w| w.value == "--") {
                    Some(k) => i + k + 1,
                    None => return Resolved::Nothing,
                }
            }
            "direnv" if next(1) == Some("exec") => i + 3,
            "bash" | "sh" | "zsh" | "dash" | "ksh" | "mksh" | "ash" => {
                // `-c` (alone or among other letters: `-lc`, `-ec`), then the command string
                let mut k = i + 1;
                let mut command = false;
                while let Some(o) = words.get(k) {
                    let v = o.value.as_str();
                    if !v.starts_with('-') || v == "-" || v == "--" {
                        break;
                    }
                    if !v.starts_with("--") && v.contains('c') {
                        command = true;
                    }
                    k += 1;
                }
                return match words.get(k) {
                    Some(c) if command && c.literal => Resolved::Text(c.value.clone(), Dialect::Sh),
                    _ => Resolved::Nothing,
                };
            }
            "eval" => {
                return match joined(words.get(i + 1..).unwrap_or(&[])) {
                    Some(text) => Resolved::Text(text, Dialect::Sh),
                    None => Resolved::Nothing,
                };
            }
            "pwsh" | "powershell" => {
                let at = words[i + 1..].iter().position(|w| {
                    let v = w.value.to_ascii_lowercase();
                    v.len() >= 2 && "-command".starts_with(&v)
                });
                return match at.and_then(|k| joined(words.get(i + 1 + k + 1..).unwrap_or(&[]))) {
                    Some(text) if !text.is_empty() => Resolved::Text(text, Dialect::Ps),
                    _ => Resolved::Nothing,
                };
            }
            _ => return Resolved::At(i),
        };
    }
    Resolved::Nothing
}

/// The label of `words` (a program and its arguments) when it visibly runs ssh.
fn ssh_label(words: &[Word], cfg: &Config) -> Option<String> {
    let name = program_name(&words.first()?.value);
    let args = &words[1..];
    let has = |list: &[&str]| {
        args.iter()
            .take_while(|w| w.value != "--")
            .any(|w| list.contains(&w.value.as_str()))
    };
    if cfg.ssh_commands.contains(&name) {
        return Some(name);
    }
    match name.as_str() {
        "ssh" | "op-reason-ssh" => ssh_connects(args).then_some(name),
        "scp" | "sftp" | "ssh-copy-id" | "sshfs" | "autossh" | "mosh" => {
            (!has(&["-h", "--help", "--version", "-V"])).then_some(name)
        }
        "rsync" => rsync_remote(args).then_some(name),
        "git" => git_network(args),
        "ansible" | "ansible-playbook" | "ansible-console" | "ansible-pull" => {
            let quiet = has(&[
                "--syntax-check",
                "--list-hosts",
                "--list-tasks",
                "--list-tags",
                "--version",
                "-h",
                "--help",
                "--connection=local",
                "-clocal",
            ]);
            let local = args.windows(2).any(|p| {
                matches!(p[0].value.as_str(), "-c" | "--connection") && p[1].value == "local"
            });
            (!quiet && !local).then_some(name)
        }
        _ => None,
    }
}

/// ssh's options up to its destination: `-V`, `-G` (print the version, the configuration), `-Q` (a query) and `-O`
/// (a control command) sign nothing, nor do `-h`, `--help` and `--version` (ssh prints its usage).
fn ssh_connects(args: &[Word]) -> bool {
    const VALUED: &str = "BbcDEeFIiJLlmOoPpQRSWw";
    let mut k = 0;
    while let Some(w) = args.get(k) {
        let v = w.value.as_str();
        if matches!(v, "-h" | "--help" | "--version") {
            return false;
        }
        if v == "--" || !v.starts_with('-') || v == "-" {
            return true;
        }
        for (n, c) in v.char_indices().skip(1) {
            if matches!(c, 'V' | 'G' | 'Q' | 'O') {
                return false;
            }
            if VALUED.contains(c) {
                // the value is the rest of this word, or the next word
                if n + c.len_utf8() == v.len() {
                    k += 1;
                }
                break;
            }
        }
        k += 1;
    }
    true
}

/// rsync over ssh: a remote path (`host:path`, not `rsync://` or `host::module`), or `-e`/`--rsh`.
fn rsync_remote(args: &[Word]) -> bool {
    let mut remote = false;
    for w in args {
        let v = w.value.as_str();
        if v == "--help" || v == "--version" {
            return false;
        }
        if v.starts_with("--rsh") || (v.starts_with('-') && !v.starts_with("--") && v.contains('e'))
        {
            remote = true;
        } else if !v.starts_with('-')
            && let Some(at) = v.find(':')
        {
            let host = &v[..at];
            let rest = &v[at + 1..];
            let drive = host.len() == 1 && host.chars().all(|c| c.is_ascii_alphabetic());
            if !host.is_empty()
                && !host.contains('/')
                && !rest.starts_with(':')
                && !v.starts_with("rsync://")
                && !(drive && (rest.starts_with('\\') || rest.starts_with('/')))
            {
                remote = true;
            }
        }
    }
    remote
}

/// git's network subcommands, after its global options.
fn git_network(args: &[Word]) -> Option<String> {
    let mut k = 0;
    while let Some(w) = args.get(k) {
        if !w.literal {
            return None;
        }
        let v = w.value.as_str();
        match v {
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--super-prefix"
            | "--config-env" => {
                k += 2;
            }
            "-h" | "--help" | "-v" | "--version" | "--exec-path" | "--html-path" | "--man-path"
            | "--info-path" => return None,
            _ if v.starts_with('-') => k += 1,
            sub => {
                let rest = &args[k + 1..];
                if rest.iter().any(|w| w.value == "-h" || w.value == "--help") {
                    return None;
                }
                let then = |word: &str| {
                    rest.iter()
                        .find(|w| !w.value.starts_with('-'))
                        .is_some_and(|w| w.value == word)
                };
                return match sub {
                    "push" | "pull" | "fetch" | "clone" | "ls-remote" => Some(format!("git {sub}")),
                    "remote" if then("update") => Some("git remote update".to_owned()),
                    "submodule" if then("update") => Some("git submodule update".to_owned()),
                    _ => None,
                };
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hook::config::Forward;

    fn sh_find(src: &str) -> Option<String> {
        find(&sh::parse(src).unwrap(), &Config::default())
    }

    fn ps_find(src: &str) -> Option<String> {
        find(&ps::parse(src).unwrap(), &Config::default())
    }

    fn with_hc() -> Config {
        Config {
            forward: vec![Forward {
                command: vec!["hc".into(), "exec".into()],
                env: vec!["--env".into(), "{name}={value}".into()],
            }],
            ..Config::default()
        }
    }

    #[test]
    fn ssh_family_commands() {
        for (src, label) in [
            ("ssh host uptime", "ssh"),
            ("ssh -p 2222 -i ~/.ssh/k me@host", "ssh"),
            ("/usr/bin/ssh host", "ssh"),
            ("scp a host:b", "scp"),
            ("sftp host", "sftp"),
            ("rsync -av src/ host:dst/", "rsync"),
            ("rsync -avz -e 'ssh -p 22' src dst", "rsync"),
            ("git push origin main", "git push"),
            (
                "git -C repo -c core.sshCommand='ssh -v' fetch --all",
                "git fetch",
            ),
            ("git --no-pager pull", "git pull"),
            ("git clone git@github.com:me/r.git", "git clone"),
            ("git ls-remote origin", "git ls-remote"),
            ("git remote -v update", "git remote update"),
            ("git submodule update --init", "git submodule update"),
            ("ansible-playbook -i inv site.yml", "ansible-playbook"),
            ("ansible all -m ping", "ansible"),
            ("op-reason-ssh host", "op-reason-ssh"),
            ("ssh-copy-id host", "ssh-copy-id"),
        ] {
            assert_eq!(sh_find(src).as_deref(), Some(label), "{src}");
        }
    }

    #[test]
    fn commands_that_sign_nothing() {
        for src in [
            "ssh -V",
            "ssh -G host",
            "ssh -Q cipher",
            "ssh -O exit host",
            "git push --help",
            "git status",
            "git commit -m 'git push later'",
            "git remote -v",
            "git --version",
            "rsync -a src/ dst/",
            "rsync -a rsync://host/mod/ dst/",
            "rsync -a host::module dst/",
            "ansible-playbook --syntax-check site.yml",
            "ansible-playbook -c local site.yml",
            "ansible all --connection=local -m ping",
            "scp --help",
            "command -v ssh",
            "command -pv ssh",
            "ssh -h",
            "ssh --help",
            "ssh --version",
            "which ssh",
            "man ssh",
            "grep ssh ~/.ssh/config",
            "echo 'ssh host'",
            "cat <<'EOF'\nssh host\nEOF",
            "ls # ssh host",
            "$SSH host",
        ] {
            assert_eq!(sh_find(src), None, "{src}");
        }
    }

    #[test]
    fn through_wrappers_runners_and_shells() {
        for (src, label) in [
            ("GIT_SSH_COMMAND='ssh -v' git push", "git push"),
            ("env -u X FOO=1 ssh host", "ssh"),
            ("sudo -u deploy ssh host", "ssh"),
            ("timeout 30 ssh host", "ssh"),
            ("timeout -k 5 30s git fetch", "git fetch"),
            ("nohup nice -n 5 rsync -a a host:b", "rsync"),
            ("xargs -I {} ssh {} uptime", "ssh"),
            ("time -p git pull", "git pull"),
            ("command ssh host", "ssh"),
            ("exec ssh host", "ssh"),
            ("watch -n 5 ssh host uptime", "ssh"),
            ("flock /tmp/l ssh host", "ssh"),
            ("flock /tmp/l -c 'git push'", "git push"),
            ("nix develop path:./nix --command git push", "git push"),
            (
                "uv run --with x ansible-playbook site.yml",
                "ansible-playbook",
            ),
            ("bundle exec ssh host", "ssh"),
            ("mise exec -- git fetch", "git fetch"),
            ("direnv exec . git push", "git push"),
            ("bash -c 'cd r && git push'", "git push"),
            ("sh -lc \"ssh host\"", "ssh"),
            ("eval ssh host", "ssh"),
            ("pwsh -NoProfile -Command 'git push'", "git push"),
            ("sshpass -p pw ssh host", "ssh"),
            ("echo $(ssh host hostname)", "ssh"),
        ] {
            assert_eq!(sh_find(src).as_deref(), Some(label), "{src}");
        }
        assert_eq!(sh_find("bash deploy.sh"), None, "a script: part 1 fills it");
        assert_eq!(sh_find("nix develop -c true"), None);
    }

    #[test]
    fn the_command_of_a_forward_tool() {
        let cfg = with_hc();
        let found = |src: &str| find(&sh::parse(src).unwrap(), &cfg);
        assert_eq!(
            found("hc exec --on m -- git push").as_deref(),
            Some("git push")
        );
        assert_eq!(found("hc exec --on m -- ls"), None);
        assert_eq!(found("hc exec --on m git push"), None, "only after --");
        // without the configuration, hc is a program like others
        assert_eq!(sh_find("hc exec --on m -- git push"), None);
        let ps = |src: &str| find(&ps::parse(src).unwrap(), &cfg);
        assert_eq!(ps("hc.exe exec --on m -- ssh host").as_deref(), Some("ssh"));
    }

    #[test]
    fn extra_ssh_commands() {
        let cfg = Config {
            ssh_commands: vec!["deploy-ssh".into()],
            ..Config::default()
        };
        let simples = sh::parse("./bin/deploy-ssh web1").unwrap();
        assert_eq!(find(&simples, &cfg).as_deref(), Some("deploy-ssh"));
    }

    #[test]
    fn powershell_commands() {
        assert_eq!(ps_find("git push origin main").as_deref(), Some("git push"));
        assert_eq!(
            ps_find("& 'C:\\Windows\\System32\\OpenSSH\\ssh.exe' host").as_deref(),
            Some("ssh")
        );
        assert_eq!(ps_find("SSH.EXE host").as_deref(), Some("ssh"));
        assert_eq!(ps_find("$r = git fetch 2>&1").as_deref(), Some("git fetch"));
        assert_eq!(ps_find("'git push' | Out-File x"), None);
        assert_eq!(ps_find("Select-String ssh $HOME\\.ssh\\config"), None);
        assert_eq!(ps_find("# git push\nGet-ChildItem"), None);
        assert_eq!(
            ps_find("Write-Output (git fetch)").as_deref(),
            Some("git fetch")
        );
    }
    fn sh_op(src: &str) -> Option<String> {
        find_op(&sh::parse(src).unwrap(), &Config::default())
    }

    fn ps_op(src: &str) -> Option<String> {
        find_op(&ps::parse(src).unwrap(), &Config::default())
    }

    #[test]
    fn commands_that_run_op_itself() {
        for (src, label) in [
            ("op item get x --fields password", "op item get"),
            ("op read op://v/i/f", "op read op://v/i/f"),
            ("OP_FORMAT=json op item list", "op item list"),
            ("op.exe whoami", "op whoami"),
            ("OP.EXE signin", "op signin"),
            ("/c/Users/me/bin/op.exe inject -i t.tpl", "op inject t.tpl"),
            ("op --account a --format json item edit x", "op item edit"),
            ("printf '{}' | op item create -", "op item create"),
            ("cd /tmp && op vault list", "op vault list"),
            ("env OP_DEBUG=1 op item get x", "op item get"),
            ("timeout 30 op item get x", "op item get"),
            ("bash -lc 'op item get x'", "op item get"),
            ("pwsh -Command 'op item get x'", "op item get"),
            ("x=$(op read op://v/i/f)", "op read op://v/i/f"),
            ("op run -- make deploy", "op run"),
        ] {
            assert_eq!(sh_op(src).as_deref(), Some(label), "{src}");
        }
        for (src, label) in [
            ("op item get x", "op item get"),
            (
                r"& 'C:\Program Files\1Password CLI\op.exe' item get x",
                "op item get",
            ),
            ("$json | op item create --vault v -", "op item create"),
            ("$t = (op read op://v/i/f)", "op read op://v/i/f"),
            ("powershell -Command \"op item list\"", "op item list"),
        ] {
            assert_eq!(ps_op(src).as_deref(), Some(label), "{src}");
        }
    }

    #[test]
    fn calls_that_ask_1password_nothing_and_other_programs() {
        for src in [
            "op",
            "op --version",
            "op -v",
            "op --help",
            "op -h",
            "op help item",
            "op item create --help",
            "op item get -h x",
            "op-reason --reason 'read the token' item get x",
            "op-reason.exe --reason 'read' read op://v/i/f",
            "op-reason --skill",
            "/c/Users/me/AppData/Local/Programs/op-reason/op-reason.exe --reason r item get x",
            "op-reason-ssh host",
            "grep -rn 'op item get' docs",
            "echo op item get x",
            "# op item get x",
            "which op",
            "command -v op",
            "wsl.exe -- op item get x",
            "wsl op item get x",
            "cat op",
            "$OP item get x",
        ] {
            assert_eq!(sh_op(src), None, "{src}");
        }
        for src in [
            "op --version",
            "Get-Command op -ErrorAction SilentlyContinue",
            "'op item get x' | Out-File notes.txt",
            "Select-String 'op item' README.md",
            "op-reason --reason 'read the token' item get x",
            // a program made of expansions is not seen (as for ssh)
            "& $op item get x",
            r#"& "$env:LOCALAPPDATA\Microsoft\WinGet\Links\op.exe" read op://v/i/f"#,
        ] {
            assert_eq!(ps_op(src), None, "{src}");
        }
        // the command of a tool of `forward` runs on another machine, where op may be op-reason
        assert_eq!(
            find_op(
                &sh::parse("hc exec --on m -- op item get x").unwrap(),
                &with_hc()
            ),
            None
        );
    }

    fn sh_cloud(src: &str) -> Option<String> {
        find_cloud(&sh::parse(src).unwrap(), &Config::default())
    }

    fn ps_cloud(src: &str) -> Option<String> {
        find_cloud(&ps::parse(src).unwrap(), &Config::default())
    }

    #[test]
    fn cloud_commands_and_wrappers() {
        for (src, label) in [
            ("aws s3 ls", "aws"),
            ("AWS_PROFILE=dev aws sts get-caller-identity", "aws"),
            ("/usr/local/bin/gcloud auth list", "gcloud"),
            ("terraform plan", "terraform"),
            ("tofu apply -auto-approve", "tofu"),
            ("terragrunt run-all plan", "terragrunt"),
            ("op-reason-cloud aws --profile prod", "op-reason-cloud"),
            ("env AWS_REGION=us-east-1 aws s3 ls", "aws"),
            ("sudo terraform plan", "terraform"),
            ("timeout 60 gcloud compute instances list", "gcloud"),
            ("nix develop path:./nix --command tofu plan", "tofu"),
            ("mise exec -- terragrunt plan", "terragrunt"),
            ("direnv exec . terraform validate", "terraform"),
            ("bash -c 'cd infra && terraform plan'", "terraform"),
            ("pwsh -Command 'aws s3 ls'", "aws"),
            ("id=$(aws sts get-caller-identity)", "aws"),
        ] {
            assert_eq!(sh_cloud(src).as_deref(), Some(label), "{src}");
        }
        for (src, label) in [
            ("aws s3 ls", "aws"),
            (r"& 'C:\Program Files\Amazon\AWSCLIV2\aws.exe' s3 ls", "aws"),
            (
                r"& 'C:\Users\me\AppData\Local\Google\Cloud SDK\google-cloud-sdk\bin\gcloud.cmd' config list",
                "gcloud",
            ),
            ("terraform.exe plan", "terraform"),
            ("op-reason-cloud.exe aws", "op-reason-cloud"),
            ("$out = (tofu output -json)", "tofu"),
        ] {
            assert_eq!(ps_cloud(src).as_deref(), Some(label), "{src}");
        }
        // forward tool
        let cfg = with_hc();
        assert_eq!(
            find_cloud(&sh::parse("hc exec --on m -- aws s3 ls").unwrap(), &cfg).as_deref(),
            Some("aws")
        );
        // extra cloud-commands
        let custom = Config {
            cloud_commands: vec!["my-cloud-cli".into()],
            ..Config::default()
        };
        assert_eq!(
            find_cloud(&sh::parse("./bin/my-cloud-cli status").unwrap(), &custom).as_deref(),
            Some("my-cloud-cli")
        );
    }

    #[test]
    fn non_cloud_commands_and_false_positives() {
        for src in [
            "ls -la",
            "git status",
            "echo aws s3 ls",
            "grep terraform README.md",
            "which gcloud",
            "command -v aws",
            "man terraform",
            "# terraform apply\nls",
            "cat <<'EOF'\naws s3 ls\nEOF",
            "$AWS s3 ls",
            "hc exec --on m -- ls",
        ] {
            assert_eq!(sh_cloud(src), None, "{src}");
        }
        for src in [
            "Get-ChildItem",
            "'aws s3 ls' | Out-File notes.txt",
            "Select-String terraform README.md",
            "# gcloud auth login\npwd",
            "& $aws s3 ls",
        ] {
            assert_eq!(ps_cloud(src), None, "{src}");
        }
    }
}
