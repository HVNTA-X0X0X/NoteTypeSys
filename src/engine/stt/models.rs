//! The speech models: which there are, whether they are on this computer, and fetching them.
//!
//! A model is downloaded once, checked against its known SHA-256 and used offline from then on.
//! A download that was interrupted goes on where it stopped.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpeechModel {
    /// NVIDIA Parakeet TDT 0.6B v3: 25 European languages with punctuation.
    Parakeet,
    WhisperSmall,
    WhisperBase,
    /// Telegram's TinyASR: small packs by language, 75 languages.
    TinyAsr,
    /// The recogniser that comes with Windows. Needs no download and understands the least.
    Windows,
}

pub(super) struct ModelFile {
    pub name: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

const VAD: ModelFile = ModelFile {
    name: "silero_vad.onnx",
    url: "https://huggingface.co/onnx-community/silero-vad/resolve/e71cae966052b992a7eca6b17738916ce0eca4ec/onnx/model.onnx",
    bytes: 2_243_022,
    sha256: "a4a068cd6cf1ea8355b84327595838ca748ec29a25bc91fc82e6c299ccdc5808",
};

macro_rules! parakeet {
    ($file:literal) => {
        concat!(
            "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/",
            $file
        )
    };
}

const PARAKEET: [ModelFile; 4] = [
    ModelFile {
        name: "vocab.txt",
        url: parakeet!("vocab.txt"),
        bytes: 93_939,
        sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
    },
    ModelFile {
        name: "nemo128.onnx",
        url: parakeet!("nemo128.onnx"),
        bytes: 138_778,
        sha256: "52a876971ab68a567d3654ae5790234601146ca2808381204e00fdc5b99a3c07",
    },
    ModelFile {
        name: "decoder_joint.onnx",
        url: parakeet!("decoder_joint-model.int8.onnx"),
        bytes: 23_543_873,
        sha256: "4a4a463225c6fb65618ce2d26b4a38e825a372a170b7dcbc1cd23a3e6d6dc5b0",
    },
    ModelFile {
        name: "encoder.onnx",
        url: parakeet!("encoder-model.int8.onnx"),
        bytes: 636_386_400,
        sha256: "9aae7296cc0207f48dab8f983a8a359ec21cf7bdc224d0e70af1a817681cc441",
    },
];

macro_rules! whisper {
    ($size:literal, $commit:literal, $tokenizer:expr, $enc:expr, $enc_sha:literal, $dec:expr, $dec_sha:literal) => {
        [
            ModelFile {
                name: "tokenizer.json",
                url: concat!(
                    "https://huggingface.co/onnx-community/whisper-",
                    $size,
                    "/resolve/",
                    $commit,
                    "/tokenizer.json"
                ),
                bytes: $tokenizer,
                sha256: "27fc476bfe7f17299480be2273fc0608e4d5a99aba2ab5dec5374b4482d1a566",
            },
            ModelFile {
                name: "encoder.onnx",
                url: concat!(
                    "https://huggingface.co/onnx-community/whisper-",
                    $size,
                    "/resolve/",
                    $commit,
                    "/onnx/encoder_model_quantized.onnx"
                ),
                bytes: $enc,
                sha256: $enc_sha,
            },
            ModelFile {
                name: "decoder.onnx",
                url: concat!(
                    "https://huggingface.co/onnx-community/whisper-",
                    $size,
                    "/resolve/",
                    $commit,
                    "/onnx/decoder_model_merged_quantized.onnx"
                ),
                bytes: $dec,
                sha256: $dec_sha,
            },
        ]
    };
}

const WHISPER_SMALL: [ModelFile; 3] = whisper!(
    "small",
    "36050c46d777d46dc4b5f43f6d90574fc38f8732",
    2_480_466,
    92_326_160,
    "a43a83f3c5361cd591cfa7c36f14b43cf7cb22f47a415cc14a8d557be800fa92",
    156_750_845,
    "ec07c3cbb64172c39791e26ee870a65ac22b458c36722bfe2776b3dbf741e0c9"
);
const WHISPER_BASE: [ModelFile; 3] = whisper!(
    "base",
    "27a07b4b52b3a4c5886134bb4320e93e1a4bbc7c",
    2_480_466,
    23_201_314,
    "5862993336bf33acd23736071aae2b32261d3b1b2f37780194460d4ef974dd46",
    53_693_315,
    "fa3ef9902734ce5ae6f9ef2bdb2ba9a6c4b5785b09f4f420ce036573dc9d090b"
);

/// Folder of all speech files. Not among the notes, whose folder may be synchronised or backed up.
pub fn models_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("NOTESYS_STT_MODEL_DIR") {
        return PathBuf::from(dir);
    }
    if crate::model::storage::fixed().is_none()
        && let Some(local) = dirs::data_local_dir()
    {
        return local.join("NoteTypeSys").join("speech");
    }
    crate::model::archive::app_data_dir().join("speech")
}

