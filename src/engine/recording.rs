//! Changes to a recording that take everything tied to its time along: the captions, the bookmarks
//! and the ink and text that were written while it ran.

use std::io::Cursor;
use std::ops::Range;
use std::sync::Arc;

use uuid::Uuid;

use super::audio::encode_pcm16_wav;
use super::transcript::{self, Cue};
use super::voice::{self, Turn};
use crate::model::archive::AssetMap;
use crate::model::document::{AudioClip, Notebook};

/// 16-bit samples, with the channels interleaved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub samples: Vec<i16>,
    pub rate: u32,
    pub channels: u16,
}

impl Sound {
    pub fn read(wav: &[u8]) -> Result<Self, String> {
        let bad = |e: hound::Error| format!("The recording could not be read: {e}");
        let mut r = hound::WavReader::new(Cursor::new(wav)).map_err(bad)?;
        let spec = r.spec();
        let samples = match (spec.sample_format, spec.bits_per_sample) {
            (hound::SampleFormat::Float, _) => r
                .samples::<f32>()
                .map(|s| s.map(|s| (s.clamp(-1.0, 1.0) * 32_767.0) as i16))
                .collect::<Result<_, _>>(),
            (_, 16) => r.samples::<i16>().collect(),
            (_, bits) => r
                .samples::<i32>()
                .map(|s| {
                    s.map(|s| {
                        (if bits > 16 {
                            s >> (bits - 16)
                        } else {
                            s << (16 - bits)
                        }) as i16
                    })
                })
                .collect(),
        }
        .map_err(bad)?;
        Ok(Self {
            samples,
            rate: spec.sample_rate.max(1),
            channels: spec.channels.max(1),
        })
    }

    pub fn write(&self) -> Result<Vec<u8>, String> {
        encode_pcm16_wav(&self.samples, self.rate, self.channels)
    }

    fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels)
    }

    pub fn ms(&self) -> u64 {
        self.frames() as u64 * 1000 / u64::from(self.rate)
    }

    fn part(&self, r: &Range<u64>) -> &[i16] {
        let ch = usize::from(self.channels);
        let at = |ms: u64| {
            let frame = ms.saturating_mul(u64::from(self.rate)) / 1000;
            (frame.min(self.frames() as u64)) as usize * ch
        };
        // The last piece keeps the rest of a millisecond.
        let end = if r.end >= self.ms() {
            self.frames() * ch
        } else {
            at(r.end)
        };
        &self.samples[at(r.start).min(end)..end]
    }

    /// The same sound with another rate and number of channels. Only ever called to raise the rate.
    fn shaped(&self, rate: u32, channels: u16) -> Vec<i16> {
        let from = usize::from(self.channels);
        let n = (self.frames() as u64 * u64::from(rate) / u64::from(self.rate)) as usize;
        let step = f64::from(self.rate) / f64::from(rate);
        let mut out = Vec::with_capacity(n * usize::from(channels));
        for i in 0..n {
            let x = i as f64 * step;
            let a = (x as usize).min(self.frames() - 1);
            let b = (a + 1).min(self.frames() - 1);
            let t = (x - a as f64) as f32;
            for c in 0..usize::from(channels) {
                let c = c.min(from - 1);
                let (p, q) = (self.samples[a * from + c], self.samples[b * from + c]);
                out.push((f32::from(p) + (f32::from(q) - f32::from(p)) * t) as i16);
            }
        }
        out
    }

    /// The loudest sample of each of `n` equal parts, from 0 to 1.
    pub fn peaks(&self, n: usize) -> Vec<f32> {
        let len = self.samples.len();
        (0..n)
            .map(|i| {
                let part = &self.samples[i * len / n..(i + 1) * len / n];
                let top = part.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
                f32::from(top) / 32_768.0
            })
            .collect()
    }
}

