//! The list of settings (design `2026-11-23-settings-design.md` §4): their names, which are kept in `settings.json`,
//! the values each takes and its default.

use crate::colors::{Appearance, ColorMode, ColorPreset, ColorRole, HexColor};
use crate::lang::Lang;
use crate::settings::values::{self, RelayMode};
use crate::sound::Sound;

/// A setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Name {
    /// `lang` (file).
    Lang,
    /// `sound` (file): notification sound preset, `off`, custom `.wav` path, or `default`.
    Sound,
    /// `colors.<normal|test>.preset` (file): window color preset or `default`.
    ColorPreset(ColorMode),
    /// `colors.<normal|test>.<dark|light>.<role>` (file): `#rrggbb` override or `default`.
    ColorRole(ColorMode, Appearance, ColorRole),
    /// `relay.mode` (file).
    RelayMode,
    /// `relay.time-limit` (file).
    RelayTimeLimit,
    /// `relay.answer-wait` (file).
    RelayAnswerWait,
    /// `relay.autostart`: op-reason's scheduled task.
    RelayAutostart,
    /// `relay.running`: the relay that answers on its pipe.
    RelayRunning,
    /// `relay.tray-icon` (file): the relay's icon in the notification area.
    RelayTrayIcon,
    /// `start-menu`: the shortcut to the settings window in the Start menu.
    StartMenu,
    /// `extension.cloud`: the companion `op-reason-cloud` extension (read-only status).
    ExtensionCloud,
    /// `skill.windows`: Claude Code's skills folder on Windows.
    SkillWindows,
    /// `skill.wsl.<distribution>`.
    SkillWsl(String),
    /// `skill.folder.<folder>`: a folder the user chose.
    SkillFolder(String),
}

/// The settings that are always there, in the order of `list` (the WSL distributions and the chosen folders follow).
pub fn fixed() -> Vec<Name> {
    vec![
        Name::Lang,
        Name::Sound,
        Name::ColorPreset(ColorMode::Normal),
        Name::ColorPreset(ColorMode::Test),
        Name::RelayMode,
        Name::RelayTimeLimit,
        Name::RelayAnswerWait,
        Name::RelayTrayIcon,
        Name::RelayAutostart,
        Name::RelayRunning,
        Name::SkillWindows,
        Name::StartMenu,
        Name::ExtensionCloud,
    ]
}

const COLORS_PREFIX: &str = "colors.";
const WSL_PREFIX: &str = "skill.wsl.";
const FOLDER_PREFIX: &str = "skill.folder.";

impl Name {
    /// A name as the command line writes it.
    pub fn parse(text: &str) -> Result<Name, Usage> {
        let name = match text {
            "lang" => Name::Lang,
            "sound" => Name::Sound,
            "relay.mode" => Name::RelayMode,
            "relay.time-limit" => Name::RelayTimeLimit,
            "relay.answer-wait" => Name::RelayAnswerWait,
            "relay.autostart" => Name::RelayAutostart,
            "relay.running" => Name::RelayRunning,
            "relay.tray-icon" => Name::RelayTrayIcon,
            "start-menu" => Name::StartMenu,
            "extension.cloud" => Name::ExtensionCloud,
            "skill.windows" => Name::SkillWindows,
            _ => {
                if let Some(rest) = text.strip_prefix(COLORS_PREFIX) {
                    let parts: Vec<&str> = rest.split('.').collect();
                    match parts.as_slice() {
                        [mode, "preset"] => {
                            let mode = ColorMode::parse(mode)
                                .ok_or_else(|| Usage::UnknownName(text.to_owned()))?;
                            Name::ColorPreset(mode)
                        }
                        [mode, app, role] => {
                            let mode = ColorMode::parse(mode)
                                .ok_or_else(|| Usage::UnknownName(text.to_owned()))?;
                            let app = Appearance::parse(app)
                                .ok_or_else(|| Usage::UnknownName(text.to_owned()))?;
                            let role = ColorRole::parse(role)
                                .ok_or_else(|| Usage::UnknownName(text.to_owned()))?;
                            Name::ColorRole(mode, app, role)
                        }
                        _ => return Err(Usage::UnknownName(text.to_owned())),
                    }
                } else if let Some(distro) = text.strip_prefix(WSL_PREFIX) {
                    if !distro_name(distro) {
                        return Err(Usage::BadDistro(distro.to_owned()));
                    }
                    Name::SkillWsl(distro.to_owned())
                } else if let Some(folder) = text.strip_prefix(FOLDER_PREFIX) {
                    if !absolute(folder) {
                        return Err(Usage::RelativeFolder(folder.to_owned()));
                    }
                    if wsl_share(folder) {
                        return Err(Usage::WslShare(folder.to_owned()));
                    }
                    Name::SkillFolder(trim_folder(folder).to_owned())
                } else {
                    return Err(Usage::UnknownName(text.to_owned()));
                }
            }
        };
        Ok(name)
    }

