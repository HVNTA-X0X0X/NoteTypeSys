//! Wait-free `cpal` microphone capture, pure-Rust 16 kHz resampler, and
//! Handy-adapted `CaptureSink` + `VadPolicy`.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::SttError;
use super::vad::{VAD_FRAME_SAMPLES, VadFrame, VoiceActivityDetector, WHISPER_SAMPLE_RATE};
use super::visualizer::{AudioVisualiser, VISUALIZER_BUCKETS, VISUALIZER_WINDOW};

const RING_CAP: usize = 65_536; // power of two (~4 s @ 16 kHz / ~1.4 s @ 44.1 kHz)
const RING_MASK: usize = RING_CAP - 1;

/// Lock-free single-producer/single-consumer ring buffer for `f32` audio samples.
pub struct FloatSpscRing {
    buf: Vec<AtomicU32>,
    write: AtomicUsize,
    read: AtomicUsize,
}

impl FloatSpscRing {
    pub fn new() -> Self {
        let mut buf = Vec::with_capacity(RING_CAP);
        for _ in 0..RING_CAP {
            buf.push(AtomicU32::new(0));
        }
        Self {
            buf,
            write: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
        }
    }

    #[inline]
    pub fn push(&self, sample: f32) {
        let w = self.write.load(Ordering::Relaxed);
        let r = self.read.load(Ordering::Acquire);
        if w.wrapping_sub(r) >= RING_CAP {
            return;
        }
        self.buf[w & RING_MASK].store(sample.to_bits(), Ordering::Relaxed);
        self.write.store(w.wrapping_add(1), Ordering::Release);
    }

    pub fn drain_into(&self, out: &mut Vec<f32>, max_batch: usize) -> usize {
        let mut r = self.read.load(Ordering::Relaxed);
        let w = self.write.load(Ordering::Acquire);
        let avail = w.wrapping_sub(r).min(max_batch);
        if avail == 0 {
            return 0;
        }
        out.reserve(avail);
        for _ in 0..avail {
            let bits = self.buf[r & RING_MASK].load(Ordering::Relaxed);
            out.push(f32::from_bits(bits));
            r = r.wrapping_add(1);
        }
        self.read.store(r, Ordering::Release);
        avail
    }
}

/// Lock-free 16-band spectrum levels shared between capture thread and UI.
pub struct VisualizerLevels {
    bands: [AtomicU32; VISUALIZER_BUCKETS],
}

