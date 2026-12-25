//! Clean-up of spoken recordings ("Voice Clarity") and telling the speakers apart.
//! Works on 16-bit samples, on this computer, without a model file.

use std::f32::consts::{PI, TAU};

include!("voice_axes.rs");

// ------------------------------------------------------------------------------------------------
// Fourier transform
// ------------------------------------------------------------------------------------------------

struct Fft {
    n: usize,
    swap: Vec<usize>,
    turn: Vec<(f32, f32)>,
}

impl Fft {
    fn new(n: usize) -> Self {
        debug_assert!(n.is_power_of_two() && n > 1);
        let bits = n.trailing_zeros();
        Self {
            n,
            swap: (0..n)
                .map(|i| i.reverse_bits() >> (usize::BITS - bits))
                .collect(),
            turn: (0..n / 2)
                .map(|k| {
                    let (s, c) = (-TAU * k as f32 / n as f32).sin_cos();
                    (c, s)
                })
                .collect(),
        }
    }

    fn run(&self, re: &mut [f32], im: &mut [f32]) {
        for (i, &j) in self.swap.iter().enumerate() {
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < self.n {
            let step = self.n / (2 * half);
            for block in (0..self.n).step_by(2 * half) {
                for k in 0..half {
                    let (c, s) = self.turn[k * step];
                    let (a, b) = (block + k, block + k + half);
                    let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                    (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            half *= 2;
        }
    }

    fn back(&self, re: &mut [f32], im: &mut [f32]) {
        self.run(im, re);
        let k = 1.0 / self.n as f32;
        re.iter_mut().chain(im).for_each(|v| *v *= k);
    }
}

fn hann(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| 0.5 - 0.5 * (TAU * i as f32 / n as f32).cos())
        .collect()
}

// ------------------------------------------------------------------------------------------------
// Voice Clarity
// ------------------------------------------------------------------------------------------------

/// Quieten steady noise and rumble, lift the consonants, and bring near and far voices to a
/// similar level. `strength` runs from 0 (nothing) to 1.
pub fn clarity(samples: &[i16], rate: u32, channels: u16, strength: f32) -> Vec<i16> {
    let strength = strength.clamp(0.0, 1.0);
    let ch = usize::from(channels.max(1));
    let mut out = samples.to_vec();
    if strength == 0.0 || samples.len() / ch < 2048 {
        return out;
    }
    let mut mono = Vec::with_capacity(samples.len() / ch + 1);
    for c in 0..ch {
        mono.clear();
        mono.extend(samples.iter().skip(c).step_by(ch).copied());
        for (i, v) in clean_channel(&mono, rate, strength).into_iter().enumerate() {
            out[i * ch + c] = v;
        }
    }
    out
}

fn clean_channel(x: &[i16], rate: u32, strength: f32) -> Vec<i16> {
    let n = if rate >= 32_000 { 1024 } else { 512 };
    let hop = n / 4;
    let fft = Fft::new(n);
    let win: Vec<f32> = hann(n).iter().map(|w| w.sqrt()).collect();
    let bins = n / 2 + 1;
    let hz = rate as f32 / n as f32;
    let at = |i: isize| -> f32 {
        usize::try_from(i)
            .ok()
            .and_then(|i| x.get(i))
            .map_or(0.0, |v| f32::from(*v) / 32768.0)
    };
    let frames = x.len() / hop + 4;
    let load = |f: usize, re: &mut [f32], im: &mut [f32]| {
        let start = f as isize * hop as isize - (n - hop) as isize;
        for i in 0..n {
            re[i] = at(start + i as isize) * win[i];
            im[i] = 0.0;
        }
        fft.run(re, im);
    };
    let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);

    // The noise in each band is what is left in the quietest fifth of the recording.
    let step = (frames / 3000).max(1);
    let mut seen: Vec<Vec<f32>> = vec![Vec::new(); bins];
    for f in (0..frames).step_by(step) {
        load(f, &mut re, &mut im);
        for (k, band) in seen.iter_mut().enumerate() {
            let p = re[k].hypot(im[k]);
            if p > 0.0 {
                band.push(p);
            }
        }
    }
    let noise: Vec<f32> = seen
        .iter_mut()
        .map(|band| {
            if band.is_empty() {
                return 0.0;
            }
            let at = band.len() / 5;
            *band.select_nth_unstable_by(at, f32::total_cmp).1
        })
        .collect();

    // Rumble goes, 2 to 5 kHz comes forward a little.
    let shape: Vec<f32> = (0..bins)
        .map(|k| {
            let f = k as f32 * hz;
            let low = ((f - 60.0) / 40.0).clamp(0.0, 1.0);
            let lift = (1.0 - ((f.max(1.0) / 3200.0).log2() / 0.9).powi(2)).max(0.0);
            (1.0 + strength * (low - 1.0)) * (1.0 + 0.4 * strength * lift)
        })
        .collect();

    let floor = 1.0 - 0.9 * strength;
    let mut gain = vec![1.0f32; bins];
    let mut now = vec![0.0f32; bins];
    let mut y = vec![0.0f32; x.len() + 2 * n];
    for f in 0..frames {
        load(f, &mut re, &mut im);
        for k in 0..bins {
            let p = re[k].hypot(im[k]);
            let over = 1.8 * noise[k] / p.max(1e-9);
            now[k] = (1.0 - over * over).max(0.0).sqrt().max(floor);
        }
        for k in 0..bins {
            // Neighbouring bands and moments share their gain, which avoids "musical" noise.
            let near = &now[k.saturating_sub(1)..(k + 2).min(bins)];
            let g = near.iter().sum::<f32>() / near.len() as f32;
            let keep = if g > gain[k] { 0.35 } else { 0.8 };
            gain[k] = keep * gain[k] + (1.0 - keep) * g;
            let g = gain[k] * shape[k];
            re[k] *= g;
            im[k] *= g;
            if k > 0 && k < n / 2 {
                re[n - k] = re[k];
                im[n - k] = -im[k];
            }
        }
        fft.back(&mut re, &mut im);
        for i in 0..n {
            y[f * hop + i] += re[i] * win[i] * 0.5;
        }
    }
    y.drain(..n - hop);
    y.truncate(x.len());
    level(&mut y, rate, strength);
    y.iter().map(|v| (v * 32767.0) as i16).collect()
}

/// Bring speech to an even loudness and keep the peaks below full scale.
fn level(y: &mut [f32], rate: u32, strength: f32) {
    const TARGET: f32 = 0.1;
    let block = (rate as usize / 20).max(1);
    let loud: Vec<f32> = y
        .chunks(block)
        .map(|b| (b.iter().map(|v| v * v).sum::<f32>() / b.len() as f32).sqrt())
        .collect();
    let mut sorted = loud.clone();
    sorted.sort_by(f32::total_cmp);
    let quiet = sorted[sorted.len() / 5];
    let gate = (quiet * 3.0).max(0.002);
    let mut want = Vec::with_capacity(loud.len());
    let mut held = 1.0f32;
    for i in 0..loud.len() {
        let around = &loud[i.saturating_sub(10)..(i + 11).min(loud.len())];
        let speech: Vec<f32> = around.iter().copied().filter(|v| *v > gate).collect();
        if speech.len() >= 3 {
            let mean = speech.iter().sum::<f32>() / speech.len() as f32;
            held = (TARGET / mean).clamp(0.5, 5.0).powf(strength);
        }
        want.push(held);
    }
    let mut g = want.first().copied().unwrap_or(1.0);
    let ease = 1.0 - (-1.0 / (0.15 * rate as f32)).exp();
    for (i, v) in y.iter_mut().enumerate() {
        g += (want[i / block] - g) * ease;
        let s = *v * g;
        let a = s.abs();
        *v = if a > 0.7 {
            s.signum() * (0.7 + 0.28 * ((a - 0.7) / 0.28).tanh())
        } else {
            s
        };
    }
}

// ------------------------------------------------------------------------------------------------
// Who is speaking
// ------------------------------------------------------------------------------------------------

/// A stretch of speech by one person, numbered from 0 in the order in which they first speak.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    pub start_ms: u64,
    pub end_ms: u64,
    pub speaker: usize,
}

const RATE: usize = 16_000;
const FRAME: usize = 512;
const HOP: usize = 160;
const CEPS: usize = 19;
const MELS: usize = 32;
/// Frames in one comparison window and between two windows (10 ms each).
const WINDOW: usize = 150;
const STRIDE: usize = 50;
pub const MAX_SPEAKERS: usize = 8;

/// Mix down and resample to 16 kHz.
fn to_16k(samples: &[i16], rate: u32, channels: u16) -> Vec<f32> {
    let ch = usize::from(channels.max(1));
    let n = samples.len() / ch;
    let ratio = rate.max(1) as f64 / RATE as f64;
    let len = (n as f64 / ratio) as usize;
    (0..len)
        .map(|i| {
            let a = (i as f64 * ratio) as usize;
            let b = (((i + 1) as f64 * ratio) as usize).clamp(a + 1, n.max(a + 1));
            let s: f32 = samples[a * ch..(b * ch).min(samples.len())]
                .iter()
                .map(|v| f32::from(*v) / 32768.0)
                .sum();
            s / ((b - a) * ch) as f32
        })
        .collect()
}

struct Frame {
    loud: f32,
    ceps: [f32; CEPS],
    /// Pitch as log2 of Hz, 0 when the sound has none.
    pitch: f32,
}

fn analyse(x: &[f32]) -> Vec<Frame> {
    use rayon::prelude::*;
    let fft = Fft::new(FRAME);
    let win = hann(FRAME);
    let mel = |f: f32| 2595.0 * (1.0 + f / 700.0).log10();
    let (lo, hi) = (mel(80.0), mel(7600.0));
    let band = |f: f32| (mel(f) - lo) / (hi - lo) * (MELS + 1) as f32 - 1.0;
    let count = x.len().saturating_sub(FRAME) / HOP;
    (0..count)
        .into_par_iter()
        .map(|f| {
            let s = &x[f * HOP..f * HOP + FRAME];
            let loud = (s.iter().map(|v| v * v).sum::<f32>() / FRAME as f32).sqrt();
            let mut re: Vec<f32> = (0..FRAME)
                .map(|i| (s[i] - 0.95 * if i > 0 { s[i - 1] } else { 0.0 }) * win[i])
                .collect();
            let mut im = vec![0.0; FRAME];
            fft.run(&mut re, &mut im);
            let mut mels = [1e-9f32; MELS];
            for k in 1..FRAME / 2 {
                let b = band(k as f32 * RATE as f32 / FRAME as f32);
                let p = re[k] * re[k] + im[k] * im[k];
                let i = b.floor();
                let frac = b - i;
                for (i, w) in [(i as isize, 1.0 - frac), (i as isize + 1, frac)] {
                    if let Some(m) = usize::try_from(i).ok().and_then(|i| mels.get_mut(i)) {
                        *m += p * w;
                    }
                }
            }
            let logs = mels.map(f32::ln);
            let ceps = std::array::from_fn(|c| {
                logs.iter()
                    .enumerate()
                    .map(|(m, v)| v * (PI * (c + 1) as f32 * (m as f32 + 0.5) / MELS as f32).cos())
                    .sum::<f32>()
                    / MELS as f32
            });
            Frame {
                loud,
                ceps,
                pitch: pitch(s),
            }
        })
        .collect()
}

/// Pitch of a voiced frame by autocorrelation between 70 and 400 Hz.
fn pitch(s: &[f32]) -> f32 {
    let (lo, hi) = (RATE / 400, RATE / 70);
    let body = &s[..FRAME - hi];
    let e0: f32 = body.iter().map(|v| v * v).sum();
    if e0 < 1e-4 {
        return 0.0;
    }
    let score = |lag: usize| {
        let other = &s[lag..lag + body.len()];
        let (mut xy, mut yy) = (0.0, 1e-9);
        for (a, b) in body.iter().zip(other) {
            xy += a * b;
            yy += b * b;
        }
        xy / (e0 * yy).sqrt()
    };
    let scores: Vec<f32> = (lo..hi).map(score).collect();
    let best = scores.iter().copied().fold(0.0, f32::max);
    if best < 0.6 {
        return 0.0;
    }
    // The first peak close to the best one; later ones are octaves below.
    let i = (1..scores.len() - 1)
        .find(|&i| {
            scores[i] > 0.9 * best && scores[i] >= scores[i - 1] && scores[i] >= scores[i + 1]
        })
        .unwrap_or(0);
    if i == 0 {
        return 0.0;
    }
    (RATE as f32 / (lo + i) as f32).log2()
}

/// Find out who speaks when. `wanted` fixes the number of people; `None` decides from the voices.
pub fn speakers(samples: &[i16], rate: u32, channels: u16, wanted: Option<usize>) -> Vec<Turn> {
    let x = to_16k(samples, rate, channels);
    let frames = analyse(&x);
    let speech = speech_frames(&frames);
    let mut windows: Vec<(usize, usize)> = Vec::new();
    for &(a, b) in &speech {
        let mut s = a;
        loop {
            let e = (s + WINDOW).min(b);
            windows.push((s, e));
            if e == b {
                break;
            }
            s += STRIDE;
        }
    }
    if windows.is_empty() {
        return Vec::new();
    }
    let marks = fingerprints(&frames, &windows);
    let label = cluster(&marks, &windows, wanted);

    // Each frame goes to the speaker who holds most of the windows over it.
    let people = label.iter().max().map_or(1, |m| m + 1);
    let mut votes = vec![[0u8; MAX_SPEAKERS]; frames.len()];
    for (&(a, b), &l) in windows.iter().zip(&label) {
        for v in &mut votes[a..b] {
            v[l] = v[l].saturating_add(1);
        }
    }
    let mut turns: Vec<Turn> = Vec::new();
    let ms = |f: usize| (f * HOP * 1000 / RATE) as u64;
    for &(a, b) in &speech {
        for (f, vote) in votes.iter().enumerate().take(b).skip(a) {
            let mut speaker = 0;
            for s in 1..people {
                if vote[s] > vote[speaker] {
                    speaker = s;
                }
            }
            match turns.last_mut() {
                Some(t) if t.speaker == speaker && ms(f) <= t.end_ms + 600 => t.end_ms = ms(f + 1),
                _ => turns.push(Turn {
                    start_ms: ms(f),
                    end_ms: ms(f + 1),
                    speaker,
                }),
            }
        }
    }
    tidy(&mut turns);
    turns
}

/// Stretches of speech as frame ranges, without pauses longer than 0.3 s.
fn speech_frames(frames: &[Frame]) -> Vec<(usize, usize)> {
    let mut loud: Vec<f32> = frames.iter().map(|f| f.loud).collect();
    if loud.is_empty() {
        return Vec::new();
    }
    loud.sort_by(f32::total_cmp);
    let (quiet, high) = (loud[loud.len() / 10], loud[loud.len() * 95 / 100]);
    // Halfway in loudness between the background and the voices, but never silence.
    let gate = (quiet.max(1e-5) * high.max(1e-5)).sqrt().clamp(0.002, 0.05);
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, f) in frames.iter().enumerate() {
        if f.loud < gate {
            continue;
        }
        match out.last_mut() {
            Some(r) if i <= r.1 + 30 => r.1 = i + 1,
            _ => out.push((i, i + 1)),
        }
    }
    out.retain(|(a, b)| b - a >= 25);
    out
}