    /// The name as the command line writes it.
    pub fn text(&self) -> String {
        match self {
            Name::Lang => "lang".into(),
            Name::Sound => "sound".into(),
            Name::ColorPreset(mode) => format!("colors.{}.preset", mode.as_str()),
            Name::ColorRole(mode, app, role) => {
                format!(
                    "colors.{}.{}.{}",
                    mode.as_str(),
                    app.as_str(),
                    role.as_str()
                )
            }
            Name::RelayMode => "relay.mode".into(),
            Name::RelayTimeLimit => "relay.time-limit".into(),
            Name::RelayAnswerWait => "relay.answer-wait".into(),
            Name::RelayAutostart => "relay.autostart".into(),
            Name::RelayRunning => "relay.running".into(),
            Name::RelayTrayIcon => "relay.tray-icon".into(),
            Name::StartMenu => "start-menu".into(),
            Name::ExtensionCloud => "extension.cloud".into(),
            Name::SkillWindows => "skill.windows".into(),
            Name::SkillWsl(d) => format!("{WSL_PREFIX}{d}"),
            Name::SkillFolder(f) => format!("{FOLDER_PREFIX}{f}"),
        }
    }

    /// Kept in `settings.json` (read by op-reason itself), rather than where the system reads it.
    pub fn is_file(&self) -> bool {
        matches!(
            self,
            Name::Lang
                | Name::Sound
                | Name::ColorPreset(_)
                | Name::ColorRole(_, _, _)
                | Name::RelayMode
                | Name::RelayTimeLimit
                | Name::RelayAnswerWait
                | Name::RelayTrayIcon
        )
    }

    /// The default as `get` prints it; `relay.running` has none (it is a state).
    pub fn default_text(&self) -> Option<&'static str> {
        match self {
            Name::Lang | Name::Sound | Name::ColorPreset(_) | Name::ColorRole(_, _, _) => {
                Some("default")
            }
            Name::RelayMode => Some(RelayMode::default().as_str()),
            Name::RelayTimeLimit => Some("60m"),
            Name::RelayAnswerWait => Some("60s"),
            Name::RelayRunning | Name::ExtensionCloud => None,
            Name::RelayTrayIcon => Some("on"),
            _ => Some("off"),
        }
    }
}

/// A distribution's name as `wsl.exe --list` gives it: letters, digits, `.`, `_` and `-`, not starting with `-`.
pub fn distro_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// An absolute folder: `X:\…` or `X:/…`, `\\server\share…`, and on Linux `/…` (on Windows `/…` is relative to the
/// current drive).
pub fn absolute(folder: &str) -> bool {
    let b = folder.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/'))
        || folder.starts_with(r"\\")
        || (!cfg!(windows) && folder.starts_with('/'))
}

/// A folder in a WSL distribution's share (`\\\\wsl.localhost\\…`, `\\\\wsl$\\…`): links cannot be told through it
/// (design §4); `skill.wsl.<distribution>` is the place inside a distribution.
pub fn wsl_share(folder: &str) -> bool {
    let lower = folder.replace('/', "\\").to_ascii_lowercase();
    lower.starts_with(r"\\wsl.localhost\") || lower.starts_with(r"\\wsl$\")
}

/// A folder without its trailing separators, unless it is a root (`C:\`, `/`).
fn trim_folder(folder: &str) -> &str {
    let trimmed = folder.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() || (trimmed.len() == 2 && trimmed.ends_with(':')) {
        &folder[..(trimmed.len() + 1).min(folder.len())]
    } else {
        trimmed
    }
}

/// A value asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Want {
    /// `default` of a relay value: not set in `settings.json` (the default counts).
    Default,
    /// `lang`: `en`, `ja`, or `default` (`None`: not chosen, `OPREASON_LANG` then English).
    Lang(Option<Lang>),
    /// `sound`: a preset, `off`, a `.wav` path, or `default` (`None`: not chosen, `OPREASON_SOUND` then `crystal-op`).
    Sound(Option<Sound>),
    /// `colors.<mode>.preset`: a concrete preset, or `None` for `default`.
    ColorPreset(Option<ColorPreset>),
    /// `colors.<mode>.<appearance>.<role>`: a `#rrggbb` override, or `None` for `default`.
    ColorHex(Option<HexColor>),
    /// `relay.mode`.
    Mode(RelayMode),
    /// `relay.time-limit`, `relay.answer-wait`: seconds.
    Secs(u64),
    /// `on` or `off`.
    On(bool),
    /// `extension.cloud`: `installed` or `not-installed`.
    Installed(bool),
}

