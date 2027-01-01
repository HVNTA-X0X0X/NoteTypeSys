//! Speech to text, on this computer and without an account.
//!
//! - [`models`]: the models to choose from, and downloading them.
//! - [`parakeet`], [`whisper`], [`windows_speech`]: what turns sound into words.
//! - [`capture`], [`vad`], [`visualizer`]: the microphone, finding speech in it, and the level meter.
//! - [`chunking`]: cutting long recordings where the speaker pauses.
//! - [`text`]: own words, filler words and stutters.
//! - [`prefs`]: what the person chose, saved.
//!
//! The way sound is captured, cut and cleaned up follows Handy (<https://github.com/cjpais/Handy>,
//! MIT licence).

pub mod capture;
pub mod chunking;
pub mod models;
pub mod parakeet;
pub mod prefs;
pub mod text;
pub mod tinyasr;
mod tinyasr_files;
pub mod vad;
pub mod visualizer;
pub mod whisper;
mod windows_speech;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ort::session::Session;
use thiserror::Error;

use crate::engine::transcript::Cue;
use capture::{CaptureVad, MicCapture, VadPolicy, VisualizerLevels};
use chunking::{Chunker, join_transcripts};
use models::SpeechModel;
use text::{OutputLanguageEvidence, post_process_transcription};
use vad::{
    AdaptiveEnergyVad, SileroOnnxVad, SmoothedVad, SpeechScorer, VAD_FRAME_SAMPLES, VAD_ONSET_MS,
    VAD_PREFILL_MS, VAD_STREAMING_HANGOVER_MS, WHISPER_SAMPLE_RATE, frames_for_duration_ms,
};
use visualizer::VISUALIZER_BUCKETS;

const RATE: usize = WHISPER_SAMPLE_RATE as usize;