/// Mean and spread of the cepstrum, and the pitch.
const RAW: usize = 2 * CEPS + 2;

/// What a window sounds like, before it is turned into a [`Print`].
fn raw_print(frames: &[Frame]) -> [f32; RAW] {
    let mean_loud = frames.iter().map(|f| f.loud).sum::<f32>() / frames.len().max(1) as f32;
    let used: Vec<&Frame> = frames
        .iter()
        .filter(|f| f.loud >= mean_loud * 0.4)
        .collect();
    let n = used.len().max(1) as f32;
    let mut row = [0.0; RAW];
    for c in 0..CEPS {
        let mean = used.iter().map(|f| f.ceps[c]).sum::<f32>() / n;
        let var = used.iter().map(|f| (f.ceps[c] - mean).powi(2)).sum::<f32>() / n;
        row[c] = mean;
        row[CEPS + c] = var.sqrt();
    }
    let mut p: Vec<f32> = used.iter().map(|f| f.pitch).filter(|p| *p > 0.0).collect();
    p.sort_by(f32::total_cmp);
    if p.len() >= 8 {
        row[RAW - 2] = p[p.len() / 2];
        row[RAW - 1] = p[p.len() * 9 / 10] - p[p.len() / 10];
    }
    row
}

/// A voice as a point in a space where one person's windows lie about one unit apart and different
/// people lie further away.
type Print = [f32; VOICE_DIMS];

