//! The app's side of FusionCore.

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use fusion_ocr_core::{
    CancellationToken, ImageBuffer, OcrConfig, OcrError, OcrProfile, PixelFormat, RecognizedLine,
};
use fusion_ocr_document::{PageId, Stroke, StrokePoint};
use fusion_ocr_router::{FusionOcrEngine, InkKind};
use image::{DynamicImage, GenericImageView};

use super::{
    OcrBackend, OcrPageOutput, OcrServiceError, Pack, Reading, dedup_overlapping_spans, folder,
    has_visible_ink_or_text, is_plausible_ocr_line, sanitize_ocr_line, windows_ocr,
};
use crate::model::ink::{Aabb, OcrSpan, ShapeKind, VectorShape};

/// What an engine was made for. Another one needs another engine.
#[derive(PartialEq, Clone)]
struct Setup {
    tags: Vec<String>,
    budget_mb: usize,
    fast: bool,
    /// Which models there were, so that a download counts at once.
    packs: [bool; Pack::ALL.len()],
}

struct Loaded {
    engine: FusionOcrEngine,
    setup: Setup,
    words: String,
    used: Instant,
}

/// The one engine of the app. Pages, selections and formulas take turns.
#[derive(Default)]
pub struct FusionCore {
    loaded: Mutex<Option<Loaded>>,
}

pub fn shared() -> Arc<FusionCore> {
    static ONE: OnceLock<Arc<FusionCore>> = OnceLock::new();
    Arc::clone(ONE.get_or_init(Arc::default))
}

impl FusionCore {
    /// Runs `task` on an engine that is right for `how`.
    fn with<R>(
        &self,
        dir: &Path,
        how: &Reading,
        task: impl FnOnce(&mut FusionOcrEngine) -> Result<R, OcrError>,
    ) -> Result<R, OcrServiceError> {
        let setup = Setup {
            tags: tags(&how.language),
            budget_mb: how.budget_mb,
            fast: how.fast,
            packs: Pack::ALL.map(|p| p.is_there(dir)),
        };
        let mut slot = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_none_or(|l| l.setup != setup) {
            // The old one goes first: two at once would need twice the memory.
            *slot = None;
            let mut config = OcrConfig {
                profile: if how.fast {
                    OcrProfile::FastNote
                } else {
                    OcrProfile::BalancedNote
                },
                language_hints: setup.tags.clone(),
                memory_budget_mb: how.budget_mb,
                ..OcrConfig::default()
            };
            if let Ok(server) = std::env::var("NOTESYS_VLM_ENDPOINT")
                && !server.trim().is_empty()
            {
                config.vlm_endpoint = Some(server);
            }
            let engine = FusionOcrEngine::load_from_dir(dir, config)?;
            *slot = Some(Loaded {
                engine,
                setup,
                words: String::new(),
                used: Instant::now(),
            });
        }
        let Some(loaded) = slot.as_mut() else {
            return Err(OcrServiceError::WorkerDisconnected);
        };
        if !how.words.is_empty() && loaded.words != how.words {
            loaded.engine.learn_vocabulary(&how.words);
            loaded.words.clone_from(&how.words);
        }
        let result = task(&mut loaded.engine);
        loaded.used = Instant::now();
        result.map_err(|e| match e {
            OcrError::Canceled => OcrServiceError::Cancelled,
            e => OcrServiceError::Core(e),
        })
    }