#[derive(Debug, Error)]
pub enum SttError {
    #[error("dictation is already running")]
    AlreadyActive,
    #[error("no microphone was found")]
    NoInputDevice,
    #[error("the microphone could not be used: {0}")]
    AudioConfig(String),
    #[error("{0}")]
    Vad(#[from] vad::VadError),
    #[error("{0}")]
    Backend(String),
    #[error("no speech model has been downloaded yet")]
    NoBackend,
    #[error("stopped")]
    Cancelled,
}

impl<T> From<ort::Error<T>> for SttError {
    fn from(e: ort::Error<T>) -> Self {
        Self::Backend(e.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SttPhase {
    #[default]
    Idle,
    Listening,
    Transcribing,
    Failed,
}

#[derive(Debug, Clone, Default)]
pub struct SttStatus {
    pub phase: SttPhase,
    pub elapsed_ms: u64,
    pub backend_name: String,
    /// The model is still being read from disk; what is said meanwhile is not lost.
    pub loading: bool,
    pub speech_detected: bool,
    pub levels: [f32; VISUALIZER_BUCKETS],
}

impl SttStatus {
    pub fn is_active(&self) -> bool {
        matches!(self.phase, SttPhase::Listening | SttPhase::Transcribing)
    }
}

#[derive(Debug, Clone)]
pub enum SttEvent {
    /// Everything understood so far; the end of it can still change.
    Partial(String),
    Final(String),
    Error(String),
    Stopped,
}

#[derive(Debug, Clone)]
pub struct SttConfig {
    /// Two-letter code; empty lets the model find out.
    pub language: String,
    /// Language of the notes, which decides about filler words when the model does not say.
    pub likely_language: String,
    pub custom_words: Vec<String>,
    pub remove_fillers: bool,
    pub microphone: Option<String>,
}

impl SttConfig {
    pub fn from_prefs(likely_language: &str) -> Self {
        let p = prefs::prefs();
        Self {
            language: p.language,
            likely_language: likely_language.to_owned(),
            custom_words: p.custom_words,
            remove_fillers: p.remove_fillers,
            microphone: p.microphone,
        }
    }

    fn clean(&self, text: &str, detected: Option<&str>) -> String {
        let evidence = match (
            detected,
            self.language.as_str(),
            self.likely_language.as_str(),
        ) {
            (Some(l), _, _) => OutputLanguageEvidence::ModelDetected(l.to_owned()),
            (None, "", "") => OutputLanguageEvidence::Unknown,
            (None, "", l) | (None, l, _) => OutputLanguageEvidence::UserSelected(l.to_owned()),
        };
        post_process_transcription(
            text,
            &evidence,
            &self.custom_words,
            0.35,
            &None,
            self.remove_fillers,
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct SttCancelToken(Arc<AtomicBool>);

impl SttCancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// A word or sentence and when it was said.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// What a model understood of a clip.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    pub text: String,
    pub language: Option<String>,
    pub marks: Vec<Mark>,
}

impl Heard {
    fn trimmed(mut self) -> Self {
        self.text = self.text.trim().to_owned();
        self
    }
}

/// Turns 16 kHz mono sound into text.
pub trait SttBackend: Send + Sync {
    fn name(&self) -> &str;

    /// Whether it is fast enough to show words while someone is speaking.
    fn live(&self) -> bool {
        true
    }

    fn transcribe(
        &self,
        pcm_16k: &[f32],
        cfg: &SttConfig,
        cancel: &SttCancelToken,
    ) -> Result<Heard, SttError>;
}

fn open_session(path: &Path, threads: usize) -> Result<Session, SttError> {
    let env = fusion_ocr_backends::shared_env().map_err(|e| SttError::Backend(e.to_string()))?;
    Ok(Session::builder(env)?
        .with_intra_threads(threads)?
        .commit_from_file(path)?)
}

/// Half of the processor, so that drawing and writing stay smooth while a model works.
fn worker_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(2, |n| n.get() / 2)
        .clamp(2, 8)
}

// ---- the model in memory --------------------------------------------------------------------

struct Loaded {
    model: SpeechModel,
    /// Which files it was read from: TinyASR changes them with the language.
    pack: &'static str,
    backend: Arc<dyn SttBackend>,
    used: Instant,
}

static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);
/// A model takes up to 1 GB of memory, so it goes when it has not been used for this long.
const IDLE: Duration = Duration::from_secs(300);

/// The model, read from disk or still there from the last time.
fn backend(model: SpeechModel) -> Result<Arc<dyn SttBackend>, SttError> {
    let mut slot = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    let files = model.files();
    let pack = files.last().map_or("", |f| f.name);
    let same = |l: &&mut Loaded| l.model == model && l.pack == pack;
    if let Some(l) = slot.as_mut().filter(same) {
        l.used = Instant::now();
        return Ok(Arc::clone(&l.backend));
    }
    *slot = None;
    let dir = model.dir();
    let backend: Arc<dyn SttBackend> = match model {
        SpeechModel::Parakeet => Arc::new(parakeet::Parakeet::load(&dir)?),
        SpeechModel::WhisperSmall | SpeechModel::WhisperBase => {
            Arc::new(whisper::Whisper::load(&dir, model.label())?)
        }
        SpeechModel::TinyAsr => {
            let [lid, vad, pack] = files else {
                return Err(SttError::NoBackend);
            };
            Arc::new(tinyasr::TinyAsr::load(
                &dir,
                [pack.name, lid.name, vad.name],
            )?)
        }
        SpeechModel::Windows => return Ok(Arc::new(windows_speech::WindowsSpeech)),
    };
    *slot = Some(Loaded {
        model,
        pack,
        backend: Arc::clone(&backend),
        used: Instant::now(),
    });
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(30));
            let mut slot = LOADED.lock().unwrap_or_else(|e| e.into_inner());
            let Some(l) = slot.as_mut() else { return };
            if Arc::strong_count(&l.backend) > 1 {
                l.used = Instant::now();
            } else if l.used.elapsed() > IDLE {
                *slot = None;
                return;
            }
        }
    });
    Ok(backend)
}

