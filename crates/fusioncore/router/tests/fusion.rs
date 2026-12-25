//! Whole-pipeline behaviour with scripted engines, so it runs without models or Tesseract.
use std::sync::{Arc, Mutex};

use fusion_ocr_backends::{
    CharSpan, CtcCharset, OnnxSession, PpOcrV6SmallBackend, RecognitionOutput, Script, ScriptEngine,
};
use fusion_ocr_core::{ImageBuffer, OcrConfig, PixelFormat, Result, SourceEngine, TextRecognizer};
use fusion_ocr_router::FusionOcrEngine;

/// Marks every dark pixel as text.
struct Det;
impl OnnxSession for Det {
    fn model_id(&self) -> &str {
        "det"
    }
    fn run(&self, x: &[f32], s: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
        let (h, w) = (s[2], s[3]);
        let map = x[..h * w]
            .iter()
            .map(|&v| if v < 0.0 { 0.95 } else { 0.0 })
            .collect();
        Ok((map, vec![1, 1, h, w]))
    }
}

/// Reads any line as `ok` with the configured confidence, repeated to fill the line.
struct Rec(f32, usize);
impl OnnxSession for Rec {
    fn model_id(&self) -> &str {
        "rec"
    }
    fn run(&self, _: &[f32], s: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
        let t = self.1 * 2;
        let row: Vec<f32> = (0..t)
            .flat_map(|i| {
                let c = 1 + i % 2;
                (0..3).map(move |k| (k == c) as u8 as f32)
            })
            .map(|v| {
                if v > 0.0 {
                    self.0
                } else {
                    (1.0 - self.0) / 2.0
                }
            })
            .collect();
        Ok((row.repeat(s[0]), vec![s[0], t, 3]))
    }
}

