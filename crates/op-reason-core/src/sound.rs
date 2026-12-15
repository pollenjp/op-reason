//! Custom notification sound settings for op-reason's approval windows.
//!
//! Supported values (in `settings.json`'s `"sound"` field and `OPREASON_SOUND`):
//! - One of the 8 built-in presets (`crystal-op` is the effective default for op-reason)
//! - `off` (silent)
//! - An absolute path to a `.wav` file
//! - `default` (in CLI / `OPREASON_SOUND`; removes `"sound"` from `settings.json` so `OPREASON_SOUND` or `crystal-op`
//!   applies)

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use crate::settings::catalog;

/// Environment variable used when `settings.json` has no `"sound"` choice.
pub const ENV_SOUND: &str = "OPREASON_SOUND";

/// Built-in notification sound presets shared with ask-reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Preset {
    /// Crystal Chime (op-reason default).
    #[default]
    CrystalOp,
    /// Crystal Chime (ask-reason variant).
    CrystalAsk,
    /// Soft Marimba (op-reason variant).
    MarimbaOp,
    /// Soft Marimba (ask-reason variant).
    MarimbaAsk,
    /// Crisp Synth Pluck (op-reason variant).
    SynthOp,
    /// Crisp Synth Pluck (ask-reason variant).
    SynthAsk,
    /// Minimal Double-Pip (op-reason variant).
    MinimalOp,
    /// Minimal Double-Pip (ask-reason variant).
    MinimalAsk,
}

impl Preset {
    /// The effective default preset for op-reason.
    pub const DEFAULT: Preset = Preset::CrystalOp;

    /// All 8 built-in presets in display order (op-reason's default first).
    pub const ALL: [Preset; 8] = [
        Preset::CrystalOp,
        Preset::CrystalAsk,
        Preset::MarimbaOp,
        Preset::MarimbaAsk,
        Preset::SynthOp,
        Preset::SynthAsk,
        Preset::MinimalOp,
        Preset::MinimalAsk,
    ];

    /// The canonical preset name used in `settings.json`, CLI, and `OPREASON_SOUND`.
    pub fn as_str(self) -> &'static str {
        match self {
            Preset::CrystalOp => "crystal-op",
            Preset::CrystalAsk => "crystal-ask",
            Preset::MarimbaOp => "marimba-op",
            Preset::MarimbaAsk => "marimba-ask",
            Preset::SynthOp => "synth-op",
            Preset::SynthAsk => "synth-ask",
            Preset::MinimalOp => "minimal-op",
            Preset::MinimalAsk => "minimal-ask",
        }
    }

    /// Parses an exact preset name.
    pub fn parse(word: &str) -> Option<Preset> {
        match word {
            "crystal-op" => Some(Preset::CrystalOp),
            "crystal-ask" => Some(Preset::CrystalAsk),
            "marimba-op" => Some(Preset::MarimbaOp),
            "marimba-ask" => Some(Preset::MarimbaAsk),
            "synth-op" => Some(Preset::SynthOp),
            "synth-ask" => Some(Preset::SynthAsk),
            "minimal-op" => Some(Preset::MinimalOp),
            "minimal-ask" => Some(Preset::MinimalAsk),
            _ => None,
        }
    }
}

/// A configured notification sound (other than `"default"` / unset).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    /// One of the 8 embedded WAV presets.
    Preset(Preset),
    /// Silent.
    Off,
    /// An absolute path to a custom `.wav` file.
    File(String),
}

impl Sound {
    /// Parses a sound value (`off`, a preset name, or an absolute `.wav` path). `"default"` returns `None` (it means
    /// unset in `settings.json`, matching [`crate::lang::Lang::parse`]).
    pub fn parse(text: &str) -> Option<Sound> {
        if text == "off" {
            return Some(Sound::Off);
        }
        if let Some(preset) = Preset::parse(text) {
            return Some(Sound::Preset(preset));
        }
        if is_wav_path(text) {
            return Some(Sound::File(text.to_owned()));
        }
        None
    }