/// Let go of the model, for example before its files are deleted.
pub fn unload() {
    *LOADED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

// ---- finding speech -------------------------------------------------------------------------

fn silero() -> Option<SileroOnnxVad> {
    SileroOnnxVad::load(models::vad_path()?, 0.45).ok()
}

fn build_vad() -> CaptureVad {
    let inner: Box<dyn vad::VoiceActivityDetector> = match silero() {
        Some(v) => Box::new(v),
        None => Box::new(AdaptiveEnergyVad::new(VAD_FRAME_SAMPLES, 0.35)),
    };
    let prefill = frames_for_duration_ms(VAD_PREFILL_MS, VAD_FRAME_SAMPLES);
    let hangover = frames_for_duration_ms(VAD_STREAMING_HANGOVER_MS, VAD_FRAME_SAMPLES);
    let onset = frames_for_duration_ms(VAD_ONSET_MS, VAD_FRAME_SAMPLES);
    CaptureVad::new(
        Box::new(SmoothedVad::new(inner, prefill, hangover, onset)),
        hangover,
    )
}

fn chunker() -> Chunker {
    Chunker::new(Box::new(|| {
        Ok(match silero() {
            Some(v) => Box::new(v) as Box<dyn SpeechScorer>,
            None => Box::new(AdaptiveEnergyVad::new(VAD_FRAME_SAMPLES, 0.35)),
        })
    }))
}

// ---- recordings -----------------------------------------------------------------------------

/// A recording that is being written down in the background.
pub struct Reading {
    /// Thousandths that are done.
    done: AtomicU32,
    cancel: SttCancelToken,
    result: Mutex<Option<Result<Vec<Cue>, String>>>,
}

impl Reading {
    pub fn start(wav: Vec<u8>, cfg: SttConfig, wake: impl Fn() + Send + 'static) -> Arc<Self> {
        let me = Arc::new(Self {
            done: AtomicU32::new(0),
            cancel: SttCancelToken::default(),
            result: Mutex::new(None),
        });
        let job = Arc::clone(&me);
        std::thread::spawn(move || {
            let result = job.run(&wav, &cfg, &wake).map_err(|e| e.to_string());
            *job.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
            wake();
        });
        me
    }

    pub fn share(&self) -> f32 {
        self.done.load(Ordering::Relaxed) as f32 / 1000.0
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
    }

    /// `None` while it is still being written.
    pub fn result(&self) -> Option<Result<Vec<Cue>, String>> {
        self.result.lock().ok().and_then(|r| r.clone())
    }

    fn run(&self, wav: &[u8], cfg: &SttConfig, wake: &dyn Fn()) -> Result<Vec<Cue>, SttError> {
        let model = prefs::prefs().ready_model().ok_or(SttError::NoBackend)?;
        let pcm = wav_to_16k(wav)?;
        let backend = backend(model)?;
        write_down(&pcm, backend.as_ref(), cfg, &self.cancel, &|share| {
            self.done.store((share * 1000.0) as u32, Ordering::Relaxed);
            wake();
        })
    }
}

fn wav_to_16k(wav: &[u8]) -> Result<Vec<f32>, SttError> {
    let bad = |e: hound::Error| SttError::Backend(format!("The recording could not be read: {e}"));
    let mut reader = hound::WavReader::new(std::io::Cursor::new(wav)).map_err(bad)?;
    let spec = reader.spec();
    let sound: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>(),
        hound::SampleFormat::Int => {
            let full = (1i64 << (spec.bits_per_sample.max(1) - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / full))
                .collect()
        }
    }
    .map_err(bad)?;
    let mut to_16k = capture::Resampler16k::new(spec.sample_rate, spec.channels);
    let mut out = Vec::with_capacity(sound.len());
    to_16k.process(&sound, &mut out);
    to_16k.finish(&mut out);
    Ok(out)
}

