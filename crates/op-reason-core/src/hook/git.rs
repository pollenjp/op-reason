//! Whether a git command that §5.1 counts stays off SSH (design `2026-12-06-ssh-reason-hook-design.md` §5.5): its
//! remotes and URLs, rewritten by `url.<base>.insteadOf` and `pushInsteadOf` as git rewrites them, use no ssh. The hook
//! then lets it run without a reason. Anything it cannot read (the command's directory, a remote, a URL made of
//! expansions, a configuration that the command itself changes) leaves the command counted.
//!
//! The configuration is read from git itself (`git config --get-regexp`), run in the command's directory with the
//! command's global options (`-C`, `-c`, `--git-dir`), so that the configuration files, `include`s, `-c` and the
//! `GIT_CONFIG_*` variables of the agent's environment all count as they do for the command.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::config::program_name;
use super::{Dialect, Simple, Word};

/// How long one `git` run of the probe may take.
const GIT_TIMEOUT: Duration = Duration::from_secs(2);

/// Names whose mention anywhere in the command makes the hook not read the configuration: the command may change what
/// git reads (`GIT_CONFIG_COUNT`, `GIT_CONFIG_PARAMETERS`, `GIT_CONFIG_GLOBAL`, `GIT_DIR`, `HOME=`), compared in lower
/// case.
const CONFIG_NAMES: [&str; 6] = [
    "git_config",
    "git_dir",
    "git_common_dir",
    "xdg_config_home",
    "home=",
    "env:home",
];

/// Where the command runs, and how to read git's configuration there.
pub struct Place {
    /// The agent's working directory for the command (`cwd` of the call).
    pub cwd: PathBuf,
    /// The program to run (`git`).
    pub git: PathBuf,
    /// Variables set for each `git` run, on top of the hook's environment (tests isolate it from the user's).
    pub env: Vec<(String, String)>,
}

impl Place {
    /// The place for a call whose working directory is `cwd`, with the `git` of `PATH`.
    pub fn new(cwd: impl Into<PathBuf>) -> Place {
        Place {
            cwd: cwd.into(),
            git: PathBuf::from("git"),
            env: Vec::new(),
        }
    }

    /// `git <dirs as -C…> <globals> <args>`: its output when it exits 0, `Some("")` when it exits 1 (`config` found
    /// nothing), `None` otherwise (an error, no git, too slow).
    fn run(&self, dirs: &[String], globals: &[String], args: &[&str]) -> Option<String> {
        let mut cmd = Command::new(&self.git);
        cmd.arg("-C").arg(&self.cwd);
        for d in dirs {
            cmd.arg("-C").arg(d);
        }
        cmd.args(globals)
            .args(args)
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn().ok()?;
        let mut stdout = child.stdout.take()?;
        let reader = std::thread::spawn(move || {
            let mut out = Vec::new();
            let _ = stdout.read_to_end(&mut out);
            out
        });
        let start = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) if start.elapsed() < GIT_TIMEOUT => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        };
        let out = reader.join().ok()?;
        match status.code() {
            Some(0) => String::from_utf8(out).ok(),
            Some(1) => Some(String::new()),
            _ => None,
        }
    }

    /// The entries of `git config -z --show-scope --get-regexp <pattern>` (plus `extra` arguments before it).
    fn config(
        &self,
        dirs: &[String],
        globals: &[String],
        extra: &[&str],
        pattern: &str,
    ) -> Option<Vec<Entry>> {
        let mut args = vec!["config", "-z", "--show-scope"];
        args.extend_from_slice(extra);
        args.extend_from_slice(&["--get-regexp", pattern]);
        Some(entries(&self.run(dirs, globals, &args)?))
    }
}

/// One configuration entry: its scope (`local`, `global`, `command`, …), its key (section and name in lower case, the
/// subsection as written) and its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub scope: String,
    pub key: String,
    pub value: String,
}

/// The entries of `git config -z --show-scope`: `scope NUL key LF value NUL` (a key without a value has no LF).
fn entries(out: &str) -> Vec<Entry> {
    let mut parts = out.split('\0');
    let mut list = Vec::new();
    while let (Some(scope), Some(item)) = (parts.next(), parts.next()) {
        let (key, value) = item.split_once('\n').unwrap_or((item, ""));
        list.push(Entry {
            scope: scope.to_owned(),
            key: key.to_owned(),
            value: value.to_owned(),
        });
    }
    list
}

/// Whether URLs use ssh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// None of them does.
    NoSsh,
    /// One does, or may (a remote helper, an unknown scheme).
    Ssh,
}

/// The transport of one URL as git reads it (after the rewrites).
pub fn reach(url: &str) -> Reach {
    if url.is_empty() {
        return Reach::Ssh;
    }
    let colon = url.find(':');
    let slash = url.find(['/', '\\']);
    if let Some(at) = url.find("://")
        && slash.is_none_or(|s| s > at)
    {
        let scheme = url[..at].to_ascii_lowercase();
        return match scheme.as_str() {
            "http" | "https" | "git" | "file" | "ftp" | "ftps" => Reach::NoSsh,
            // ssh, git+ssh, ssh+git, and remote helpers that may run ssh themselves
            _ => Reach::Ssh,
        };
    }
    match colon {
        // `<transport>::<address>`: a remote helper (`ext::ssh …`)
        Some(c) if url[c..].starts_with("::") && slash.is_none_or(|s| s > c) => Reach::Ssh,
        // `[user@]host:path` when no slash comes before the colon
        Some(c) if slash.is_none_or(|s| s > c) => {
            let host = &url[..c];
            let rest = &url[c + 1..];
            let drive = host.len() == 1 && host.chars().all(|ch| ch.is_ascii_alphabetic());
            if cfg!(windows) && drive && (rest.is_empty() || rest.starts_with(['/', '\\'])) {
                Reach::NoSsh
            } else {
                Reach::Ssh
            }
        }
        // a path: a local repository or bundle
        _ => Reach::NoSsh,
    }
}