/// Windows without a clear pitch get the usual one of the recording, so that it does not count.
fn fingerprints(frames: &[Frame], windows: &[(usize, usize)]) -> Vec<Print> {
    let mut rows: Vec<[f32; RAW]> = windows
        .iter()
        .map(|&(a, b)| raw_print(&frames[a..b]))
        .collect();
    for c in [RAW - 2, RAW - 1] {
        let mut known: Vec<f32> = rows.iter().map(|r| r[c]).filter(|p| *p > 0.0).collect();
        known.sort_by(f32::total_cmp);
        let usual = known.get(known.len() / 2).copied().unwrap_or(VOICE_MEAN[c]);
        for r in rows.iter_mut().filter(|r| r[RAW - 2] == 0.0 || r[c] <= 0.0) {
            r[c] = usual;
        }
    }
    rows.iter()
        .map(|r| {
            std::array::from_fn(|d| {
                (0..RAW)
                    .map(|c| (r[c] - VOICE_MEAN[c]) * VOICE_AXES[d][c])
                    .sum()
            })
        })
        .collect()
}

fn distance(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f32>()
        .sqrt()
}

fn longest_run(members: &[usize]) -> usize {
    let mut m = members.to_vec();
    m.sort_unstable();
    let (mut run, mut best) = (1, 1);
    for w in m.windows(2) {
        run = if w[1] == w[0] + 1 { run + 1 } else { 1 };
        best = best.max(run);
    }
    best
}