/// Everything an edit may touch, to take it back.
pub struct Before {
    clips: Vec<AudioClip>,
    files: Vec<(String, Option<Arc<Vec<u8>>>)>,
    links: Vec<(Uuid, Option<Uuid>, Option<u64>)>,
}

impl Before {
    fn of(nb: &Notebook, files: &mut AssetMap) -> Self {
        let mut names: Vec<String> = Vec::new();
        for c in &nb.audio_clips {
            names.push(c.asset_name.clone());
            names.push(transcript::asset_name(c.id));
        }
        let mut links = Vec::new();
        for p in &nb.pages {
            let ink = p.strokes.iter();
            links.extend(
                ink.filter(|s| s.audio_clip_id.is_some())
                    .map(|s| (s.id, s.audio_clip_id, s.audio_offset_ms)),
            );
            let text = p.text_boxes.iter();
            links.extend(
                text.filter(|t| t.audio_clip_id.is_some())
                    .map(|t| (t.id, t.audio_clip_id, t.audio_offset_ms)),
            );
        }
        Self {
            clips: nb.audio_clips.clone(),
            files: names
                .into_iter()
                .map(|n| (n.clone(), files.materialize_lazy(&n)))
                .collect(),
            links,
        }
    }

    pub fn restore(self, nb: &mut Notebook, files: &mut AssetMap) {
        for c in &nb.audio_clips {
            if !self.clips.iter().any(|b| b.id == c.id) {
                files.remove(&c.asset_name);
                files.remove(&transcript::asset_name(c.id));
            }
        }
        for (name, bytes) in self.files {
            match bytes {
                Some(b) => files.insert_arc(name, b),
                None => files.remove(&name),
            };
        }
        nb.audio_clips = self.clips;
        let links: std::collections::HashMap<Uuid, _> = self
            .links
            .into_iter()
            .map(|(i, c, o)| (i, (c, o)))
            .collect();
        for_links(nb, |id, clip, at| {
            if let Some(&(c, o)) = links.get(&id) {
                (*clip, *at) = (c, o);
            }
        });
        nb.touch();
    }
}

fn for_links(nb: &mut Notebook, mut f: impl FnMut(Uuid, &mut Option<Uuid>, &mut Option<u64>)) {
    for p in &mut nb.pages {
        for s in &mut p.strokes {
            f(s.id, &mut s.audio_clip_id, &mut s.audio_offset_ms);
        }
        for t in &mut p.text_boxes {
            f(t.id, &mut t.audio_clip_id, &mut t.audio_offset_ms);
        }
    }
}

/// A stretch of one recording and where it goes.
struct Move {
    from: Uuid,
    range: Range<u64>,
    to: Uuid,
    at: u64,
}

pub fn cues(files: &mut AssetMap, clip: Uuid) -> Option<Vec<Cue>> {
    let bytes = files.materialize_lazy(&transcript::asset_name(clip))?;
    serde_json::from_slice(&bytes).ok()
}

pub fn set_cues(files: &mut AssetMap, clip: Uuid, cues: &[Cue]) -> Result<(), String> {
    let bytes = serde_json::to_vec(cues).map_err(|e| e.to_string())?;
    files.insert(transcript::asset_name(clip), bytes);
    Ok(())
}