    /// The setting text as stored in `settings.json` and printed by `get`.
    pub fn as_str(&self) -> &str {
        match self {
            Sound::Preset(p) => p.as_str(),
            Sound::Off => "off",
            Sound::File(path) => path.as_str(),
        }
    }

    /// Compares two sound values (file paths ignore ASCII case on Windows).
    pub fn same(&self, other: &Sound) -> bool {
        match (self, other) {
            (Sound::File(a), Sound::File(b)) => a.eq_ignore_ascii_case(b),
            _ => self == other,
        }
    }
}

/// Whether `text` is an absolute path ending in `.wav` (case-insensitive) with a non-empty stem and no control
/// characters.
pub fn is_wav_path(text: &str) -> bool {
    if text.chars().any(char::is_control) || !catalog::absolute(text) {
        return false;
    }
    let name = text.rsplit(['\\', '/']).next().unwrap_or("");
    name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(".wav")
}

/// Resolves the effective sound: the chosen value in `settings.json` first, otherwise `OPREASON_SOUND` when set and
/// accepted, otherwise [`Preset::DEFAULT`] (`crystal-op`).
pub fn resolve(chosen: Option<&Sound>, env: &dyn Fn(&str) -> Option<String>) -> Sound {
    if let Some(sound) = chosen {
        return sound.clone();
    }
    if let Some(raw) = env(ENV_SOUND) {
        let v = raw.trim();
        if !v.is_empty()
            && v != "default"
            && let Some(sound) = Sound::parse(v)
        {
            return sound;
        }
    }
    Sound::Preset(Preset::DEFAULT)
}

/// [`resolve`] with the process environment.
pub fn pick(chosen: Option<&Sound>) -> Sound {
    resolve(chosen, &|k| std::env::var(k).ok())
}

/// Result of inspecting a custom `.wav` file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WavFileState {
    /// File exists and begins with a `RIFF....WAVE` header.
    Ok,
    /// File does not exist.
    Missing,
    /// File exists and is readable, but does not begin with a `RIFF....WAVE` header.
    NotWav,
    /// File could not be opened or read.
    Unreadable(String),
}

/// Checks whether a byte slice begins with a valid WAV `RIFF....WAVE` header.
pub fn check_wav_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE"
}