impl Default for VisualizerLevels {
    fn default() -> Self {
        Self {
            bands: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}

impl VisualizerLevels {
    pub fn store(&self, vals: &[f32; VISUALIZER_BUCKETS]) {
        for (slot, &v) in self.bands.iter().zip(vals.iter()) {
            slot.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        }
    }

    pub fn load(&self) -> [f32; VISUALIZER_BUCKETS] {
        std::array::from_fn(|i| f32::from_bits(self.bands[i].load(Ordering::Relaxed)))
    }

    pub fn clear(&self) {
        for slot in &self.bands {
            slot.store(0, Ordering::Relaxed);
        }
    }
}

/// Mixes channels to one and changes the rate to 16 kHz, block by block.
///
/// A windowed sinc filter keeps what lies above 8 kHz from folding back into the speech.
pub struct Resampler16k {
    channels: usize,
    /// Input samples per output sample.
    step: f64,
    /// Input still needed, and where in it the next output sample lies.
    input: Vec<f32>,
    pos: f64,
    half: usize,
    /// `PHASES + 1` filters of `2 * half` weights, one for each position between two samples.
    filters: Vec<f32>,
}

const PHASES: usize = 64;

impl Resampler16k {
    pub fn new(src_rate: u32, channels: u16) -> Self {
        let step = f64::from(src_rate.max(1)) / f64::from(WHISPER_SAMPLE_RATE);
        let wide = step.max(1.0);
        let half = (12.0 * wide).ceil() as usize;
        let cutoff = 0.46 / wide;
        let mut filters = Vec::with_capacity((PHASES + 1) * 2 * half);
        for p in 0..=PHASES {
            let from = filters.len();
            for i in 0..2 * half {
                let x = i as f64 - (half - 1) as f64 - p as f64 / PHASES as f64;
                let angle = std::f64::consts::TAU * cutoff * x;
                let sinc = if angle.abs() < 1e-9 {
                    1.0
                } else {
                    angle.sin() / angle
                };
                let w = std::f64::consts::PI * x / half as f64;
                let window = 0.5 + 0.5 * w.cos();
                filters.push((sinc * window) as f32);
            }
            let sum: f32 = filters[from..].iter().sum();
            filters[from..].iter_mut().for_each(|w| *w /= sum);
        }
        Self {
            channels: usize::from(channels.max(1)),
            step,
            input: vec![0.0; half],
            pos: half as f64,
            half,
            filters,
        }
    }

    pub fn process(&mut self, interleaved: &[f32], out_16k: &mut Vec<f32>) {
        let share = 1.0 / self.channels as f32;
        let mono = interleaved
            .chunks_exact(self.channels)
            .map(|f| f.iter().sum::<f32>() * share);
        if self.step == 1.0 {
            out_16k.extend(mono);
            return;
        }
        self.input.extend(mono);
        while self.pos as usize + self.half < self.input.len() {
            let base = self.pos as usize;
            let phase = ((self.pos - base as f64) * PHASES as f64).round() as usize;
            let weights = &self.filters[phase * 2 * self.half..][..2 * self.half];
            let around = &self.input[base + 1 - self.half..][..2 * self.half];
            out_16k.push(weights.iter().zip(around).map(|(w, s)| w * s).sum());
            self.pos += self.step;
        }
        let gone = (self.pos as usize).saturating_sub(self.half);
        self.input.drain(..gone.min(self.input.len()));
        self.pos -= gone as f64;
    }

    /// The last samples, which were waiting for what comes after them.
    pub fn finish(&mut self, out_16k: &mut Vec<f32>) {
        let quiet = vec![0.0; self.half * self.channels];
        if self.step != 1.0 {
            self.process(&quiet, out_16k);
        }
    }
}

/// Names of the microphones that are connected.
pub fn microphones() -> Vec<String> {
    crate::engine::com::audio_host()
        .input_devices()
        .map(|all| all.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VadPolicy {
    Disabled,
    Streaming,
}

pub struct CaptureVad {
    pub detector: Box<dyn VoiceActivityDetector>,
    pub streaming_hangover_frames: usize,
}

impl CaptureVad {
    pub fn new(detector: Box<dyn VoiceActivityDetector>, streaming_hangover_frames: usize) -> Self {
        Self {
            detector,
            streaming_hangover_frames,
        }
    }

    pub fn hangover_for(&self, policy: VadPolicy) -> usize {
        match policy {
            VadPolicy::Streaming | VadPolicy::Disabled => self.streaming_hangover_frames,
        }
    }
}

pub struct CapturedAudio {
    pub input_silent: bool,
}

/// Sink consuming 16 kHz mono frames from capture and feeding FFT spectrum + VAD gating.
pub struct CaptureSink {
    vad: CaptureVad,
    policy: VadPolicy,
    visualizer: AudioVisualiser,
    levels: Arc<VisualizerLevels>,
    speech_detected: Arc<AtomicBool>,
    heard_sound: bool,
    saw_any_chunk: bool,
}

impl CaptureSink {
    pub fn new(
        mut vad: CaptureVad,
        policy: VadPolicy,
        levels: Arc<VisualizerLevels>,
        speech_detected: Arc<AtomicBool>,
    ) -> Self {
        if policy != VadPolicy::Disabled {
            let hangover = vad.hangover_for(policy);
            vad.detector.set_hangover_frames(hangover);
            vad.detector.reset();
        }
        Self {
            vad,
            policy,
            visualizer: AudioVisualiser::new(WHISPER_SAMPLE_RATE, VISUALIZER_WINDOW, 400.0, 4000.0),
            levels,
            speech_detected,
            heard_sound: false,
            saw_any_chunk: false,
        }
    }

    pub fn process_frame(&mut self, frame: &[f32], on_speech: &mut impl FnMut(&[f32])) {
        self.saw_any_chunk = true;
        if !self.heard_sound && frame.iter().any(|&s| s.abs() > 1e-6) {
            self.heard_sound = true;
        }
        if let Some(bands) = self.visualizer.feed(frame) {
            self.levels.store(&bands);
        }

        if self.policy == VadPolicy::Disabled {
            on_speech(frame);
            return;
        }

        let mut padded = [0.0f32; VAD_FRAME_SAMPLES];
        let input = if frame.len() == VAD_FRAME_SAMPLES {
            frame
        } else {
            let n = frame.len().min(VAD_FRAME_SAMPLES);
            padded[..n].copy_from_slice(&frame[..n]);
            &padded[..]
        };

        match self
            .vad
            .detector
            .push_frame(input)
            .unwrap_or(VadFrame::Speech(input))
        {
            VadFrame::Speech(speech) => {
                self.speech_detected.store(true, Ordering::Release);
                on_speech(speech);
            }
            VadFrame::Noise => {}
        }
    }

    pub fn finish(mut self) -> CapturedAudio {
        self.visualizer.reset();
        CapturedAudio {
            input_silent: self.saw_any_chunk && !self.heard_sound,
        }
    }
}

/// Active `cpal` mic capture handle with deterministic RAII stop + thread join on `Drop`.
pub struct MicCapture {
    failed: Arc<std::sync::Mutex<Option<String>>>,
    active: Arc<AtomicBool>,
    stream: Option<cpal::Stream>,
    worker: Option<JoinHandle<CapturedAudio>>,
}

impl MicCapture {
    /// `name` picks a microphone; without one, or when it is not connected, Windows decides.
    pub fn start(
        name: Option<&str>,
        vad: CaptureVad,
        policy: VadPolicy,
        levels: Arc<VisualizerLevels>,
        speech_detected: Arc<AtomicBool>,
        on_speech_tx: Option<mpsc::Sender<Vec<f32>>>,
    ) -> Result<Self, SttError> {
        let host = crate::engine::com::audio_host();
        let chosen = name.and_then(|n| {
            host.input_devices()
                .ok()?
                .find(|d| d.name().is_ok_and(|have| have == n))
        });
        let device = chosen
            .or_else(|| host.default_input_device())
            .ok_or(SttError::NoInputDevice)?;
        let config = device
            .default_input_config()
            .map_err(|e| SttError::AudioConfig(format!("failed to read mic config: {e}")))?;

        let sample_rate = config.sample_rate().0;
        let channels = config.channels();
        let ring = Arc::new(FloatSpscRing::new());
        let active = Arc::new(AtomicBool::new(true));

        let r_prod = Arc::clone(&ring);
        let a_prod = Arc::clone(&active);
        let failed = Arc::new(std::sync::Mutex::new(None));
        let report = Arc::clone(&failed);
        let err_fn = move |e: cpal::StreamError| {
            if let Ok(mut slot) = report.lock() {
                *slot = Some(match e {
                    cpal::StreamError::DeviceNotAvailable => "it was disconnected".to_owned(),
                    other => other.to_string(),
                });
            }
        };

        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_input_stream(
                &config.into(),
                move |data: &[f32], _| {
                    if !a_prod.load(Ordering::Relaxed) {
                        return;
                    }
                    for &s in data {
                        r_prod.push(s);
                    }
                },
                err_fn,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream(
                &config.into(),
                move |data: &[i16], _| {
                    if !a_prod.load(Ordering::Relaxed) {
                        return;
                    }
                    let inv = 1.0 / i16::MAX as f32;
                    for &s in data {
                        r_prod.push(s as f32 * inv);
                    }
                },
                err_fn,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_input_stream(
                &config.into(),
                move |data: &[u16], _| {
                    if !a_prod.load(Ordering::Relaxed) {
                        return;
                    }
                    for &s in data {
                        r_prod.push((s as f32 - 32768.0) / 32768.0);
                    }
                },
                err_fn,
                None,
            ),
            other => {
                return Err(SttError::AudioConfig(format!(
                    "unsupported microphone format: {other:?}"
                )));
            }
        }
        .map_err(|e| SttError::AudioConfig(format!("failed to open microphone stream: {e}")))?;

        let r_cons = Arc::clone(&ring);
        let a_cons = Arc::clone(&active);
        let frame_samples = vad.detector.frame_samples().max(1);
        let worker = std::thread::Builder::new()
            .name("notesys-stt-capture".into())
            .spawn(move || {
                let mut resampler = Resampler16k::new(sample_rate, channels);
                let mut sink = CaptureSink::new(vad, policy, levels, speech_detected);
                let mut raw_buf = Vec::with_capacity(4096);
                let mut pcm_16k = Vec::with_capacity(frame_samples * 4);

                let mut emit = |speech: &[f32]| {
                    if let Some(tx) = &on_speech_tx {
                        let _ = tx.send(speech.to_vec());
                    }
                };

                while a_cons.load(Ordering::Acquire) {
                    raw_buf.clear();
                    r_cons.drain_into(&mut raw_buf, 8192);
                    if !raw_buf.is_empty() {
                        resampler.process(&raw_buf, &mut pcm_16k);
                        let mut offset = 0;
                        while offset + frame_samples <= pcm_16k.len() {
                            sink.process_frame(&pcm_16k[offset..offset + frame_samples], &mut emit);
                            offset += frame_samples;
                        }
                        if offset > 0 {
                            pcm_16k.drain(..offset);
                        }
                    } else {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                }

                // Drain trailing samples on shutdown.
                raw_buf.clear();
                r_cons.drain_into(&mut raw_buf, 16_384);
                if !raw_buf.is_empty() {
                    resampler.process(&raw_buf, &mut pcm_16k);
                }
                resampler.finish(&mut pcm_16k);
                if !pcm_16k.is_empty() {
                    for chunk in pcm_16k.chunks(frame_samples) {
                        sink.process_frame(chunk, &mut emit);
                    }
                }
                sink.finish()
            })
            .map_err(|e| SttError::AudioConfig(format!("failed to spawn capture worker: {e}")))?;

        stream.play().map_err(|e| {
            SttError::AudioConfig(format!("failed to start microphone stream: {e}"))
        })?;

        Ok(Self {
            failed,
            active,
            stream: Some(stream),
            worker: Some(worker),
        })
    }

    /// Why the microphone stopped by itself, if it did.
    pub fn error(&self) -> Option<String> {
        self.failed.lock().ok().and_then(|e| e.clone())
    }

    pub fn stop(&mut self) -> Option<CapturedAudio> {
        self.active.store(false, Ordering::Release);
        self.stream.take();
        self.worker.take().and_then(|h| h.join().ok())
    }
}

impl Drop for MicCapture {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(test)]
    use crate::engine::stt::vad::{
        AdaptiveEnergyVad, SmoothedVad, VAD_ONSET_MS, VAD_PREFILL_MS, VAD_STREAMING_HANGOVER_MS,
        frames_for_duration_ms,
    };

    #[test]
    fn resampler_converts_48khz_stereo_to_16khz_mono() {
        let tone = |hz: f32, blocks: usize| {
            let stereo: Vec<f32> = (0..4800)
                .flat_map(|i| {
                    let s = (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin() * 0.5;
                    [s, s]
                })
                .collect();
            let mut r = Resampler16k::new(48_000, 2);
            let mut out = Vec::new();
            for b in stereo.chunks(9600 / blocks / 2 * 2) {
                r.process(b, &mut out);
            }
            r.finish(&mut out);
            out
        };
        let out = tone(440.0, 1);
        assert!((1599..=1601).contains(&out.len()), "{}", out.len());
        for (i, s) in out.iter().enumerate().skip(50).take(1450) {
            let want = (std::f32::consts::TAU * 440.0 * i as f32 / 16_000.0).sin() * 0.5;
            assert!((s - want).abs() < 0.005, "{i}: {s} {want}");
        }
        let blocks = tone(440.0, 7);
        assert!(out.iter().zip(&blocks).all(|(a, b)| (a - b).abs() < 1e-6));
        // 10 kHz would come back as 6 kHz.
        let high = tone(10_000.0, 1);
        assert!(high[50..1500].iter().all(|s| s.abs() < 0.01));
    }

    #[test]
    fn capture_sink_detects_digital_silence_and_passes_speech() {
        let prefill = frames_for_duration_ms(VAD_PREFILL_MS, VAD_FRAME_SAMPLES);
        let streaming = frames_for_duration_ms(VAD_STREAMING_HANGOVER_MS, VAD_FRAME_SAMPLES);
        let onset = frames_for_duration_ms(VAD_ONSET_MS, VAD_FRAME_SAMPLES);

        let inner = Box::new(AdaptiveEnergyVad::new(VAD_FRAME_SAMPLES, 0.3));
        let smoothed = Box::new(SmoothedVad::new(inner, prefill, streaming, onset));
        let vad = CaptureVad::new(smoothed, streaming);

        let levels = Arc::new(VisualizerLevels::default());
        let speech_flag = Arc::new(AtomicBool::new(false));
        let mut sink = CaptureSink::new(
            vad,
            VadPolicy::Streaming,
            Arc::clone(&levels),
            Arc::clone(&speech_flag),
        );

        let silence = [0.0f32; VAD_FRAME_SAMPLES];
        let mut emitted = Vec::new();
        sink.process_frame(&silence, &mut |f| emitted.extend_from_slice(f));
        assert!(emitted.is_empty());

        let speech: Vec<f32> = (0..VAD_FRAME_SAMPLES)
            .map(|i| (2.0 * std::f32::consts::PI * 240.0 * i as f32 / 16_000.0).sin() * 0.35)
            .collect();
        for _ in 0..5 {
            sink.process_frame(&speech, &mut |f| emitted.extend_from_slice(f));
        }
        assert!(speech_flag.load(Ordering::Acquire));
        assert!(!emitted.is_empty());

        let cap = sink.finish();
        assert!(!cap.input_silent);
    }
}