/// Move times along. What was tied to a stretch that is gone loses its tie, but not its content.
fn follow(nb: &mut Notebook, files: &mut AssetMap, moves: &[Move]) {
    let olds: Vec<Uuid> = {
        let mut v: Vec<Uuid> = moves.iter().map(|m| m.from).collect();
        v.dedup();
        v
    };
    let place = |clip: Uuid, ms: u64| {
        moves
            .iter()
            .filter(|m| m.from == clip)
            .find(|m| m.range.contains(&ms))
            .map(|m| (m.to, ms - m.range.start + m.at))
    };
    for_links(nb, |_, clip, at| {
        if let Some(c) = *clip
            && olds.contains(&c)
        {
            let new = place(c, at.unwrap_or(0));
            *clip = new.map(|n| n.0);
            *at = new.map(|n| n.1);
        }
    });

    let mut marks = Vec::new();
    let mut words: Vec<(Uuid, Vec<Cue>)> = Vec::new();
    for old in &olds {
        if let Some(c) = nb.audio_clips.iter_mut().find(|c| c.id == *old) {
            for mut b in std::mem::take(&mut c.bookmarks) {
                if let Some((to, ms)) = place(*old, b.offset_ms) {
                    b.offset_ms = ms;
                    marks.push((to, b));
                }
            }
        }
        let Some(cues) = cues(files, *old) else {
            continue;
        };
        files.remove(&transcript::asset_name(*old));
        for mut cue in cues {
            // A caption that is cut in two goes with the longer part.
            let shared = |m: &&Move| {
                let end = cue.end_ms.max(cue.start_ms + 1).min(m.range.end);
                end.saturating_sub(cue.start_ms.max(m.range.start))
            };
            let own = moves.iter().filter(|m| m.from == *old);
            let Some(m) = own.max_by_key(shared).filter(|m| shared(m) > 0) else {
                continue;
            };
            let shift = |ms: u64| ms.clamp(m.range.start, m.range.end) - m.range.start + m.at;
            cue.start_ms = shift(cue.start_ms);
            cue.end_ms = shift(cue.end_ms);
            for w in &mut cue.segments {
                w.start_ms = shift(w.start_ms);
            }
            match words.iter_mut().find(|w| w.0 == m.to) {
                Some(w) => w.1.push(cue),
                None => words.push((m.to, vec![cue])),
            }
        }
    }
    for (to, b) in marks {
        if let Some(c) = nb.audio_clips.iter_mut().find(|c| c.id == to) {
            c.bookmarks.push(b);
        }
    }
    for (to, mut cues) in words {
        cues.sort_by_key(|c| c.start_ms);
        let _ = set_cues(files, to, &cues);
    }
    nb.touch();
}

fn sound(nb: &Notebook, files: &mut AssetMap, clip: Uuid) -> Result<(usize, Sound), String> {
    let i = nb
        .audio_clips
        .iter()
        .position(|c| c.id == clip)
        .ok_or("The recording is not in this notebook")?;
    let wav = files
        .materialize_lazy(&nb.audio_clips[i].asset_name)
        .ok_or("The recording is missing from this notebook")?;
    Ok((i, Sound::read(&wav)?))
}

fn check(sound: &Sound, r: &Range<u64>) -> Result<(), String> {
    if r.start >= r.end || r.start >= sound.ms() {
        return Err("Choose a part of the recording first".into());
    }
    Ok(())
}

/// Keep only the chosen stretch.
pub fn keep(
    nb: &mut Notebook,
    files: &mut AssetMap,
    clip: Uuid,
    range: Range<u64>,
) -> Result<Before, String> {
    let (i, mut s) = sound(nb, files, clip)?;
    let range = range.start..range.end.min(s.ms());
    check(&s, &range)?;
    let before = Before::of(nb, files);
    s.samples = s.part(&range).to_vec();
    files.insert(nb.audio_clips[i].asset_name.clone(), s.write()?);
    nb.audio_clips[i].duration_ms = s.ms();
    let all = Move {
        from: clip,
        range,
        to: clip,
        at: 0,
    };
    follow(nb, files, &[all]);
    Ok(before)
}