fn write_down(
    pcm: &[f32],
    backend: &dyn SttBackend,
    cfg: &SttConfig,
    cancel: &SttCancelToken,
    progress: &dyn Fn(f32),
) -> Result<Vec<Cue>, SttError> {
    let mut chunker = chunker();
    let mut chunks = chunker.push(pcm.to_vec());
    chunks.extend(chunker.finish());
    // A crumb at the end is hard to understand by itself, so the last two parts share the rest.
    if chunks.len() > 1 && chunks.last().is_some_and(|c| c.len() < 6 * RATE) {
        let crumb = chunks.pop().unwrap_or_default();
        let mut both = chunks.pop().unwrap_or_default();
        both.extend(crumb);
        let from = both.len() * 35 / 100;
        let cut = from + quietest(&both[from..both.len() * 65 / 100]);
        let rest = both.split_off(cut);
        chunks.extend([both, rest]);
    }
    let mut cues = Vec::new();
    let mut at = 0usize;
    for chunk in chunks {
        if cancel.is_cancelled() {
            return Err(SttError::Cancelled);
        }
        let heard = backend.transcribe(&chunk, cfg, cancel)?;
        let from = (at * 1000 / RATE) as u64;
        at += chunk.len();
        let marks = if heard.marks.is_empty() && !heard.text.is_empty() {
            vec![Mark {
                start_ms: 0,
                end_ms: (chunk.len() * 1000 / RATE) as u64,
                text: heard.text,
            }]
        } else {
            heard.marks
        };
        for (start_ms, end_ms, text) in sentences(&marks) {
            let text = cfg.clean(&text, heard.language.as_deref());
            if !text.is_empty() {
                cues.push(Cue {
                    start_ms: from + start_ms,
                    end_ms: from + end_ms.max(start_ms + 200),
                    text,
                    ..Cue::default()
                });
            }
        }
        progress(at as f32 / pcm.len().max(1) as f32);
    }
    Ok(cues)
}

/// Words put together into lines: up to the end of a sentence, a pause, or about 90 letters.
fn sentences(marks: &[Mark]) -> Vec<(u64, u64, String)> {
    let mut lines: Vec<(u64, u64, String)> = Vec::new();
    let mut open = false;
    for m in marks {
        if let Some(line) = lines.last_mut().filter(|l| {
            open && m.start_ms < l.1 + 900 && l.2.chars().count() + m.text.chars().count() < 90
        }) {
            line.1 = m.end_ms;
            line.2.push_str(&m.text);
        } else {
            lines.push((m.start_ms, m.end_ms, m.text.clone()));
        }
        open = !m
            .text
            .trim_end()
            .ends_with(['.', '?', '!', '\u{3002}', '\u{ff1f}', '\u{ff01}']);
    }
    lines
}

// ---- dictation ------------------------------------------------------------------------------

struct SharedSttState {
    status: Mutex<SttStatus>,
    levels: Arc<VisualizerLevels>,
    speech_detected: Arc<AtomicBool>,
    session_gen: AtomicU64,
}

/// Listens to the microphone and reports the text; never blocks the window.
pub struct SttEngine {
    shared: Arc<SharedSttState>,
    events_rx: Mutex<Option<mpsc::Receiver<SttEvent>>>,
    stop_flag: Arc<AtomicBool>,
    cancel_token: Mutex<SttCancelToken>,
    worker: Mutex<Option<JoinHandle<()>>>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for SttEngine {
    fn default() -> Self {
        Self::new(None)
    }
}

impl SttEngine {
    pub fn new(wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
        Self {
            shared: Arc::new(SharedSttState {
                status: Mutex::default(),
                levels: Arc::default(),
                speech_detected: Arc::default(),
                session_gen: AtomicU64::new(0),
            }),
            events_rx: Mutex::new(None),
            stop_flag: Arc::default(),
            cancel_token: Mutex::default(),
            worker: Mutex::new(None),
            wake,
        }
    }

    pub fn is_active(&self) -> bool {
        self.shared.status.lock().is_ok_and(|s| s.is_active())
    }

    pub fn status(&self) -> SttStatus {
        let mut snap = self
            .shared
            .status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        snap.levels = self.shared.levels.load();
        snap.speech_detected = self.shared.speech_detected.load(Ordering::Acquire);
        snap
    }

