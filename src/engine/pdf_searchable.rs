//! Makes the text of scanned PDF pages searchable: what the text recognition reads is laid over the
//! picture as words that cannot be seen.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use hayro::hayro_syntax::Pdf;
use image::DynamicImage;
use lopdf::dictionary;

use super::pdf_files::{Source, save};
use super::pdf_io::{PT_PER_MM, UNICODE_FONT, add_unicode_font, render_open_page};
use super::pdf_layout::{add_form, hidden_words, paint_over};
use super::pdf_text::extract_spans;
use crate::model::ink::OcrSpan;

/// Shared with whoever waits for the result.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub stop: AtomicBool,
}

impl Progress {
    pub(super) fn go_on(&self) -> Result<(), String> {
        if self.stop.load(Ordering::Relaxed) {
            return Err("Stopped. Nothing was saved.".into());
        }
        Ok(())
    }
}

/// Finer than this does not help the recognition, and takes longer.
const WIDTH: u32 = 2200;

/// The file with its scanned pages readable, and how many those were. Pages that have text stay as
/// they are. `read` gets a picture of a page and its size in millimetres.
pub fn make_searchable(
    file: &Source,
    progress: &Progress,
    mut read: impl FnMut(&DynamicImage, (f32, f32)) -> Result<Vec<OcrSpan>, String>,
) -> Result<(Vec<u8>, usize), String> {
    // The pages are drawn from the file as it was opened, without its protection.
    let mut doc = file.copy();
    let pdf = Pdf::new(Arc::new(save(&mut doc)?)).map_err(|_| "The PDF cannot be drawn")?;
    let scans: Vec<usize> = (0..file.page_count())
        .filter(|i| {
            let words = extract_spans(&pdf, *i, (0.0, 0.0));
            words.iter().all(|s| s.text.trim().is_empty())
        })
        .collect();
    progress.total.store(scans.len(), Ordering::Relaxed);
    let font = add_unicode_font(&mut doc);
    let mut found = 0;
    for (n, i) in scans.into_iter().enumerate() {
        progress.done.store(n, Ordering::Relaxed);
        progress.go_on()?;
        let page = pdf.pages().get(i).ok_or("A page is missing")?;
        let (w, h) = page.render_dimensions();
        let picture = DynamicImage::ImageRgb8(render_open_page(page, i, WIDTH)?);
        let lines = read(&picture, (w / PT_PER_MM, h / PT_PER_MM))?;
        if lines.is_empty() {
            continue;
        }
        found += 1;
        let mut ops = Vec::new();
        for line in lines {
            let b = line.bounds;
            let (wide, high) = (b.max_x - b.min_x, b.max_y - b.min_y);
            if wide <= 0.0 || high <= 0.0 {
                continue;
            }
            let size = (high * 0.9).max(0.5) * PT_PER_MM;
            let start = [b.min_x * PT_PER_MM, h - (b.max_y - high * 0.22) * PT_PER_MM];
            hidden_words(&mut ops, &line.text, start, size, wide * PT_PER_MM);
        }
        let fonts = dictionary! { UNICODE_FONT => font };
        let form = add_form(&mut doc, [w, h], dictionary! { "Font" => fonts }, ops)?;
        paint_over(&mut doc, file.pages[i], form, None)?;
    }
    progress.go_on()?;
    Ok((save(&mut doc)?, found))
}

/// Confidence threshold at or below which recognized lines are flagged for user review.
pub const DOUBTFUL_CONFIDENCE: f32 = 0.5;

/// One low-confidence recognized OCR span requiring review on a page.
#[derive(Clone, Debug, PartialEq)]
pub struct DoubtfulScanSpan {
    pub page_index: usize,
    pub span_index: usize,
    pub text: String,
    pub confidence: f32,
    pub bounds: crate::model::ink::Aabb,
}

/// Collect all OCR spans across `nb` whose confidence is at or below [`DOUBTFUL_CONFIDENCE`].
pub fn collect_doubtful_spans(nb: &crate::model::document::Notebook) -> Vec<DoubtfulScanSpan> {
    let mut out = Vec::new();
    for (page_index, page) in nb.pages.iter().enumerate() {
        for (span_index, span) in page.ocr_spans.iter().enumerate() {
            if span.confidence.is_finite()
                && span.confidence <= DOUBTFUL_CONFIDENCE
                && !span.text.trim().is_empty()
            {
                out.push(DoubtfulScanSpan {
                    page_index,
                    span_index,
                    text: span.text.clone(),
                    confidence: span.confidence,
                    bounds: span.bounds,
                });
            }
        }
    }
    out
}

