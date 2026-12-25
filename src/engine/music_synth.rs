//! Pure-Rust Polyphonic Music Staff Synthesizer & Tap-Tempo Practice Metronome.
//!
//! Synthesizes crisp warm piano-like additive-harmonic 16-bit PCM WAV buffers from note sequences
//! (e.g. `"C4 E4 G4 C5"` or MIDI pitches) and metronome click loops playable directly via `AudioEngine`.

const SAMPLE_RATE: u32 = 44_100;

/// Parse a note token like `"C4"`, `"F#4"`, `"Bb3"`, or `"R"` (rest) into a MIDI note number.
pub fn parse_note_midi(tok: &str) -> Option<i32> {
    let t = tok.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("r") || t == "-" {
        return None;
    }
    let bytes = t.as_bytes();
    let base = match bytes[0].to_ascii_uppercase() {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => return None,
    };
    let mut idx = 1usize;
    let mut accidental = 0i32;
    if idx < bytes.len() {
        match bytes[idx] {
            b'#' | b's' => {
                accidental = 1;
                idx += 1;
            }
            b'b' => {
                accidental = -1;
                idx += 1;
            }
            _ => {}
        }
    }
    let octave: i32 = t[idx..].parse().unwrap_or(4).clamp(1, 8);
    Some((octave + 1) * 12 + base + accidental)
}

#[inline]
pub fn midi_to_hz(midi: i32) -> f32 {
    440.0 * 2.0_f32.powf((midi - 69) as f32 / 12.0)
}

/// Synthesize a whitespace-separated sequence of notes or chords (`"C4+E4+G4 F4+A4+C5 G4 C5"`)
/// at `bpm` into a playable 16-bit mono WAV byte buffer.
pub fn synthesize_sequence_wav(score: &str, bpm: f32) -> Result<Vec<u8>, String> {
    let bpm = bpm.clamp(40.0, 240.0);
    let beat_s = 60.0 / bpm;
    let beat_samples = (beat_s * SAMPLE_RATE as f32) as usize;
    let tokens: Vec<&str> = score.split_whitespace().collect();
    if tokens.is_empty() {
        return Err("Enter notes such as `C4 E4 G4 C5` or chords `C4+E4+G4`".to_owned());
    }
    let total_samples = tokens.len() * beat_samples + SAMPLE_RATE as usize / 4;
    let mut mix = vec![0.0_f32; total_samples];

    for (bi, tok) in tokens.iter().enumerate() {
        let start = bi * beat_samples;
        let notes: Vec<i32> = tok.split('+').filter_map(parse_note_midi).collect();
        if notes.is_empty() {
            continue;
        }
        let voice_gain = 0.42 / (notes.len() as f32).sqrt();
        let dur = (beat_samples as f32 * 1.15) as usize;
        for midi in notes {
            let f0 = midi_to_hz(midi);
            for i in 0..dur {
                let idx = start + i;
                if idx >= mix.len() {
                    break;
                }
                let t = i as f32 / SAMPLE_RATE as f32;
                // Warm electric-piano envelope (fast 6ms attack, natural exponential decay)
                let attack = (t / 0.006).min(1.0);
                let env = attack * (-t * 3.8).exp();
                let w = std::f32::consts::TAU * f0 * t;
                let sig = 0.65 * w.sin() + 0.25 * (2.0 * w).sin() + 0.10 * (3.0 * w).sin();
                mix[idx] += sig * env * voice_gain;
            }
        }
    }

    encode_mono_wav(&mix)
}

/// Synthesize a crisp 4-bar practice metronome click track (`bpm`, `beats_per_bar`, `bars`).
pub fn synthesize_metronome_wav(
    bpm: f32,
    beats_per_bar: u32,
    bars: u32,
) -> Result<Vec<u8>, String> {
    let bpm = bpm.clamp(40.0, 240.0);
    let bpb = beats_per_bar.clamp(2, 12);
    let total_beats = (bpb * bars.clamp(1, 16)) as usize;
    let beat_samples = ((60.0 / bpm) * SAMPLE_RATE as f32) as usize;
    let mut mix = vec![0.0_f32; total_beats * beat_samples];

    let click_len = (0.028 * SAMPLE_RATE as f32) as usize;
    for b in 0..total_beats {
        let accent = (b as u32).is_multiple_of(bpb);
        let freq = if accent { 1560.0_f32 } else { 1040.0_f32 };
        let gain = if accent { 0.65_f32 } else { 0.42_f32 };
        let start = b * beat_samples;
        for i in 0..click_len {
            let idx = start + i;
            if idx >= mix.len() {
                break;
            }
            let t = i as f32 / SAMPLE_RATE as f32;
            let env = (-t * 140.0).exp();
            mix[idx] += (std::f32::consts::TAU * freq * t).sin() * env * gain;
        }
    }
    encode_mono_wav(&mix)
}

fn encode_mono_wav(samples: &[f32]) -> Result<Vec<u8>, String> {
    let pcm: Vec<i16> = samples
        .iter()
        .map(|&v| (v.tanh().clamp(-1.0, 1.0) * 32767.0) as i16)
        .collect();
    crate::engine::audio::encode_pcm16_wav(&pcm, SAMPLE_RATE, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesizes_piano_chord_and_metronome_wavs() {
        assert_eq!(parse_note_midi("A4"), Some(69));
        let wav = synthesize_sequence_wav("C4+E4+G4 F4 G4 C5", 120.0).unwrap();
        assert!(wav.starts_with(b"RIFF") && wav.len() > 44_000);
        let met = synthesize_metronome_wav(120.0, 4, 2).unwrap();
        assert!(met.starts_with(b"RIFF"));
    }
}