/// A mistake on the command line: nothing is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Usage {
    /// A word that `--settings` does not know.
    UnknownWord(String),
    /// A setting that does not exist.
    UnknownName(String),
    /// A value that the setting does not take.
    BadValue {
        /// The setting.
        name: String,
        /// The value given.
        value: String,
    },
    /// A distribution name that `wsl.exe` would not give.
    BadDistro(String),
    /// A folder that is not absolute.
    RelativeFolder(String),
    /// A folder in a WSL distribution's share.
    WslShare(String),
    /// A word or a setting without what must follow it.
    NoValue(String),
    /// A setting named twice in one command.
    Twice(String),
    /// An argument too many.
    Extra(String),
}

/// The value `text` for the setting `name`.
pub fn want(name: &Name, text: &str) -> Result<Want, Usage> {
    let bad = || Usage::BadValue {
        name: name.text(),
        value: text.to_owned(),
    };
    match name {
        Name::Lang => match text {
            "default" => Ok(Want::Lang(None)),
            _ => Lang::parse(text)
                .map(|l| Want::Lang(Some(l)))
                .ok_or_else(bad),
        },
        Name::Sound => match text {
            "default" => Ok(Want::Sound(None)),
            _ => Sound::parse(text)
                .map(|s| Want::Sound(Some(s)))
                .ok_or_else(bad),
        },
        Name::ColorPreset(_) => match ColorPreset::parse(text) {
            Some(ColorPreset::Default) => Ok(Want::ColorPreset(None)),
            Some(preset) => Ok(Want::ColorPreset(Some(preset))),
            None => Err(bad()),
        },
        Name::ColorRole(_, _, _) => match text {
            "default" => Ok(Want::ColorHex(None)),
            _ => HexColor::parse(text)
                .map(|c| Want::ColorHex(Some(c)))
                .ok_or_else(bad),
        },
        _ if text == "default" && name.is_file() => Ok(Want::Default),
        Name::RelayMode => RelayMode::parse(text).map(Want::Mode).ok_or_else(bad),
        Name::RelayTimeLimit => values::time_limit(text).map(Want::Secs).ok_or_else(bad),
        Name::RelayAnswerWait => values::answer_wait(text).map(Want::Secs).ok_or_else(bad),
        Name::ExtensionCloud => match text {
            "installed" => Ok(Want::Installed(true)),
            "not-installed" => Ok(Want::Installed(false)),
            _ => Err(bad()),
        },
        _ => match text {
            "on" => Ok(Want::On(true)),
            "off" => Ok(Want::On(false)),
            _ => Err(bad()),
        },
    }
}

