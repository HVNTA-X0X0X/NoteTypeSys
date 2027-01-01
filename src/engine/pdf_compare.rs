//! Which words differ between two documents with PDF text, and where they are on both.
//!
//! All words of a document are compared as one sequence, so an added page does not make every page
//! after it differ. Grouping and rectangles follow `pdfcraft-compare` (PdfCraft, MIT).

use crate::engine::pdf_ops::{PageDiff, compare_notebooks};
use crate::engine::text_diff::{Op, diff};
use crate::model::archive::NotebookAssets;
use crate::model::document::{Notebook, PdfTextSpan};

/// A word, its page (from 0) and its box in millimetres on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub page: usize,
    pub rect: [f32; 4],
}

/// One side of a change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Side {
    pub text: String,
    /// The page it starts on. Where nothing is on this side, the page where it would be.
    pub page: usize,
    /// A box for each line of the words, with its page.
    pub rects: Vec<(usize, [f32; 4])>,
    /// Where nothing is on this side: the box of the word next to the gap.
    pub near: Option<[f32; 4]>,
}

impl Side {
    /// The box to go to.
    pub fn place(&self) -> Option<[f32; 4]> {
        self.rects.first().map(|r| r.1).or(self.near)
    }
}

/// Words that were removed (`old`), added (`new`), or replaced (both).
#[derive(Clone, Debug, PartialEq)]
pub struct TextChange {
    pub old: Side,
    pub new: Side,
}

/// What a comparison of two documents found.
pub struct Report {
    pub pages: Vec<PageDiff>,
    pub changes: Vec<TextChange>,
}

/// Everything the compare view shows. Slow for long documents: run it off the drawing thread.
pub fn report(
    a: &mut Notebook,
    a_assets: &mut NotebookAssets,
    b: &mut Notebook,
    b_assets: &mut NotebookAssets,
) -> Result<Report, String> {
    read_text(a, a_assets);
    read_text(b, b_assets);
    Ok(Report {
        changes: compare(&words(a), &words(b)),
        pages: compare_notebooks(a, a_assets, b, b_assets)?,
    })
}

/// Fills in the text of PDF pages that have none yet: a long PDF is imported without it.
fn read_text(notebook: &mut Notebook, assets: &mut NotebookAssets) {
    let mut open = rustc_hash::FxHashMap::default();
    for page in &mut notebook.pages {
        let Some(index) = page.pdf_page_index else {
            continue;
        };
        if !page.pdf_text_spans.is_empty() {
            continue;
        }
        let key = page.pdf_asset.clone().unwrap_or("source.pdf".to_owned());
        let pdf = open.entry(key).or_insert_with_key(|key| {
            let bytes = assets.files.materialize_lazy(key)?;
            hayro::hayro_syntax::Pdf::new(std::sync::Arc::new(bytes.to_vec())).ok()
        });
        if let Some(pdf) = pdf {
            let size = (page.width_mm, page.height_mm);
            // A damaged page is left without text, as on import.
            let spans = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::engine::pdf_text::extract_spans(pdf, index, size)
            }));
            page.pdf_text_spans = std::sync::Arc::new(spans.unwrap_or_default());
        }
    }
}

/// The words of the PDF text of a document, in reading order.
pub fn words(notebook: &Notebook) -> Vec<Word> {
    let mut out = Vec::new();
    for (page, p) in notebook.pages.iter().enumerate() {
        page_words(&p.pdf_text_spans, page, &mut out);
    }
    out
}

fn page_words(spans: &[PdfTextSpan], page: usize, out: &mut Vec<Word>) {
    // Where the last span ended, when a word ran up to its end: a change of font splits words.
    let mut open: Option<[f32; 4]> = None;
    for s in spans {
        let count = s.text.chars().count();
        let height = if s.height_mm > 0.0 {
            s.height_mm
        } else {
            s.font_size_pt * 0.38
        };
        let width = if s.width_mm > 0.0 {
            s.width_mm
        } else {
            count as f32 * s.font_size_pt * 0.19
        };
        // The left edge of character `i`; one past the last is the right end.
        let x = |i: usize| {
            s.x_mm
                + if s.offsets_mm.len() == count + 1 {
                    s.offsets_mm[i]
                } else {
                    width * i as f32 / count.max(1) as f32
                }
        };
        let mut joins = open.take().is_some_and(|last| {
            let gap = s.x_mm - last[2];
            (s.y_mm - last[1]).abs() < height * 0.5 && gap > -height && gap <= height * 0.15
        });
        let mut start: Option<(usize, usize)> = None;
        let chars = s.text.char_indices().map(Some).chain([None]);
        for (i, c) in chars.enumerate() {
            let space = c.is_none_or(|(_, c)| c.is_whitespace());
            let byte = c.map_or(s.text.len(), |(byte, _)| byte);
            if !space {
                start.get_or_insert((i, byte));
                continue;
            }
            if let Some((from, from_byte)) = start.take() {
                let text = &s.text[from_byte..byte];
                let rect = [x(from), s.y_mm, x(i), s.y_mm + height];
                match out.last_mut() {
                    Some(last) if joins && from == 0 => {
                        last.text.push_str(text);
                        last.rect[2] = rect[2];
                    }
                    _ => out.push(Word {
                        text: text.to_owned(),
                        page,
                        rect,
                    }),
                }
                if c.is_none() {
                    open = Some(rect);
                }
            }
            joins = false;
        }
    }
}