    pub fn poll_events(&self) -> Vec<SttEvent> {
        self.events_rx
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|rx| rx.try_iter().collect()))
            .unwrap_or_default()
    }

    pub fn start(&self, cfg: SttConfig) -> Result<(), SttError> {
        let model = prefs::prefs().ready_model().ok_or(SttError::NoBackend)?;
        self.start_with(cfg, model.label(), move || backend(model))
    }

    fn start_with(
        &self,
        cfg: SttConfig,
        name: &str,
        load: impl FnOnce() -> Result<Arc<dyn SttBackend>, SttError> + Send + 'static,
    ) -> Result<(), SttError> {
        if self.is_active() {
            return Err(SttError::AlreadyActive);
        }
        self.join_previous_worker();
        let (tx, rx) = mpsc::channel();
        if let Ok(mut guard) = self.events_rx.lock() {
            *guard = Some(rx);
        }
        let cancel = SttCancelToken::default();
        if let Ok(mut guard) = self.cancel_token.lock() {
            *guard = cancel.clone();
        }
        self.stop_flag.store(false, Ordering::Release);
        self.shared.speech_detected.store(false, Ordering::Release);
        self.shared.levels.clear();
        let sgen = self.shared.session_gen.fetch_add(1, Ordering::AcqRel) + 1;
        if let Ok(mut st) = self.shared.status.lock() {
            *st = SttStatus {
                phase: SttPhase::Listening,
                backend_name: name.to_owned(),
                loading: true,
                ..SttStatus::default()
            };
        }
        let ctx = WorkerCtx {
            sgen,
            cfg,
            shared: Arc::clone(&self.shared),
            stop_flag: Arc::clone(&self.stop_flag),
            cancel,
            tx,
            wake: self.wake.clone(),
        };
        let handle = std::thread::Builder::new()
            .name("notesys-stt-worker".into())
            .spawn(move || {
                let result = listen(&ctx, load);
                ctx.finish_idle(match result {
                    Ok(()) | Err(SttError::Cancelled) => None,
                    Err(e) => Some(e.to_string()),
                });
            })
            .map_err(|e| SttError::Backend(e.to_string()))?;
        if let Ok(mut guard) = self.worker.lock() {
            *guard = Some(handle);
        }
        Ok(())
    }

    /// Stop listening and finish what has been said.
    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Release);
    }

    /// Stop at once and forget what has been said.
    pub fn cancel(&self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Ok(c) = self.cancel_token.lock() {
            c.cancel();
        }
    }

    fn join_previous_worker(&self) {
        if let Some(h) = self.worker.lock().ok().and_then(|mut g| g.take()) {
            let _ = h.join();
        }
    }
}

impl Drop for SttEngine {
    fn drop(&mut self) {
        self.cancel();
        self.join_previous_worker();
    }
}

struct WorkerCtx {
    sgen: u64,
    cfg: SttConfig,
    shared: Arc<SharedSttState>,
    stop_flag: Arc<AtomicBool>,
    cancel: SttCancelToken,
    tx: mpsc::Sender<SttEvent>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl WorkerCtx {
    fn trigger_wake(&self) {
        if let Some(w) = &self.wake {
            w();
        }
    }

    /// Change the status, unless another dictation has started since.
    fn status(&self, edit: impl FnOnce(&mut SttStatus)) {
        if self.shared.session_gen.load(Ordering::Acquire) == self.sgen
            && let Ok(mut st) = self.shared.status.lock()
        {
            edit(&mut st);
        }
    }

    fn finish_idle(&self, err: Option<String>) {
        self.shared.levels.clear();
        self.status(|st| {
            st.phase = if err.is_some() {
                SttPhase::Failed
            } else {
                SttPhase::Idle
            };
        });
        if let Some(e) = err {
            let _ = self.tx.send(SttEvent::Error(e));
        }
        let _ = self.tx.send(SttEvent::Stopped);
        self.trigger_wake();
    }
}

/// Speech that is understood while it is still going on.
///
/// The newest seconds are read again and again as they grow, because a word is often only clear once
/// the next one has been said. What lies before a pause is final and is not read again.
struct Live<'a> {
    backend: &'a dyn SttBackend,
    cfg: &'a SttConfig,
    cancel: &'a SttCancelToken,
    fixed: Vec<String>,
    language: Option<String>,
    open: Vec<f32>,
    /// Text of `open` and how many samples of it had been read for that.
    guess: String,
    read: usize,
    last_read: Instant,
    took: Duration,
}

/// Longest stretch that is read again as a whole.
const OPEN_MAX: usize = 18 * RATE;
const OPEN_MIN: usize = 5 * RATE;