/// The language that picks TinyASR's pack: the one dictated in, or else the app's own.
fn tiny_language() -> String {
    let chosen = super::prefs::prefs().language;
    if !chosen.is_empty() {
        return chosen;
    }
    let app = format!("{:?}", crate::i18n::active()).to_ascii_lowercase();
    app.chars().take(2).collect()
}

/// The voice detector, if it has been downloaded.
pub fn vad_path() -> Option<PathBuf> {
    Some(models_dir().join(VAD.name)).filter(|p| p.is_file())
}

impl SpeechModel {
    pub const ALL: [SpeechModel; 5] = [
        Self::Parakeet,
        Self::WhisperSmall,
        Self::WhisperBase,
        Self::TinyAsr,
        Self::Windows,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Parakeet => "Parakeet",
            Self::WhisperSmall => "Whisper Small",
            Self::WhisperBase => "Whisper Base",
            Self::TinyAsr => "TinyASR",
            Self::Windows => "Windows",
        }
    }

    pub fn details(self) -> &'static str {
        match self {
            Self::Parakeet => {
                "Fastest and most accurate. German, English and 23 more European languages."
            }
            Self::WhisperSmall => "99 languages. Slower, for languages Parakeet does not know.",
            Self::WhisperBase => "99 languages. Small download, more mistakes.",
            Self::TinyAsr => {
                "Very small and fast, 75 languages. One download for each group of languages."
            }
            Self::Windows => "No download. Only understands simple dictation.",
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Self::Parakeet => "parakeet-v3",
            Self::WhisperSmall => "whisper-small",
            Self::WhisperBase => "whisper-base",
            Self::TinyAsr => "tinyasr",
            Self::Windows => "",
        }
    }

    pub(super) fn files(self) -> &'static [ModelFile] {
        match self {
            Self::Parakeet => &PARAKEET,
            Self::WhisperSmall => &WHISPER_SMALL,
            Self::WhisperBase => &WHISPER_BASE,
            Self::TinyAsr => super::tinyasr_files::files(&tiny_language()),
            Self::Windows => &[],
        }
    }

    pub fn dir(self) -> PathBuf {
        models_dir().join(self.folder())
    }

    /// Bytes to download, without the voice detector that all of them share.
    pub fn size(self) -> u64 {
        self.files().iter().map(|f| f.bytes).sum()
    }

    pub fn installed(self) -> bool {
        // A file only gets its final name once it is complete and checked.
        self.files()
            .iter()
            .all(|f| std::fs::metadata(self.dir().join(f.name)).is_ok_and(|m| m.len() == f.bytes))
    }

    pub fn remove(self) -> Result<(), String> {
        // Every language pack goes, not only the one of the language chosen now.
        if self == Self::TinyAsr {
            return match std::fs::remove_dir_all(self.dir()) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    Err(format!("{} could not be deleted: {e}", self.label()))
                }
                _ => Ok(()),
            };
        }
        for f in self.files() {
            for name in [f.name.to_owned(), format!("{}.part", f.name)] {
                match std::fs::remove_file(self.dir().join(name)) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        return Err(format!("{} could not be deleted: {e}", self.label()));
                    }
                    _ => {}
                }
            }
        }
        // Only goes when nothing else is in it.
        let _ = std::fs::remove_dir(self.dir());
        Ok(())
    }
}

/// A download that is running or has just ended.
pub struct Download {
    pub model: SpeechModel,
    pub total: u64,
    done: AtomicU64,
    stop: AtomicBool,
    result: Mutex<Option<Result<(), String>>>,
}

impl Download {
    pub fn start(model: SpeechModel, wake: impl Fn() + Send + 'static) -> Arc<Self> {
        let me = Arc::new(Self {
            model,
            total: model.size() + VAD.bytes,
            done: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            result: Mutex::new(None),
        });
        let job = Arc::clone(&me);
        std::thread::spawn(move || {
            let result = job.run(&wake);
            if let Ok(mut slot) = job.result.lock() {
                *slot = Some(result);
            }
            wake();
        });
        me
    }

    pub fn share(&self) -> f32 {
        self.done.load(Ordering::Relaxed) as f32 / self.total.max(1) as f32
    }