    pub(super) fn read_page(
        &self,
        dir: &Path,
        image: &DynamicImage,
        page_size_mm: (f32, f32),
        how: &Reading,
        cancel: &CancellationToken,
    ) -> Result<OcrPageOutput, OcrServiceError> {
        let started = Instant::now();
        let (w, h) = image.dimensions();
        if w == 0 || h == 0 {
            return Err(OcrServiceError::EmptyInput);
        }
        cancel.check().map_err(|_| OcrServiceError::Cancelled)?;
        let done = |spans, markdown, backend: &str| OcrPageOutput {
            spans,
            markdown,
            backend: backend.to_owned(),
            total_ms: started.elapsed().as_secs_f64() * 1000.0,
        };
        if !has_visible_ink_or_text(image) {
            return Ok(done(Vec::new(), String::new(), "Empty page"));
        }
        let (sx, sy) = (page_size_mm.0 / w as f32, page_size_mm.1 / h as f32);
        let span = |text: &str, [x0, y0, x1, y1]: [f32; 4], confidence| {
            let text = sanitize_ocr_line(text);
            let (min_x, min_y) = (
                (x0 * sx).clamp(0.0, page_size_mm.0),
                (y0 * sy).clamp(0.0, page_size_mm.1),
            );
            let bounds = Aabb {
                min_x,
                min_y,
                max_x: (x1 * sx).clamp(min_x, page_size_mm.0),
                max_y: (y1 * sy).clamp(min_y, page_size_mm.1),
            };
            (!text.is_empty()).then_some(OcrSpan {
                text,
                bounds,
                confidence,
            })
        };
        if !Pack::Print.is_there(dir) {
            let tag = tags(&how.language).swap_remove(0);
            let lines =
                windows_ocr::read(image, &tag).map_err(|e| OcrServiceError::MissingModels {
                    model_dir: dir.to_owned(),
                    hint: format!("download them in Settings > Text recognition; {e}"),
                })?;
            let text: Vec<_> = lines.iter().map(|l| l.text.as_str()).collect();
            // Windows does not say what it doubts, and sees text in pictures.
            let lines = lines
                .iter()
                .filter(|l| is_plausible_ocr_line(&l.text, 0.89));
            let spans = lines.filter_map(|l| span(&l.text, l.area, 0.89)).collect();
            return Ok(done(spans, text.join("\n"), "Windows"));
        }
        let picture = buffer(image)?;
        let page = self.with(dir, how, |engine| {
            engine.recognize_to_document_page(&picture, PageId(0), 0, cancel)
        })?;
        let mut spans: Vec<OcrSpan> = Vec::new();
        for element in &page.elements {
            use fusion_ocr_document::ElementContent as Content;
            let area = |r: fusion_ocr_core::Rect| [r.x, r.y, r.right(), r.bottom()];
            // What the engine doubts can still be found, but counts as doubtful.
            let sure = element.confidence.unwrap_or(0.9);
            let sure = if element.doubtful {
                sure.min(0.5)
            } else {
                sure.max(0.7)
            };
            match &element.content {
                Content::Text(line) => spans.extend(span(line, area(element.bounds), sure)),
                Content::Math(math) => spans.extend(span(&math.latex, area(element.bounds), sure)),
                Content::Table(table) => {
                    spans.extend(
                        table
                            .cells
                            .iter()
                            .filter_map(|c| span(&c.text, area(c.bounds), sure)),
                    );
                }
                _ => {}
            }
        }
        dedup_overlapping_spans(&mut spans);
        Ok(done(spans, page.to_markdown(), "FusionCore"))
    }
}

impl OcrBackend for FusionCore {
    fn recognize_page(
        &self,
        image: &DynamicImage,
        page_size_mm: (f32, f32),
        how: &Reading,
        cancel: &CancellationToken,
    ) -> Result<OcrPageOutput, OcrServiceError> {
        self.read_page(&folder(), image, page_size_mm, how, cancel)
    }

    fn unload_if_idle(&self, max_idle: Duration) -> bool {
        // Busy is not idle.
        let Ok(mut slot) = self.loaded.try_lock() else {
            return false;
        };
        let idle = slot.as_ref().is_some_and(|l| l.used.elapsed() >= max_idle);
        if idle {
            *slot = None;
        }
        idle
    }