/// Take the chosen stretch out.
pub fn cut(
    nb: &mut Notebook,
    files: &mut AssetMap,
    clip: Uuid,
    range: Range<u64>,
) -> Result<Before, String> {
    let (i, mut s) = sound(nb, files, clip)?;
    let len = s.ms();
    let range = range.start..range.end.min(len);
    check(&s, &range)?;
    if range == (0..len) {
        return Err("This would leave nothing of the recording".into());
    }
    let before = Before::of(nb, files);
    let mut out = s.part(&(0..range.start)).to_vec();
    let join = out.len();
    if range.end < len {
        out.extend_from_slice(s.part(&(range.end..len)));
    }
    soften(&mut out, join, s.rate, s.channels);
    s.samples = out;
    files.insert(nb.audio_clips[i].asset_name.clone(), s.write()?);
    nb.audio_clips[i].duration_ms = s.ms();
    let moves = [
        Move {
            from: clip,
            range: 0..range.start,
            to: clip,
            at: 0,
        },
        Move {
            from: clip,
            range: range.end..len + 1,
            to: clip,
            at: range.start,
        },
    ];
    follow(nb, files, &moves);
    Ok(before)
}

/// Fade 5 ms out and in around a joint, so that it does not click.
fn soften(samples: &mut [i16], at: usize, rate: u32, channels: u16) {
    let ch = usize::from(channels);
    let n = (rate / 200) as usize;
    for i in 0..n {
        let k = i as f32 / n as f32;
        for c in 0..ch {
            let (left, right) = (at.checked_sub((i + 1) * ch), at + i * ch + c);
            if let Some(v) = left.and_then(|l| samples.get_mut(l + c)) {
                *v = (f32::from(*v) * k) as i16;
            }
            if let Some(v) = samples.get_mut(right) {
                *v = (f32::from(*v) * k) as i16;
            }
        }
    }
}

/// Make two recordings out of one. Returns the id of the second.
pub fn split(
    nb: &mut Notebook,
    files: &mut AssetMap,
    clip: Uuid,
    at: u64,
) -> Result<(Before, Uuid), String> {
    let (i, s) = sound(nb, files, clip)?;
    let len = s.ms();
    if at < 100 || at + 100 > len {
        return Err("Move the line to where the recording should be split".into());
    }
    let before = Before::of(nb, files);
    let id = Uuid::new_v4();
    let part = |r: Range<u64>| Sound {
        samples: s.part(&r).to_vec(),
        ..s
    };
    let (a, b) = (part(0..at), part(at..len));
    let old = &mut nb.audio_clips[i];
    files.insert(old.asset_name.clone(), a.write()?);
    old.duration_ms = a.ms();
    let new = AudioClip {
        id,
        asset_name: format!("audio_{id}.wav"),
        label: format!("{} (2)", old.label),
        duration_ms: b.ms(),
        created_at: old.created_at + chrono::Duration::milliseconds(at as i64),
        bookmarks: Vec::new(),
    };
    files.insert(new.asset_name.clone(), b.write()?);
    nb.audio_clips.insert(i + 1, new);
    let to = |range: Range<u64>, to: Uuid| Move {
        from: clip,
        range,
        to,
        at: 0,
    };
    follow(nb, files, &[to(0..at, clip), to(at..len + 1, id)]);
    Ok((before, id))
}

/// Put all recordings together, in order, into the first one.
pub fn join(nb: &mut Notebook, files: &mut AssetMap) -> Result<Before, String> {
    if nb.audio_clips.len() < 2 {
        return Err("There is only one recording".into());
    }
    let ids: Vec<Uuid> = nb.audio_clips.iter().map(|c| c.id).collect();
    let mut parts = Vec::new();
    for id in &ids {
        parts.push(sound(nb, files, *id)?.1);
    }
    let before = Before::of(nb, files);
    let rate = parts.iter().map(|s| s.rate).max().unwrap_or(48_000);
    let channels = parts.iter().map(|s| s.channels).max().unwrap_or(1);
    let mut all = Sound {
        samples: Vec::new(),
        rate,
        channels,
    };
    let mut moves = Vec::new();
    for (id, s) in ids.iter().zip(parts) {
        moves.push(Move {
            from: *id,
            range: 0..s.ms() + 1,
            to: ids[0],
            at: all.ms(),
        });
        if s.rate == rate && s.channels == channels {
            all.samples.extend_from_slice(&s.samples);
        } else if !s.samples.is_empty() {
            all.samples.extend(s.shaped(rate, channels));
        }
    }
    files.insert(nb.audio_clips[0].asset_name.clone(), all.write()?);
    nb.audio_clips[0].duration_ms = all.ms();
    follow(nb, files, &moves);
    for c in nb.audio_clips.drain(1..) {
        files.remove(&c.asset_name);
    }
    Ok(before)
}

