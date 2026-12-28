//! Full-text and regex search across every content source in a Notebook:
//! text boxes, sticky notes, PDF extracted spans, recognized handwriting, flow text,
//! and (when present) OCR spans.

use crate::engine::richtext::CompiledQuery;
use crate::model::document::Notebook;

pub use crate::engine::richtext::FindOpts as SearchOpts;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchSource {
    TextBox,
    StickyNote,
    PdfText,
    RecognizedInk,
    FlowText,
    PageBlock,
    OcrSpan,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub page_index: usize,
    pub snippet: String,
    /// Approximate page bounding rectangle in millimetres `[x0, y0, x1, y1]`.
    pub rect_mm: Option<[f32; 4]>,
    pub source: SearchSource,
    pub match_start: usize,
    pub match_end: usize,
}

/// Cuts the surroundings of hits out of a text. Hits come from front to back, so the text is walked
/// through only once, however many there are.
struct Snippets<'a> {
    text: &'a str,
    /// Where the walk is, in characters and in bytes.
    chars: usize,
    bytes: usize,
    /// One byte is one character, so places are known without walking.
    ascii: bool,
}

impl<'a> Snippets<'a> {
    fn of(text: &'a str) -> Self {
        Self {
            text,
            chars: 0,
            bytes: 0,
            ascii: text.is_ascii(),
        }
    }

    fn around(&mut self, char_start: usize, char_end: usize) -> String {
        let from = char_start.saturating_sub(24);
        if self.ascii {
            let to = (char_end + 24).min(self.text.len());
            let from = from.min(to);
            let mut out = Vec::with_capacity(to - from + 6);
            if from > 0 {
                out.extend_from_slice("\u{2026}".as_bytes());
            }
            let blank = |b: &u8| {
                if matches!(b, b'\n' | b'\r' | b'\t') {
                    b' '
                } else {
                    *b
                }
            };
            out.extend(self.text.as_bytes()[from..to].iter().map(blank));
            if to < self.text.len() {
                out.extend_from_slice("\u{2026}".as_bytes());
            }
            return String::from_utf8(out).unwrap_or_default();
        }
        let mut it = self.text[self.bytes..].chars();
        for _ in self.chars..from {
            let Some(c) = it.next() else { break };
            self.bytes += c.len_utf8();
        }
        self.chars = self.chars.max(from);
        let take = (char_end + 24).saturating_sub(from);
        let mut out = String::with_capacity(take.min(96) + 6);
        if from > 0 {
            out.push('\u{2026}');
        }
        let blank = |c| {
            if matches!(c, '\n' | '\r' | '\t') {
                ' '
            } else {
                c
            }
        };
        out.extend(it.by_ref().take(take).map(blank));
        if it.next().is_some() {
            out.push('\u{2026}');
        }
        out
    }
}

pub fn search_notebook(
    nb: &Notebook,
    query: &str,
    opts: SearchOpts,
) -> Result<Vec<SearchHit>, String> {
    search_notebook_limited(nb, query, opts, usize::MAX)
}

