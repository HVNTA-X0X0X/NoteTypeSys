//! OpenAI Whisper: looks at 30 seconds as a picture of sound and writes the text piece by piece.

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use ort::session::Session;
use ort::value::{DynValue, TensorRef};
use rayon::prelude::*;

use super::{
    Heard, Mark, SttBackend, SttCancelToken, SttConfig, SttError, open_session, spoken_ms,
    typical_loudness,
};

const RATE: usize = 16_000;
const WINDOW: usize = 400;
const HOP: usize = 160;
const BINS: usize = WINDOW / 2 + 1;
const MELS: usize = 80;
/// Frames of the 30 seconds the model always looks at.
const FRAMES: usize = 3_000;
const CLIP: usize = 30 * RATE;

const END: i64 = 50_257;
const START: i64 = 50_258;
const FIRST_LANGUAGE: i64 = 50_259;
const LAST_LANGUAGE: i64 = 50_357;
const TRANSCRIBE: i64 = 50_359;
const NO_SPEECH: usize = 50_362;
/// `<|0.00|>`; every token after it is 20 ms later.
const TIME: i64 = 50_364;
const MAX_TOKENS: usize = 220;
/// Signs that are read out as descriptions of noises, such as brackets and music notes.
const SUPPRESSED: [usize; 82] = [
    1, 2, 7, 8, 9, 10, 14, 25, 26, 27, 28, 29, 31, 58, 59, 60, 61, 62, 63, 90, 91, 92, 93, 359,
    503, 522, 542, 873, 893, 902, 918, 922, 931, 1350, 1853, 1982, 2460, 2627, 3246, 3253, 3268,
    3536, 3846, 3961, 4183, 4667, 6585, 6647, 7273, 9061, 9383, 10428, 10929, 11938, 12033, 12331,
    12562, 13793, 14157, 14635, 15265, 15618, 16553, 16604, 18362, 18956, 20075, 21675, 22520,
    26130, 26161, 26435, 28279, 29464, 31650, 32302, 32470, 36865, 42863, 47425, 49870, 50254,
];

pub struct Whisper {
    name: &'static str,
    pieces: Vec<Vec<u8>>,
    /// Two-letter codes, in the order of their tokens.
    languages: Vec<String>,
    layers: usize,
    heads: usize,
    parts: Mutex<(Session, Session)>,
}

impl Whisper {
    pub fn load(dir: &Path, name: &'static str) -> Result<Self, SttError> {
        let broken = || SttError::Backend("The speech model is incomplete".into());
        let raw = std::fs::read(dir.join("tokenizer.json"))
            .map_err(|e| SttError::Backend(e.to_string()))?;
        let json: serde_json::Value = serde_json::from_slice(&raw).map_err(|_| broken())?;
        let vocab = json["model"]["vocab"].as_object().ok_or_else(broken)?;
        let table = byte_table();
        let mut pieces = vec![Vec::new(); END as usize];
        for (piece, id) in vocab {
            let Some(slot) = id.as_u64().and_then(|i| pieces.get_mut(i as usize)) else {
                continue;
            };
            *slot = piece
                .chars()
                .filter_map(|c| table.get(c as usize).copied().flatten())
                .collect();
        }
        let languages: Vec<String> = json["added_tokens"]
            .as_array()
            .ok_or_else(broken)?
            .iter()
            .filter(|t| {
                let id = t["id"].as_i64().unwrap_or(0);
                (FIRST_LANGUAGE..=LAST_LANGUAGE).contains(&id)
            })
            .filter_map(|t| {
                Some(
                    t["content"]
                        .as_str()?
                        .trim_matches(['<', '>', '|'])
                        .to_owned(),
                )
            })
            .collect();
        let encoder = open_session(&dir.join("encoder.onnx"), super::worker_threads())?;
        let decoder = open_session(&dir.join("decoder.onnx"), super::worker_threads())?;
        let layers = decoder
            .inputs()
            .iter()
            .filter(|i| i.name().ends_with(".decoder.key"))
            .count();
        // Every Whisper has 64 values for each head.
        let heads = if layers == 12 { 12 } else { 8 };
        Ok(Self {
            name,
            pieces,
            languages,
            layers,
            heads,
            parts: Mutex::new((encoder, decoder)),
        })
    }