/// Checks whether `path` exists and starts with a `RIFF....WAVE` header.
pub fn check_wav_file(path: &Path) -> WavFileState {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return WavFileState::Missing,
        Err(e) => return WavFileState::Unreadable(e.to_string()),
    };
    let mut header = [0u8; 12];
    let mut filled = 0;
    while filled < header.len() {
        match file.read(&mut header[filled..]) {
            Ok(0) => return WavFileState::NotWav,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return WavFileState::Unreadable(e.to_string()),
        }
    }
    if check_wav_bytes(&header) {
        WavFileState::Ok
    } else {
        WavFileState::NotWav
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;

    fn with(chosen: Option<&Sound>, pairs: &[(&str, &str)]) -> Sound {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        resolve(chosen, &|k| map.get(k).cloned())
    }

    #[test]
    fn presets_round_trip() {
        assert_eq!(Preset::ALL.len(), 8);
        assert_eq!(Preset::DEFAULT, Preset::CrystalOp);
        for p in Preset::ALL {
            assert_eq!(Preset::parse(p.as_str()), Some(p));
            assert_eq!(Sound::parse(p.as_str()), Some(Sound::Preset(p)));
        }
        assert_eq!(Preset::parse("crystal"), None);
        assert_eq!(Preset::parse("CRYSTAL-OP"), None);
    }

    #[test]
    fn sound_parses_presets_off_and_absolute_wav_paths() {
        assert_eq!(Sound::parse("off"), Some(Sound::Off));
        assert_eq!(Sound::parse("default"), None);
        assert_eq!(Sound::parse(""), None);
        assert_eq!(Sound::parse("unknown"), None);
        assert_eq!(
            Sound::parse(r"C:\sounds\chime.wav"),
            Some(Sound::File(r"C:\sounds\chime.wav".into()))
        );
        assert_eq!(
            Sound::parse(r"C:\sounds\CHIME.WAV"),
            Some(Sound::File(r"C:\sounds\CHIME.WAV".into()))
        );
        assert_eq!(
            Sound::parse(r"\\server\share\alert.wav"),
            Some(Sound::File(r"\\server\share\alert.wav".into()))
        );
        assert_eq!(
            Sound::parse("D:/sounds/a=b.wav"),
            Some(Sound::File("D:/sounds/a=b.wav".into()))
        );
        for bad in [
            "relative.wav",
            r"sub\chime.wav",
            r"C:\sounds\chime.mp3",
            r"C:\sounds\.wav",
            "C:\\sounds\\a\nb.wav",
        ] {
            assert_eq!(Sound::parse(bad), None, "{bad:?}");
        }
        let unix = Sound::parse("/tmp/chime.wav");
        if cfg!(windows) {
            assert_eq!(unix, None);
        } else {
            assert_eq!(unix, Some(Sound::File("/tmp/chime.wav".into())));
        }
    }

    #[test]
    fn resolve_prefers_chosen_then_env_then_crystal_op() {
        assert_eq!(with(None, &[]), Sound::Preset(Preset::CrystalOp));
        assert_eq!(
            with(None, &[(ENV_SOUND, "marimba-ask")]),
            Sound::Preset(Preset::MarimbaAsk)
        );
        assert_eq!(with(None, &[(ENV_SOUND, "off")]), Sound::Off);
        assert_eq!(
            with(None, &[(ENV_SOUND, "default")]),
            Sound::Preset(Preset::CrystalOp)
        );
        assert_eq!(
            with(None, &[(ENV_SOUND, "invalid-value")]),
            Sound::Preset(Preset::CrystalOp)
        );
        assert_eq!(
            with(None, &[(ENV_SOUND, r"C:\sounds\ding.wav")]),
            Sound::File(r"C:\sounds\ding.wav".into())
        );
        assert_eq!(
            with(Some(&Sound::Off), &[(ENV_SOUND, "synth-op")]),
            Sound::Off
        );
        assert_eq!(
            with(
                Some(&Sound::Preset(Preset::MinimalOp)),
                &[(ENV_SOUND, "off")]
            ),
            Sound::Preset(Preset::MinimalOp)
        );
    }

    #[test]
    fn sound_same_ignores_case_for_files() {
        let a = Sound::File(r"C:\Sounds\Chime.wav".into());
        let b = Sound::File(r"c:\sounds\chime.WAV".into());
        assert!(a.same(&b));
        assert!(!a.same(&Sound::Off));
        assert!(Sound::Preset(Preset::CrystalOp).same(&Sound::Preset(Preset::CrystalOp)));
    }

    #[test]
    fn check_wav_file_detects_ok_missing_not_wav_and_unreadable() {
        let dir: PathBuf =
            std::env::temp_dir().join(format!("op-reason-sound-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let missing = dir.join("missing.wav");
        assert_eq!(check_wav_file(&missing), WavFileState::Missing);

        let valid = dir.join("valid.wav");
        let mut wav = b"RIFF\x24\x00\x00\x00WAVEfmt ".to_vec();
        wav.extend_from_slice(&[0u8; 28]);
        fs::write(&valid, &wav).unwrap();
        assert_eq!(check_wav_file(&valid), WavFileState::Ok);

        let bogus = dir.join("bogus.wav");
        fs::write(&bogus, b"not a wav file at all").unwrap();
        assert_eq!(check_wav_file(&bogus), WavFileState::NotWav);

        let short = dir.join("short.wav");
        fs::write(&short, b"RIFF").unwrap();
        assert_eq!(check_wav_file(&short), WavFileState::NotWav);

        let as_dir = dir.join("dir.wav");
        fs::create_dir_all(&as_dir).unwrap();
        assert!(matches!(
            check_wav_file(&as_dir),
            WavFileState::Unreadable(_)
        ));

        let _ = fs::remove_dir_all(&dir);
    }
}
