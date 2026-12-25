//! `Windows.Media.Ocr` adapter: reads the scripts whose OCR language packs are installed in
//! Windows, without shipping any model.
use fusion_ocr_core::{ImageBuffer, OcrError, Result, SourceEngine};
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

use crate::script_engine::{Script, ScriptEngine};
use crate::{CharSpan, RecognitionOutput};

/// `OcrResult` carries no confidence. This lets a well-fitting reading replace a failed PP-OCRv6
/// one while losing to any engine that reports real confidence above it.
const ASSUMED_CONFIDENCE: f32 = 0.85;
/// The engine rejects or misreads very small images, so crops get a margin.
const MARGIN: u32 = 12;

pub struct WindowsMediaOcrEngine {
    /// Installed recognizer language tags with the script each one reads.
    languages: Vec<(Script, String)>,
}

fn win_err(e: windows::core::Error) -> OcrError {
    OcrError::InvalidOperation(format!("Windows OCR: {e}"))
}

/// A line on a margin of its own paper colour.
pub(crate) fn line_bitmap(crop: &ImageBuffer) -> windows::core::Result<SoftwareBitmap> {
    let (w, h) = (crop.width + 2 * MARGIN, crop.height + 2 * MARGIN);
    let paper = crop.luma_at(0, 0);
    let mut pixels = vec![paper; w as usize * h as usize];
    for y in 0..crop.height {
        for x in 0..crop.width {
            pixels[((y + MARGIN) * w + x + MARGIN) as usize] = crop.luma_at(x, y);
        }
    }
    let writer = DataWriter::new()?;
    writer.WriteBytes(&pixels)?;
    SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Gray8,
        w as i32,
        h as i32,
    )
}

/// Where a position in [`line_bitmap`] lies along the line, from 0 to 1.
pub(crate) fn position(x: f32, crop: &ImageBuffer) -> f32 {
    ((x - MARGIN as f32) / crop.width as f32).clamp(0.0, 1.0)
}

impl WindowsMediaOcrEngine {
    /// List installed OCR languages; `None` when there are none.
    pub fn discover() -> Option<Self> {
        let installed = OcrEngine::AvailableRecognizerLanguages().ok()?;
        let mut languages = Vec::new();
        for lang in installed {
            let Ok(tag) = lang.LanguageTag() else {
                continue;
            };
            let tag = tag.to_string();
            if let Some(script) = Script::from_language_hint(&tag) {
                languages.push((script, tag));
            }
        }
        (!languages.is_empty()).then_some(Self { languages })
    }

    fn recognize(
        engine: &OcrEngine,
        crop: &ImageBuffer,
        script: Script,
    ) -> windows::core::Result<RecognitionOutput> {
        let result = engine.RecognizeAsync(&line_bitmap(crop)?)?.get()?;
        let mut chars: Vec<CharSpan> = Vec::new();
        for line in result.Lines()? {
            for word in line.Words()? {
                let r = word.BoundingRect()?;
                // Chinese and Japanese come back one character per word.
                if !chars.is_empty() && script != Script::Cjk {
                    chars.push(CharSpan {
                        text: " ".into(),
                        confidence: 1.0,
                        u0: 0.0,
                        u1: 0.0,
                    });
                }
                chars.push(CharSpan {
                    text: word.Text()?.to_string(),
                    confidence: ASSUMED_CONFIDENCE,
                    u0: position(r.X, crop),
                    u1: position(r.X + r.Width, crop),
                });
            }
        }
        Ok(RecognitionOutput {
            text: chars.iter().map(|c| c.text.as_str()).collect(),
            confidence: if chars.is_empty() {
                0.0
            } else {
                ASSUMED_CONFIDENCE
            },
            latex: None,
            chars,
        })
    }
}

impl ScriptEngine for WindowsMediaOcrEngine {
    fn source(&self) -> SourceEngine {
        SourceEngine::WindowsMediaOcr
    }

    fn supports(&self, script: Script) -> bool {
        self.languages.iter().any(|(s, _)| *s == script)
    }

    fn recognize_lines(
        &self,
        crops: &[&ImageBuffer],
        script: Script,
    ) -> Result<Vec<RecognitionOutput>> {
        let (_, tag) = self
            .languages
            .iter()
            .find(|(s, _)| *s == script)
            .ok_or_else(|| {
                OcrError::InvalidOperation(format!("no Windows OCR language for {script:?}"))
            })?;
        let lang = Language::CreateLanguage(&HSTRING::from(tag.as_str())).map_err(win_err)?;
        let engine = OcrEngine::TryCreateFromLanguage(&lang).map_err(win_err)?;
        // The engine refuses oversized images; treat that line as unread instead of failing all.
        crops
            .iter()
            .map(|c| Ok(Self::recognize(&engine, c, script).unwrap_or_default()))
            .collect()
    }
}