    /// The text of tokens between two time marks.
    fn words(&self, tokens: &[i64]) -> String {
        let bytes: Vec<u8> = tokens
            .iter()
            .filter_map(|t| self.pieces.get(*t as usize))
            .flatten()
            .copied()
            .collect();
        String::from_utf8_lossy(&bytes).replace('\u{fffd}', "")
    }

    fn hear(
        &self,
        pcm: &[f32],
        language: &str,
        cancel: &SttCancelToken,
    ) -> Result<(Vec<Mark>, Option<String>), SttError> {
        let mel = log_mel(pcm);
        let mut parts = self.parts.lock().unwrap_or_else(|e| e.into_inner());
        let (encoder, decoder) = &mut *parts;
        let seen = encoder.run(ort::inputs! {
            "input_features" => TensorRef::from_array_view(([1, MELS, FRAMES], mel.as_slice()))?,
        })?;
        let seen = &seen["last_hidden_state"];
        let mut memory = Memory::new(self.layers, self.heads);

        let known = self.languages.iter().position(|l| l == language);
        let first = memory.step(decoder, seen, &[START])?;
        let spoken = first
            .get(FIRST_LANGUAGE as usize..=LAST_LANGUAGE as usize)
            .map_or(0, best);
        let nothing = share_of(&first, NO_SPEECH);
        let lang = known.unwrap_or(spoken);
        let mut scores = memory.step(decoder, seen, &[FIRST_LANGUAGE + lang as i64, TRANSCRIBE])?;

        let longest = (pcm.len() as f32 / RATE as f32 / 0.02).ceil() as i64 + 1;
        let mut tokens: Vec<i64> = Vec::new();
        let mut sure = 0.0f32;
        while tokens.len() < MAX_TOKENS {
            if cancel.is_cancelled() {
                return Err(SttError::Cancelled);
            }
            restrict(&mut scores, &tokens, longest);
            let token = best(&scores);
            sure += share_of(&scores, token).max(1e-9).ln();
            if token as i64 == END || going_in_circles(&tokens) {
                break;
            }
            tokens.push(token as i64);
            scores = memory.step(decoder, seen, &[token as i64])?;
        }
        let sure = sure / (tokens.len() + 1) as f32;
        // Silence makes Whisper invent sentences; it says so itself.
        if nothing > 0.6 && sure < -1.0 {
            return Ok((Vec::new(), None));
        }

        let mut marks = Vec::new();
        let (mut from, mut line) = (0, Vec::new());
        let end = (pcm.len() * 1000 / RATE) as u64;
        for t in tokens {
            if t < TIME {
                line.push(t);
                continue;
            }
            let at = (t - TIME) as u64 * 20;
            if !line.is_empty() {
                marks.push(Mark {
                    start_ms: from,
                    end_ms: at.min(end),
                    text: self.words(&line),
                });
                line.clear();
            }
            from = at;
        }
        if !line.is_empty() {
            marks.push(Mark {
                start_ms: from,
                end_ms: end,
                text: self.words(&line),
            });
        }
        Ok((marks, self.languages.get(lang).cloned()))
    }
}

impl SttBackend for Whisper {
    fn name(&self) -> &str {
        self.name
    }