struct Group {
    middle: Print,
    size: f32,
    members: Vec<usize>,
}

/// Join the most similar windows step by step (Ward's method), then choose where to stop.
fn cluster(rows: &[Print], windows: &[(usize, usize)], wanted: Option<usize>) -> Vec<usize> {
    // Long recordings: join neighbours first so that the number of groups stays small.
    let per = rows.len().div_ceil(600);
    let ids: Vec<usize> = (0..rows.len()).collect();
    let mut groups: Vec<Group> = ids
        .chunks(per)
        .map(|ids| Group {
            middle: std::array::from_fn(|d| {
                ids.iter().map(|&i| rows[i][d]).sum::<f32>() / ids.len() as f32
            }),
            size: ids.len() as f32,
            members: ids.to_vec(),
        })
        .collect();
    let limit = wanted.unwrap_or(MAX_SPEAKERS).clamp(1, MAX_SPEAKERS);
    let mut best = vec![0; rows.len()];
    while groups.len() > 1 {
        let mut pick = (0, 1, f32::MAX);
        let mut nearest = f32::MAX;
        for i in 0..groups.len() {
            for j in i + 1..groups.len() {
                let (a, b) = (&groups[i], &groups[j]);
                let far = distance(&a.middle, &b.middle);
                let share = 1.0 / a.size + 1.0 / b.size;
                // The middle of a few windows is off by chance; that part does not count.
                nearest = nearest.min(far * far - VOICE_DIMS as f32 * share);
                let cost = far * far / share;
                if cost < pick.2 {
                    pick = (i, j, cost);
                }
            }
        }
        // A person speaks for a while at least once. Groups that never do are noises, or windows in
        // which one person stops and another starts.
        let settled = wanted.is_some()
            || (nearest > VOICE_APART * VOICE_APART
                && groups.iter().all(|g| longest_run(&g.members) * per >= 4));
        if groups.len() <= limit && settled {
            for (g, group) in groups.iter().enumerate() {
                group.members.iter().for_each(|&i| best[i] = g);
            }
            break;
        }
        let gone = groups.swap_remove(pick.1);
        let g = &mut groups[pick.0];
        let total = g.size + gone.size;
        for (a, b) in g.middle.iter_mut().zip(&gone.middle) {
            *a = (*a * g.size + b * gone.size) / total;
        }
        g.size = total;
        g.members.extend(gone.members);
    }
    // Number the people in the order in which they speak.
    let mut order: Vec<usize> = Vec::new();
    let mut by_time = ids;
    by_time.sort_by_key(|&i| windows[i].0);
    for i in by_time {
        if !order.contains(&best[i]) {
            order.push(best[i]);
        }
    }
    best.iter()
        .map(|l| order.iter().position(|o| o == l).unwrap_or(0))
        .collect()
}