/// Everything on one page that matches, in reading order, at most `max_hits`.
fn search_page(
    compiled: &CompiledQuery,
    page_index: usize,
    page: &crate::model::document::Page,
    max_hits: usize,
) -> Vec<SearchHit> {
    let mut hits = Vec::new();
    let mut scratch = Vec::new();
    for b in &page.blocks {
        for text in [&b.text, &b.detail]
            .into_iter()
            .chain(b.rows.iter().flatten())
        {
            compiled.find_into(text, &mut scratch);
            let mut snippets = Snippets::of(text);
            for &(start, end) in &scratch {
                hits.push(SearchHit {
                    page_index,
                    snippet: snippets.around(start, end),
                    rect_mm: None,
                    source: SearchSource::PageBlock,
                    match_start: start,
                    match_end: end,
                });
                if hits.len() >= max_hits {
                    return hits;
                }
            }
        }
    }
    for tb in &page.text_boxes {
        compiled.find_into(&tb.text, &mut scratch);
        let mut snippets = Snippets::of(&tb.text);
        for &(ms, me) in &scratch {
            hits.push(SearchHit {
                page_index,
                snippet: snippets.around(ms, me),
                rect_mm: Some([tb.x, tb.y, tb.x + tb.width, tb.y + tb.height]),
                source: SearchSource::TextBox,
                match_start: ms,
                match_end: me,
            });
            if hits.len() >= max_hits {
                return hits;
            }
        }
    }
    for sn in &page.sticky_notes {
        compiled.find_into(&sn.text, &mut scratch);
        let mut snippets = Snippets::of(&sn.text);
        for &(ms, me) in &scratch {
            hits.push(SearchHit {
                page_index,
                snippet: snippets.around(ms, me),
                rect_mm: Some([sn.x, sn.y, sn.x + sn.width, sn.y + sn.height]),
                source: SearchSource::StickyNote,
                match_start: ms,
                match_end: me,
            });
            if hits.len() >= max_hits {
                return hits;
            }
        }
    }
    let has_ocr = !page.ocr_spans.is_empty();
    for span in page.pdf_text_spans.iter() {
        // Match FIRST before running expensive char counts or bounding-box math.
        compiled.find_into(&span.text, &mut scratch);
        if scratch.is_empty() {
            continue;
        }
        let char_total = span.text.chars().count().max(1);
        let exact = span.offsets_mm.len() == char_total + 1;
        if !exact && has_ocr {
            continue;
        }
        let approx_w = (span.text.len() as f32 * span.font_size_pt * 0.21).max(4.0);
        let approx_h = if span.height_mm > 0.0 {
            span.height_mm
        } else {
            (span.font_size_pt * 0.42).max(3.5)
        };
        let mut snippets = Snippets::of(&span.text);
        for &(ms, me) in &scratch {
            let (x0, x1) = if exact {
                (
                    span.x_mm + span.offsets_mm[ms.min(char_total)],
                    span.x_mm + span.offsets_mm[me.min(char_total)],
                )
            } else {
                (
                    span.x_mm + approx_w * (ms as f32 / char_total as f32),
                    span.x_mm + approx_w * (me as f32 / char_total as f32),
                )
            };
            hits.push(SearchHit {
                page_index,
                snippet: snippets.around(ms, me),
                rect_mm: Some([x0, span.y_mm, x1.max(x0 + 2.0), span.y_mm + approx_h]),
                source: SearchSource::PdfText,
                match_start: ms,
                match_end: me,
            });
            if hits.len() >= max_hits {
                return hits;
            }
        }
    }
    for span in &page.ocr_spans {
        compiled.find_into(&span.text, &mut scratch);
        if scratch.is_empty() {
            continue;
        }
        let char_total = span.text.chars().count().max(1);
        let span_w = (span.bounds.max_x - span.bounds.min_x).max(2.0);
        let mut snippets = Snippets::of(&span.text);
        for &(ms, me) in &scratch {
            let x0 = span.bounds.min_x + span_w * (ms as f32 / char_total as f32);
            let x1 = span.bounds.min_x + span_w * (me as f32 / char_total as f32);
            hits.push(SearchHit {
                page_index,
                snippet: snippets.around(ms, me),
                rect_mm: Some([x0, span.bounds.min_y, x1.max(x0 + 2.0), span.bounds.max_y]),
                source: SearchSource::OcrSpan,
                match_start: ms,
                match_end: me,
            });
            if hits.len() >= max_hits {
                return hits;
            }
        }
    }
    for rec in &page.recognized_ink {
        compiled.find_into(&rec.text, &mut scratch);
        if scratch.is_empty() {
            continue;
        }
        let char_total = rec.text.chars().count().max(1);
        let span_w = (rec.bounds.max_x - rec.bounds.min_x).max(2.0);
        let mut snippets = Snippets::of(&rec.text);
        for &(ms, me) in &scratch {
            let x0 = rec.bounds.min_x + span_w * (ms as f32 / char_total as f32);
            let x1 = rec.bounds.min_x + span_w * (me as f32 / char_total as f32);
            hits.push(SearchHit {
                page_index,
                snippet: snippets.around(ms, me),
                rect_mm: Some([x0, rec.bounds.min_y, x1.max(x0 + 2.0), rec.bounds.max_y]),
                source: SearchSource::RecognizedInk,
                match_start: ms,
                match_end: me,
            });
            if hits.len() >= max_hits {
                return hits;
            }
        }
    }
    hits
}