/// The rewrites of one kind: `(base, prefix)`, the URL prefix that `url.<base>.insteadOf` (or `pushInsteadOf`) names.
fn rewrites(entries: &[Entry], suffix: &str) -> Vec<(String, String)> {
    entries
        .iter()
        .filter_map(|e| {
            let base = e.key.strip_prefix("url.")?.strip_suffix(suffix)?;
            Some((base.to_owned(), e.value.clone()))
        })
        .collect()
}

/// `url` rewritten by the longest matching prefix of `rules`, if one matches.
fn rewrite_with(url: &str, rules: &[(String, String)]) -> Option<String> {
    rules
        .iter()
        .filter(|(_, prefix)| !prefix.is_empty() && url.starts_with(prefix.as_str()))
        .max_by_key(|(_, prefix)| prefix.len())
        .map(|(base, prefix)| format!("{base}{}", &url[prefix.len()..]))
}

/// The configuration that decides where a command goes.
#[derive(Debug, Clone, Default)]
pub struct Remotes {
    entries: Vec<Entry>,
}

impl Remotes {
    pub fn new(entries: Vec<Entry>) -> Remotes {
        Remotes { entries }
    }

    fn values(&self, key: &str) -> impl Iterator<Item = &str> {
        self.entries
            .iter()
            .filter(move |e| e.key == key)
            .map(|e| e.value.as_str())
    }

    /// The configured remotes' names (those with a URL).
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for e in &self.entries {
            if let Some(name) = e
                .key
                .strip_prefix("remote.")
                .and_then(|r| r.strip_suffix(".url"))
                && !names.iter().any(|n| n == name)
            {
                names.push(name.to_owned());
            }
        }
        names
    }

    fn is_remote(&self, name: &str) -> bool {
        self.values(&format!("remote.{name}.url")).next().is_some()
    }

    /// `url` as git fetches from it.
    pub fn fetch_url(&self, url: &str) -> String {
        rewrite_with(url, &rewrites(&self.entries, ".insteadof")).unwrap_or_else(|| url.to_owned())
    }

    /// `url` as git pushes to it, when the remote has no `pushurl`.
    pub fn push_url(&self, url: &str) -> String {
        rewrite_with(url, &rewrites(&self.entries, ".pushinsteadof"))
            .unwrap_or_else(|| self.fetch_url(url))
    }

    /// The URLs that the remote `name` reaches, for a fetch or a push.
    pub fn remote_urls(&self, name: &str, push: bool) -> Vec<String> {
        let urls: Vec<&str> = self.values(&format!("remote.{name}.url")).collect();
        if !push {
            return urls.iter().map(|u| self.fetch_url(u)).collect();
        }
        let pushurls: Vec<&str> = self.values(&format!("remote.{name}.pushurl")).collect();
        if pushurls.is_empty() {
            urls.iter().map(|u| self.push_url(u)).collect()
        } else {
            pushurls.iter().map(|u| self.fetch_url(u)).collect()
        }
    }

    /// Every URL of every remote, for fetches and pushes.
    pub fn all_urls(&self) -> Vec<String> {
        let mut all = Vec::new();
        for name in self.names() {
            all.extend(self.remote_urls(&name, false));
            all.extend(self.remote_urls(&name, true));
        }
        all
    }

    /// The URLs that `repository` (a remote's name, a URL, a path or a group of remotes) reaches.
    pub fn repository_urls(&self, repository: &str, push: bool) -> Vec<String> {
        if self.is_remote(repository) {
            return self.remote_urls(repository, push);
        }
        if looks_like_url(repository) {
            let url = if push {
                self.push_url(repository)
            } else {
                self.fetch_url(repository)
            };
            return vec![url];
        }
        // a group of remotes (`remotes.<group>`), or a directory: every remote covers both
        self.all_urls()
    }
}

/// A word that git takes as a URL or a path rather than a remote's name.
fn looks_like_url(word: &str) -> bool {
    word.contains([':', '/', '\\']) || word.starts_with('.')
}

/// What a counted git command reaches, from its words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The directories of git's `-C` options, in order.
    pub dirs: Vec<String>,
    /// Global options passed on to the probe (`-c name=value`, `--git-dir=…`).
    pub globals: Vec<String>,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// `fetch`, `pull`, `push`, `ls-remote`, `remote update`: a repository (none: the default remotes) and whether
    /// submodules may be reached too.
    Remotes {
        push: bool,
        repository: Option<String>,
        submodules: bool,
    },
    /// `clone`: the words that may be the URL (every argument, the directory too).
    Clone { urls: Vec<String> },
    /// `submodule update`.
    Submodules { recursive: bool },
}

