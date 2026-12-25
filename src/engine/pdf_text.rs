//! Where the words of a PDF page really are.
//!
//! `lopdf` can give the text of a page but not its position, so the old text layer laid the lines out
//! one under the other from the top of the page and search could never point at the real word. This
//! walks the page with the same interpreter that draws it (hayro) and records every glyph's real
//! position, then joins glyphs on one baseline into runs. Each run keeps the x position of every
//! character, so a match can be marked exactly, word by word.

use hayro::hayro_interpret::TransformExt;
use hayro::hayro_interpret::font::Glyph;
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache,
    InterpreterSettings, Paint, PathDrawMode, SoftMask, interpret_page,
};
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::page::Page as PdfPage;
use hayro::vello_cpu::kurbo::{Affine, BezPath, Point, Rect, Shape};

use crate::model::document::PdfTextSpan;

pub(super) const MM_PER_PT: f64 = 25.4 / 72.0;
/// hayro's glyph space has 1000 units to the em.
const UNITS_PER_EM: f64 = 1000.0;

pub(super) struct Placed {
    pub text: String,
    /// Origin of the glyph (left end of its baseline), in millimetres, y down.
    pub x: f64,
    pub y: f64,
    /// Height of the em square, in millimetres.
    pub em: f64,
    /// Visual ink bounds (y-down, mm) and advance width along baseline (mm).
    pub top: f64,
    pub bottom: f64,
    pub adv_w: f64,
}

/// Where a glyph stands, `m` being the way from its own coordinates to millimetres on the page.
pub(super) fn placed(glyph: &Glyph<'_>, m: Affine) -> Option<Placed> {
    let text = match glyph.as_unicode()? {
        BfString::Char(c) => c.to_string(),
        BfString::String(s) => s,
    };
    if text.is_empty() {
        return None;
    }
    let o = m * Point::new(0.0, 0.0);
    let up = m * Point::new(0.0, UNITS_PER_EM);
    let em = ((up.x - o.x).powi(2) + (up.y - o.y).powi(2))
        .sqrt()
        .max(0.5);
    let (adv_w, top, bottom) = match glyph {
        Glyph::Outline(og) => {
            let adv = og.advance_width().unwrap_or(500.0) as f64;
            let adv_pt = m * Point::new(adv, 0.0);
            let adv_w = ((adv_pt.x - o.x).powi(2) + (adv_pt.y - o.y).powi(2))
                .sqrt()
                .max(0.0);
            let outline = m * og.outline();
            if outline.segments().next().is_some() {
                let bb = outline.bounding_box();
                if bb.x0.is_finite()
                    && bb.y0.is_finite()
                    && bb.x1.is_finite()
                    && bb.y1.is_finite()
                    && bb.height() > 0.05
                {
                    (adv_w, bb.y0, bb.y1)
                } else {
                    (adv_w, o.y - em * 0.78, o.y + em * 0.22)
                }
            } else {
                (adv_w, o.y - em * 0.78, o.y + em * 0.22)
            }
        }
        Glyph::Type3(_) => (em * 0.5, o.y - em * 0.78, o.y + em * 0.22),
    };
    Some(Placed {
        text,
        x: o.x,
        y: o.y,
        em,
        top,
        bottom,
        adv_w,
    })
}

#[derive(Default)]
struct Collector {
    glyphs: Vec<Placed>,
}

