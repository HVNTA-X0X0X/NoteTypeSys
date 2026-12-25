//! NVIDIA Parakeet TDT: a conformer that hears the whole clip at once and a small decoder that
//! writes down word pieces with the moment they were said.

use std::path::Path;
use std::sync::Mutex;

use ort::session::Session;
use ort::value::TensorRef;

use super::{
    Heard, Mark, RATE, SttBackend, SttCancelToken, SttConfig, SttError, open_session, quietest,
    spoken_ms, typical_loudness,
};

/// Milliseconds one step of the encoder covers.
const STEP_MS: f64 = 80.0;
/// More word pieces than this within one step are a decoder going in circles.
const MAX_PER_STEP: usize = 10;
/// Shorter clips than this hold no word and upset the encoder.
const SHORTEST: usize = 3_200;
const STATE: [usize; 3] = [2, 1, 640];

pub struct Parakeet {
    vocab: Vec<String>,
    blank: usize,
    parts: Mutex<Parts>,
}

struct Parts {
    features: Session,
    encoder: Session,
    decoder: Session,
}

impl Parakeet {
    pub fn load(dir: &Path) -> Result<Self, SttError> {
        let raw = std::fs::read_to_string(dir.join("vocab.txt"))
            .map_err(|e| SttError::Backend(e.to_string()))?;
        let vocab: Vec<String> = raw
            .lines()
            .map(|l| l.rsplit_once(' ').map_or(l, |(piece, _)| piece).to_owned())
            .collect();
        let blank = vocab
            .iter()
            .position(|v| v == "<blk>")
            .ok_or_else(|| SttError::Backend("The speech model is incomplete".into()))?;
        Ok(Self {
            vocab,
            blank,
            parts: Mutex::new(Parts {
                features: open_session(&dir.join("nemo128.onnx"), 1)?,
                encoder: open_session(&dir.join("encoder.onnx"), super::worker_threads())?,
                decoder: open_session(&dir.join("decoder_joint.onnx"), 1)?,
            }),
        })
    }
}

fn best(row: &[f32]) -> usize {
    let mut at = 0;
    for (i, v) in row.iter().enumerate() {
        if *v > row[at] {
            at = i;
        }
    }
    at
}

/// Quiet that is put behind every clip; without it the model likes to drop the last words.
const TAIL: usize = RATE;
/// A silence between two words that is longer than this is looked at once more.
const HOLE_MS: u64 = 1600;
const DEEPEST: usize = 3;

impl Parts {
    /// One pass over a clip.
    fn read(
        &mut self,
        pcm: &[f32],
        vocab: &[String],
        blank: usize,
        cancel: &SttCancelToken,
    ) -> Result<Vec<Mark>, SttError> {
        let mut padded = Vec::with_capacity(pcm.len() + TAIL);
        padded.extend_from_slice(pcm);
        padded.resize(pcm.len() + TAIL, 0.0);
        let count = [padded.len() as i64];
        let feats = self.features.run(ort::inputs! {
            "waveforms" => TensorRef::from_array_view(([1, padded.len()], padded.as_slice()))?,
            "waveforms_lens" => TensorRef::from_array_view(([1usize], count.as_slice()))?,
        })?;
        if cancel.is_cancelled() {
            return Err(SttError::Cancelled);
        }
        let encoded = self.encoder.run(ort::inputs! {
            "audio_signal" => &feats["features"],
            "length" => &feats["features_lens"],
        })?;
        let (shape, data) = encoded["outputs"].try_extract_tensor::<f32>()?;
        let (_, len) = encoded["encoded_lengths"].try_extract_tensor::<i64>()?;
        let (width, room) = (shape[1] as usize, shape[2] as usize);
        let steps = (len[0].max(0) as usize).min(room);
        let end_ms = (pcm.len() * 1000 / RATE) as u64;

        let mut state = [vec![0.0f32; 1280], vec![0.0f32; 1280]];
        let mut frame = vec![0.0f32; width];
        let mut last = blank as i32;
        let (mut at, mut here) = (0usize, 0usize);
        let mut marks: Vec<Mark> = Vec::new();
        while at < steps {
            if cancel.is_cancelled() {
                return Err(SttError::Cancelled);
            }
            for (i, v) in frame.iter_mut().enumerate() {
                *v = data[i * room + at];
            }
            let out = self.decoder.run(ort::inputs! {
                "encoder_outputs" => TensorRef::from_array_view(([1, width, 1], frame.as_slice()))?,
                "targets" => TensorRef::from_array_view(([1usize, 1], [last].as_slice()))?,
                "target_length" => TensorRef::from_array_view(([1usize], [1i32].as_slice()))?,
                "input_states_1" => TensorRef::from_array_view((STATE, state[0].as_slice()))?,
                "input_states_2" => TensorRef::from_array_view((STATE, state[1].as_slice()))?,
            })?;
            let (_, scores) = out["outputs"].try_extract_tensor::<f32>()?;
            let (tokens, spans) = scores.split_at(vocab.len().min(scores.len()));
            let token = best(tokens);
            let span = if spans.is_empty() { 0 } else { best(spans) };
            if token != blank {
                for (i, name) in ["output_states_1", "output_states_2"].iter().enumerate() {
                    let (_, next) = out[*name].try_extract_tensor::<f32>()?;
                    state[i].copy_from_slice(next);
                }
                last = token as i32;
                here += 1;
                let from = (at as f64 * STEP_MS) as u64;
                let to = ((at + span.max(1)) as f64 * STEP_MS) as u64;
                push_piece(&mut marks, &vocab[token], from.min(end_ms), to.min(end_ms));
            }
            if span > 0 {
                at += span;
                here = 0;
            } else if token == blank || here >= MAX_PER_STEP {
                at += 1;
                here = 0;
            }
        }
        Ok(marks)
    }