/// The options of each subcommand that take their value in the next word (`--depth 1`, `-o x`).
const FETCH_VALUED: [&str; 14] = [
    "--depth",
    "--deepen",
    "--shallow-since",
    "--shallow-exclude",
    "--refmap",
    "--negotiation-tip",
    "--server-option",
    "--upload-pack",
    "--jobs",
    "--filter",
    "--recurse-submodules-default",
    "--submodule-prefix",
    "-o",
    "-j",
];
const PULL_VALUED: [&str; 4] = ["--strategy", "--strategy-option", "-s", "-X"];
const PUSH_VALUED: [&str; 6] = [
    "--repo",
    "--receive-pack",
    "--exec",
    "--push-option",
    "-o",
    "--upload-pack",
];
const LS_REMOTE_VALUED: [&str; 4] = ["--upload-pack", "--server-option", "--sort", "-o"];
const CLONE_VALUED: [&str; 23] = [
    "-o",
    "--origin",
    "-b",
    "--branch",
    "-u",
    "--upload-pack",
    "--reference",
    "--reference-if-able",
    "--separate-git-dir",
    "--depth",
    "--shallow-since",
    "--shallow-exclude",
    "-c",
    "--config",
    "--server-option",
    "-j",
    "--jobs",
    "--filter",
    "--template",
    "--bundle-uri",
    "--ref-format",
    "--revision",
    "--shallow-submodules-depth",
];
const SUBMODULE_VALUED: [&str; 8] = [
    "--reference",
    "--depth",
    "-j",
    "--jobs",
    "--filter",
    "--ref-format",
    "--single-branch-depth",
    "--name",
];

/// The options of a subcommand, with their values.
type Options = Vec<(String, Option<String>)>;

/// The arguments of a subcommand: `(option, value)` for options (the value of a valued option taken from the next
/// word), and the other words, in order. `None` when an option or a word before the first positional is not literal.
fn split(args: &[Word], valued: &[&str]) -> Option<(Options, Vec<Word>)> {
    let mut options = Vec::new();
    let mut positional = Vec::new();
    let mut k = 0;
    while let Some(w) = args.get(k) {
        k += 1;
        let v = w.value.as_str();
        if !positional.is_empty() || !v.starts_with('-') || v == "-" {
            positional.push(w.clone());
            continue;
        }
        if !w.literal {
            return None;
        }
        if v == "--" {
            positional.extend(args[k..].iter().cloned());
            break;
        }
        if let Some(long) = v.strip_prefix("--") {
            if let Some((name, value)) = long.split_once('=') {
                options.push((format!("--{name}"), Some(value.to_owned())));
            } else if valued.contains(&v) {
                let value = args.get(k)?;
                if !value.literal {
                    return None;
                }
                options.push((v.to_owned(), Some(value.value.clone())));
                k += 1;
            } else {
                options.push((v.to_owned(), None));
            }
            continue;
        }
        // a cluster of short options: the first valued one takes the rest of the word, or the next word
        for (n, c) in v.char_indices().skip(1) {
            let short = format!("-{c}");
            if valued.contains(&short.as_str()) {
                let rest = &v[n + c.len_utf8()..];
                if rest.is_empty() {
                    let value = args.get(k)?;
                    if !value.literal {
                        return None;
                    }
                    options.push((short, Some(value.value.clone())));
                    k += 1;
                } else {
                    options.push((short, Some(rest.to_owned())));
                }
                break;
            }
            options.push((short, None));
        }
    }
    Some((options, positional))
}

/// The plan of `args`, git's arguments (after the program), for a command that §5.1 counts. `None`: the hook cannot
/// tell what it reaches.
pub fn plan(args: &[Word]) -> Option<Plan> {
    let mut dirs = Vec::new();
    let mut globals = Vec::new();
    let mut k = 0;
    let sub = loop {
        let w = args.get(k)?;
        if !w.literal {
            return None;
        }
        let v = w.value.as_str();
        let next = || {
            args.get(k + 1)
                .filter(|n| n.literal)
                .map(|n| n.value.clone())
        };
        match v {
            "-C" => {
                dirs.push(next()?);
                k += 2;
            }
            "-c" => {
                globals.push("-c".to_owned());
                globals.push(next()?);
                k += 2;
            }
            "--git-dir" | "--work-tree" => {
                globals.push(format!("{v}={}", next()?));
                k += 2;
            }
            "--namespace" | "--super-prefix" => k += 2,
            // the value is read from a variable the command may set
            "--config-env" => return None,
            _ if v.starts_with("--config-env=") => return None,
            _ if v.starts_with("--git-dir=") || v.starts_with("--work-tree=") => {
                globals.push(v.to_owned());
                k += 1;
            }
            _ if v.starts_with('-') => k += 1,
            _ => break v,
        }
    };
    let rest = &args[k + 1..];
    let kind = match sub {
        "fetch" | "pull" | "push" | "ls-remote" => {
            let push = sub == "push";
            let mut valued: Vec<&str> = match sub {
                "push" => PUSH_VALUED.to_vec(),
                "ls-remote" => LS_REMOTE_VALUED.to_vec(),
                _ => FETCH_VALUED.to_vec(),
            };
            if sub == "pull" {
                valued.extend(PULL_VALUED);
            }
            let (options, positional) = split(rest, &valued)?;
            let mut repository = None;
            let mut all = false;
            // fetch, pull and push may go on into submodules; ls-remote does not
            let mut submodules = sub != "ls-remote";
            for (name, value) in &options {
                match name.as_str() {
                    "--all" | "--multiple" => all = true,
                    "--repo" => repository = value.clone(),
                    "--no-recurse-submodules" => submodules = false,
                    "--recurse-submodules" if value.as_deref() == Some("no") => submodules = false,
                    _ => {}
                }
            }
            if repository.is_none() && !all {
                match positional.first() {
                    Some(w) if w.literal => repository = Some(w.value.clone()),
                    Some(_) => return None,
                    None => {}
                }
            }
            Kind::Remotes {
                push,
                repository: if all { None } else { repository },
                submodules,
            }
        }
        "remote" => {
            let (_, positional) = split(rest, &[])?;
            if positional.first().map(|w| w.value.as_str()) != Some("update") {
                return None;
            }
            Kind::Remotes {
                push: false,
                repository: None,
                submodules: false,
            }
        }
        "clone" => {
            let (options, positional) = split(rest, &CLONE_VALUED)?;
            let mut urls = Vec::new();
            for (name, value) in &options {
                match name.as_str() {
                    "--recurse-submodules" | "--recursive" => return None,
                    "-c" | "--config" => {
                        globals.push("-c".to_owned());
                        globals.push(value.clone()?);
                    }
                    _ => {}
                }
            }
            for w in &positional {
                if !w.literal {
                    return None;
                }
                urls.push(w.value.clone());
            }
            if urls.is_empty() {
                return None;
            }
            Kind::Clone { urls }
        }
        "submodule" => {
            let (_, positional) = split(rest, &[])?;
            if positional.first().map(|w| w.value.as_str()) != Some("update") {
                return None;
            }
            let (options, _) = split(&positional[1..], &SUBMODULE_VALUED)?;
            let recursive = options.iter().any(|(n, _)| n == "--recursive");
            Kind::Submodules { recursive }
        }
        _ => return None,
    };
    Some(Plan {
        dirs,
        globals,
        kind,
    })
}