/// The words of one side as text, with one box for each line.
fn side(words: &[Word], next: Option<&Word>) -> Side {
    let mut rects: Vec<(usize, [f32; 4])> = Vec::new();
    for w in words {
        let r = w.rect;
        let h = r[3] - r[1];
        match rects.last_mut() {
            Some((page, l))
                if *page == w.page
                    && (l[1] - r[1]).abs() < h * 0.5
                    && r[0] - l[2] < h * 2.0
                    && r[0] >= l[0] - 1.0 =>
            {
                *l = [
                    l[0].min(r[0]),
                    l[1].min(r[1]),
                    l[2].max(r[2]),
                    l[3].max(r[3]),
                ];
            }
            _ => rects.push((w.page, r)),
        }
    }
    let at = words.first().or(next);
    Side {
        text: words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        page: at.map_or(0, |w| w.page),
        near: next.filter(|_| words.is_empty()).map(|w| w.rect),
        rects,
    }
}

/// The changes from the words of `old` to those of `new`.
pub fn compare(old: &[Word], new: &[Word]) -> Vec<TextChange> {
    let a: Vec<&str> = old.iter().map(|w| w.text.as_str()).collect();
    let b: Vec<&str> = new.iter().map(|w| w.text.as_str()).collect();
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let (mut from_i, mut from_j) = (0, 0);
    for op in diff(&a, &b).into_iter().map(Some).chain([None]) {
        match op {
            Some(Op::Delete) => i += 1,
            Some(Op::Insert) => j += 1,
            kept_or_end => {
                if i > from_i || j > from_j {
                    out.push(TextChange {
                        old: side(&old[from_i..i], old.get(i).or_else(|| old.last())),
                        new: side(&new[from_j..j], new.get(j).or_else(|| new.last())),
                    });
                }
                if kept_or_end.is_some() {
                    (i, j) = (i + 1, j + 1);
                    (from_i, from_j) = (i, j);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(x: f32, y: f32, text: &str) -> PdfTextSpan {
        PdfTextSpan {
            x_mm: x,
            y_mm: y,
            font_size_pt: 12.0,
            width_mm: text.chars().count() as f32 * 2.0,
            height_mm: 4.0,
            text: text.to_owned(),
            ..Default::default()
        }
    }

    fn pages(texts: &[&str]) -> Vec<Word> {
        let mut out = Vec::new();
        for (page, text) in texts.iter().enumerate() {
            page_words(&[span(10.0, 20.0, text)], page, &mut out);
        }
        out
    }

    #[test]
    fn an_added_page_is_one_change() {
        let old = pages(&["first page words", "second page words", "third one"]);
        let new = pages(&[
            "first page words",
            "brand new sheet",
            "second page words",
            "third one",
        ]);
        let c = compare(&old, &new);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(
            (c[0].new.text.as_str(), c[0].new.page),
            ("brand new sheet", 1)
        );
        assert_eq!((c[0].old.text.as_str(), c[0].old.page), ("", 1));
        assert_eq!(c[0].new.rects, [(1, [10.0, 20.0, 40.0, 24.0])]);
        assert!(c[0].old.place().is_some());
    }

    #[test]
    fn a_word_split_by_a_change_of_font_is_one_word() {
        let mut out = Vec::new();
        page_words(
            &[span(10.0, 20.0, "Hel"), span(16.0, 20.0, "lo you")],
            0,
            &mut out,
        );
        let got: Vec<&str> = out.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(got, ["Hello", "you"]);
        assert_eq!(out[0].rect, [10.0, 20.0, 20.0, 24.0]);
    }
}