/// A value as the command line writes it.
pub fn want_text(name: &Name, want: &Want) -> String {
    match want {
        Want::Default
        | Want::Lang(None)
        | Want::Sound(None)
        | Want::ColorPreset(None)
        | Want::ColorHex(None) => "default".into(),
        Want::Lang(Some(l)) => l.code().into(),
        Want::Sound(Some(s)) => s.as_str().to_owned(),
        Want::ColorPreset(Some(p)) => p.as_str().into(),
        Want::ColorHex(Some(c)) => c.to_hex(),
        Want::Mode(m) => m.as_str().into(),
        Want::Secs(s) => match name {
            Name::RelayTimeLimit => values::minutes_text(*s),
            _ => values::seconds_text(*s),
        },
        Want::On(true) => "on".into(),
        Want::On(false) => "off".into(),
        Want::Installed(true) => "installed".into(),
        Want::Installed(false) => "not-installed".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;
    use crate::settings::values::RelayMode;
    use crate::sound::{Preset, Sound};

    #[test]
    fn names_round_trip() {
        for text in [
            "lang",
            "sound",
            "relay.mode",
            "relay.time-limit",
            "relay.answer-wait",
            "relay.autostart",
            "relay.running",
            "relay.tray-icon",
            "start-menu",
            "extension.cloud",
            "skill.windows",
            "skill.wsl.Ubuntu-24.04",
            r"skill.folder.D:\agents\skills",
            r"skill.folder.\\server\share\skills",
        ] {
            assert_eq!(Name::parse(text).unwrap().text(), text, "{text}");
        }
        assert_eq!(
            Name::parse("skill.wsl.Ubuntu-24.04"),
            Ok(Name::SkillWsl("Ubuntu-24.04".into()))
        );
        assert_eq!(
            Name::parse(r"skill.folder.C:\x\"),
            Ok(Name::SkillFolder(r"C:\x".into())),
            "a trailing separator goes"
        );
        assert_eq!(
            Name::parse(r"skill.folder.C:\"),
            Ok(Name::SkillFolder(r"C:\".into())),
            "but not the root's"
        );
    }

    #[test]
    fn names_that_are_refused() {
        for bad in [
            "",
            "relay",
            "relay.modes",
            "Lang",
            "skill.wsl.",
            "skill.wsl.-x",
            "skill.wsl.a b",
        ] {
            assert!(Name::parse(bad).is_err(), "{bad:?}");
        }
        assert_eq!(
            Name::parse("skill.folder.relative/skills"),
            Err(Usage::RelativeFolder("relative/skills".into()))
        );
        assert_eq!(
            Name::parse("skill.wsl.a;b"),
            Err(Usage::BadDistro("a;b".into()))
        );
        assert_eq!(Name::parse("nope"), Err(Usage::UnknownName("nope".into())));
        let unix = Name::parse("skill.folder./tmp/skills");
        if cfg!(windows) {
            assert_eq!(
                unix,
                Err(Usage::RelativeFolder("/tmp/skills".into())),
                "on Windows /… is relative to the current drive"
            );
        } else {
            assert_eq!(unix, Ok(Name::SkillFolder("/tmp/skills".into())));
        }
        for share in [
            r"\\wsl.localhost\Ubuntu\home\me\.codex\skills",
            r"\\WSL$\Ubuntu\x",
        ] {
            assert_eq!(
                Name::parse(&format!("skill.folder.{share}")),
                Err(Usage::WslShare(share.into())),
                "{share}"
            );
        }
    }

    #[test]
    fn kinds_and_defaults() {
        assert!(Name::Lang.is_file() && Name::Sound.is_file() && Name::RelayAnswerWait.is_file());
        assert!(!Name::RelayAutostart.is_file() && !Name::SkillWindows.is_file());
        assert_eq!(Name::Lang.default_text(), Some("default"));
        assert_eq!(Name::Sound.default_text(), Some("default"));
        assert_eq!(Name::RelayMode.default_text(), Some("per-call"));
        assert_eq!(Name::RelayTimeLimit.default_text(), Some("60m"));
        assert_eq!(Name::RelayAnswerWait.default_text(), Some("60s"));
        assert_eq!(Name::RelayAutostart.default_text(), Some("off"));
        assert_eq!(Name::SkillWsl("U".into()).default_text(), Some("off"));
        assert_eq!(Name::RelayRunning.default_text(), None);
        assert!(Name::RelayTrayIcon.is_file() && !Name::StartMenu.is_file());
        assert!(!Name::ExtensionCloud.is_file());
        assert_eq!(Name::ExtensionCloud.default_text(), None);
        assert_eq!(Name::RelayTrayIcon.default_text(), Some("on"));
        assert_eq!(Name::StartMenu.default_text(), Some("off"));
        assert_eq!(fixed().len(), 13);
        assert!(
            fixed().contains(&Name::Sound)
                && fixed().contains(&Name::ColorPreset(ColorMode::Normal))
                && fixed().contains(&Name::ColorPreset(ColorMode::Test))
                && fixed().contains(&Name::RelayTrayIcon)
                && fixed().contains(&Name::StartMenu)
                && fixed().contains(&Name::ExtensionCloud)
        );
    }

    #[test]
    fn values() {
        assert_eq!(want(&Name::Lang, "ja"), Ok(Want::Lang(Some(Lang::Ja))));
        assert_eq!(want(&Name::Lang, "default"), Ok(Want::Lang(None)));
        assert_eq!(want(&Name::Sound, "default"), Ok(Want::Sound(None)));
        assert_eq!(
            want(&Name::Sound, "crystal-op"),
            Ok(Want::Sound(Some(Sound::Preset(Preset::CrystalOp))))
        );
        assert_eq!(want(&Name::Sound, "off"), Ok(Want::Sound(Some(Sound::Off))));
        assert_eq!(
            want(&Name::Sound, r"C:\sounds\chime.wav"),
            Ok(Want::Sound(Some(Sound::File(
                r"C:\sounds\chime.wav".into()
            ))))
        );
        assert!(want(&Name::Sound, "relative.wav").is_err());
        assert!(want(&Name::Sound, "unknown-preset").is_err());
        assert_eq!(
            want(&Name::RelayMode, "show-only"),
            Ok(Want::Mode(RelayMode::ShowOnly))
        );
        assert_eq!(want(&Name::RelayMode, "default"), Ok(Want::Default));
        assert_eq!(
            want(&Name::RelayMode, "later"),
            Err(Usage::BadValue {
                name: "relay.mode".into(),
                value: "later".into()
            })
        );
        assert_eq!(want(&Name::RelayTimeLimit, "90"), Ok(Want::Secs(5400)));
        assert_eq!(want(&Name::RelayTimeLimit, "24h"), Ok(Want::Secs(86400)));
        assert!(want(&Name::RelayTimeLimit, "25h").is_err(), "at most a day");
        assert_eq!(want(&Name::RelayAnswerWait, "60m"), Ok(Want::Secs(3600)));
        assert!(
            want(&Name::RelayAnswerWait, "61m").is_err(),
            "at most an hour"
        );
        assert!(want(&Name::RelayAnswerWait, "18446744073709551615").is_err());
        assert_eq!(want(&Name::RelayAnswerWait, "90"), Ok(Want::Secs(90)));
        assert!(want(&Name::RelayAnswerWait, "1h").is_err());
        assert_eq!(want(&Name::RelayAutostart, "on"), Ok(Want::On(true)));
        assert_eq!(want(&Name::SkillWindows, "off"), Ok(Want::On(false)));
        assert_eq!(want(&Name::RelayTrayIcon, "off"), Ok(Want::On(false)));
        assert_eq!(want(&Name::RelayTrayIcon, "default"), Ok(Want::Default));
        assert_eq!(want(&Name::StartMenu, "on"), Ok(Want::On(true)));
        assert_eq!(
            want(&Name::ExtensionCloud, "installed"),
            Ok(Want::Installed(true))
        );
        assert_eq!(
            want(&Name::ExtensionCloud, "not-installed"),
            Ok(Want::Installed(false))
        );
        assert!(want(&Name::ExtensionCloud, "on").is_err());
        assert!(want(&Name::ExtensionCloud, "default").is_err());
        assert_eq!(
            want_text(&Name::ExtensionCloud, &Want::Installed(true)),
            "installed"
        );
        assert_eq!(
            want_text(&Name::ExtensionCloud, &Want::Installed(false)),
            "not-installed"
        );
        assert!(want(&Name::RelayRunning, "yes").is_err());
        assert!(
            want(&Name::RelayRunning, "default").is_err(),
            "only file settings have a default to go back to"
        );
        assert_eq!(want_text(&Name::RelayTimeLimit, &Want::Secs(5400)), "90m");
        assert_eq!(want_text(&Name::RelayAnswerWait, &Want::Secs(60)), "60s");
        assert_eq!(want_text(&Name::Lang, &Want::Lang(None)), "default");
        assert_eq!(want_text(&Name::Sound, &Want::Sound(None)), "default");
        assert_eq!(
            want_text(
                &Name::Sound,
                &Want::Sound(Some(Sound::Preset(Preset::SynthAsk)))
            ),
            "synth-ask"
        );
        assert_eq!(
            want_text(&Name::Sound, &Want::Sound(Some(Sound::Off))),
            "off"
        );
        assert_eq!(want_text(&Name::RelayMode, &Want::Default), "default");
        assert_eq!(want_text(&Name::SkillWindows, &Want::On(true)), "on");
    }
}