/// The directory a command runs in, as far as the hook follows the `cd`s before it: the directories to pass as `-C`
/// after the call's, or `None` when a change cannot be followed (`cd` alone, `cd -`, `popd`, a variable).
pub type Dirs = Option<Vec<String>>;

/// The directories that the simple commands of a command move to, before each of them: `dirs[i]` holds for
/// `simples[i]`. A `git` command before that changes the configuration (`config`, `remote add`, `submodule init`, …)
/// makes the rest unknown too.
pub fn dirs_before(simples: &[Simple], dialect: Dialect) -> Vec<Dirs> {
    let mut now: Dirs = Some(Vec::new());
    let mut out = Vec::with_capacity(simples.len());
    for s in simples {
        out.push(now.clone());
        let words: Vec<&Word> = s.words.iter().skip_while(|w| w.assign.is_some()).collect();
        let Some(first) = words.first() else {
            continue;
        };
        if !first.literal {
            continue;
        }
        let name = program_name(&first.value);
        match name.as_str() {
            "cd" | "chdir" | "pushd" | "set-location" | "sl" | "push-location" => {
                let target = cd_target(&words[1..], dialect);
                now = match (now, target) {
                    (Some(mut d), Some(t)) => {
                        d.push(t);
                        Some(d)
                    }
                    _ => None,
                };
            }
            "popd" | "pop-location" => now = None,
            "git" if changes_config(&words[1..]) => now = None,
            _ => {}
        }
    }
    out
}

/// The directory of a `cd` (or `Set-Location`) with these arguments.
fn cd_target(args: &[&Word], dialect: Dialect) -> Option<String> {
    let mut target = None;
    let mut k = 0;
    while let Some(w) = args.get(k) {
        k += 1;
        if !w.literal {
            return None;
        }
        let v = w.value.as_str();
        match dialect {
            Dialect::Sh if v == "-P" || v == "-L" || v == "-e" || v == "-@" => continue,
            Dialect::Sh if v == "--" => continue,
            // `pushd -n`, `cd -x`: not followed
            Dialect::Sh if v.starts_with('-') && v.len() > 1 => return None,
            Dialect::Ps if v.starts_with('-') && v.len() > 1 => {
                let lower = v.to_ascii_lowercase();
                if "-path".starts_with(&lower) || "-literalpath".starts_with(&lower) {
                    continue;
                }
                // other parameters (`-PassThru`, `-StackName x`) are not followed
                return None;
            }
            _ => {}
        }
        if target.is_some() {
            return None;
        }
        target = Some(v.to_owned());
    }
    let t = target?;
    if t.is_empty() || t == "-" || t.starts_with('~') || t.starts_with('+') {
        return None;
    }
    Some(windows_path(&t, dialect))
}

/// On Windows, a Git Bash path `/c/Users/…` as `C:/Users/…`.
pub fn windows_path(path: &str, dialect: Dialect) -> String {
    if cfg!(windows) && dialect == Dialect::Sh {
        let b = path.as_bytes();
        if b.len() >= 2
            && b[0] == b'/'
            && b[1].is_ascii_alphabetic()
            && (b.len() == 2 || b[2] == b'/')
        {
            return format!(
                "{}:/{}",
                (b[1] as char).to_ascii_uppercase(),
                &path[b.len().min(3)..]
            );
        }
    }
    path.to_owned()
}

