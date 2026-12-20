// Voice pipeline helper: turns raw captured audio level statistics into a
// push-to-talk transcript request. Audio is recorded on the shell side and
// transcribed on-device through the Windows speech recognizer, so this module
// stays platform-neutral.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    pub text: String,
    pub duration_ms: u64,
    pub on_device: bool,
}

pub const MIN_TRANSCRIPT_CHARS: usize = 2;
pub const MAX_PTT_MS: u64 = 60_000;
pub const SAMPLE_RATE: u32 = 16_000;
pub const SPEECH_RMS_THRESHOLD: f64 = 120.0;

pub fn accept_transcript(
    raw: &str,
    duration_ms: u64,
    on_device: bool,
) -> Result<Transcript, String> {
    if duration_ms > MAX_PTT_MS {
        return Err("recording was longer than 60 seconds".into());
    }
    let text = raw.trim().to_string();
    if text.chars().count() < MIN_TRANSCRIPT_CHARS {
        return Err("no speech was recognized".into());
    }
    Ok(Transcript {
        text,
        duration_ms,
        on_device,
    })
}

pub fn rms(samples: &[i16]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|s| (*s as f64) * (*s as f64)).sum();
    (sum / samples.len() as f64).sqrt()
}

pub fn has_speech(samples: &[i16]) -> bool {
    rms(samples) >= SPEECH_RMS_THRESHOLD
}

/// 16-bit mono PCM WAV container that the speech recognizer can read back.
pub fn wav_bytes(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_short_commands_and_rejects_empty_or_long() {
        let ok = accept_transcript("  open notepad ", 1500, true).unwrap();
        assert_eq!(ok.text, "open notepad");
        assert!(accept_transcript(" ", 100, true).is_err());
        assert!(accept_transcript("open", 61_000, true).is_err());
    }

    #[test]
    fn writes_valid_wav_header_and_detects_speech() {
        let silence = vec![0i16; 160];
        let speech: Vec<i16> = (0..160)
            .map(|i| if i % 2 == 0 { 4000 } else { -4000 })
            .collect();
        let wav = wav_bytes(&speech, SAMPLE_RATE);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(wav.len(), 44 + speech.len() * 2);
        assert_eq!(
            u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize,
            36 + speech.len() * 2
        );
        assert_eq!(
            u32::from_le_bytes(wav[24..28].try_into().unwrap()),
            SAMPLE_RATE
        );
        assert_eq!(
            u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize,
            speech.len() * 2
        );
        assert!(!has_speech(&silence));
        assert!(has_speech(&speech));
    }
}
