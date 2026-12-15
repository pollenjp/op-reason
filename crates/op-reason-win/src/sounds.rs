//! Embedded built-in notification sound presets (44.1 kHz / 16-bit PCM mono WAV).
//!
//! Portable so Linux tests can verify every embedded WAV header and format.

use op_reason_core::sound::Preset;

/// 4-byte aligned wrapper so `PlaySoundW(..., SND_MEMORY)` always receives an aligned buffer.
#[repr(C, align(4))]
struct Aligned<const N: usize>([u8; N]);

macro_rules! embed_wav {
    ($name:ident, $path:literal) => {
        static $name: Aligned<{ include_bytes!($path).len() }> = Aligned(*include_bytes!($path));
    };
}

embed_wav!(CRYSTAL_OP, "../assets/sounds/crystal-op.wav");
embed_wav!(CRYSTAL_ASK, "../assets/sounds/crystal-ask.wav");
embed_wav!(MARIMBA_OP, "../assets/sounds/marimba-op.wav");
embed_wav!(MARIMBA_ASK, "../assets/sounds/marimba-ask.wav");
embed_wav!(SYNTH_OP, "../assets/sounds/synth-op.wav");
embed_wav!(SYNTH_ASK, "../assets/sounds/synth-ask.wav");
embed_wav!(MINIMAL_OP, "../assets/sounds/minimal-op.wav");
embed_wav!(MINIMAL_ASK, "../assets/sounds/minimal-ask.wav");

/// Returns the embedded WAV bytes for a built-in preset.
pub fn bytes(preset: Preset) -> &'static [u8] {
    match preset {
        Preset::CrystalOp => &CRYSTAL_OP.0,
        Preset::CrystalAsk => &CRYSTAL_ASK.0,
        Preset::MarimbaOp => &MARIMBA_OP.0,
        Preset::MarimbaAsk => &MARIMBA_ASK.0,
        Preset::SynthOp => &SYNTH_OP.0,
        Preset::SynthAsk => &SYNTH_ASK.0,
        Preset::MinimalOp => &MINIMAL_OP.0,
        Preset::MinimalAsk => &MINIMAL_ASK.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use op_reason_core::sound::check_wav_bytes;

    #[test]
    fn every_embedded_preset_is_a_valid_44100hz_16bit_mono_pcm_wav() {
        for preset in Preset::ALL {
            let data = bytes(preset);
            assert!(
                check_wav_bytes(data),
                "{}: missing RIFF/WAVE header",
                preset.as_str()
            );
            assert!(data.len() >= 44, "{}: too short", preset.as_str());
            assert_eq!(
                data.as_ptr() as usize % 4,
                0,
                "{}: 4-byte aligned for PlaySoundW",
                preset.as_str()
            );
            assert_eq!(&data[12..16], b"fmt ", "{}", preset.as_str());
            let audio_format = u16::from_le_bytes([data[20], data[21]]);
            let channels = u16::from_le_bytes([data[22], data[23]]);
            let sample_rate = u32::from_le_bytes([data[24], data[25], data[26], data[27]]);
            let bits_per_sample = u16::from_le_bytes([data[34], data[35]]);
            assert_eq!(audio_format, 1, "{}: PCM", preset.as_str());
            assert_eq!(channels, 1, "{}: mono", preset.as_str());
            assert_eq!(sample_rate, 44_100, "{}: 44.1 kHz", preset.as_str());
            assert_eq!(bits_per_sample, 16, "{}: 16-bit", preset.as_str());
        }
    }
}