/// A git command that changes what later git commands read: `config`, `remote` (but `update`, `-v`, `show`,
/// `get-url`), `submodule` (but `update`, `status`, `foreach`), `init`, `clone`, `worktree`.
fn changes_config(args: &[&Word]) -> bool {
    let mut k = 0;
    while let Some(w) = args.get(k) {
        let v = w.value.as_str();
        match v {
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--super-prefix"
            | "--config-env" => k += 2,
            _ if v.starts_with('-') => k += 1,
            sub => {
                let then = args[k + 1..]
                    .iter()
                    .find(|w| !w.value.starts_with('-'))
                    .map(|w| w.value.as_str());
                return match sub {
                    "config" | "init" | "clone" | "worktree" => true,
                    "remote" => !matches!(then, None | Some("update" | "show" | "get-url")),
                    "submodule" => !matches!(
                        then,
                        None | Some("update" | "status" | "foreach" | "summary")
                    ),
                    _ => false,
                };
            }
        }
    }
    false
}

/// The command mentions a variable that changes what git reads (`GIT_CONFIG_COUNT`, `GIT_DIR`, `HOME=`, …).
pub fn mentions_config(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    CONFIG_NAMES.iter().any(|n| lower.contains(n))
}

const PATTERN_REMOTES: &str = r"^(remote\..*\.(url|pushurl)|url\..*\.(insteadof|pushinsteadof))$";
const PATTERN_URLS: &str = r"^url\..*\.(insteadof|pushinsteadof)$";
const PATTERN_SUBMODULES: &str = r"^submodule\..*\.(url|path)$";

/// Whether the command of `plan`, run in `dirs` (after the call's directory), stays off SSH.
pub fn stays_off_ssh(plan: &Plan, dirs: &[String], place: &Place) -> bool {
    let mut all_dirs: Vec<String> = dirs.to_vec();
    all_dirs.extend(plan.dirs.iter().cloned());
    let urls = match &plan.kind {
        Kind::Clone { urls } => {
            // clone reads no repository's own configuration
            let entries = match place.config(&all_dirs, &plan.globals, &[], PATTERN_URLS) {
                Some(e) => e,
                None => return false,
            };
            let entries: Vec<Entry> = entries
                .into_iter()
                .filter(|e| e.scope != "local" && e.scope != "worktree")
                .collect();
            let remotes = Remotes::new(entries);
            urls.iter().map(|u| remotes.fetch_url(u)).collect()
        }
        Kind::Remotes {
            push,
            repository,
            submodules,
        } => {
            let Some(remotes) = place
                .config(&all_dirs, &plan.globals, &[], PATTERN_REMOTES)
                .map(Remotes::new)
            else {
                return false;
            };
            let mut urls = match repository {
                Some(r) => remotes.repository_urls(r, *push),
                None => remotes.all_urls(),
            };
            if *submodules {
                match submodule_urls(place, &all_dirs, &plan.globals, &remotes, false) {
                    Some(more) => urls.extend(more),
                    None => return false,
                }
            }
            urls
        }
        Kind::Submodules { recursive } => {
            let Some(remotes) = place
                .config(&all_dirs, &plan.globals, &[], PATTERN_REMOTES)
                .map(Remotes::new)
            else {
                return false;
            };
            match submodule_urls(place, &all_dirs, &plan.globals, &remotes, *recursive) {
                Some(urls) if !urls.is_empty() => urls,
                _ => return false,
            }
        }
    };
    !urls.is_empty() && urls.iter().all(|u| reach(u) == Reach::NoSsh)
}

/// The URLs that the submodules of the repository in `dirs` reach: their configured URLs (rewritten, relative ones
/// against each remote of the superproject) and the remotes of those checked out. `Some(empty)`: no submodules.
/// `None`: something could not be read, or a checked-out submodule has submodules of its own (or one is not checked
/// out while `recursive`).
fn submodule_urls(
    place: &Place,
    dirs: &[String],
    globals: &[String],
    remotes: &Remotes,
    recursive: bool,
) -> Option<Vec<String>> {
    let Some(top) = place.run(dirs, globals, &["rev-parse", "--show-toplevel"]) else {
        // no work tree (a bare repository): no checked-out submodules
        return Some(Vec::new());
    };
    let top = PathBuf::from(top.trim_end_matches(['\n', '\r']));
    let file = top.join(".gitmodules");
    if !file.exists() {
        return Some(Vec::new());
    }
    let file_arg = file.to_string_lossy().into_owned();
    let listed = place.config(dirs, globals, &["-f", &file_arg], PATTERN_SUBMODULES)?;
    let configured = place.config(dirs, globals, &[], PATTERN_SUBMODULES)?;
    let mut urls = Vec::new();
    let names: Vec<String> = listed
        .iter()
        .filter_map(|e| {
            e.key
                .strip_prefix("submodule.")?
                .strip_suffix(".path")
                .map(str::to_owned)
        })
        .collect();
    for name in &names {
        let key_url = format!("submodule.{name}.url");
        let url = configured
            .iter()
            .chain(listed.iter())
            .find(|e| e.key == key_url)
            .map(|e| e.value.clone())?;
        if url.starts_with("./") || url.starts_with("../") {
            let bases = remotes.names();
            if bases.is_empty() {
                // relative to the superproject itself
                continue;
            }
            for base in bases {
                for b in remotes.values(&format!("remote.{base}.url")) {
                    urls.push(remotes.fetch_url(&relative(b, &url)));
                }
            }
        } else {
            urls.push(remotes.fetch_url(&url));
        }
        let path = listed
            .iter()
            .find(|e| e.key == format!("submodule.{name}.path"))
            .map(|e| e.value.clone())?;
        let sub = top.join(&path);
        if sub.join(".git").exists() {
            if sub.join(".gitmodules").exists() {
                return None;
            }
            let sub_dirs = vec![sub.to_string_lossy().into_owned()];
            let own = place.config(&sub_dirs, &[], &[], PATTERN_REMOTES)?;
            urls.extend(Remotes::new(own).all_urls());
        } else if recursive {
            return None;
        }
    }
    Some(urls)
}

