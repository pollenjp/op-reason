//! Asynchronous notification sound playback via Win32 `PlaySoundW`.
//!
//! - Built-in presets play directly from `&'static [u8]` (`SND_MEMORY | SND_ASYNC | SND_NODEFAULT`).
//! - Custom `.wav` files play by path (`SND_FILENAME | SND_ASYNC | SND_NODEFAULT`) after checking for a valid
//!   `RIFF....WAVE` header so missing or malformed files fall back silently without errors or OS default beeps.
//! - `off` plays nothing.

use std::path::Path;

use op_reason_core::settings;
use op_reason_core::sound::{self, Sound, WavFileState};
use windows::Win32::Media::Audio::{
    PlaySoundW, SND_ASYNC, SND_FILENAME, SND_MEMORY, SND_NODEFAULT,
};
use windows::core::{HSTRING, PCWSTR};

use super::app;

/// Reads the effective notification sound from `settings.json` (fresh every time, so changes apply without restarting
/// the SSH relay), falling back to `OPREASON_SOUND` and then `crystal-op`.
pub fn configured() -> Sound {
    let text = app::settings_file()
        .and_then(|f| std::fs::read(f).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned());
    let values = settings::values(text.as_deref());
    sound::pick(values.sound.as_ref())
}

/// Plays the configured notification sound asynchronously (silent on `off` or invalid/missing custom `.wav`).
pub fn play_configured() {
    let _ = play(&configured());
}

/// Plays `sound` asynchronously. Returns `true` when playback was started, `false` for `off` or when a custom file is
/// missing, invalid, or could not be played.
pub fn play(sound: &Sound) -> bool {
    match sound {
        Sound::Off => false,
        Sound::Preset(preset) => {
            let bytes = crate::sounds::bytes(*preset);
            // SAFETY: `bytes` is `'static` and 4-byte aligned, so it stays valid for the lifetime of `SND_ASYNC`
            // playback; `SND_MEMORY` tells `PlaySoundW` to read WAV bytes at this pointer.
            unsafe {
                PlaySoundW(
                    PCWSTR(bytes.as_ptr().cast::<u16>()),
                    None,
                    SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
                )
                .as_bool()
            }
        }
        Sound::File(path) => {
            if sound::check_wav_file(Path::new(path)) != WavFileState::Ok {
                return false;
            }
            let wide = HSTRING::from(path.as_str());
            // SAFETY: `wide` is null-terminated and outlives the `PlaySoundW` call; `SND_FILENAME | SND_NODEFAULT`
            // never falls back to the OS default beep.
            unsafe { PlaySoundW(&wide, None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT).as_bool() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use op_reason_core::sound::Preset;

    #[test]
    fn off_and_missing_or_invalid_wav_fall_back_silently() {
        assert!(!play(&Sound::Off));
        let dir = std::env::temp_dir().join(format!("op-reason-win-sound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let missing = dir.join("missing.wav");
        assert!(!play(&Sound::File(missing.display().to_string())));

        let invalid = dir.join("invalid.wav");
        std::fs::write(&invalid, b"not a wav").unwrap();
        assert!(!play(&Sound::File(invalid.display().to_string())));

        // Built-in preset never panics even on a runner without an audio device
        let _ = play(&Sound::Preset(Preset::CrystalOp));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
