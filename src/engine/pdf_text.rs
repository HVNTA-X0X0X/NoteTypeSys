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

use rustc_hash::FxHashMap;
use std::rc::Rc;

use crate::model::document::PdfTextSpan;

pub(super) const MM_PER_PT: f64 = 25.4 / 72.0;
/// hayro's glyph space has 1000 units to the em.
const UNITS_PER_EM: f64 = 1000.0;

pub(super) struct Placed {
    pub text: Rc<str>,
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

/// What is the same wherever a glyph stands.
struct Known {
    text: Rc<str>,
    /// Advance width, in glyph units.
    advance: f64,
    /// Not set for a space.
    outline: Option<(BezPath, Rect)>,
}

/// The glyphs of a document that were seen before, as working out their outline takes longest.
#[derive(Default)]
pub(super) struct Glyphs(FxHashMap<(u128, u32), Option<Known>>);

impl Glyphs {
    /// Where a glyph stands, `m` being the way from its own coordinates to millimetres on the page.
    /// Without `ink`, its top and bottom are those of its line.
    pub fn placed(&mut self, glyph: &Glyph<'_>, m: Affine, ink: bool) -> Option<Placed> {
        let text = |g: &Glyph<'_>| {
            let text: Rc<str> = match g.as_unicode()? {
                BfString::Char(c) => c.encode_utf8(&mut [0; 4]).into(),
                BfString::String(s) => s.into(),
            };
            (!text.is_empty()).then_some(text)
        };
        let known = match glyph {
            Glyph::Outline(og) => {
                let key = (og.font_cache_key(), og.char_code());
                let known = self.0.entry(key).or_insert_with(|| {
                    Some(Known {
                        text: text(glyph)?,
                        advance: f64::from(og.advance_width().unwrap_or(500.0)),
                        outline: None,
                    })
                });
                let known = known.as_mut()?;
                if ink && known.outline.is_none() {
                    let path = og.outline();
                    let area = path.bounding_box();
                    known.outline = Some((path, area));
                }
                Some(&*known)
            }
            Glyph::Type3(_) => None,
        };
        let text = match known {
            Some(k) => Rc::clone(&k.text),
            None => text(glyph)?,
        };
        let o = m * Point::ZERO;
        let long = |p: Point| ((p.x - o.x).powi(2) + (p.y - o.y).powi(2)).sqrt();
        let em = long(m * Point::new(0.0, UNITS_PER_EM)).max(0.5);
        let adv_w = known.map_or(em * 0.5, |k| long(m * Point::new(k.advance, 0.0)));
        let (mut top, mut bottom) = (o.y - em * 0.78, o.y + em * 0.22);
        if let Some((path, area)) = known.and_then(|k| k.outline.as_ref()).filter(|_| ink)
            && path.segments().next().is_some()
        {
            let [a, b, c, d, ..] = m.as_coeffs();
            let straight = b == 0.0 && c == 0.0 || a == 0.0 && d == 0.0;
            let area = if straight {
                m.transform_rect_bbox(*area)
            } else {
                (m * path).bounding_box()
            };
            if area.is_finite() && area.height() > 0.05 {
                (top, bottom) = (area.y0, area.y1);
            }
        }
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
}

#[derive(Default)]
struct Collector {
    known: Glyphs,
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
        let placed = self.known.placed(glyph, transform * glyph_transform, true);
        self.glyphs.extend(placed);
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
pub(super) fn walk<'a>(
    page: &'a PdfPage<'a>,
    (sx, sy): (f64, f64),
    cache: &InterpreterCache<'a>,
    dev: &mut impl Device<'a>,
) {
    let (w, h) = page.render_dimensions();
    let initial = Affine::scale_non_uniform(sx, sy) * page.initial_transform(true).to_kurbo();
    let bbox = Rect::new(0.0, 0.0, (w as f64 * sx).max(1.0), (h as f64 * sy).max(1.0));
    let mut ctx = Context::new(
        initial,
        bbox,
        cache,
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
    walk(page, (sx, sy), &InterpreterCache::new(), &mut dev);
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

    /// One page that draws `content` with these objects, which start at number 5.
    fn page(content: &str, resources: &str, more: &[(String, String)]) -> Vec<u8> {
        use lopdf::{Dictionary, Document, Object, Stream};
        let dict = |s: &str| -> Dictionary {
            let content = format!("/X <<{s}>> DP").into_bytes();
            let content = lopdf::content::Content::decode(&content).unwrap();
            content.operations[0].operands[1].as_dict().unwrap().clone()
        };
        let mut doc = Document::with_version("1.5");
        let all = format!("/Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]/Resources<<{resources}>>");
        let mut add = |n: u32, o: Object| doc.objects.insert((n, 0), o);
        add(1, dict("/Type/Catalog/Pages 2 0 R").into());
        add(2, dict("/Type/Pages/Kids[3 0 R]/Count 1").into());
        let mut only = dict(&all);
        only.set("Contents", Object::Reference((4, 0)));
        add(3, only.into());
        add(4, Stream::new(Dictionary::new(), content.into()).into());
        for (i, (head, body)) in more.iter().enumerate() {
            let stream = Stream::new(dict(head), body.clone().into_bytes());
            add(5 + i as u32, stream.into());
        }
        doc.max_id = 5 + more.len() as u32;
        doc.trailer.set("Root", Object::Reference((1, 0)));
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    /// Forms that draw themselves or each other, and patterns and letters made of themselves, were
    /// 2^50 steps of work or had no end.
    #[test]
    fn drawings_inside_themselves_come_to_an_end() {
        const FORM: &str = "/Type/XObject/Subtype/Form/BBox[0 0 200 200]";
        const FONT: &str = "/Font<</F<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>";
        let words = "BT /F 12 Tf 10 100 Td (hello) Tj ET";
        let chain = |n: usize| -> Vec<(String, String)> {
            let one = |i: usize| match i + 1 == n {
                true => (format!("{FORM}/Resources<<{FONT}>>"), words.to_owned()),
                false => (
                    format!("{FORM}/Resources<</XObject<</A {} 0 R>>>>", i + 6),
                    "/A Do /A Do".to_owned(),
                ),
            };
            (0..n).map(one).collect()
        };
        let top = "/XObject<</A 5 0 R>>";
        let text = |pdf: Vec<u8>| super::text_of_file(pdf).unwrap();
        // Four levels are drawn whole.
        let found = text(page("/A Do", top, &chain(4)));
        assert_eq!(found.matches("hello").count(), 8, "{found}");
        let started = std::time::Instant::now();
        let _ = text(page("/A Do", top, &chain(45)));
        println!("forms of forms: {:?}", started.elapsed());
        let own = format!("{FORM}/Resources<<{FONT}/XObject<</A 5 0 R>>>>");
        let own = page("/A Do", top, &[(own, format!("{words} /A Do /A Do"))]);
        assert_eq!(text(own).matches("hello").count(), 1);

        let png = |pdf: Vec<u8>| {
            crate::engine::pdf_io::render_pdf_asset_thumb_png(pdf.into(), 0, 200).unwrap()
        };
        let fill = "/Pattern cs /P scn 0 0 200 200 re f";
        let pattern = "/PatternType 1/PaintType 1/TilingType 1/BBox[0 0 50 50]/XStep 50/YStep 50\
                       /Resources<</Pattern<</P 5 0 R>>>>";
        png(page(
            fill,
            "/Pattern<</P 5 0 R>>",
            &[(pattern.to_owned(), fill.to_owned())],
        ));
        let font = "/Font<</F<</Type/Font/Subtype/Type3/FontBBox[0 0 1 1]/FontMatrix[1 0 0 1 0 0]\
                    /CharProcs<</a 5 0 R>>/Encoding<</Differences[97/a]>>/FirstChar 97/LastChar 97\
                    /Widths[1]>>>>";
        let letter = "BT /F 12 Tf (aa) Tj ET";
        let body = format!("1 0 d0 0 0 1 1 re f {letter}");
        png(page(letter, font, &[(String::new(), body)]));
        println!("all: {:?}", started.elapsed());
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
