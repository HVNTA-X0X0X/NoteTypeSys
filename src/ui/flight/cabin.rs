//! The sound of the cabin, made while it plays: a deep rumble, air that slowly swells and falls, and
//! two engines a hair apart in pitch. Each ear hears its own air, which is what makes it a room.
//!
//! Nothing is opened until the sound is switched on.

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

thread_local! {
    static PLAYING: RefCell<Option<cpal::Stream>> = const { RefCell::new(None) };
}

static GAIN: AtomicU8 = AtomicU8::new(45);

pub(super) fn set_gain(percent: u8) {
    GAIN.store(percent, Relaxed);
}

/// Noise through two gentle filters: what is left is between them.
struct Ear {
    seed: u32,
    rumble: f32,
    low: f32,
    lower: f32,
}

impl Ear {
    fn next(&mut self, k: &Filters) -> (f32, f32) {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        let white = self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
        self.rumble += k.rumble * (white - self.rumble);
        self.low += k.air_top * (white - self.low);
        self.lower += k.air_bottom * (self.low - self.lower);
        (self.rumble, self.low - self.lower)
    }
}

struct Filters {
    rumble: f32,
    air_top: f32,
    air_bottom: f32,
}

pub(super) struct Cabin {
    ears: [Ear; 2],
    filters: Filters,
    /// Turns of the two engines and of the slow swell, 0 to 1.
    turns: [f32; 3],
    steps: [f32; 3],
    gain: f32,
    glide: f32,
}

impl Cabin {
    pub(super) fn new(rate: f32) -> Self {
        let filter = |hz: f32| 1.0 - (-TAU * hz / rate).exp();
        let ear = |seed| Ear {
            seed,
            rumble: 0.0,
            low: 0.0,
            lower: 0.0,
        };
        Self {
            ears: [ear(0x9E37_79B9), ear(0x51ED_270B)],
            filters: Filters {
                rumble: filter(90.0),
                air_top: filter(900.0),
                air_bottom: filter(220.0),
            },
            turns: [0.0; 3],
            steps: [86.0 / rate, 86.7 / rate, 0.07 / rate],
            gain: 0.0,
            // Half a second or so to any new volume, so nothing ever clicks.
            glide: 1.0 - (-1.0 / (0.45 * rate)).exp(),
        }
    }

    /// The next moment for the left and the right ear, at a volume of 0 to 1.
    pub(super) fn next(&mut self, volume: f32) -> [f32; 2] {
        self.gain += self.glide * (volume - self.gain);
        for (turn, step) in self.turns.iter_mut().zip(self.steps) {
            *turn = (*turn + step).fract();
        }
        let engines = [
            (self.turns[0] * TAU).sin() * 0.05,
            (self.turns[1] * TAU).sin() * 0.05,
        ];
        let swell = 0.85 + 0.15 * (self.turns[2] * TAU).sin();
        let heard = self.ears.each_mut().map(|e| e.next(&self.filters));
        [0, 1].map(|side| {
            let (rumble, air) = heard[side];
            // The rumble goes through the whole hull, the far engine is quieter.
            let deep = rumble * 0.7 + heard[1 - side].0 * 0.3;
            let tone = engines[side] + engines[1 - side] * 0.45;
            ((deep * 1.5 + air * 0.35 * swell + tone) * self.gain * 0.5).clamp(-0.35, 0.35)
        })
    }
}

pub(super) fn start() -> bool {
    PLAYING.with(|slot| {
        if slot.borrow().is_some() {
            return true;
        }
        let Some(device) = crate::engine::com::audio_host().default_output_device() else {
            return false;
        };
        let Ok(config) = device.default_output_config() else {
            return false;
        };
        let channels = config.channels().max(1) as usize;
        let mut cabin = Cabin::new(config.sample_rate().0 as f32);
        let mut fill = move |frame: &mut dyn Iterator<Item = &mut f32>| {
            let both = cabin.next(f32::from(GAIN.load(Relaxed)) / 100.0);
            if channels == 1 {
                frame.for_each(|s| *s = (both[0] + both[1]) * 0.5);
            } else {
                // Left and right in front; further speakers stay silent.
                for (i, s) in frame.enumerate() {
                    *s = both.get(i).copied().unwrap_or(0.0);
                }
            }
        };
        let on_error = |_e: cpal::StreamError| {};
        let format = config.sample_format();
        let stream = match format {
            cpal::SampleFormat::F32 => device.build_output_stream(
                &config.into(),
                move |out: &mut [f32], _| {
                    for frame in out.chunks_mut(channels) {
                        fill(&mut frame.iter_mut());
                    }
                },
                on_error,
                None,
            ),
            cpal::SampleFormat::I16 => {
                let mut made = vec![0.0f32; channels];
                device.build_output_stream(
                    &config.into(),
                    move |out: &mut [i16], _| {
                        for frame in out.chunks_mut(channels) {
                            fill(&mut made.iter_mut());
                            for (to, from) in frame.iter_mut().zip(&made) {
                                *to = (from * 32_767.0) as i16;
                            }
                        }
                    },
                    on_error,
                    None,
                )
            }
            _ => return false,
        };
        match stream {
            Ok(s) if s.play().is_ok() => {
                *slot.borrow_mut() = Some(s);
                true
            }
            _ => false,
        }
    })
}

pub(super) fn stop() {
    PLAYING.with(|slot| *slot.borrow_mut() = None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cabin_fades_in_fills_both_ears_and_stays_soft() {
        let mut cabin = Cabin::new(48_000.0);
        let sound: Vec<[f32; 2]> = (0..48_000 * 4).map(|_| cabin.next(1.0)).collect();
        let loud = |s: &[[f32; 2]], side: usize| {
            (s.iter().map(|x| x[side] * x[side]).sum::<f32>() / s.len() as f32).sqrt()
        };
        let (start, later) = (&sound[..2_400], &sound[96_000..]);
        assert!(loud(start, 0) < loud(later, 0) * 0.25, "no sudden start");
        for side in 0..2 {
            let level = loud(later, side);
            assert!((0.02..0.12).contains(&level), "side {side}: {level}");
            assert!(later.iter().all(|x| x[side].abs() < 0.35), "never clips");
        }
        let apart = later.iter().map(|x| (x[0] - x[1]).abs()).sum::<f32>() / later.len() as f32;
        assert!(apart > 0.005, "each ear has its own air: {apart}");
        for _ in 0..48_000 * 5 {
            cabin.next(0.0);
        }
        assert!(cabin.next(0.0)[0].abs() < 0.001, "volume 0 is silence");
    }
}