    fn transcribe(
        &self,
        pcm: &[f32],
        cfg: &SttConfig,
        cancel: &SttCancelToken,
    ) -> Result<Heard, SttError> {
        let mut heard = Heard::default();
        let mut at = 0;
        while pcm.len() - at >= RATE / 5 {
            let rest = &pcm[at..];
            let clip = &rest[..rest.len().min(CLIP)];
            let (marks, language) = self.hear(clip, &cfg.language, cancel)?;
            heard.language = heard.language.or(language);
            let by = (at * 1000 / RATE) as u64;
            // It sometimes stops early. Then the next look starts where it stopped, if there is more.
            let end = marks.last().map_or(0, |m| m.end_ms as usize * RATE / 1000);
            let stopped_early = end >= RATE
                && end < clip.len()
                && typical_loudness(clip).is_some_and(|t| spoken_ms(&clip[end..], t) > 600);
            at += if stopped_early { end } else { clip.len() };
            heard.marks.extend(marks.into_iter().map(|m| Mark {
                start_ms: m.start_ms + by,
                end_ms: m.end_ms + by,
                ..m
            }));
        }
        heard.text = heard.marks.iter().map(|m| m.text.as_str()).collect();
        Ok(heard.trimmed())
    }
}

/// What the decoder remembers of the pieces it has written so far.
struct Memory {
    names: Vec<(String, String)>,
    past: Vec<Option<DynValue>>,
    heads: usize,
}

impl Memory {
    fn new(layers: usize, heads: usize) -> Self {
        let mut names = Vec::new();
        for l in 0..layers {
            for side in ["decoder", "encoder"] {
                for kind in ["key", "value"] {
                    names.push((
                        format!("past_key_values.{l}.{side}.{kind}"),
                        format!("present.{l}.{side}.{kind}"),
                    ));
                }
            }
        }
        Self {
            past: names.iter().map(|_| None).collect(),
            names,
            heads,
        }
    }

    /// Feed `tokens` and return the scores for the piece after them.
    fn step(
        &mut self,
        decoder: &mut Session,
        seen: &DynValue,
        tokens: &[i64],
    ) -> Result<Vec<f32>, SttError> {
        let started = self.past.iter().all(Option::is_some);
        // The first call has no memory yet; the model wants something in its place.
        let empty = vec![0.0f32; self.heads * 64];
        let flag = [started];
        let mut inputs: Vec<(
            std::borrow::Cow<'_, str>,
            ort::session::SessionInputValue<'_>,
        )> = Vec::with_capacity(self.names.len() + 3);
        inputs.push((
            "input_ids".into(),
            TensorRef::from_array_view(([1, tokens.len()], tokens))?.into(),
        ));
        inputs.push(("encoder_hidden_states".into(), seen.into()));
        inputs.push((
            "use_cache_branch".into(),
            TensorRef::from_array_view(([1usize], flag.as_slice()))?.into(),
        ));
        for ((name, _), value) in self.names.iter().zip(&self.past) {
            let value = match value {
                Some(v) => v.into(),
                None => {
                    TensorRef::from_array_view(([1, self.heads, 1, 64], empty.as_slice()))?.into()
                }
            };
            inputs.push((name.as_str().into(), value));
        }
        let mut out = decoder.run(inputs)?;
        let (shape, logits) = out["logits"].try_extract_tensor::<f32>()?;
        let width = shape[2] as usize;
        let scores = logits[logits.len() - width..].to_vec();
        for (i, (_, present)) in self.names.iter().enumerate() {
            // What was seen never changes, and later steps do not repeat it.
            if started && present.contains(".encoder.") {
                continue;
            }
            self.past[i] = out.remove(present);
        }
        Ok(scores)
    }
}