/// A submodule's relative URL (`../other.git`) against its superproject's remote URL, as git resolves it.
fn relative(base: &str, rel: &str) -> String {
    let mut base = base.trim_end_matches('/').to_owned();
    let mut rel = rel;
    loop {
        if let Some(r) = rel.strip_prefix("./") {
            rel = r;
        } else if let Some(r) = rel.strip_prefix("../") {
            rel = r;
            match base.rfind(['/', ':']) {
                Some(at) => base.truncate(at + usize::from(base.as_bytes()[at] == b':')),
                None => base.clear(),
            }
        } else {
            break;
        }
    }
    if base.ends_with(':') || base.is_empty() {
        format!("{base}{rel}")
    } else {
        format!("{base}/{rel}")
    }
}

/// The call's working directory as a path, when there is one.
pub fn cwd_of(call: &serde_json::Value) -> Option<PathBuf> {
    let cwd = call.get("cwd")?.as_str()?;
    let p = Path::new(cwd);
    p.is_absolute().then(|| p.to_path_buf())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::hook::{ps, sh};

    fn words(src: &str) -> Vec<Word> {
        let s = sh::parse(src).unwrap();
        // the last command: those of substitutions end first
        s[s.len() - 1].words[1..].to_vec()
    }

    #[test]
    fn transports() {
        for url in [
            "https://github.com/me/r.git",
            "http://host/r",
            "git://host/r",
            "file:///srv/r.git",
            "/srv/r.git",
            "../r",
            "./r",
            "r.bundle",
            "dir/with:colon",
        ] {
            assert_eq!(reach(url), Reach::NoSsh, "{url}");
        }
        for url in [
            "git@github.com:me/r.git",
            "host:r",
            "ssh://git@github.com/me/r.git",
            "git+ssh://host/r",
            "SSH://host/r",
            "ext::ssh -i key host %S 'r'",
            "codecommit::us-east-1://r",
            "persistent-https://host/r",
            "[::1]:r",
            "",
        ] {
            assert_eq!(reach(url), Reach::Ssh, "{url}");
        }
    }

    fn entry(scope: &str, key: &str, value: &str) -> Entry {
        Entry {
            scope: scope.into(),
            key: key.into(),
            value: value.into(),
        }
    }

    #[test]
    fn the_output_of_git_config() {
        assert_eq!(
            entries(
                "local\0remote.origin.url\nhttps://h/r\0command\0url.https://h/.insteadof\ngit@h:\0local\0x.flag\0"
            ),
            vec![
                entry("local", "remote.origin.url", "https://h/r"),
                entry("command", "url.https://h/.insteadof", "git@h:"),
                entry("local", "x.flag", ""),
            ]
        );
        assert!(entries("").is_empty());
    }

    #[test]
    fn rewrites_as_git_does() {
        let r = Remotes::new(vec![
            entry("local", "remote.origin.url", "git@github.com:me/r.git"),
            entry("local", "remote.up.url", "https://github.com/up/r.git"),
            entry("local", "remote.mirror.url", "https://example.org/r.git"),
            entry("local", "remote.mirror.pushurl", "git@example.org:r.git"),
            entry(
                "command",
                "url.https://github.com/.insteadof",
                "git@github.com:",
            ),
            entry(
                "command",
                "url.https://github.com/.insteadof",
                "ssh://git@github.com/",
            ),
            entry(
                "global",
                "url.git@github.com:up/.pushinsteadof",
                "https://github.com/up/",
            ),
        ]);
        assert_eq!(r.names(), ["origin", "up", "mirror"]);
        assert_eq!(
            r.remote_urls("origin", false),
            ["https://github.com/me/r.git"]
        );
        assert_eq!(
            r.remote_urls("origin", true),
            ["https://github.com/me/r.git"]
        );
        assert_eq!(r.remote_urls("up", false), ["https://github.com/up/r.git"]);
        assert_eq!(
            r.remote_urls("up", true),
            ["git@github.com:up/r.git"],
            "pushInsteadOf first"
        );
        assert_eq!(
            r.remote_urls("mirror", true),
            ["git@example.org:r.git"],
            "a pushurl"
        );
        assert_eq!(
            r.repository_urls("ssh://git@github.com/x/y", false),
            ["https://github.com/x/y"]
        );
        assert_eq!(r.repository_urls("../other", false), ["../other"]);
        assert_eq!(r.repository_urls("group", false).len(), 6, "every remote");
        // the longest prefix wins
        let r = Remotes::new(vec![
            entry("global", "url.ssh://a/.insteadof", "https://h/"),
            entry("global", "url.https://b/.insteadof", "https://h/x/"),
        ]);
        assert_eq!(r.fetch_url("https://h/x/r"), "https://b/r");
        assert_eq!(r.fetch_url("https://h/y/r"), "ssh://a/y/r");
    }

    #[test]
    fn relative_submodule_urls() {
        assert_eq!(
            relative("https://h/o/r.git", "../x.git"),
            "https://h/o/x.git"
        );
        assert_eq!(relative("https://h/o/r/", "./x"), "https://h/o/r/x");
        assert_eq!(relative("git@h:o/r.git", "../x.git"), "git@h:o/x.git");
        assert_eq!(relative("git@h:r.git", "../x.git"), "git@h:x.git");
    }

    #[test]
    fn plans() {
        let p = plan(&words("git -C sub -c a.b=c fetch --depth 1 origin main")).unwrap();
        assert_eq!(p.dirs, ["sub"]);
        assert_eq!(p.globals, ["-c", "a.b=c"]);
        assert_eq!(
            p.kind,
            Kind::Remotes {
                push: false,
                repository: Some("origin".into()),
                submodules: true
            }
        );
        let p = plan(&words(
            "git push -o ci.skip --force-with-lease up HEAD:refs/heads/x",
        ))
        .unwrap();
        assert_eq!(
            p.kind,
            Kind::Remotes {
                push: true,
                repository: Some("up".into()),
                submodules: true
            }
        );
        let p = plan(&words("git push --repo=up")).unwrap();
        assert!(matches!(p.kind, Kind::Remotes { repository: Some(r), .. } if r == "up"));
        let p = plan(&words("git fetch --all --no-recurse-submodules")).unwrap();
        assert_eq!(
            p.kind,
            Kind::Remotes {
                push: false,
                repository: None,
                submodules: false
            }
        );
        let p = plan(&words("git pull -s ours --rebase")).unwrap();
        assert!(matches!(
            p.kind,
            Kind::Remotes {
                repository: None,
                ..
            }
        ));
        let p = plan(&words("git ls-remote -oX https://h/r")).unwrap();
        assert!(matches!(p.kind, Kind::Remotes { repository: Some(r), .. } if r == "https://h/r"));
        let p = plan(&words("git push origin \"$(git branch --show-current)\"")).unwrap();
        assert!(matches!(p.kind, Kind::Remotes { repository: Some(r), .. } if r == "origin"));
        let p = plan(&words("git clone --depth 1 -c x.y=z https://h/r dir")).unwrap();
        assert_eq!(
            p.kind,
            Kind::Clone {
                urls: vec!["https://h/r".into(), "dir".into()]
            }
        );
        assert_eq!(p.globals, ["-c", "x.y=z"]);
        assert_eq!(
            plan(&words("git remote -v update")).unwrap().kind,
            Kind::Remotes {
                push: false,
                repository: None,
                submodules: false
            }
        );
        assert_eq!(
            plan(&words("git submodule update --init --recursive"))
                .unwrap()
                .kind,
            Kind::Submodules { recursive: true }
        );
        for src in [
            "git push \"$REMOTE\" main",
            "git --config-env=a.b=V fetch",
            "git clone --recurse-submodules https://h/r",
            "git clone \"$URL\"",
            "git -C \"$d\" fetch",
            "git fetch --upload-pack",
        ] {
            assert_eq!(plan(&words(src)), None, "{src}");
        }
    }

    #[test]
    fn directories_before_each_command() {
        let s =
            sh::parse("cd repo && git fetch; cd -P ../b; git push; cd \"$X\"; git pull").unwrap();
        let d = dirs_before(&s, Dialect::Sh);
        assert_eq!(d[1], Some(vec!["repo".to_owned()]));
        assert_eq!(d[3], Some(vec!["repo".to_owned(), "../b".to_owned()]));
        assert_eq!(d[5], None);
        let s = sh::parse("cd; git fetch").unwrap();
        assert_eq!(dirs_before(&s, Dialect::Sh)[1], None);
        let s = sh::parse("git remote set-url origin git@h:r; git push").unwrap();
        assert_eq!(dirs_before(&s, Dialect::Sh)[1], None);
        let s = sh::parse("git remote -v; git status; git push").unwrap();
        assert_eq!(dirs_before(&s, Dialect::Sh)[2], Some(vec![]));
        let s = ps::parse("Set-Location -Path 'C:\\w\\r'; git fetch").unwrap();
        assert_eq!(
            dirs_before(&s, Dialect::Ps)[1],
            Some(vec!["C:\\w\\r".to_owned()])
        );
        let s = ps::parse("Push-Location r; git fetch; Pop-Location; git push").unwrap();
        let d = dirs_before(&s, Dialect::Ps);
        assert_eq!(
            (d[1].clone(), d[3].clone()),
            (Some(vec!["r".to_owned()]), None)
        );
        if cfg!(windows) {
            let s = sh::parse("cd /c/w/r && git fetch").unwrap();
            assert_eq!(
                dirs_before(&s, Dialect::Sh)[1],
                Some(vec!["C:/w/r".to_owned()])
            );
        }
    }

    #[test]
    fn mentions_of_the_configuration() {
        assert!(mentions_config("export GIT_CONFIG_COUNT=1; git push"));
        assert!(mentions_config("$env:GIT_DIR = 'x'; git push"));
        assert!(mentions_config("HOME=/tmp git push"));
        assert!(mentions_config("$env:HOME = 'x'; git push"));
        assert!(!mentions_config("cd $HOME/r && git push"));
    }

    // --- with git itself ---

    /// A place isolated from the user's configuration, or `None` without git.
    pub(crate) fn isolated(cwd: &Path) -> Option<Place> {
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let place = Place {
            cwd: cwd.to_path_buf(),
            git: PathBuf::from("git"),
            env: vec![
                ("GIT_CONFIG_GLOBAL".into(), null.into()),
                ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
                ("GIT_CONFIG_COUNT".into(), "0".into()),
                ("GIT_CONFIG_PARAMETERS".into(), String::new()),
            ],
        };
        place.run(&[], &[], &["--version"]).map(|_| place)
    }

    pub(crate) fn temp_repo(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "op-reason-git-{tag}-{}-{}",
            std::process::id(),
            crate::log::random_u64()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub(crate) fn git(place: &Place, dir: &Path, args: &[&str]) {
        let d = vec![dir.to_string_lossy().into_owned()];
        assert!(place.run(&d, &[], args).is_some(), "git {args:?}");
    }

    fn off(place: &Place, src: &str, dirs: &[&str]) -> bool {
        let p = plan(&words(src)).unwrap();
        let dirs: Vec<String> = dirs.iter().map(|d| (*d).to_owned()).collect();
        stays_off_ssh(&p, &dirs, place)
    }

    #[test]
    fn reads_the_remotes_with_git() {
        let root = temp_repo("remotes");
        let Some(place) = isolated(&root) else {
            eprintln!("no git: skipped");
            return;
        };
        let r = root.join("r");
        std::fs::create_dir_all(&r).unwrap();
        git(&place, &r, &["init", "-q"]);
        git(
            &place,
            &r,
            &["remote", "add", "origin", "https://github.com/me/r.git"],
        );
        assert!(off(&place, "git fetch", &["r"]));
        assert!(off(&place, "git push origin main", &["r"]));
        assert!(off(&place, "git -C r ls-remote origin", &[]));
        assert!(
            !off(&place, "git fetch", &[]),
            "not a repository: no remotes"
        );
        assert!(!off(&place, "git fetch", &["missing"]));
        assert!(!off(
            &place,
            "git ls-remote git@github.com:me/r.git",
            &["r"]
        ));
        assert!(off(
            &place,
            "git -c url.https://github.com/.insteadOf=git@github.com: ls-remote git@github.com:me/r.git",
            &["r"]
        ));
        assert!(!off(
            &place,
            "git -c url.git@github.com:.pushInsteadOf=https://github.com/ push",
            &["r"]
        ));
        assert!(off(&place, "git clone https://github.com/me/r.git", &[]));
        assert!(!off(&place, "git clone git@github.com:me/r.git", &[]));
        assert!(off(
            &place,
            "git clone -c url.https://github.com/.insteadOf=git@github.com: git@github.com:me/r.git",
            &[]
        ));
        git(
            &place,
            &r,
            &["remote", "add", "up", "git@github.com:up/r.git"],
        );
        assert!(off(&place, "git fetch origin", &["r"]));
        assert!(!off(&place, "git fetch up", &["r"]));
        assert!(
            !off(&place, "git fetch", &["r"]),
            "the default may be any remote"
        );
        assert!(!off(&place, "git remote update", &["r"]));
        // the agent's environment rewrites it (settings.json's env in Claude Code)
        let mut rewritten = isolated(&root).unwrap();
        rewritten.env.retain(|(k, _)| k != "GIT_CONFIG_COUNT");
        rewritten.env.extend([
            ("GIT_CONFIG_COUNT".to_owned(), "1".to_owned()),
            (
                "GIT_CONFIG_KEY_0".to_owned(),
                "url.https://github.com/.insteadOf".to_owned(),
            ),
            (
                "GIT_CONFIG_VALUE_0".to_owned(),
                "git@github.com:".to_owned(),
            ),
        ]);
        assert!(off(&rewritten, "git fetch", &["r"]));
        assert!(off(&rewritten, "git push up", &["r"]));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_the_submodules_with_git() {
        let root = temp_repo("submodules");
        let Some(place) = isolated(&root) else {
            eprintln!("no git: skipped");
            return;
        };
        let r = root.join("r");
        std::fs::create_dir_all(&r).unwrap();
        git(&place, &r, &["init", "-q"]);
        git(
            &place,
            &r,
            &["remote", "add", "origin", "https://github.com/me/r.git"],
        );
        assert!(
            !off(&place, "git submodule update --init", &["r"]),
            "no submodules"
        );
        std::fs::write(
            r.join(".gitmodules"),
            "[submodule \"lib\"]\n\tpath = lib\n\turl = ../lib.git\n",
        )
        .unwrap();
        assert!(off(&place, "git submodule update --init", &["r"]));
        assert!(off(&place, "git fetch", &["r"]));
        assert!(
            !off(&place, "git submodule update --init --recursive", &["r"]),
            "not checked out"
        );
        std::fs::write(
            r.join(".gitmodules"),
            "[submodule \"lib\"]\n\tpath = lib\n\turl = git@github.com:me/lib.git\n",
        )
        .unwrap();
        assert!(!off(&place, "git submodule update", &["r"]));
        assert!(!off(&place, "git fetch", &["r"]));
        assert!(off(&place, "git fetch --no-recurse-submodules", &["r"]));
        // a checked-out submodule fetches from its own remotes
        std::fs::write(
            r.join(".gitmodules"),
            "[submodule \"lib\"]\n\tpath = lib\n\turl = https://github.com/me/lib.git\n",
        )
        .unwrap();
        let lib = r.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        git(&place, &lib, &["init", "-q"]);
        git(
            &place,
            &lib,
            &["remote", "add", "origin", "https://github.com/me/lib.git"],
        );
        assert!(off(&place, "git submodule update --recursive", &["r"]));
        git(
            &place,
            &lib,
            &["remote", "add", "fork", "git@github.com:me/lib.git"],
        );
        assert!(!off(&place, "git fetch", &["r"]));
        let _ = std::fs::remove_dir_all(&root);
    }
}