/// Put another sound of the same length in place, such as one with a clearer voice.
pub fn replace(
    nb: &mut Notebook,
    files: &mut AssetMap,
    clip: Uuid,
    wav: Vec<u8>,
) -> Result<Before, String> {
    let name = nb
        .audio_clips
        .iter()
        .find(|c| c.id == clip)
        .map(|c| c.asset_name.clone())
        .ok_or("The recording is not in this notebook")?;
    let before = Before::of(nb, files);
    files.insert(name, wav);
    nb.touch();
    Ok(before)
}

pub fn clearer(wav: &[u8], strength: f32) -> Result<Vec<u8>, String> {
    let mut s = Sound::read(wav)?;
    s.samples = voice::clarity(&s.samples, s.rate, s.channels, strength);
    s.write()
}

pub fn turns(wav: &[u8], people: Option<usize>) -> Result<Vec<Turn>, String> {
    let s = Sound::read(wav)?;
    Ok(voice::speakers(&s.samples, s.rate, s.channels, people))
}

/// Write the speakers into the captions. A caption with timed words is cut where the voice changes.
pub fn name_speakers(cues: &[Cue], turns: &[Turn]) -> Vec<Cue> {
    let mut out: Vec<Cue> = Vec::new();
    let name = |a: u64, b: u64| {
        voice::speaker_at(turns, a, b.max(a + 1)).map(|n| format!("Speaker {}", n + 1))
    };
    for cue in cues {
        if cue.segments.len() < 2 {
            let mut c = cue.clone();
            c.speaker = name(c.start_ms, c.end_ms);
            out.push(c);
            continue;
        }
        let first = out.len();
        for (i, w) in cue.segments.iter().enumerate() {
            let end = cue.segments.get(i + 1).map_or(cue.end_ms, |n| n.start_ms);
            let who = name(w.start_ms, end);
            let last = out[first..].last_mut();
            if let Some(c) =
                last.filter(|c| who.is_none() || c.speaker.is_none() || c.speaker == who)
            {
                c.speaker = c.speaker.take().or(who);
                c.end_ms = end;
                if !c.text.ends_with(' ') && !w.text.starts_with(' ') {
                    c.text.push(' ');
                }
                c.text.push_str(&w.text);
                c.segments.push(w.clone());
            } else {
                out.push(Cue {
                    start_ms: w.start_ms,
                    end_ms: end,
                    text: w.text.trim_start().to_owned(),
                    segments: vec![w.clone()],
                    speaker: who,
                });
            }
        }
    }
    out
}