/// Rules of the text: time marks come in pairs and never go back, and no signs for noises.
fn restrict(scores: &mut [f32], tokens: &[i64], longest: i64) {
    let none = f32::NEG_INFINITY;
    for s in SUPPRESSED {
        scores[s] = none;
    }
    scores[START as usize..TIME as usize].fill(none);
    if tokens.is_empty() {
        // Starts with a time within the first second, and not with a space or the end.
        scores[..TIME as usize].fill(none);
        scores[TIME as usize + 51..].fill(none);
        return;
    }
    let is_time = |back: usize| tokens.len() >= back && tokens[tokens.len() - back] >= TIME;
    if tokens.len() == 1 {
        scores[220] = none;
        scores[END as usize] = none;
    }
    if is_time(1) {
        if tokens.len() < 2 || is_time(2) {
            scores[TIME as usize..].fill(none);
        } else {
            scores[..END as usize].fill(none);
        }
    }
    if let Some(last) = tokens.iter().rev().find(|t| **t >= TIME) {
        let next = *last + i64::from(!is_time(1));
        scores[TIME as usize..(next as usize).min(TIME as usize + 1501)].fill(none);
    }
    let end = (TIME + longest) as usize;
    if end < scores.len() {
        scores[end..].fill(none);
    }
    // If a time mark is more likely than any single word, it is one.
    let top = scores.iter().copied().fold(none, f32::max);
    let sum = |s: &[f32]| s.iter().map(|v| (v - top).exp()).sum::<f32>();
    let word = scores[..TIME as usize].iter().copied().fold(none, f32::max);
    if sum(&scores[TIME as usize..]) > (word - top).exp() {
        scores[..TIME as usize].fill(none);
    }
}

/// The same few pieces over and over: what Whisper does when it has lost the thread.
fn going_in_circles(tokens: &[i64]) -> bool {
    let words: Vec<i64> = tokens.iter().copied().filter(|t| *t < TIME).collect();
    (1..=12).any(|n| {
        let need = if n < 3 { 6 } else { 4 };
        words.len() >= n * need && {
            let tail = &words[words.len() - n * need..];
            tail.chunks(n).all(|c| c == &tail[..n])
        }
    })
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

/// Probability of `at`.
fn share_of(scores: &[f32], at: usize) -> f32 {
    let top = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let sum: f32 = scores.iter().map(|v| (v - top).exp()).sum();
    (scores[at] - top).exp() / sum
}

/// The tokenizer writes every byte as a printable letter; this turns the letters back.
fn byte_table() -> Vec<Option<u8>> {
    let mut table = vec![None; 400];
    let mut extra = 256;
    for b in 0..=255u8 {
        let printable = matches!(b, b'!'..=b'~' | 0xa1..=0xac | 0xae..=0xff);
        let at = if printable {
            b as usize
        } else {
            extra += 1;
            extra - 1
        };
        table[at] = Some(b);
    }
    table
}

struct Tables {
    window: [f32; WINDOW],
    /// Cosine and sine of every bin over the first half of the window, whose halves are mirrored.
    waves: Vec<[f32; 2]>,
    filters: Vec<Vec<(usize, f32)>>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let turn = std::f64::consts::TAU / WINDOW as f64;
        let window = std::array::from_fn(|i| (0.5 - 0.5 * (turn * i as f64).cos()) as f32);
        let half = WINDOW / 2;
        let mut waves = Vec::with_capacity(BINS * (half + 1));
        for k in 0..BINS {
            for n in 0..=half {
                let (s, c) = (turn * ((k * n) % WINDOW) as f64).sin_cos();
                waves.push([c as f32, s as f32]);
            }
        }
        // Mel scale after Slaney: even up to 1 kHz, logarithmic above.
        let step = 6.4f64.ln() / 27.0;
        let to_hz = |m: f64| {
            if m < 15.0 {
                m * 200.0 / 3.0
            } else {
                1000.0 * ((m - 15.0) * step).exp()
            }
        };
        let top = 15.0 + 8.0f64.ln() / step;
        let edge: Vec<f64> = (0..MELS + 2)
            .map(|i| to_hz(top * i as f64 / (MELS + 1) as f64))
            .collect();
        let filters = edge
            .windows(3)
            .map(|e| {
                (0..BINS)
                    .filter_map(|k| {
                        let hz = (k * RATE) as f64 / WINDOW as f64;
                        let up = (hz - e[0]) / (e[1] - e[0]);
                        let down = (e[2] - hz) / (e[2] - e[1]);
                        let w = up.min(down) * 2.0 / (e[2] - e[0]);
                        (w > 0.0).then_some((k, w as f32))
                    })
                    .collect()
            })
            .collect();
        Tables {
            window,
            waves,
            filters,
        }
    })
}

