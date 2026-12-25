//! `hook.json`, the hook's configuration (design `2026-12-06-ssh-reason-hook-design.md` §6): read on each call; a
//! missing file means the defaults, and so does one that cannot be read or parsed (with a warning).

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The variable that names the file.
pub const ENV_CONFIG: &str = "OPREASON_HOOK_CONFIG";
/// The file's name in op-reason's folder.
pub const FILE: &str = "hook.json";

/// What the hook does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Part 1: fill the reason from the description.
    pub describe: bool,
    /// Part 2: deny commands that visibly run ssh without a reason.
    pub require: bool,
    /// More programs that part 2 counts (their file names, lower case, without `.exe`).
    pub ssh_commands: Vec<String>,
    /// Part 3: the tools that run a command elsewhere.
    pub forward: Vec<Forward>,
    /// On Windows, deny commands that run the 1Password CLI itself (`op`, `op.exe`) rather than through op-reason.
    pub deny_op: bool,
    /// Inject `OPREASON_CLOUD_REASON` / `OPREASON_CLOUD_REASON_SOURCE` for detected cloud commands (never denies).
    pub cloud_reason: bool,
    /// Extra cloud command names (file names, lower case, without `.exe`/`.cmd`/`.bat`).
    pub cloud_commands: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            describe: true,
            require: true,
            ssh_commands: Vec::new(),
            forward: Vec::new(),
            deny_op: true,
            cloud_reason: true,
            cloud_commands: Vec::new(),
        }
    }
}

/// A tool that runs a command on another machine, and how it takes a variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forward {
    /// The words its commands start with: the program (lower case, without `.exe`), then words that follow exactly.
    pub command: Vec<String>,
    /// The arguments for one variable, with `{name}` and `{value}`.
    pub env: Vec<String>,
}

/// A program's name as the hook compares it: the file name, lower case, without `.exe`.
pub fn program_name(word: &str) -> String {
    let file = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let lower = file.to_lowercase();
    match lower.strip_suffix(".exe") {
        Some(stem) => stem.to_owned(),
        None => lower,
    }
}

/// A cloud command's name: like [`program_name`], also stripping `.cmd` and `.bat` (for Windows `gcloud.cmd`, etc.).
pub fn cloud_program_name(word: &str) -> String {
    let base = program_name(word);
    if let Some(stem) = base
        .strip_suffix(".cmd")
        .or_else(|| base.strip_suffix(".bat"))
    {
        stem.to_owned()
    } else {
        base
    }
}

/// The file: `OPREASON_HOOK_CONFIG`, else `%LOCALAPPDATA%\op-reason\hook.json` (Windows) or
/// `${XDG_CONFIG_HOME:-~/.config}/op-reason/hook.json`.
pub fn default_path(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let set = |k: &str| env(k).filter(|v| !v.is_empty());
    if let Some(p) = set(ENV_CONFIG) {
        return Some(PathBuf::from(p));
    }
    if cfg!(windows) {
        return set("LOCALAPPDATA").map(|d| PathBuf::from(d).join("op-reason").join(FILE));
    }
    let base = set("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| set("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("op-reason").join(FILE))
}

/// The configuration in `path` (the defaults when there is none), and a warning when the file could not be used
/// whole.
pub fn load(path: Option<&Path>) -> (Config, Option<String>) {
    let Some(path) = path else {
        return (Config::default(), None);
    };
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let (cfg, problems) = parse(&text);
            let warning = (!problems.is_empty())
                .then(|| format!("{}: {}", path.display(), problems.join("; ")));
            (cfg, warning)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Config::default(), None),
        Err(e) => (Config::default(), Some(format!("{}: {e}", path.display()))),
    }
}

/// The configuration in `text`, and what in it was not used.
pub fn parse(text: &str) -> (Config, Vec<String>) {
    let mut cfg = Config::default();
    let mut problems = Vec::new();
    let root: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return (cfg, vec![format!("not JSON ({e})")]),
    };
    let Some(map) = root.as_object() else {
        return (cfg, vec!["not a JSON object".to_owned()]);
    };
    for (key, value) in map {
        match key.as_str() {
            "describe" => match value.as_bool() {
                Some(b) => cfg.describe = b,
                None => problems.push("describe is not true or false".to_owned()),
            },
            "require" => match value.as_bool() {
                Some(b) => cfg.require = b,
                None => problems.push("require is not true or false".to_owned()),
            },
            "deny-op" => match value.as_bool() {
                Some(b) => cfg.deny_op = b,
                None => problems.push("deny-op is not true or false".to_owned()),
            },
            "cloud-reason" => match value.as_bool() {
                Some(b) => cfg.cloud_reason = b,
                None => problems.push("cloud-reason is not true or false".to_owned()),
            },
            "cloud-commands" => match strings(value) {
                Some(list) => {
                    cfg.cloud_commands = list.iter().map(|s| cloud_program_name(s)).collect();
                }
                None => problems.push("cloud-commands is not a list of names".to_owned()),
            },
            "ssh-commands" => match strings(value) {
                Some(list) => cfg.ssh_commands = list.iter().map(|s| program_name(s)).collect(),
                None => problems.push("ssh-commands is not a list of names".to_owned()),
            },
            "forward" => match value.as_array() {
                Some(list) => {
                    for (n, entry) in list.iter().enumerate() {
                        match forward(entry) {
                            Some(f) => cfg.forward.push(f),
                            None => problems.push(format!(
                                "forward[{n}] is not {{\"command\": [words], \"env\": [arguments with {{name}} and {{value}}]}} \
                                 (arguments of letters, digits and _ = : . / + - only)"
                            )),
                        }
                    }
                }
                None => problems.push("forward is not a list".to_owned()),
            },
            other => problems.push(format!("unknown key {other}")),
        }
    }
    (cfg, problems)
}

