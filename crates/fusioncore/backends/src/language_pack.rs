//! PaddleOCR single-script recognition models (`languages/<name>/rec.onnx` + `dict.txt`).
use std::sync::Arc;

use fusion_ocr_core::{ImageBuffer, Result, SourceEngine};

use crate::ctc::CtcCharset;
use crate::script_engine::{Script, ScriptEngine};
use crate::{CharSpan, OnnxSession, PpOcrV6SmallBackend, RecognitionOutput};

/// A PP-OCR recognizer for scripts missing from the main model. What it can read is taken from
/// its dictionary, so any pack works without a registry of names.
pub struct PpOcrLanguagePack {
    backend: PpOcrV6SmallBackend,
    scripts: Vec<Script>,
}

impl PpOcrLanguagePack {
    pub fn new(rec: Arc<dyn OnnxSession>, charset: CtcCharset) -> Self {
        let scripts = Script::NEEDS_FALLBACK
            .into_iter()
            .filter(|&s| {
                let n = charset
                    .tokens()
                    .iter()
                    .filter(|t| t.chars().next().and_then(Script::of_char) == Some(s))
                    .count();
                // Every Paddle dictionary lists the bare Greek alphabet for formulas; only one
                // with accented vowels can read Greek text.
                n >= 20 && (s != Script::Greek || charset.tokens().iter().any(|t| t == "ά"))
            })
            .collect();
        Self {
            backend: PpOcrV6SmallBackend::new(Vec::new()).with_rec_session(rec, charset),
            scripts,
        }
    }

    pub fn scripts(&self) -> &[Script] {
        &self.scripts
    }
}

impl ScriptEngine for PpOcrLanguagePack {
    fn source(&self) -> SourceEngine {
        SourceEngine::PpOcrLanguagePack
    }

    fn supports(&self, script: Script) -> bool {
        self.scripts.contains(&script)
    }

    fn release(&self) {
        self.backend.release();
    }

    fn recognize_lines(
        &self,
        crops: &[&ImageBuffer],
        script: Script,
    ) -> Result<Vec<RecognitionOutput>> {
        let (mut outs, _) = self.backend.recognize_batch(crops, "")?;
        if script.is_rtl() {
            for o in &mut outs {
                o.chars = visual_to_logical(std::mem::take(&mut o.chars));
                o.text = o.chars.iter().map(|c| c.text.as_str()).collect();
            }
        }
        Ok(outs)
    }
}

/// CTC reads left to right. Reverse right-to-left text into reading order, keeping embedded
/// numbers and Latin words as they are.
fn visual_to_logical(chars: Vec<CharSpan>) -> Vec<CharSpan> {
    let ltr = |c: &CharSpan| {
        c.text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ":*./%+-".contains(c))
    };
    let mut out: Vec<CharSpan> = Vec::with_capacity(chars.len());
    let mut run_start = None;
    for c in chars.into_iter().rev() {
        if ltr(&c) {
            run_start.get_or_insert(out.len());
        } else if let Some(s) = run_start.take() {
            out[s..].reverse();
        }
        out.push(c);
    }
    if let Some(s) = run_start {
        out[s..].reverse();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoRun;
    impl OnnxSession for NoRun {
        fn model_id(&self) -> &str {
            "none"
        }
        fn run(&self, _: &[f32], _: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
            Ok((Vec::new(), Vec::new()))
        }
    }

    #[test]
    fn formula_letters_do_not_make_a_greek_pack() {
        let bare: Vec<String> = ('α'..='ω').map(String::from).collect();
        let pack =
            |t: Vec<String>| PpOcrLanguagePack::new(Arc::new(NoRun), CtcCharset::from_tokens(t));
        assert!(pack(bare.clone()).scripts().is_empty());
        let full: Vec<String> = bare.into_iter().chain(["ά".into()]).collect();
        assert_eq!(pack(full).scripts(), [Script::Greek]);
    }

    #[test]
    fn rtl_reordering_keeps_numbers() {
        // Visual "25 בא" is logical "אב 25".
        let v: Vec<CharSpan> = "25 בא"
            .chars()
            .map(|c| CharSpan {
                text: c.into(),
                confidence: 1.0,
                u0: 0.0,
                u1: 0.0,
            })
            .collect();
        let s: String = visual_to_logical(v)
            .iter()
            .map(|c| c.text.as_str())
            .collect();
        assert_eq!(s, "אב 25");
    }
}