    pub fn received(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// `None` while it is still running.
    pub fn result(&self) -> Option<Result<(), String>> {
        self.result.lock().ok().and_then(|r| r.clone())
    }

    fn run(&self, wake: &dyn Fn()) -> Result<(), String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(std::time::Duration::from_secs(20)))
            .timeout_recv_response(Some(std::time::Duration::from_secs(30)))
            .build()
            .into();
        let jobs = std::iter::once((models_dir(), &VAD))
            .chain(self.model.files().iter().map(|f| (self.model.dir(), f)));
        let mut before = 0;
        for (dir, file) in jobs {
            std::fs::create_dir_all(&dir).map_err(|e| format!("No room for the model: {e}"))?;
            self.fetch(&agent, &dir, file, before, wake)?;
            before += file.bytes;
            self.done.store(before, Ordering::Relaxed);
        }
        Ok(())
    }

    fn fetch(
        &self,
        agent: &ureq::Agent,
        dir: &std::path::Path,
        file: &ModelFile,
        before: u64,
        wake: &dyn Fn(),
    ) -> Result<(), String> {
        let dest = dir.join(file.name);
        if std::fs::metadata(&dest).is_ok_and(|m| m.len() == file.bytes) {
            return Ok(());
        }
        let part = dir.join(format!("{}.part", file.name));
        let mut last = String::new();
        // A line that drops now and then should not end a download of 600 MB.
        for attempt in 0..5 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_secs(1 << attempt));
            }
            if self.stop.load(Ordering::Relaxed) {
                return Err("Download stopped".into());
            }
            match self.receive(agent, file, &part, before, wake) {
                Ok(()) => {}
                Err(e) => {
                    last = e;
                    continue;
                }
            }
            if self.stop.load(Ordering::Relaxed) {
                return Err("Download stopped".into());
            }
            let have = std::fs::metadata(&part).map_or(0, |m| m.len());
            if have < file.bytes {
                last = "the connection ended early".into();
                continue;
            }
            if have == file.bytes && sha256(&part).is_ok_and(|s| s == file.sha256) {
                return std::fs::rename(&part, &dest)
                    .map_err(|e| format!("The model could not be saved: {e}"));
            }
            last = "the file arrived damaged".into();
            let _ = std::fs::remove_file(&part);
        }
        Err(format!("The model could not be downloaded: {last}"))
    }

    fn receive(
        &self,
        agent: &ureq::Agent,
        file: &ModelFile,
        part: &std::path::Path,
        before: u64,
        wake: &dyn Fn(),
    ) -> Result<(), String> {
        let have = std::fs::metadata(part).map_or(0, |m| m.len());
        if have >= file.bytes {
            return Ok(());
        }
        let mut request = agent.get(file.url);
        if have > 0 {
            request = request.header("Range", format!("bytes={have}-"));
        }
        let mut answer = request.call().map_err(|e| e.to_string())?;
        let resumed = answer.status().as_u16() == 206;
        let mut out = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(part)
            .map_err(|e| e.to_string())?;
        let mut got = if resumed { have } else { 0 };
        // More than announced is never taken.
        let mut body = answer
            .body_mut()
            .as_reader()
            .take(file.bytes.saturating_sub(got) + 1);
        let mut buf = vec![0u8; 256 * 1024];
        let mut shown = std::time::Instant::now();
        while !self.stop.load(Ordering::Relaxed) {
            let n = body.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            got += n as u64;
            self.done.store(before + got, Ordering::Relaxed);
            if shown.elapsed().as_millis() > 100 {
                shown = std::time::Instant::now();
                wake();
            }
        }
        out.sync_all().map_err(|e| e.to_string())
    }
}

fn sha256(path: &std::path::Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_is_pinned() {
        for m in SpeechModel::ALL {
            for f in m.files() {
                assert!(f.bytes > 0 && f.sha256.len() == 64 && f.url.starts_with("https://"));
            }
        }
        assert!(SpeechModel::Windows.installed());
        assert_eq!(SpeechModel::Parakeet.size() / 1_000_000, 660);
    }

    /// Needs the network: `cargo test -- --ignored the_smallest`.
    #[test]
    #[ignore = "downloads 80 MB"]
    fn the_smallest_model_downloads_resumes_and_is_checked() {
        assert!(std::env::var_os("NOTESYS_STT_MODEL_DIR").is_some());
        let dir = SpeechModel::WhisperBase.dir();
        std::fs::create_dir_all(&dir).unwrap();
        // A start that is wrong must not survive the check.
        std::fs::write(dir.join("tokenizer.json.part"), b"not the file").unwrap();
        let d = Download::start(SpeechModel::WhisperBase, || {});
        while d.result().is_none() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert_eq!(d.result(), Some(Ok(())));
        assert!(SpeechModel::WhisperBase.installed() && vad_path().is_some());
        assert!((d.share() - 1.0).abs() < 1e-6);
        SpeechModel::WhisperBase.remove().unwrap();
        assert!(!SpeechModel::WhisperBase.installed() && !dir.exists());
    }
}