impl<'a> Live<'a> {
    fn new(backend: &'a dyn SttBackend, cfg: &'a SttConfig, cancel: &'a SttCancelToken) -> Self {
        Self {
            backend,
            cfg,
            cancel,
            fixed: Vec::new(),
            language: None,
            open: Vec::new(),
            guess: String::new(),
            read: 0,
            last_read: Instant::now(),
            took: Duration::ZERO,
        }
    }

    fn hear(&mut self, upto: usize) -> Result<String, SttError> {
        let begun = Instant::now();
        let heard = self
            .backend
            .transcribe(&self.open[..upto], self.cfg, self.cancel)?;
        self.language = heard.language.or(self.language.take());
        self.took = begun.elapsed();
        self.last_read = Instant::now();
        Ok(heard.text)
    }

    fn settle(&mut self, upto: usize, text: String) {
        if !text.is_empty() {
            self.fixed.push(text);
        }
        self.open.drain(..upto);
        self.guess.clear();
        self.read = 0;
    }

    /// Read what is new, if it is time to. `quiet` says that nobody has spoken for a while.
    /// Returns whether the text has changed.
    fn step(&mut self, quiet: bool) -> Result<bool, SttError> {
        if self.open.len() > OPEN_MAX {
            let cut = quietest(&self.open[OPEN_MIN..self.open.len() - RATE]) + OPEN_MIN;
            let text = self.hear(cut)?;
            self.settle(cut, text);
            return Ok(true);
        }
        let new = self.open.len() - self.read;
        if quiet && !self.open.is_empty() {
            let all = self.open.len();
            let text = if new == 0 {
                std::mem::take(&mut self.guess)
            } else {
                self.hear(all)?
            };
            self.settle(all, text);
            return Ok(new > 0);
        }
        // At most half of the time goes into reading, however slow the computer is.
        if self.backend.live() && new > RATE * 7 / 10 && self.last_read.elapsed() >= self.took {
            self.guess = self.hear(self.open.len())?;
            self.read = self.open.len();
            return Ok(true);
        }
        Ok(false)
    }

    fn text(&self) -> String {
        let mut parts: Vec<&str> = self.fixed.iter().map(String::as_str).collect();
        parts.push(&self.guess);
        parts.retain(|p| !p.is_empty());
        self.cfg
            .clean(&join_transcripts(&parts), self.language.as_deref())
    }
}

/// Middle of the quietest fifth of a second.
fn quietest(pcm: &[f32]) -> usize {
    let hop = RATE / 50;
    let loud: Vec<f32> = pcm
        .chunks(hop)
        .map(|c| c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32)
        .collect();
    let at = loud
        .windows(10.min(loud.len()).max(1))
        .enumerate()
        .min_by(|a, b| a.1.iter().sum::<f32>().total_cmp(&b.1.iter().sum()))
        .map_or(0, |(i, _)| i);
    ((at + 5) * hop).min(pcm.len())
}

// ---- loudness -------------------------------------------------------------------------------

/// A twentieth of a second.
const WINDOW: usize = RATE / 20;

fn loudness(window: &[f32]) -> f32 {
    (window.iter().map(|v| v * v).sum::<f32>() / window.len() as f32).sqrt()
}

/// How loud the louder parts of a clip are, or `None` when it is silent.
fn typical_loudness(pcm: &[f32]) -> Option<f32> {
    let mut all: Vec<f32> = pcm
        .as_chunks::<WINDOW>()
        .0
        .iter()
        .map(|w| loudness(w))
        .collect();
    let at = all.len().checked_sub(1)? * 9 / 10;
    let (_, loud, _) = all.select_nth_unstable_by(at, f32::total_cmp);
    (*loud > 1e-3).then_some(*loud)
}

/// Milliseconds of a stretch that are loud enough to be speech.
fn spoken_ms(pcm: &[f32], typical: f32) -> usize {
    let loud = pcm
        .as_chunks::<WINDOW>()
        .0
        .iter()
        .filter(|w| loudness(w.as_slice()) > typical * 0.15);
    loud.count() * 1000 * WINDOW / RATE
}