impl<'a> Device<'a> for Collector {
    fn set_soft_mask(&mut self, _: Option<SoftMask<'a>>) {}
    fn set_blend_mode(&mut self, _: BlendMode) {}
    fn draw_path(&mut self, _: &BezPath, _: Affine, _: &Paint<'a>, _: &PathDrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_glyph(
        &mut self,
        glyph: &Glyph<'a>,
        transform: Affine,
        glyph_transform: Affine,
        _: &Paint<'a>,
        _: &GlyphDrawMode,
    ) {
        self.glyphs
            .extend(placed(glyph, transform * glyph_transform));
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: Affine) {}
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// From which gap on, in ems, two glyphs belong to two words. Justified lines have narrow spaces, and
/// spaced out headings have gaps between all their letters.
fn word_gap(glyphs: &[&Placed]) -> f64 {
    let mut gaps: Vec<f64> = glyphs
        .windows(2)
        .map(|w| (w[1].x - w[0].x - w[0].adv_w) / w[0].em)
        .collect();
    if gaps.is_empty() {
        return 0.12;
    }
    let middle = gaps.len() / 2;
    let usual = *gaps.select_nth_unstable_by(middle, f64::total_cmp).1;
    0.12 + usual.clamp(0.0, 0.5)
}

/// Join glyphs (in drawing order) into runs on one baseline. A run ends when the baseline moves, the
/// text jumps backwards, or a gap opens that is wider than a word space (a column break).
pub(super) fn into_runs(glyphs: &[Placed]) -> Vec<PdfTextSpan> {
    let mut runs: Vec<PdfTextSpan> = Vec::new();
    let mut cur: Option<(Vec<&Placed>, f64)> = None; // glyphs, run's baseline
    let flush = |cur: &mut Option<(Vec<&Placed>, f64)>, runs: &mut Vec<PdfTextSpan>| {
        let Some((g, _)) = cur.take() else { return };
        if g.is_empty() {
            return;
        }
        let em = g.iter().map(|p| p.em).fold(0.0, f64::max).max(0.5);
        let x0 = g[0].x;
        let mut text = String::new();
        let mut offsets: Vec<f32> = Vec::new();
        let least = word_gap(&g);
        for (i, p) in g.iter().enumerate() {
            let next_x = g
                .get(i + 1)
                .map(|n| n.x)
                .unwrap_or(p.x + p.adv_w.max(p.em * 0.25));
            let n = p.text.chars().count().max(1);
            let width = (next_x - p.x).clamp(0.0, p.adv_w.max(p.em * 0.5) * 1.6);
            for (k, c) in p.text.chars().enumerate() {
                text.push(c);
                offsets.push((p.x - x0 + width * k as f64 / n as f64) as f32);
            }
            // A gap that is wider than a space between glyphs with no space glyph: add one.
            let end_x = p.x + p.adv_w;
            if let Some(nx) = g.get(i + 1)
                && !p.text.ends_with(' ')
                && !nx.text.starts_with(' ')
                && nx.x - p.x - p.adv_w > least * p.em
            {
                text.push(' ');
                offsets.push((end_x - x0) as f32);
            }
        }
        let last = g[g.len() - 1];
        offsets.push((last.x - x0 + last.adv_w.max(last.em * 0.25)) as f32);
        let baseline = g[0].y;
        let run_top = g
            .iter()
            .map(|p| p.top)
            .fold(f64::INFINITY, f64::min)
            .min(baseline - em * 0.65);
        let run_bottom = g
            .iter()
            .map(|p| p.bottom)
            .fold(f64::NEG_INFINITY, f64::max)
            .max(baseline + em * 0.15);
        runs.push(PdfTextSpan {
            x_mm: x0 as f32,
            y_mm: run_top.max(0.0) as f32,
            font_size_pt: (em / MM_PER_PT) as f32,
            text,
            width_mm: *offsets.last().unwrap_or(&0.0),
            height_mm: (run_bottom - run_top).max(em * 0.7) as f32,
            offsets_mm: offsets,
        });
    };
    for g in glyphs {
        match cur.as_mut() {
            Some((list, base)) => {
                let prev = list[list.len() - 1];
                let same_line = (g.y - *base).abs() < prev.em.max(g.em) * 0.35;
                let forward = g.x >= prev.x - prev.em * 0.1;
                let gap_ok = g.x - prev.x < prev.em.max(g.em) * 6.0;
                if same_line && forward && gap_ok {
                    list.push(g);
                } else {
                    flush(&mut cur, &mut runs);
                    cur = Some((vec![g], g.y));
                }
            }
            None => cur = Some((vec![g], g.y)),
        }
    }
    flush(&mut cur, &mut runs);
    runs
}

/// Shows `dev` everything on a page, in millimetres with y down. `sx` and `sy` are those of a point.
pub(super) fn walk<'a>(page: &'a PdfPage<'a>, (sx, sy): (f64, f64), dev: &mut impl Device<'a>) {
    let (w, h) = page.render_dimensions();
    let initial = Affine::scale_non_uniform(sx, sy) * page.initial_transform(true).to_kurbo();
    let bbox = Rect::new(0.0, 0.0, (w as f64 * sx).max(1.0), (h as f64 * sy).max(1.0));
    let cache = InterpreterCache::new();
    let mut ctx = Context::new(
        initial,
        bbox,
        &cache,
        page.xref(),
        InterpreterSettings::default(),
    );
    interpret_page(page, &mut ctx, dev);
}

/// The text runs of page `index` of `pdf`, positioned in millimetres on the page (y down), or an
/// empty list when the page has no text layer (a scan) or cannot be read.
pub fn extract_spans(pdf: &Pdf, index: usize, page_size_mm: (f32, f32)) -> Vec<PdfTextSpan> {
    let pages = pdf.pages();
    let Some(page) = pages.get(index) else {
        return Vec::new();
    };
    let (w, h) = page.render_dimensions();
    let sx = if w > 0.1 && page_size_mm.0 > 0.1 {
        page_size_mm.0 as f64 / w as f64
    } else {
        MM_PER_PT
    };
    let sy = if h > 0.1 && page_size_mm.1 > 0.1 {
        page_size_mm.1 as f64 / h as f64
    } else {
        MM_PER_PT
    };
    let mut dev = Collector::default();
    walk(page, (sx, sy), &mut dev);
    into_runs(&dev.glyphs)
}

/// The text of a page as lines. Runs next to each other, which a change of font splits up, belong to
/// one line; a wide gap, as between two columns, starts a new one.
pub fn lines(spans: &[PdfTextSpan]) -> String {
    let mut out = String::new();
    let mut last: Option<&PdfTextSpan> = None;
    for s in spans {
        if let Some(l) = last {
            let size = (s.font_size_pt.max(l.font_size_pt) * 0.352_8).max(1.0);
            let gap = s.x_mm - (l.x_mm + l.width_mm);
            let level = (s.y_mm + s.height_mm - l.y_mm - l.height_mm).abs() < size * 0.5;
            if l.width_mm > 0.0 && level && gap > -size && gap < size * 3.0 {
                if gap > size * 0.15 && !out.ends_with(' ') && !s.text.starts_with(' ') {
                    out.push(' ');
                }
            } else {
                out.push('\n');
            }
        }
        out.push_str(&s.text);
        last = Some(s);
    }
    out
}

/// All text of a PDF file.
pub fn text_of_file(bytes: Vec<u8>) -> Result<String, String> {
    let pdf = Pdf::new(std::sync::Arc::new(bytes))
        .map_err(|_| "The PDF is damaged or has a password".to_owned())?;
    let pages = pdf.pages().len();
    let text: Vec<String> = (0..pages)
        .map(|i| lines(&extract_spans(&pdf, i, (0.0, 0.0))))
        .collect();
    Ok(text.join("\n"))
}

#[cfg(test)]
mod tests {