/// Confirm or correct the text of an OCR span and mark its confidence as verified (`1.0`).
pub fn update_ocr_span_text(
    nb: &mut crate::model::document::Notebook,
    page_index: usize,
    span_index: usize,
    new_text: String,
) -> bool {
    let Some(page) = nb.pages.get_mut(page_index) else {
        return false;
    };
    let Some(span) = page.ocr_spans.get_mut(span_index) else {
        return false;
    };
    let trimmed = new_text.trim();
    if !trimmed.is_empty() {
        span.text = trimmed.to_owned();
    }
    span.confidence = 1.0;
    page.bump_dirty();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::pdf_files::tests::sample;
    use crate::model::ink::Aabb;
    use lopdf::{Dictionary, Stream};

    /// Two pages, of which the second has a drawing but no text.
    fn half_scanned() -> Source {
        let file = sample("a.pdf", 2);
        let mut doc = file.copy();
        let part = doc.get_page_contents(file.pages[1])[0];
        let drawing = Stream::new(Dictionary::new(), b"100 100 200 300 re f".to_vec());
        doc.objects.insert(part, drawing.into());
        Source::open("scan.pdf", save(&mut doc).unwrap()).unwrap()
    }

    #[test]
    fn a_scan_can_be_searched_where_its_words_are() {
        let file = half_scanned();
        let progress = Progress::default();
        let mut sizes = Vec::new();
        let (bytes, found) = make_searchable(&file, &progress, |picture, size| {
            sizes.push((picture.width(), size));
            let bounds = Aabb {
                min_x: 40.0,
                min_y: 50.0,
                max_x: 120.0,
                max_y: 58.0,
            };
            Ok(vec![OcrSpan {
                text: "Grüße, Мир 世界".into(),
                bounds,
                confidence: 0.9,
            }])
        })
        .unwrap();
        assert_eq!((found, sizes.len()), (1, 1), "only the page without text");
        assert!(sizes[0].0 > 2000 && sizes[0].1.0 > 290.0, "{sizes:?}");
        let pdf = Pdf::new(Arc::new(bytes.clone())).unwrap();
        let words = extract_spans(&pdf, 1, (0.0, 0.0));
        assert_eq!(words[0].text, "Grüße, Мир 世界");
        let w = &words[0];
        assert!((w.x_mm - 40.0).abs() < 0.5 && (w.width_mm - 80.0).abs() < 3.0);
        assert!(w.y_mm > 47.0 && w.y_mm + w.height_mm < 61.0, "{w:?}");
        // A second time there is nothing left to read.
        let again = Source::open("b.pdf", bytes).unwrap();
        let (_, found) = make_searchable(&again, &progress, |_, _| panic!("read")).unwrap();
        assert_eq!(found, 0);
    }

    #[test]
    fn it_can_be_stopped() {
        let progress = Progress::default();
        progress.stop.store(true, Ordering::Relaxed);
        let result = make_searchable(&half_scanned(), &progress, |_, _| Ok(Vec::new()));
        assert!(result.unwrap_err().starts_with("Stopped"));
    }

    #[test]
    fn collects_and_confirms_doubtful_ocr_spans() {
        let mut nb = crate::model::document::Notebook::new(
            "ScanReview",
            None,
            crate::model::document::CoverStyle::Navy,
            crate::model::document::PaperSize::Custom,
            crate::model::document::PaperTemplate::Blank,
            crate::model::document::PaperTheme::White,
        );
        nb.pages[0].ocr_spans = vec![
            OcrSpan {
                text: "Clear text".into(),
                bounds: Aabb::from_rect(10.0, 10.0, 50.0, 6.0),
                confidence: 0.92,
            },
            OcrSpan {
                text: "Blurry l1ne".into(),
                bounds: Aabb::from_rect(10.0, 20.0, 50.0, 6.0),
                confidence: 0.42,
            },
        ];
        let flagged = collect_doubtful_spans(&nb);
        assert_eq!(flagged.len(), 1);
        assert_eq!(flagged[0].page_index, 0);
        assert_eq!(flagged[0].span_index, 1);
        assert_eq!(flagged[0].text, "Blurry l1ne");

        assert!(update_ocr_span_text(&mut nb, 0, 1, "Blurry line".into()));
        assert_eq!(nb.pages[0].ocr_spans[1].text, "Blurry line");
        assert_eq!(nb.pages[0].ocr_spans[1].confidence, 1.0);
        assert!(collect_doubtful_spans(&nb).is_empty());
        assert!(!update_ocr_span_text(&mut nb, 9, 0, "x".into()));
    }
}