fn listen(
    ctx: &WorkerCtx,
    load: impl FnOnce() -> Result<Arc<dyn SttBackend>, SttError>,
) -> Result<(), SttError> {
    let (pcm_tx, pcm_rx) = mpsc::channel::<Vec<f32>>();
    // The microphone first: words said while the model is loading count too.
    let mut mic = MicCapture::start(
        ctx.cfg.microphone.as_deref(),
        build_vad(),
        VadPolicy::Streaming,
        Arc::clone(&ctx.shared.levels),
        Arc::clone(&ctx.shared.speech_detected),
        Some(pcm_tx),
    )?;
    let started = Instant::now();
    let backend = load()?;
    ctx.status(|st| {
        st.loading = false;
        st.backend_name = backend.name().to_owned();
    });
    let mut live = Live::new(backend.as_ref(), &ctx.cfg, &ctx.cancel);
    let mut heard_at = Instant::now();
    let mut lost = None;
    while !ctx.stop_flag.load(Ordering::Acquire) {
        for frame in pcm_rx.try_iter() {
            live.open.extend_from_slice(&frame);
            heard_at = Instant::now();
        }
        if live.step(heard_at.elapsed() > Duration::from_millis(400))? {
            let _ = ctx.tx.send(SttEvent::Partial(live.text()));
        }
        ctx.status(|st| st.elapsed_ms = started.elapsed().as_millis() as u64);
        ctx.trigger_wake();
        // A headset that was unplugged ends the dictation, but not what has been said.
        lost = mic.error();
        if lost.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(35));
    }
    let silent = mic.stop().is_some_and(|c| c.input_silent);
    if ctx.cancel.is_cancelled() {
        return Err(SttError::Cancelled);
    }
    ctx.status(|st| st.phase = SttPhase::Transcribing);
    ctx.trigger_wake();
    for frame in pcm_rx.try_iter() {
        live.open.extend_from_slice(&frame);
    }
    while !live.open.is_empty() {
        live.step(true)?;
    }
    let text = live.text();
    if text.is_empty() {
        return if let Some(e) = lost {
            Err(SttError::AudioConfig(e))
        } else if silent {
            Err(SttError::AudioConfig("it only sends silence".into()))
        } else {
            Err(SttError::Backend("Nothing was understood".into()))
        };
    }
    let _ = ctx.tx.send(SttEvent::Final(text));
    lost.map_or(Ok(()), |e| Err(SttError::AudioConfig(e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Understands one word for each second of sound.
    struct Counter;

    impl SttBackend for Counter {
        fn name(&self) -> &str {
            "Counter"
        }

        fn transcribe(
            &self,
            pcm: &[f32],
            _cfg: &SttConfig,
            cancel: &SttCancelToken,
        ) -> Result<Heard, SttError> {
            if cancel.is_cancelled() {
                return Err(SttError::Cancelled);
            }
            let marks: Vec<Mark> = (0..pcm.len() / RATE)
                .map(|i| Mark {
                    start_ms: i as u64 * 1000,
                    end_ms: i as u64 * 1000 + 900,
                    text: [" red", " word", " blue", " tree", " sun."][i % 5].to_owned(),
                })
                .collect();
            Ok(Heard {
                text: marks.iter().map(|m| m.text.as_str()).collect(),
                language: Some("en".into()),
                marks,
            }
            .trimmed())
        }
    }

    fn cfg() -> SttConfig {
        SttConfig {
            language: String::new(),
            likely_language: "en".into(),
            custom_words: Vec::new(),
            remove_fillers: true,
            microphone: None,
        }
    }

    #[test]
    fn live_text_grows_and_keeps_what_is_settled() {
        let (cfg, cancel) = (cfg(), SttCancelToken::default());
        let mut live = Live::new(&Counter, &cfg, &cancel);
        for _ in 0..60 {
            live.took = Duration::ZERO;
            live.open.extend(vec![0.1; RATE]);
            assert!(live.step(false).unwrap());
            assert!(live.open.len() <= OPEN_MAX);
        }
        let count = |l: &Live| l.text().split_whitespace().count();
        // Cutting can cost the word at each cut, never more.
        assert!((54..=60).contains(&count(&live)), "{}", count(&live));
        let before = live.text();
        assert!(!live.step(true).unwrap(), "nothing new to read");
        assert_eq!(live.text(), before);
        assert!(live.open.is_empty() && !live.fixed.is_empty());
    }

    #[test]
    fn a_long_recording_becomes_timed_lines() {
        let pcm = vec![0.1f32; RATE * 100];
        let cues = write_down(&pcm, &Counter, &cfg(), &SttCancelToken::default(), &|_| {}).unwrap();
        assert!(cues.len() >= 18, "{}", cues.len());
        assert!(cues.windows(2).all(|c| c[0].end_ms <= c[1].start_ms));
        assert_eq!(cues[0].text, "red word blue tree sun.");
        assert_eq!((cues[0].start_ms, cues[0].end_ms), (0, 4900));
        let stop = SttCancelToken::default();
        stop.cancel();
        assert!(write_down(&pcm, &Counter, &cfg(), &stop, &|_| {}).is_err());
    }

    #[test]
    fn own_words_and_fillers_are_put_right() {
        let mut cfg = cfg();
        cfg.custom_words = vec!["ChargeBee".into(), "R&D".into()];
        assert_eq!(
            cfg.clean("Uhm, Charge B I I I I think R and D works", Some("en")),
            "ChargeBee I think R&D works"
        );
    }

    #[test]
    fn the_cut_falls_into_the_pause() {
        let mut pcm = vec![0.3f32; RATE * 4];
        pcm[RATE * 2..RATE * 2 + RATE / 4].fill(0.0);
        let cut = quietest(&pcm);
        assert!((RATE * 2..RATE * 2 + RATE / 4).contains(&cut), "{cut}");
    }

    #[test]
    fn starting_without_a_model_says_so_and_a_session_ends_cleanly() {
        let engine = SttEngine::new(None);
        assert!(!engine.is_active());
        // Without a microphone the session ends by itself, with one it is cancelled.
        engine
            .start_with(cfg(), "Counter", || Ok(Arc::new(Counter)))
            .unwrap();
        assert_eq!(engine.status().backend_name, "Counter");
        engine.cancel();
        engine.join_previous_worker();
        assert!(!engine.is_active());
        assert!(matches!(
            engine.poll_events().last(),
            Some(SttEvent::Stopped)
        ));
    }

    /// Real models on real speech. `STT_CLIPS` is a folder with `*.wav` and `ref.json`-style texts in
    /// `<name>.txt`; run with `-- --ignored real_speech --nocapture`.
    #[test]
    #[ignore = "needs downloaded models and clips"]
    fn real_speech_is_understood() {
        let dir = std::env::var("STT_CLIPS").unwrap();
        let cfg = cfg();
        for model in SpeechModel::ALL {
            if model == SpeechModel::Windows || !model.installed() {
                continue;
            }
            let begun = Instant::now();
            let b = backend(model).unwrap();
            println!("== {model:?} loaded in {:?}", begun.elapsed());
            let mut names: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| Some(e.ok()?.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "wav"))
                .collect();
            names.sort();
            for wav in names {
                let pcm = wav_to_16k(&std::fs::read(&wav).unwrap()).unwrap();
                let begun = Instant::now();
                let cues = write_down(&pcm, b.as_ref(), &cfg, &SttCancelToken::default(), &|_| {})
                    .unwrap();
                println!(
                    "{} {:.1}s in {:.2?}",
                    wav.file_stem().unwrap().to_string_lossy(),
                    pcm.len() as f32 / RATE as f32,
                    begun.elapsed()
                );
                for c in &cues {
                    println!("  {:6}-{:6} {}", c.start_ms, c.end_ms, c.text);
                }
            }
        }
    }

    #[test]
    fn holes_with_speech_differ_from_pauses() {
        let mut pcm: Vec<f32> = (0..RATE * 4)
            .map(|i| (i as f32 * 0.1).sin() * 0.3)
            .collect();
        pcm[RATE * 2..].iter_mut().for_each(|v| *v *= 0.01);
        let typical = typical_loudness(&pcm).unwrap();
        assert_eq!(spoken_ms(&pcm[..RATE * 2], typical), 2000);
        assert_eq!(spoken_ms(&pcm[RATE * 2..], typical), 0);
        assert_eq!(typical_loudness(&vec![0.0; RATE]), None);
        assert_eq!(typical_loudness(&[]), None);
    }
}