/// Give a speaker another name everywhere. Two speakers with one name become one.
pub fn rename_speaker(cues: &mut [Cue], old: &str, new: &str) {
    let new = new.trim();
    for c in cues
        .iter_mut()
        .filter(|c| c.speaker.as_deref() == Some(old))
    {
        c.speaker = (!new.is_empty()).then(|| new.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::transcript::Segment;
    use crate::model::document::{AudioBookmark, CoverStyle, PaperSize, PaperTemplate, PaperTheme};
    use crate::model::ink::{PenTool, RgbaColor, Stroke};

    /// Every millisecond has its own value, so that a sample says where it is from.
    fn wav(ms: u64, rate: u32, channels: u16) -> Vec<u8> {
        let n = ms * u64::from(rate) / 1000;
        let samples = (0..n)
            .flat_map(|i| {
                let v = (i * 1000 / u64::from(rate)) as i16;
                std::iter::repeat_n(v, usize::from(channels))
            })
            .collect();
        Sound {
            samples,
            rate,
            channels,
        }
        .write()
        .unwrap()
    }

    fn cue(a: u64, b: u64, text: &str) -> Cue {
        Cue {
            start_ms: a,
            end_ms: b,
            text: text.into(),
            ..Cue::default()
        }
    }

    fn notebook(lens: &[(u64, u32, u16)]) -> (Notebook, AssetMap) {
        let mut nb = Notebook::new(
            "T",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        let mut files = AssetMap::default();
        for (i, &(ms, rate, ch)) in lens.iter().enumerate() {
            let id = Uuid::new_v4();
            let asset_name = format!("audio_{id}.wav");
            files.insert(asset_name.clone(), wav(ms, rate, ch));
            nb.audio_clips.push(AudioClip {
                id,
                asset_name,
                label: format!("R{i}"),
                duration_ms: ms,
                created_at: chrono::Utc::now(),
                bookmarks: vec![AudioBookmark {
                    id: Uuid::new_v4(),
                    label: "B".into(),
                    offset_ms: 700,
                }],
            });
            set_cues(
                &mut files,
                id,
                &[
                    cue(0, 400, "one"),
                    cue(400, 800, "two"),
                    cue(800, 1000, "three"),
                ],
            )
            .unwrap();
            for at in [100, 700, 950] {
                let mut s = Stroke::new(
                    PenTool::FountainPen,
                    RgbaColor::rgb(0, 0, 0),
                    1.0,
                    Vec::new(),
                );
                s.audio_clip_id = Some(id);
                s.audio_offset_ms = Some(at);
                nb.pages[0].strokes.push(s);
            }
        }
        (nb, files)
    }

    fn state(nb: &Notebook, files: &mut AssetMap) -> String {
        let mut s = String::new();
        for (i, c) in nb.audio_clips.iter().enumerate() {
            let snd = Sound::read(files.get(&c.asset_name).unwrap()).unwrap();
            let marks: Vec<u64> = c.bookmarks.iter().map(|b| b.offset_ms).collect();
            let words: Vec<String> = cues(files, c.id)
                .unwrap_or_default()
                .iter()
                .map(|c| format!("{}@{}-{}", c.text, c.start_ms, c.end_ms))
                .collect();
            let ink: Vec<Option<u64>> = nb.pages[0]
                .strokes
                .iter()
                .filter(|s| s.audio_clip_id == Some(c.id))
                .map(|s| s.audio_offset_ms)
                .collect();
            let ink: Vec<u64> = ink.into_iter().flatten().collect();
            s += &format!(
                "{i}: {} {} {marks:?} {words:?} {ink:?}\n",
                snd.ms(),
                c.duration_ms
            );
        }
        s
    }

    #[test]
    fn everything_follows_an_edit_and_comes_back() {
        let whole = "0: 1000 1000 [700] [\"one@0-400\", \"two@400-800\", \"three@800-1000\"] [100, 700, 950]\n";
        let (mut nb, mut files) = notebook(&[(1000, 8000, 1)]);
        let id = nb.audio_clips[0].id;
        assert_eq!(state(&nb, &mut files), whole);

        let undo = keep(&mut nb, &mut files, id, 500..900).unwrap();
        assert_eq!(
            state(&nb, &mut files),
            "0: 400 400 [200] [\"two@0-300\", \"three@300-400\"] [200]\n"
        );
        let first = Sound::read(files.get(&nb.audio_clips[0].asset_name).unwrap()).unwrap();
        assert_eq!(
            (first.samples[0], *first.samples.last().unwrap()),
            (500, 899)
        );
        undo.restore(&mut nb, &mut files);
        assert_eq!(state(&nb, &mut files), whole);

        let undo = cut(&mut nb, &mut files, id, 200..800).unwrap();
        assert_eq!(
            state(&nb, &mut files),
            "0: 400 400 [] [\"one@0-200\", \"three@200-400\"] [100, 350]\n"
        );
        undo.restore(&mut nb, &mut files);
        assert_eq!(state(&nb, &mut files), whole);

        let (undo, _) = split(&mut nb, &mut files, id, 500).unwrap();
        assert_eq!(
            state(&nb, &mut files),
            "0: 500 500 [] [\"one@0-400\"] [100]\n\
             1: 500 500 [200] [\"two@0-300\", \"three@300-500\"] [200, 450]\n"
        );
        undo.restore(&mut nb, &mut files);
        assert_eq!(state(&nb, &mut files), whole);
        assert_eq!(
            files.keys().count(),
            2,
            "nothing of the second part is left"
        );
    }

    #[test]
    fn joined_recordings_keep_their_speed() {
        let (mut nb, mut files) = notebook(&[(1000, 8000, 1), (1000, 16000, 2)]);
        let before = state(&nb, &mut files);
        let undo = join(&mut nb, &mut files).unwrap();
        assert_eq!(nb.audio_clips.len(), 1);
        let s = Sound::read(files.get(&nb.audio_clips[0].asset_name).unwrap()).unwrap();
        assert_eq!((s.rate, s.channels, s.ms()), (16000, 2, 2000));
        for ms in [100, 990, 1500] {
            let v = s.samples[ms * 32];
            assert!((i32::from(v) - (ms % 1000) as i32).abs() <= 1, "{ms}: {v}");
        }
        assert!(state(&nb, &mut files).contains(
            "[700, 1700] [\"one@0-400\", \"two@400-800\", \"three@800-1000\", \"one@1000-1400\", \
             \"two@1400-1800\", \"three@1800-2000\"] [100, 700, 950, 1100, 1700, 1950]"
        ));
        undo.restore(&mut nb, &mut files);
        assert_eq!(state(&nb, &mut files), before);
    }

    #[test]
    fn impossible_edits_change_nothing() {
        let (mut nb, mut files) = notebook(&[(1000, 8000, 1)]);
        let id = nb.audio_clips[0].id;
        let before = state(&nb, &mut files);
        assert!(keep(&mut nb, &mut files, id, 2000..3000).is_err());
        assert!(cut(&mut nb, &mut files, id, 0..5000).is_err());
        assert!(split(&mut nb, &mut files, id, 1000).is_err());
        assert!(join(&mut nb, &mut files).is_err());
        assert!(keep(&mut nb, &mut files, Uuid::new_v4(), 0..10).is_err());
        assert!(Sound::read(b"no sound").is_err());
        assert_eq!(state(&nb, &mut files), before);
    }

    #[test]
    fn captions_are_cut_where_the_voice_changes() {
        let turn = |a, b, speaker| Turn {
            start_ms: a,
            end_ms: b,
            speaker,
        };
        let turns = [turn(0, 1000, 0), turn(1000, 2000, 1)];
        let word = |start_ms, text: &str| Segment {
            start_ms,
            text: text.into(),
        };
        let mut long = cue(0, 2000, "How are you? Fine, thanks.");
        long.segments = vec![
            word(0, "How are"),
            word(500, "you?"),
            word(1000, "Fine,"),
            word(1500, "thanks."),
        ];
        let mut got = name_speakers(&[long, cue(1500, 1900, "Good.")], &turns);
        let said = |c: &[Cue]| -> Vec<String> {
            c.iter()
                .map(|c| format!("{}: {}", c.speaker.as_deref().unwrap_or("?"), c.text))
                .collect()
        };
        assert_eq!(
            said(&got),
            [
                "Speaker 1: How are you?",
                "Speaker 2: Fine, thanks.",
                "Speaker 2: Good."
            ]
        );
        rename_speaker(&mut got, "Speaker 2", " Ada ");
        assert_eq!(said(&got)[2], "Ada: Good.");
        let old: Cue = serde_json::from_str(r#"{"start_ms":0,"end_ms":1,"text":"a"}"#).unwrap();
        assert_eq!(old.speaker, None);
    }
}