    /// The model now and then jumps over a whole stretch of speech. Its word times show where, so
    /// those stretches are read again by themselves.
    fn read_all(
        &mut self,
        pcm: &[f32],
        vocab: &[String],
        blank: usize,
        cancel: &SttCancelToken,
        depth: usize,
    ) -> Result<Vec<Mark>, SttError> {
        if pcm.len() < SHORTEST {
            return Ok(Vec::new());
        }
        let words = self.read(pcm, vocab, blank, cancel)?;
        if depth >= DEEPEST {
            return Ok(words);
        }
        let Some(typical) = typical_loudness(pcm) else {
            return Ok(words);
        };
        let end = (pcm.len() * 1000 / RATE) as u64;
        let sample = |ms: u64| (ms as usize * RATE / 1000).min(pcm.len());
        let mut all: Vec<Mark> = Vec::with_capacity(words.len());
        let mut before = 0;
        for next in words.into_iter().map(Some).chain([None]) {
            let from = next.as_ref().map_or(end, |w| w.start_ms);
            if from.saturating_sub(before) > HOLE_MS
                && spoken_ms(&pcm[sample(before)..sample(from)], typical) > 800
            {
                let lo = before;
                let hi = (from + 100).min(end);
                if hi - lo + 1000 < end {
                    let found = self.read_all(
                        &pcm[sample(lo)..sample(hi)],
                        vocab,
                        blank,
                        cancel,
                        depth + 1,
                    )?;
                    all.extend(found.into_iter().map(|w| moved(w, lo)));
                } else if end > 4000 {
                    // Next to nothing was understood: two halves fare better than one whole.
                    let (a, b) = (pcm.len() * 35 / 100, pcm.len() * 65 / 100);
                    let cut = a + quietest(&pcm[a..b]);
                    let mut both = self.read_all(&pcm[..cut], vocab, blank, cancel, depth + 1)?;
                    let rest = self.read_all(&pcm[cut..], vocab, blank, cancel, depth + 1)?;
                    let by = (cut * 1000 / RATE) as u64;
                    both.extend(rest.into_iter().map(|w| moved(w, by)));
                    return Ok(both);
                }
            }
            if let Some(w) = next {
                before = w.end_ms;
                all.push(w);
            }
        }
        Ok(all)
    }
}

fn moved(mut m: Mark, by: u64) -> Mark {
    m.start_ms += by;
    m.end_ms += by;
    m
}

impl SttBackend for Parakeet {
    fn name(&self) -> &str {
        "Parakeet"
    }

    fn transcribe(
        &self,
        pcm: &[f32],
        _cfg: &SttConfig,
        cancel: &SttCancelToken,
    ) -> Result<Heard, SttError> {
        let mut parts = self.parts.lock().unwrap_or_else(|e| e.into_inner());
        let marks = parts.read_all(pcm, &self.vocab, self.blank, cancel, 0)?;
        Ok(Heard {
            text: marks.iter().map(|m| m.text.as_str()).collect::<String>(),
            language: None,
            marks,
        }
        .trimmed())
    }
}

/// Word pieces that start with `▁` begin a word, the others continue it.
fn push_piece(marks: &mut Vec<Mark>, piece: &str, start_ms: u64, end_ms: u64) {
    if piece.starts_with('<') && piece.ends_with('>') {
        return;
    }
    let text = piece.replace('\u{2581}', " ");
    match marks.last_mut() {
        Some(word) if !text.starts_with(' ') => {
            word.text.push_str(&text);
            word.end_ms = end_ms;
        }
        _ => marks.push(Mark {
            start_ms,
            end_ms,
            text,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_join_into_words_with_times() {
        let mut m = Vec::new();
        for (i, p) in ["\u{2581}Gu", "ten", "\u{2581}Tag", ".", "<|de|>"]
            .iter()
            .enumerate()
        {
            push_piece(&mut m, p, i as u64 * 80, (i as u64 + 1) * 80);
        }
        let words: Vec<_> = m
            .iter()
            .map(|w| (w.text.as_str(), w.start_ms, w.end_ms))
            .collect();
        assert_eq!(words, [(" Guten", 0, 160), (" Tag.", 160, 320)]);
    }
}