/// A list of non-empty strings.
fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array()?
        .iter()
        .map(|s| s.as_str().filter(|s| !s.is_empty()).map(str::to_owned))
        .collect()
}

fn forward(v: &Value) -> Option<Forward> {
    let mut command = strings(v.get("command")?)?;
    let env = v
        .get("env")?
        .as_array()?
        .iter()
        .map(|s| s.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let first = command.first_mut()?;
    *first = program_name(first);
    let placeholders =
        env.iter().any(|a| a.contains("{value}")) && env.iter().any(|a| a.contains("{name}"));
    let inert = env
        .iter()
        .all(|a| inert_word(&a.replace("{name}", "N").replace("{value}", "v")));
    (placeholders && inert).then_some(Forward { command, env })
}

/// A word that means nothing but itself to bash, zsh and PowerShell, inside quotes or out: letters, digits and
/// `_ = : . / + - %`, not starting with `=` (zsh's `=command`), and not `--%` (PowerShell's stop-parsing token). The
/// hook writes only such words into a command (design `2026-12-06-ssh-reason-hook-design.md` §6.1), so that a word put
/// in a place the lexer misjudged (inside a string, say) stays text there.
pub fn inert_word(word: &str) -> bool {
    !word.is_empty()
        && !word.starts_with('=')
        && word != "--%"
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_=:./+-%".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_without_a_file() {
        let (cfg, warning) = load(Some(Path::new("/nonexistent/op-reason/hook.json")));
        assert_eq!(cfg, Config::default());
        assert!(
            cfg.describe
                && cfg.require
                && cfg.deny_op
                && cfg.cloud_reason
                && cfg.cloud_commands.is_empty()
                && cfg.forward.is_empty()
        );
        assert_eq!(warning, None);
        assert_eq!(load(None), (Config::default(), None));
    }

    #[test]
    fn reads_every_key() {
        let (cfg, problems) = parse(
            r#"{"describe": false, "require": true, "deny-op": false, "cloud-reason": false,
                "cloud-commands": ["my-aws", "C:\\bin\\GCloud-Wrap.CMD"],
                "ssh-commands": ["deploy-ssh", "C:\\bin\\My-SSH.exe"],
                "forward": [{"command": ["HC.exe", "exec"], "env": ["--env", "{name}={value}"]}]}"#,
        );
        assert!(problems.is_empty(), "{problems:?}");
        assert!(!cfg.describe && !cfg.deny_op && !cfg.cloud_reason);
        assert_eq!(cfg.cloud_commands, vec!["my-aws", "gcloud-wrap"]);
        assert_eq!(cfg.ssh_commands, vec!["deploy-ssh", "my-ssh"]);
        assert_eq!(
            cfg.forward,
            vec![Forward {
                command: vec!["hc".into(), "exec".into()],
                env: vec!["--env".into(), "{name}={value}".into()],
            }]
        );
    }

    #[test]
    fn bad_parts_are_skipped_and_named() {
        let (cfg, problems) = parse(
            r#"{"describe": "yes", "deny-op": 0, "cloud-reason": "no", "cloud-commands": 42,
                "forward": [{"command": [], "env": ["{name}={value}"]},
                {"command": ["hc"], "env": ["--env"]}, {"command": ["hc", "run"], "env": ["-e", "{name}={value}"]}],
                "other": 1}"#,
        );
        assert!(
            cfg.describe && cfg.deny_op && cfg.cloud_reason && cfg.cloud_commands.is_empty(),
            "a wrong value keeps the default"
        );
        assert_eq!(cfg.forward.len(), 1);
        assert_eq!(cfg.forward[0].command, vec!["hc", "run"]);
        assert_eq!(problems.len(), 7, "{problems:?}");
        let (cfg, problems) = parse("not json");
        assert_eq!(cfg, Config::default());
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn forward_arguments_must_be_inert() {
        for env in [
            r#"["--env", "'{name}={value}'"]"#,
            r#"["--env", "{name}=\"{value}\""]"#,
            r#"["--env {name}={value}"]"#,
            r#"["--env", "{name}=$({value})"]"#,
            r#"["={name}={value}"]"#,
        ] {
            let (cfg, problems) = parse(&format!(
                r#"{{"forward": [{{"command": ["hc", "exec"], "env": {env}}}]}}"#
            ));
            assert!(cfg.forward.is_empty(), "{env}");
            assert_eq!(problems.len(), 1, "{env}: {problems:?}");
        }
        assert!(inert_word("OPREASON_SSH_REASON=pct:a%20b"));
        assert!(inert_word("--setenv=N=v"));
        assert!(!inert_word("--%"));
        assert!(!inert_word("a b"));
    }

    #[test]
    fn the_path() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| (*v).to_owned())
            }
        };
        assert_eq!(
            default_path(&env(&[(ENV_CONFIG, "/x/h.json"), ("HOME", "/home/me")])),
            Some(PathBuf::from("/x/h.json"))
        );
        if !cfg!(windows) {
            assert_eq!(
                default_path(&env(&[("HOME", "/home/me")])),
                Some(PathBuf::from("/home/me/.config/op-reason/hook.json"))
            );
            assert_eq!(
                default_path(&env(&[("XDG_CONFIG_HOME", "/cfg"), ("HOME", "/home/me")])),
                Some(PathBuf::from("/cfg/op-reason/hook.json"))
            );
        }
        assert_eq!(program_name("/usr/bin/SSH"), "ssh");
        assert_eq!(
            program_name("C:\\Windows\\System32\\OpenSSH\\ssh.exe"),
            "ssh"
        );
    }
}