struct FakeScript(Script, &'static str, f32, Mutex<usize>);
impl ScriptEngine for FakeScript {
    fn source(&self) -> SourceEngine {
        SourceEngine::Tesseract
    }
    fn supports(&self, s: Script) -> bool {
        s == self.0
    }
    fn recognize_lines(&self, crops: &[&ImageBuffer], _: Script) -> Result<Vec<RecognitionOutput>> {
        *self.3.lock().unwrap() += crops.len();
        let span = CharSpan {
            text: self.1.into(),
            confidence: self.2,
            u0: 0.0,
            u1: 1.0,
        };
        let out = RecognitionOutput {
            text: self.1.into(),
            confidence: self.2,
            latex: None,
            chars: vec![span],
        };
        Ok(vec![out; crops.len()])
    }
}

fn page() -> ImageBuffer {
    let (w, h) = (640usize, 320usize);
    let mut d = vec![255u8; w * h];
    for top in [64, 160, 256] {
        for y in top..top + 16 {
            d[y * w + 40..y * w + 600].fill(0);
        }
    }
    ImageBuffer::new(w as u32, h as u32, PixelFormat::Gray8, d).unwrap()
}

fn engine(confidence: f32, chars: usize) -> FusionOcrEngine {
    let cfg = OcrConfig {
        enable_tesseract: false,
        vlm_endpoint: None,
        ..OcrConfig::default()
    };
    FusionOcrEngine::new(cfg).with_ppocr(PpOcrV6SmallBackend::new(vec![]).with_sessions(
        Arc::new(Det),
        Arc::new(Rec(confidence, chars)),
        CtcCharset::from_tokens(vec!["o".into(), "k".into()]),
    ))
}

#[test]
fn unreadable_lines_go_to_the_best_fitting_script() {
    let ru = Arc::new(FakeScript(
        Script::Cyrillic,
        "Глава третья о погоде",
        0.95,
        Mutex::new(0),
    ));
    let th = Arc::new(FakeScript(
        Script::Thai,
        "ท6บ 1ก๓2 ล9ห ก1ข2ม",
        0.96,
        Mutex::new(0),
    ));
    let mut e = engine(0.99, 1); // Two characters for a line 20 heights long.
    e.add_script_engine(th);
    e.add_script_engine(ru);
    let res = e.recognize_sync(&page()).unwrap();
    assert_eq!(res.lines.len(), 3);
    assert!(
        res.lines.iter().all(|l| l.text.starts_with("Глава")),
        "{:?}",
        res.full_text()
    );
    assert_eq!(res.telemetry.lines_script_fallback, 3);
    assert_eq!(res.lines[0].source_engine, SourceEngine::Tesseract);
}

#[test]
fn confident_lines_are_read_once_and_never_reach_other_engines() {
    let ru = Arc::new(FakeScript(Script::Cyrillic, "Глава", 1.0, Mutex::new(0)));
    let mut e = engine(0.99, 20);
    e.add_script_engine(ru.clone());
    let res = e.recognize_sync(&page()).unwrap();
    // Lines this long are read one by one to save memory.
    assert_eq!(
        (res.telemetry.lines_ppocr, res.telemetry.rec_batches),
        (3, 3)
    );
    assert_eq!(*ru.3.lock().unwrap(), 0);
    let again = e.recognize_sync(&page()).unwrap();
    assert_eq!(
        (again.telemetry.cache_hits, again.telemetry.rec_batches),
        (3, 0)
    );
}

#[test]
fn boxes_are_reported_in_input_coordinates() {
    let cfg = OcrConfig {
        max_image_dimension: 320,
        enable_tesseract: false,
        vlm_endpoint: None,
        ..OcrConfig::default()
    };
    let mut e =
        FusionOcrEngine::new(cfg).with_ppocr(PpOcrV6SmallBackend::new(vec![]).with_sessions(
            Arc::new(Det),
            Arc::new(Rec(0.99, 20)),
            CtcCharset::from_tokens(vec!["o".into(), "k".into()]),
        ));
    let res = e.recognize_sync(&page()).unwrap();
    let r = res.lines[1].rect;
    assert!(
        r.x < 45.0 && r.right() > 595.0 && r.y < 162.0 && r.bottom() > 174.0,
        "{r:?}"
    );
    assert!(r.y > 120.0 && r.bottom() < 220.0, "{r:?}");
}

#[test]
fn odd_images_do_not_panic() {
    for (w, h) in [
        (1u32, 1u32),
        (1, 500),
        (500, 1),
        (3, 3),
        (31, 33),
        (2000, 7),
    ] {
        for v in [0u8, 128, 255] {
            let img =
                ImageBuffer::new(w, h, PixelFormat::Gray8, vec![v; (w * h) as usize]).unwrap();
            let mut e = engine(0.5, 3);
            e.recognize_sync(&img)
                .unwrap_or_else(|err| panic!("{w}x{h} value {v}: {err}"));
            let mut bare = FusionOcrEngine::new(OcrConfig::default());
            assert!(matches!(
                bare.recognize_sync(&img),
                Err(fusion_ocr_core::OcrError::NotReady(_))
            ));
        }
    }
}

#[test]
fn low_confidence_and_disagreeing_lines_are_flagged_doubtful() {
    let ru = Arc::new(FakeScript(
        Script::Cyrillic,
        "Глава третья о погоде",
        0.72,
        Mutex::new(0),
    ));
    let mut e = engine(0.99, 1);
    e.add_script_engine(ru);
    let res = e.recognize_sync(&page()).unwrap();
    assert!(!res.lines.is_empty());
    assert!(
        res.lines.iter().all(|l| l.doubtful),
        "expected doubtful lines: {:?}",
        res.lines
    );

    let mut clean = engine(0.99, 20);
    let ok = clean.recognize_sync(&page()).unwrap();
    assert!(!ok.lines.is_empty());
    assert!(
        ok.lines.iter().all(|l| !l.doubtful),
        "expected confident lines: {:?}",
        ok.lines
    );
}

#[test]
fn very_low_confidence_noise_lines_are_dropped() {
    let mut noisy = engine(0.25, 1);
    let res = noisy.recognize_sync(&page()).unwrap();
    assert!(
        res.lines.is_empty(),
        "expected noise dropped, got {:?}",
        res.lines
    );

    let mut real = engine(0.99, 20);
    let ok = real.recognize_sync(&page()).unwrap();
    assert_eq!(ok.lines.len(), 3);
}