pub fn search_notebook_limited(
    nb: &Notebook,
    query: &str,
    opts: SearchOpts,
    max_hits: usize,
) -> Result<Vec<SearchHit>, String> {
    if query.is_empty() || max_hits == 0 {
        return Ok(Vec::new());
    }
    let compiled = CompiledQuery::compile(query, opts)?;
    let mut hits = Vec::new();
    let mut scratch = Vec::new();
    if max_hits == usize::MAX && nb.pages.len() >= 16 {
        use rayon::prelude::*;
        let found: Vec<Vec<SearchHit>> = nb
            .pages
            .par_iter()
            .enumerate()
            .map(|(i, page)| search_page(&compiled, i, page, max_hits))
            .collect();
        hits.reserve(found.iter().map(Vec::len).sum());
        for page in found {
            hits.extend(page);
        }
    } else {
        for (i, page) in nb.pages.iter().enumerate() {
            hits.extend(search_page(&compiled, i, page, max_hits - hits.len()));
            if hits.len() >= max_hits {
                break;
            }
        }
    }

    let cells = nb.word_data.table_text();
    for text in [&nb.flow_text, &cells] {
        if hits.len() >= max_hits || text.is_empty() {
            continue;
        }
        compiled.find_into(text, &mut scratch);
        let mut snippets = Snippets::of(text);
        for &(ms, me) in &scratch {
            hits.push(SearchHit {
                page_index: 0,
                snippet: snippets.around(ms, me),
                rect_mm: None,
                source: SearchSource::FlowText,
                match_start: ms,
                match_end: me,
            });
            if hits.len() >= max_hits {
                break;
            }
        }
    }

    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::document::PdfTextSpan;
    use crate::model::document::{CoverStyle, PaperSize, PaperTemplate, PaperTheme};
    use crate::model::ink::{RgbaColor, StickyNote, TextBox};
    use std::sync::Arc;
    use uuid::Uuid;

    #[test]
    fn snippets_show_the_surroundings_of_every_hit() {
        let plain = "ea\n".repeat(50);
        let (mut quick, mut slow) = (Snippets::of(&plain), Snippets::of(&plain));
        slow.ascii = false;
        for at in [0usize, 3, 30, 125, 126, 149] {
            assert_eq!(quick.around(at, at + 1), slow.around(at, at + 1), "{at}");
        }
        let text = "\u{e9}a\n".repeat(50);
        let mut s = Snippets::of(&text);
        assert_eq!(
            s.around(0, 1),
            format!("{}\u{e9}\u{2026}", "\u{e9}a ".repeat(8))
        );
        for at in [3usize, 30, 33, 149] {
            let all: Vec<char> = text.replace('\n', " ").chars().collect();
            let (a, b) = (at.saturating_sub(24), (at + 25).min(all.len()));
            let mut want: String = all[a..b].iter().collect();
            if a > 0 {
                want.insert(0, '\u{2026}');
            }
            if b < all.len() {
                want.push('\u{2026}');
            }
            assert_eq!(s.around(at, at + 1), want, "{at}");
        }
    }

    #[test]
    fn words_in_tables_are_found_and_counted() {
        let mut nb = Notebook::new_text_document("Lab", None);
        let mut table = crate::engine::wordcraft::DocTable::new(77, 2, 2);
        table.rows[1][1] = "Kaliumpermanganat 5 g".into();
        let block = crate::engine::wordcraft::DocBlock::Table(table);
        let before = nb.word_data.table_words();
        nb.word_data.blocks.push(block);
        assert_eq!(nb.word_data.table_words(), before + 7);
        let options = SearchOpts::default();
        let hits = search_notebook_limited(&nb, "permanganat", options, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].snippet.contains("Kaliumpermanganat"));
        let meta = crate::model::archive::build_notebook_meta(&nb, 1);
        assert!(meta.search_corpus.contains("Kaliumpermanganat"));
    }

    #[test]
    fn search_covers_boxes_stickies_pdf_and_regex() {
        let mut nb = Notebook::new(
            "S",
            None,
            CoverStyle::Bright,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        nb.pages[0].text_boxes.push(TextBox {
            id: Uuid::new_v4(),
            x: 10.0,
            y: 20.0,
            width: 80.0,
            height: 20.0,
            text: "Thermodynamics Equation 42".into(),
            font_size_pt: 12.0,
            color: RgbaColor::rgb(0, 0, 0),
            ..Default::default()
        });
        nb.pages[0].sticky_notes.push(StickyNote {
            id: Uuid::new_v4(),
            x: 40.0,
            y: 60.0,
            width: 30.0,
            height: 30.0,
            color: RgbaColor::rgb(255, 235, 120),
            text: "Review equation 99 tomorrow".into(),
            ..Default::default()
        });
        Arc::make_mut(&mut nb.pages[0].pdf_text_spans).push(PdfTextSpan {
            x_mm: 15.0,
            y_mm: 100.0,
            font_size_pt: 11.0,
            text: "Section 12.4 Entropy".into(),
            ..Default::default()
        });

        let plain = search_notebook(&nb, "equation", SearchOpts::default()).unwrap();
        assert_eq!(plain.len(), 2);

        let rx = search_notebook(
            &nb,
            r"\b\d{2}\b",
            SearchOpts {
                regex: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(rx.len(), 3);
        assert!(rx[0].rect_mm.is_some());

        assert!(
            search_notebook(
                &nb,
                "(unclosed",
                SearchOpts {
                    regex: true,
                    ..Default::default()
                }
            )
            .is_err()
        );

        let capped = search_notebook_limited(&nb, "equation", SearchOpts::default(), 1).unwrap();
        assert_eq!(capped.len(), 1);
        assert_eq!(capped[0], plain[0]);
        assert!(
            search_notebook_limited(&nb, "equation", SearchOpts::default(), 0)
                .unwrap()
                .is_empty()
        );
    }
}