/// The picture of the sound: 80 bands by 3000 moments, silence after the end of `pcm`.
fn log_mel(pcm: &[f32]) -> Vec<f32> {
    let t = tables();
    let half = WINDOW / 2;
    // The first moment looks 200 samples back; the sound is mirrored there.
    let at = |i: isize| {
        let i = i.unsigned_abs();
        pcm.get(i).copied().unwrap_or(0.0)
    };
    let used = (pcm.len() / HOP + 2).min(FRAMES);
    let columns: Vec<[f32; MELS]> = (0..used)
        .into_par_iter()
        .map(|f| {
            let start = (f * HOP) as isize - half as isize;
            let x: [f32; WINDOW] = std::array::from_fn(|i| at(start + i as isize) * t.window[i]);
            let mut even = [0.0f32; WINDOW / 2 + 1];
            let mut odd = [0.0f32; WINDOW / 2 + 1];
            even[0] = x[0];
            even[half] = x[half];
            for n in 1..half {
                even[n] = x[n] + x[WINDOW - n];
                odd[n] = x[n] - x[WINDOW - n];
            }
            let mut power = [0.0f32; BINS];
            for (p, wave) in power.iter_mut().zip(t.waves.chunks_exact(half + 1)) {
                let mut sum = [[0.0f32; 2]; 8];
                let (w8, we) = wave.as_chunks::<8>();
                let (ee, oe) = (&even[half / 8 * 8..], &odd[half / 8 * 8..]);
                for ((w, e), o) in w8
                    .iter()
                    .zip(even.as_chunks::<8>().0.iter())
                    .zip(odd.as_chunks::<8>().0.iter())
                {
                    for i in 0..8 {
                        sum[i][0] += w[i][0] * e[i];
                        sum[i][1] += w[i][1] * o[i];
                    }
                }
                let (mut re, mut im) = sum.iter().fold((0.0, 0.0), |a, s| (a.0 + s[0], a.1 + s[1]));
                for ((w, e), o) in we.iter().zip(ee).zip(oe) {
                    re += w[0] * e;
                    im += w[1] * o;
                }
                *p = re * re + im * im;
            }
            std::array::from_fn(|m| {
                let sum: f32 = t.filters[m].iter().map(|(k, w)| power[*k] * w).sum();
                sum.max(1e-10).log10()
            })
        })
        .collect();
    let top = columns.iter().flatten().copied().fold(-10.0f32, f32::max);
    let level = |v: f32| (v.max(top - 8.0) + 4.0) / 4.0;
    let mut out = vec![level(-10.0); MELS * FRAMES];
    for (f, column) in columns.iter().enumerate() {
        for (m, v) in column.iter().enumerate() {
            out[m * FRAMES + f] = level(*v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_turn_back_into_bytes() {
        let t = byte_table();
        assert_eq!(t['A' as usize], Some(b'A'));
        assert_eq!(t['\u{120}' as usize], Some(b' '));
        assert_eq!(t.iter().flatten().count(), 256);
    }

    #[test]
    fn a_tone_lights_up_its_band() {
        let tone: Vec<f32> = (0..RATE)
            .map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / RATE as f32).sin() * 0.5)
            .collect();
        let mel = log_mel(&tone);
        let column: Vec<f32> = (0..MELS).map(|m| mel[m * FRAMES + 50]).collect();
        // 1 kHz is mel 15 of 45.25, which is band 26 of 81.
        assert!((25..=27).contains(&best(&column)), "{}", best(&column));
        assert!(mel[FRAMES - 1] < column[26] - 1.0, "silence after the end");
    }

    #[test]
    fn repeating_is_noticed() {
        assert!(going_in_circles(&[5, 6, 7, 5, 6, 7, 5, 6, 7, 5, 6, 7]));
        assert!(!going_in_circles(&[5, 6, 7, 5, 6, 8, 5, 6, 7, 5, 6, 7]));
    }
}