    use crate::model::archive::NotebookAssets;
    use crate::model::document::{CoverStyle, Notebook, PaperSize, PaperTemplate, PaperTheme};
    use crate::model::ink::{RgbaColor, TextBox};

    /// A page with real text in a known place goes out as a PDF and comes back with the words where they are.
    #[test]
    fn words_come_back_where_they_were_put() {
        let mut nb = Notebook::new(
            "T",
            None,
            CoverStyle::NoCover,
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        nb.pages[0].text_boxes.push(TextBox {
            x: 30.0,
            y: 60.0,
            width: 150.0,
            height: 12.0,
            text: "Hello entropy world".into(),
            font_size_pt: 14.0,
            color: RgbaColor::rgb(0, 0, 0),
            ..Default::default()
        });
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.pdf");
        crate::engine::pdf_io::export_notebook_to_pdf(&path, &nb, &NotebookAssets::default(), &[0])
            .expect("export");
        let (imported, _) =
            crate::engine::pdf_io::import_pdf_file(&path, None, String::new()).expect("import");
        let spans = &imported.pages[0].pdf_text_spans;
        let all: String = spans
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(all.contains("entropy"), "text layer: {all:?}");
        let s = spans.iter().find(|s| s.text.contains("entropy")).unwrap();
        assert!(
            s.width_mm > 10.0 && s.offsets_mm.len() == s.text.chars().count() + 1,
            "{s:?}"
        );
        // Search marks the word itself, inside the text box, not at the top of the page.
        let hits = crate::engine::search::search_notebook(&imported, "entropy", Default::default())
            .unwrap();
        let r = hits.iter().find_map(|h| h.rect_mm).expect("a rect");
        assert!(
            r[0] >= 28.0 && r[2] <= 185.0 && r[1] >= 55.0 && r[3] <= 80.0,
            "{r:?}"
        );
        assert!(
            r[2] - r[0] > 8.0 && r[2] - r[0] < 40.0,
            "the box is about the word's width: {r:?}"
        );
        let whole = &imported.pages[0].pdf_text_spans[0];
        assert!(
            r[0] > whole.x_mm,
            "the match starts after the first word: {r:?} vs {whole:?}"
        );
    }

    #[test]
    fn runs_of_one_line_stay_together() {
        let run = |x: f32, y: f32, w: f32, text: &str| super::PdfTextSpan {
            x_mm: x,
            y_mm: y,
            font_size_pt: 12.0,
            text: text.into(),
            width_mm: w,
            height_mm: 4.0,
            offsets_mm: Vec::new(),
        };
        let page = [
            run(20.0, 20.0, 30.0, "Osmosis:"),
            run(51.5, 20.1, 40.0, "water moves"),
            run(120.0, 20.0, 30.0, "Second column"),
            run(20.0, 27.0, 30.0, "next line"),
        ];
        assert_eq!(
            super::lines(&page),
            "Osmosis: water moves\nSecond column\nnext line"
        );
    }
}