    fn unload(&self) {
        *self.loaded.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn buffer(image: &DynamicImage) -> Result<ImageBuffer, OcrServiceError> {
    let (w, h) = image.dimensions();
    Ok(ImageBuffer::new(
        w,
        h,
        PixelFormat::Rgb8,
        image.to_rgb8().into_raw(),
    )?)
}

/// The language tags for a name in the settings, best first.
fn tags(language: &str) -> Vec<String> {
    const TAGS: [(&str, &str); 38] = [
        ("English (UK)", "en-GB"),
        ("Deutsch", "de-DE"),
        ("Fran", "fr-FR"),
        ("Espa", "es-ES"),
        ("Italiano", "it-IT"),
        ("Português (B", "pt-BR"),
        ("Português", "pt-PT"),
        ("Nederlands", "nl-NL"),
        ("Polski", "pl-PL"),
        ("Svenska", "sv-SE"),
        ("Dansk", "da-DK"),
        ("Suomi", "fi-FI"),
        ("Norsk", "nb-NO"),
        ("Čeština", "cs-CZ"),
        ("Română", "ro-RO"),
        ("Magyar", "hu-HU"),
        ("Türkçe", "tr-TR"),
        ("Tiếng", "vi-VN"),
        ("Bahasa", "id-ID"),
        ("Català", "ca-ES"),
        ("Hrvatski", "hr-HR"),
        ("中文", "zh-Hans-CN"),
        ("日本語", "ja-JP"),
        ("한국어", "ko-KR"),
        ("Русский", "ru-RU"),
        ("Українська", "uk-UA"),
        ("Български", "bg-BG"),
        ("Српски", "sr-Cyrl-RS"),
        ("Ελληνικά", "el-GR"),
        ("العربية", "ar-SA"),
        ("فارسی", "fa-IR"),
        ("اردو", "ur-PK"),
        ("हिन्दी", "hi-IN"),
        ("मराठी", "mr-IN"),
        ("नेपाली", "ne-NP"),
        ("தமிழ்", "ta-IN"),
        ("తెలుగు", "te-IN"),
        ("ไทย", "th-TH"),
    ];
    let own = TAGS
        .iter()
        .find(|(name, _)| language.starts_with(name))
        .map(|t| t.1);
    let own = own.or(language.starts_with("संस्कृत").then_some("sa-IN"));
    match own {
        Some("en-GB") => vec!["en-GB".into()],
        // Notes in any language have English words in them.
        Some(tag) => vec![tag.into(), "en-US".into()],
        None => vec!["en-US".into()],
    }
}

fn plain(language: &str) -> Reading {
    Reading {
        language: language.into(),
        budget_mb: 560,
        fast: false,
        words: String::new(),
    }
}

/// Handwritten strokes and straight lines as LaTeX. `None` when nothing could be read.
pub fn recognize_handwritten_math_strokes(
    strokes: &[crate::model::ink::Stroke],
    shapes: &[VectorShape],
) -> Option<String> {
    read_formula(&folder(), strokes, shapes)
}

fn read_formula(
    dir: &Path,
    strokes: &[crate::model::ink::Stroke],
    shapes: &[VectorShape],
) -> Option<String> {
    if !Pack::Print.is_there(dir) || !Pack::Formulas.is_there(dir) {
        return None;
    }
    let written = strokes
        .iter()
        .filter(|s| !s.tool.is_highlighter())
        .map(|s| s.samples.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>());
    // Fraction bars and the like may have been straightened.
    let ruled = shapes
        .iter()
        .filter(|s| {
            use ShapeKind::{Arrow, DoubleArrow, Line, Polyline};
            matches!(s.kind, Line | Arrow | DoubleArrow | Polyline)
        })
        .map(|s| s.points.iter().map(|p| (p.0, p.1)).collect());
    let point = |(x, y)| StrokePoint {
        x,
        y,
        timestamp_ms: 0,
        pressure: 1.0,
    };
    let ink: Vec<Stroke> = written
        .chain(ruled)
        .filter(|points| !points.is_empty())
        .zip(1..)
        .map(|(points, id)| Stroke {
            id,
            points: points.into_iter().map(point).collect(),
        })
        .collect();
    if ink.is_empty() {
        return None;
    }
    let read = shared().with(dir, &plain(""), |engine| {
        engine.recognize_strokes(&ink, InkKind::Formula, &CancellationToken::new())
    });
    latex(read.ok()?.lines.into_iter().next()?.line)
}

fn latex(line: RecognizedLine) -> Option<String> {
    let text = line.latex.unwrap_or(line.text).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// Reads a picture of selected ink, as text or as one formula.
pub fn recognize_selection_crop(
    png_bytes: &[u8],
    language: &str,
    math_mode: bool,
) -> Result<String, String> {
    let image = image::load_from_memory(png_bytes).map_err(|e| format!("Decode crop PNG: {e}"))?;
    let (w, h) = image.dimensions();
    let dir = folder();
    let how = plain(language);
    if math_mode && Pack::Print.is_there(&dir) && Pack::Formulas.is_there(&dir) {
        let picture = buffer(&image).map_err(|e| e.to_string())?;
        let read = shared().with(&dir, &how, |engine| engine.recognize_formula(&picture));
        if let Some(text) = read.ok().flatten().and_then(latex) {
            return Ok(text);
        }
    }
    let size = (w as f32 * 0.25, h as f32 * 0.25);
    let page = shared()
        .read_page(&dir, &image, size, &how, &CancellationToken::new())
        .map_err(|e| e.to_string())?;
    let text = page.markdown.trim();
    if text.is_empty() {
        return Err("Nothing could be read in the selection".to_owned());
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_have_tags() {
        assert_eq!(tags("Auto Detect"), ["en-US"]);
        assert_eq!(tags("English (UK)"), ["en-GB"]);
        assert_eq!(tags("Português (Brasil)"), ["pt-BR", "en-US"]);
        assert_eq!(tags("Русский (Russian)")[0], "ru-RU");
    }

    /// With real models in `NOTESYS_OCR_MODEL_DIR`: every picture of the fixtures, and ink.
    #[test]
    #[ignore = "needs the models"]
    fn reads_the_fixtures() {
        let dir = folder();
        assert!(Pack::Print.is_there(&dir), "{}", dir.display());
        for name in [
            "note_screenshot",
            "handwriting_note",
            "two_column_math",
            "complex_math",
            "whiteboard_photo",
        ] {
            let path = format!(
                "{}/tests/fixtures/ocr/{name}.png",
                env!("CARGO_MANIFEST_DIR")
            );
            let image = image::open(path).unwrap();
            for fast in [true, false] {
                let how = Reading {
                    fast,
                    ..plain("English (US)")
                };
                let page = shared()
                    .read_page(
                        &dir,
                        &image,
                        (210.0, 297.0),
                        &how,
                        &CancellationToken::new(),
                    )
                    .unwrap();
                println!(
                    "== {name} fast={fast} {:.0} ms, {} spans\n{}",
                    page.total_ms,
                    page.spans.len(),
                    page.markdown
                );
                assert_eq!(page.backend, "FusionCore");
                assert!(!page.spans.is_empty());
            }
        }
        let stroke = |points: &[(f32, f32)]| {
            let mut s = crate::model::ink::Stroke::default();
            s.samples = Arc::new(
                points
                    .iter()
                    .map(|p| crate::model::ink::StrokeSample {
                        x: p.0,
                        y: p.1,
                        ..Default::default()
                    })
                    .collect(),
            );
            s
        };
        // x = 1
        let ink = [
            stroke(&[(0.0, 0.0), (5.0, 8.0)]),
            stroke(&[(5.0, 0.0), (0.0, 8.0)]),
            stroke(&[(10.0, 3.0), (16.0, 3.0)]),
            stroke(&[(10.0, 6.0), (16.0, 6.0)]),
            stroke(&[(20.0, 2.0), (22.0, -2.0), (22.0, 8.0)]),
        ];
        let read = read_formula(&dir, &ink, &[]).unwrap().replace(' ', "");
        println!("ink: {read}");
        assert!(read.contains("=1"), "{read}");
    }
}