/// Give a turn shorter than 0.6 s that interrupts one person back to that person.
fn tidy(turns: &mut Vec<Turn>) {
    let mut i = 1;
    while i + 1 < turns.len() {
        let (a, t, b) = (turns[i - 1], turns[i], turns[i + 1]);
        let near = t.start_ms <= a.end_ms + 300 && b.start_ms <= t.end_ms + 300;
        if t.end_ms - t.start_ms < 600 && a.speaker == b.speaker && near {
            turns[i - 1].end_ms = b.end_ms;
            turns.drain(i..=i + 1);
        } else {
            i += 1;
        }
    }
}

/// Who speaks for most of the time between `start_ms` and `end_ms`.
pub fn speaker_at(turns: &[Turn], start_ms: u64, end_ms: u64) -> Option<usize> {
    let mut time = [0u64; MAX_SPEAKERS];
    for t in turns {
        let shared = t
            .end_ms
            .min(end_ms)
            .saturating_sub(t.start_ms.max(start_ms));
        time[t.speaker.min(MAX_SPEAKERS - 1)] += shared;
    }
    let (who, most) = time.iter().enumerate().max_by_key(|(_, t)| **t)?;
    (*most > 0).then_some(who)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Glottal pulses through three resonances, which is roughly how a vowel is made.
    fn voice(out: &mut Vec<f32>, secs: f32, f0: f32, formants: [f32; 3], seed: &mut u32) {
        let n = (secs * RATE as f32) as usize;
        let mut state = [[0.0f32; 2]; 3];
        let mut phase = 0.0f32;
        for i in 0..n {
            let t = i as f32 / RATE as f32;
            phase += f0 * (1.0 + 0.04 * (TAU * 0.7 * t).sin()) / RATE as f32;
            let pulse = if phase >= 1.0 {
                phase -= 1.0;
                1.0
            } else {
                0.0
            };
            let mut v = 0.0;
            for (k, f) in formants.iter().enumerate() {
                let f = f * (1.0 + 0.1 * (TAU * (1.3 + k as f32) * t).sin());
                let r = 0.97f32;
                let y = pulse + 2.0 * r * (TAU * f / RATE as f32).cos() * state[k][0]
                    - r * r * state[k][1];
                state[k] = [y, state[k][0]];
                v += y * [1.0, 0.6, 0.3][k];
            }
            // Syllables, and a little breath
            let env = (TAU * 2.1 * t).sin().max(0.0).sqrt();
            *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let breath = *seed as f32 / u32::MAX as f32 - 0.5;
            out.push(0.05 * v * env + 0.004 * breath);
        }
    }

    const LOW: (f32, [f32; 3]) = (110.0, [520.0, 1150.0, 2400.0]);
    const HIGH: (f32, [f32; 3]) = (215.0, [700.0, 1750.0, 2900.0]);

    fn talk(order: &[(f32, bool)]) -> Vec<i16> {
        let mut x = Vec::new();
        let mut seed = 7;
        for &(secs, high) in order {
            let (f0, f) = if high { HIGH } else { LOW };
            voice(&mut x, secs, f0, f, &mut seed);
        }
        x.iter()
            .map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16)
            .collect()
    }

    #[test]
    fn the_transform_and_its_inverse_cancel_out() {
        let fft = Fft::new(256);
        let x: Vec<f32> = (0..256).map(|i| (i as f32 * 0.3).sin() + 0.2).collect();
        let (mut re, mut im) = (x.clone(), vec![0.0; 256]);
        fft.run(&mut re, &mut im);
        assert!((re[0] - x.iter().sum::<f32>()).abs() < 1e-2);
        fft.back(&mut re, &mut im);
        assert!(re.iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-4));
    }

    #[test]
    fn two_voices_are_told_apart_and_one_voice_is_not_split() {
        let x = talk(&[(5.0, false), (4.0, true), (6.0, false), (4.0, true)]);
        let turns = speakers(&x, 16_000, 1, None);
        let who = |s: u64| speaker_at(&turns, s * 1000, s * 1000 + 500);
        assert_eq!(who(2), Some(0), "{turns:?}");
        assert_eq!(who(7), Some(1), "{turns:?}");
        assert_eq!(who(12), Some(0), "{turns:?}");
        assert_eq!(who(17), Some(1), "{turns:?}");

        let one = speakers(&talk(&[(12.0, true)]), 16_000, 1, None);
        assert!(one.iter().all(|t| t.speaker == 0), "{one:?}");
        let fixed = speakers(&x, 16_000, 1, Some(1));
        assert!(fixed.iter().all(|t| t.speaker == 0));
        assert!(speakers(&[0; 32_000], 16_000, 1, None).is_empty());
        assert!(speakers(&[], 16_000, 1, Some(2)).is_empty());
    }

    #[test]
    fn stereo_and_other_rates_are_accepted() {
        let x = talk(&[(4.0, false), (4.0, true)]);
        let stereo: Vec<i16> = x.iter().flat_map(|v| [*v, *v, *v, *v]).collect();
        let turns = speakers(&stereo, 32_000, 2, Some(2));
        assert_eq!(speaker_at(&turns, 1000, 2000), Some(0));
        assert_eq!(speaker_at(&turns, 6000, 7000), Some(1));
    }

    fn rms(x: &[i16]) -> f32 {
        (x.iter().map(|v| f32::from(*v).powi(2)).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn clarity_lowers_the_noise_and_keeps_the_voice() {
        let rate = 16_000usize;
        let mut seed = 99u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 16) as f32 / 65_535.0 - 0.5) * 1_600.0
        };
        // Two seconds of noise and hum, then two of the same with a voice
        let voice = talk(&[(2.0, false)]);
        let x: Vec<i16> = (0usize..4 * rate)
            .map(|i| {
                let hum = 1_500.0 * (TAU * 50.0 * i as f32 / rate as f32).sin();
                let v = i.checked_sub(2 * rate).map_or(0.0, |k| f32::from(voice[k]));
                (v + hum + noise()).clamp(-32767.0, 32767.0) as i16
            })
            .collect();
        let y = clarity(&x, rate as u32, 1, 1.0);
        assert_eq!(y.len(), x.len());
        let (a, b) = (rate / 2, 3 * rate / 2);
        let before = rms(&x[2 * rate + a..2 * rate + b]) / rms(&x[a..b]);
        let after = rms(&y[2 * rate + a..2 * rate + b]) / rms(&y[a..b]);
        assert!(after > before * 2.5, "{before} -> {after}");
        assert_eq!(clarity(&x, rate as u32, 1, 0.0), x);
        assert_eq!(clarity(&x[..100], rate as u32, 1, 1.0), x[..100]);
        let stereo: Vec<i16> = x.iter().flat_map(|v| [*v, 0]).collect();
        let s = clarity(&stereo, rate as u32, 2, 1.0);
        assert!(s.iter().skip(1).step_by(2).all(|v| *v == 0));
    }
}
