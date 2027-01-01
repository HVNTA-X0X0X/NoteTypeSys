//! TinyASR (Apache-2.0, its source in `vendor/tinyasr`), run inside the app.

use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Mutex;

use super::{Heard, Mark, SttBackend, SttCancelToken, SttConfig, SttError};

/// What earlier versions downloaded: TinyASR as a program of its own, with its licence.
const LEFT_OVER: [&str; 4] = [
    "notesys-tinyasr.exe",
    "notesys-tinyasr.exe.part",
    "LICENSE-GPL-3.0.txt",
    "LICENSE-GPL-3.0.txt.part",
];

pub struct TinyAsr {
    engine: Mutex<Engine>,
}

struct Engine {
    models: ::tinyasr::Models,
    lid: ::tinyasr::lid::Model,
}

fn failed(why: impl std::fmt::Display) -> SttError {
    SttError::Backend(format!("TinyASR: {why}"))
}

/// A fault inside the engine ends this piece of dictation, not the app.
fn guarded<T>(run: impl FnOnce() -> Result<T, SttError>) -> Result<T, SttError> {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err(failed("the engine stopped")))
}

fn unzipped(path: &Path) -> Result<Vec<u8>, SttError> {
    let file = std::fs::File::open(path).map_err(failed)?;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(file)
        .take(1 << 30)
        .read_to_end(&mut out)
        .map_err(failed)?;
    Ok(out)
}

impl TinyAsr {
    /// `files` are the names of the pack, the language finder and the voice detector in `dir`.
    pub fn load(dir: &Path, files: [&str; 3]) -> Result<Self, SttError> {
        for name in LEFT_OVER {
            // Not there on a new install, and no harm if it cannot go.
            let _ = std::fs::remove_file(dir.join(name));
        }
        let [pack, lid, vad] = files.map(|f| dir.join(f));
        guarded(|| {
            let (asr, vad) = (unzipped(&pack)?, unzipped(&vad)?);
            let mut models = ::tinyasr::Models::load(::tinyasr::Files {
                asr: &asr,
                vad: &vad,
            })
            .map_err(failed)?;
            let mut lid = ::tinyasr::lid::Model::from_bytes(&unzipped(&lid)?).map_err(failed)?;
            lid.set_vad(&vad).map_err(failed)?;
            let threads = super::worker_threads();
            models.set_threads(threads);
            lid.set_threads(threads);
            Ok(Self {
                engine: Mutex::new(Engine { models, lid }),
            })
        })
    }
}

impl Engine {
    fn write_down(&self, wanted: &str, pcm: &[f32]) -> Result<Heard, SttError> {
        let known = self.models.langs();
        let lang = chosen(&known, wanted)
            .or_else(|| self.lid.detect(pcm, &known).map(|(l, _)| l))
            .or_else(|| known.first().map(|l| (*l).to_owned()))
            .ok_or_else(|| failed("the model names no language"))?;
        let mut t = ::tinyasr::Transcription::new(&self.models, &lang, ::tinyasr::DEFAULT_BEAM)
            .map_err(failed)?;
        t.push(pcm);
        t.finish();
        let language = t.lang().to_owned();
        Ok(heard(&language, (&mut t).flatten()))
    }
}

/// The language to recognise in, unless it has to be found out from the sound. "no" and "sr" come
/// in variants; a code the pack does not have is not forced on it.
fn chosen(known: &[&str], wanted: &str) -> Option<String> {
    let has = |l: &str| known.iter().any(|k| k.split(['-', '_']).next() == Some(l));
    match known {
        _ if !wanted.is_empty() && has(wanted) => Some(wanted.to_owned()),
        [only] => Some((*only).to_owned()),
        _ => None,
    }
}

/// The words of the engine as marks. A word that begins a new one starts with a space.
fn heard(language: &str, words: impl Iterator<Item = ::tinyasr::Word>) -> Heard {
    let ms = |s: f32| (s.max(0.0) * 1000.0) as u64;
    let marks: Vec<Mark> = words
        .map(|w| {
            let space = if w.join { "" } else { " " };
            Mark {
                start_ms: ms(w.start),
                end_ms: ms(w.end),
                text: format!("{space}{}", w.text.replace(['\t', '\n'], " ")),
            }
        })
        .collect();
    Heard {
        text: marks.iter().map(|m| m.text.as_str()).collect(),
        language: language
            .split(['-', '_'])
            .next()
            .filter(|l| !l.is_empty())
            .map(str::to_owned),
        marks,
    }
}

impl SttBackend for TinyAsr {
    fn name(&self) -> &str {
        "TinyASR"
    }

    fn transcribe(
        &self,
        pcm_16k: &[f32],
        cfg: &SttConfig,
        cancel: &SttCancelToken,
    ) -> Result<Heard, SttError> {
        if cancel.is_cancelled() {
            return Err(SttError::Cancelled);
        }
        let engine = self.engine.lock().unwrap_or_else(|e| e.into_inner());
        guarded(|| engine.write_down(&cfg.language, pcm_16k))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_become_marks_with_times() {
        let word = |text: &str, start, join| ::tinyasr::Word {
            text: text.to_owned(),
            start,
            end: start + 0.5,
            join,
        };
        let h = heard(
            "de-CH",
            [word("Guten", 0.0, false), word("Morgen.", 0.4, false)].into_iter(),
        );
        assert_eq!((h.text.as_str(), h.marks.len()), (" Guten Morgen.", 2));
        assert_eq!(h.language.as_deref(), Some("de"));
        assert_eq!(h.marks[1].end_ms, 900);
        assert_eq!(heard("zh", [word("你", 0.0, true)].into_iter()).text, "你");
    }

    #[test]
    fn a_language_the_pack_lacks_is_not_forced() {
        assert_eq!(chosen(&["en", "no-Bokmål"], "no").as_deref(), Some("no"));
        assert_eq!(chosen(&["en", "ru"], "de"), None);
        assert_eq!(chosen(&["fa"], "").as_deref(), Some("fa"));
    }

    #[test]
    fn a_fault_or_a_missing_file_is_an_error() {
        assert!(guarded::<()>(|| panic!("inside")).is_err());
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join(LEFT_OVER[0]);
        std::fs::write(&old, b"old").unwrap();
        assert!(TinyAsr::load(dir.path(), ["a", "b", "c"]).is_err());
        assert!(!old.exists());
    }

    /// With real models: put `en-es-it-pt.tzf.gz`, `tinylid.bin.gz` and `silero_vad.onnx.gz` in a
    /// folder and name it in `NOTESYS_TINYASR_DIR`.
    #[test]
    #[ignore = "needs the models"]
    fn real_models_load_and_hear_silence() {
        let dir = std::path::PathBuf::from(std::env::var_os("NOTESYS_TINYASR_DIR").unwrap());
        let asr = TinyAsr::load(
            &dir,
            ["en-es-it-pt.tzf.gz", "tinylid.bin.gz", "silero_vad.onnx.gz"],
        )
        .unwrap();
        for lang in ["", "en"] {
            let cfg = SttConfig {
                language: lang.into(),
                likely_language: "en".into(),
                custom_words: Vec::new(),
                remove_fillers: false,
                microphone: None,
            };
            let h = asr
                .transcribe(&vec![0.0; 32_000], &cfg, &SttCancelToken::default())
                .unwrap();
            assert!(h.text.trim().is_empty(), "{}", h.text);
        }
    }
}
