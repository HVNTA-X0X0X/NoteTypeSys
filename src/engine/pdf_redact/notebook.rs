//! Redaction in a notebook: which files its boxes lie on, and those files without what is under them.
//!
//! The words of a PDF page are in its file, and those of a scan in its picture. So the file itself is
//! changed, also where another page of the notebook shows the same part of it. Everything that
//! leaves the program goes through [`safe`]: also a notebook that was redacted when boxes only
//! covered what is below.

use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, Weak};

use ::image::{DynamicImage, ImageFormat};
use hayro::vello_cpu::kurbo::{Affine, Vec2};
use uuid::Uuid;

use super::super::pdf_io::PT_PER_MM;
use super::{Area, Cover, Place, Report, image, redact};
use crate::model::archive::{AssetMap, NotebookAssets};
use crate::model::document::{Notebook, OutlineItem, Page, PdfTextSpan};
use crate::model::ink::{Aabb, PageImage};

/// Stands for a title that repeated what was taken out.
pub(super) const BLACKED: &str = "\u{2588}\u{2588}\u{2588}\u{2588}\u{2588}";

/// A redaction box and the file it lies on.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// The box, and the page it is on.
    pub id: Uuid,
    pub page: Uuid,
    pub asset: String,
    spot: Spot,
    fill: [u8; 3],
}

#[derive(Clone, Debug, PartialEq)]
enum Spot {
    Pdf(usize, Place),
    /// How the picture lies on the page, and the box there.
    Picture(Affine, Area),
}

/// All boxes of a notebook that lie on a PDF or on a picture.
pub fn marks_of(nb: &Notebook) -> Vec<Mark> {
    let away = nb.deleted_pages.iter().map(|d| &d.page);
    let mut out = Vec::new();
    for page in nb.pages.iter().chain(away) {
        for red in page.redactions.iter().filter(|r| r.applied) {
            let mut add = |asset: &str, spot| {
                out.push(Mark {
                    id: red.id,
                    page: page.id,
                    asset: asset.to_owned(),
                    spot,
                    fill: [red.fill_color.r, red.fill_color.g, red.fill_color.b],
                });
            };
            if let Some(index) = page.pdf_page_index {
                let place = on_sheet(page, red.rect_mm);
                add(
                    page.pdf_asset.as_deref().unwrap_or("source.pdf"),
                    Spot::Pdf(index, place),
                );
            }
            let (w, h) = page.effective_dimensions_mm();
            let paper = page.background_asset.as_ref().map(|key| PageImage {
                asset_name: key.clone(),
                x: (w - page.width_mm) / 2.0,
                y: (h - page.height_mm) / 2.0,
                width: page.width_mm,
                height: page.height_mm,
                rotation_deg: page.rotation_deg as f32,
                ..Default::default()
            });
            let [x0, y0, x1, y1] = red.rect_mm.map(f64::from);
            // With y up, as in a PDF
            let area = Area::new((x0, -y0), (x1, -y1));
            for picture in paper.iter().chain(&page.images) {
                let at = placed(picture);
                let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
                let corners = corners.map(|p| at * hayro::vello_cpu::kurbo::Point::from(p));
                let xs = corners.map(|p| p.x);
                let ys = corners.map(|p| p.y);
                let low = |v: [f64; 4]| v.into_iter().fold(f64::INFINITY, f64::min);
                let high = |v: [f64; 4]| v.into_iter().fold(f64::NEG_INFINITY, f64::max);
                if area.meets(&Area::new((low(xs), low(ys)), (high(xs), high(ys)))) {
                    add(&picture.asset_name, Spot::Picture(at, area));
                }
            }
        }
    }
    out
}

/// From a box on the page as it is shown, which may be turned, to the PDF page that lies on it.
pub(in crate::engine) fn on_sheet(page: &Page, [x0, y0, x1, y1]: [f32; 4]) -> Place {
    let (w, h) = (f64::from(page.width_mm), f64::from(page.height_mm));
    let back = |x: f32, y: f32| {
        let (x, y) = (f64::from(x), f64::from(y));
        let (x, y) = match page.rotation_deg % 360 {
            90 => (y, h - x),
            180 => (w - x, h - y),
            270 => (w - y, x),
            _ => (x, y),
        };
        (x * f64::from(PT_PER_MM), (h - y) * f64::from(PT_PER_MM))
    };
    let size = [w, h].map(|v| v * f64::from(PT_PER_MM));
    Place::Sheet(Area::new(back(x0, y0), back(x1, y1)), size)
}

/// The whole picture on the page, also what is cropped away, as in an exported PDF.
fn placed(im: &PageImage) -> Affine {
    let v = f64::from;
    let (w, h) = (v(im.width), v(im.height));
    let [u0, v0, u1, v1] = im.crop_uv.unwrap_or([0.0, 0.0, 1.0, 1.0]).map(v);
    let (full_w, full_h) = (w / (u1 - u0).max(1e-4), h / (v1 - v0).max(1e-4));
    let middle = Vec2::new(v(im.x) + w / 2.0, -(v(im.y) + h / 2.0));
    Affine::translate(middle)
        * Affine::rotate(-v(im.rotation_deg).to_radians())
        * Affine::new([
            full_w,
            0.0,
            0.0,
            full_h,
            -w / 2.0 - u0 * full_w,
            h / 2.0 + v0 * full_h - full_h,
        ])
}

/// A file with boxes on it, and what became of it.
pub struct Cleaned {
    pub asset: String,
    pub from: Arc<Vec<u8>>,
    pub result: Result<(Arc<Vec<u8>>, Report), String>,
}

/// What was worked out lately: the file it was for, the boxes on it, and the answer. Saving, the
/// copy beside the notebook and an export all ask for the same.
type Known = (Weak<Vec<u8>>, u64, Result<(Arc<Vec<u8>>, Report), String>);
static KNOWN: Mutex<VecDeque<Known>> = Mutex::new(VecDeque::new());

/// The files that `marks` lie on, without what is under them.
pub fn clean(marks: &[Mark], assets: &AssetMap) -> Vec<Cleaned> {
    let mut names: Vec<&str> = marks.iter().map(|m| m.asset.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    let files = names.into_iter().filter_map(|asset| {
        let from = Arc::clone(assets.get_arc(asset)?);
        let on: Vec<&Mark> = marks.iter().filter(|m| m.asset == asset).collect();
        Some(Cleaned {
            asset: asset.to_owned(),
            result: one(&from, &on),
            from,
        })
    });
    files.collect()
}

fn one(from: &Arc<Vec<u8>>, marks: &[&Mark]) -> Result<(Arc<Vec<u8>>, Report), String> {
    let mut hasher = rustc_hash::FxHasher::default();
    for m in marks {
        format!("{:?} {:?}", m.spot, m.fill).hash(&mut hasher);
    }
    let boxes = hasher.finish();
    // Held on purpose while the work is done: whoever asks for the same at once gets this answer.
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    known.retain(|k| k.0.strong_count() > 0);
    let old = known
        .iter()
        .find(|k| k.1 == boxes && k.0.as_ptr() == Arc::as_ptr(from));
    if let Some(old) = old {
        return old.2.clone();
    }
    let work = || {
        let covers: Vec<Cover> = marks
            .iter()
            .filter_map(|m| match m.spot {
                Spot::Pdf(page, place) => Some(Cover {
                    page,
                    place,
                    fill: m.fill,
                }),
                Spot::Picture(..) => None,
            })
            .collect();
        if covers.is_empty() {
            black_out(from, marks)
        } else {
            redact(from, &covers)
        }
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err("The PDF is damaged".into()));
    if let Ok((new, _)) = &result
        && !Arc::ptr_eq(new, from)
    {
        // The result needs no work of its own.
        let done = (Arc::clone(new), Report::default());
        known.push_back((Arc::downgrade(new), boxes, Ok(done)));
    }
    known.push_back((Arc::downgrade(from), boxes, result.clone()));
    while known.len() > 6 {
        known.pop_front();
    }
    result
}

/// A picture with the boxes painted into it.
fn black_out(from: &Arc<Vec<u8>>, marks: &[&Mark]) -> Result<(Arc<Vec<u8>>, Report), String> {
    let mut report = Report::default();
    let broken = "A picture under a box cannot be read";
    let photo = matches!(::image::guess_format(from), Ok(ImageFormat::Jpeg));
    let mut picture = ::image::load_from_memory(from).map_err(|_| broken)?;
    let size = (picture.width(), picture.height());
    for m in marks {
        let Spot::Picture(at, area) = m.spot else {
            continue;
        };
        for rows in image::covered(at, size, &[area]) {
            if !image::faint(&picture, &rows, photo) {
                report.changed = true;
                image::paint(&mut picture, &rows, m.fill);
            }
        }
    }
    if !report.changed {
        return Ok((Arc::clone(from), report));
    }
    let bytes = if photo {
        image::jpeg(&picture)?
    } else {
        png(&picture)?
    };
    Ok((Arc::new(bytes), report))
}

fn png(picture: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    let done = picture.write_to(&mut out, ImageFormat::Png);
    done.map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// The notebook without anything that lies under its boxes, or `None` if it has no boxes. It fails
/// when that cannot be done, and then nothing may leave the program.
pub fn safe(
    nb: &Notebook,
    assets: &AssetMap,
) -> Result<Option<(Notebook, NotebookAssets)>, String> {
    if nb
        .pages
        .iter()
        .chain(nb.deleted_pages.iter().map(|d| &d.page))
        .any(|p| p.redactions.iter().any(|r| !r.applied))
    {
        return Err("Pending redactions must be resolved before export".into());
    }
    safe_draft(nb, assets)
}

/// Internal save only. Pending boxes are preserved as pending, not treated as secure.
pub fn safe_draft(
    nb: &Notebook,
    assets: &AssetMap,
) -> Result<Option<(Notebook, NotebookAssets)>, String> {
    let boxed = |p: &Page| p.redactions.iter().any(|r| r.applied);
    if !nb.pages.iter().any(boxed) && !nb.deleted_pages.iter().any(|d| boxed(&d.page)) {
        return Ok(None);
    }
    let mut nb = nb.clone();
    let mut files = assets.clone();
    let marks = marks_of(&nb);
    if marks
        .iter()
        .any(|mark| assets.get_arc(&mark.asset).is_none())
    {
        return Err("A file under a redaction box is missing".into());
    }
    for done in clean(&marks, assets) {
        let (bytes, report) = done
            .result
            .map_err(|e| format!("What is under a redaction box could not be removed: {e}"))?;
        files.insert_arc(done.asset, bytes);
        forget(&mut nb, &report);
    }
    let away = nb.deleted_pages.iter_mut().map(|d| &mut d.page);
    for page in nb.pages.iter_mut().chain(away) {
        let done = page.redactions.iter().filter(|r| r.applied);
        let boxes: Vec<[f32; 4]> = done.map(|r| r.rect_mm).collect();
        boxes.into_iter().for_each(|b| strip_text(page, b));
    }
    Ok(Some((nb, NotebookAssets { files })))
}

/// Takes what was found under the boxes out of the outline and the form of the notebook as well.
/// Returns whether the outline has changed.
pub fn forget(nb: &mut Notebook, report: &Report) -> bool {
    fn walk(items: &mut [OutlineItem], words: &[String]) -> bool {
        let mut changed = false;
        for item in items {
            if super::repeats(&item.title, words) {
                item.title = BLACKED.to_owned();
                changed = true;
            }
            changed |= walk(&mut item.children, words);
        }
        changed
    }
    let changed = walk(&mut nb.outline, &report.words);
    for field in &report.fields {
        nb.pdf_form_values.remove(field);
    }
    changed
}

fn bounds(r: [f32; 4]) -> Aabb {
    Aabb {
        min_x: r[0].min(r[2]),
        min_y: r[1].min(r[3]),
        max_x: r[0].max(r[2]),
        max_y: r[1].max(r[3]),
    }
}

/// Takes the words under a box out of what is kept for searching and copying.
pub fn strip_text(page: &mut Page, rect_mm: [f32; 4]) {
    let area = bounds(rect_mm);
    let turned = !page.rotation_deg.is_multiple_of(360);
    // Lists that stay the same stay shared, so that the page need not be saved again.
    if page
        .pdf_text_spans
        .iter()
        .any(|s| left(s, &area, turned).is_some())
    {
        let spans = page.pdf_text_spans.iter();
        let kept = spans.flat_map(|s| left(s, &area, turned).unwrap_or_else(|| vec![s.clone()]));
        page.pdf_text_spans = Arc::new(kept.collect());
    }
    if page.pdf_links.iter().any(|l| area.intersects(&l.rect)) {
        Arc::make_mut(&mut page.pdf_links).retain(|l| !area.intersects(&l.rect));
    }
    page.recognized_ink.retain(|s| !area.intersects(&s.bounds));
    page.ocr_spans.retain(|s| !area.intersects(&s.bounds));
    page.math_results.retain(|m| !area.intersects(&m.bounds));
    for im in &mut page.images {
        let (w, h) = (im.width / 2.0, im.height / 2.0);
        let (sin, cos) = im.rotation_deg.to_radians().sin_cos();
        let (sin, cos) = (sin.abs(), cos.abs());
        let (rx, ry) = (w * cos + h * sin, w * sin + h * cos);
        let place = Aabb::from_rect(im.x + w - rx, im.y + h - ry, rx * 2.0, ry * 2.0);
        if area.intersects(&place) {
            // Which of the words are under the box is not known.
            im.ocr_text = None;
            im.latex_source = None;
            im.molecule = None;
        }
    }
}

/// What is left of a line of text, or `None` if the box takes nothing from it.
fn left(s: &PdfTextSpan, area: &Aabb, turned: bool) -> Option<Vec<PdfTextSpan>> {
    let count = s.text.chars().count();
    if turned {
        // Only where the line begins is known then.
        let long = s.width_mm.max(count as f32 * s.font_size_pt * 0.2);
        let around = Aabb::from_rect(s.x_mm - long, s.y_mm - long, long * 2.0, long * 2.0);
        return area.intersects(&around).then(Vec::new);
    }
    if s.width_mm <= 0.0 || s.offsets_mm.len() != count + 1 {
        // Older notebooks have lines whose place was guessed.
        let h = (s.font_size_pt * 0.3527).max(2.5);
        let w = (count as f32 * h * 0.55).max(3.0);
        let place = Aabb::from_rect(s.x_mm, (s.y_mm - h).max(0.0), w, h);
        return area.intersects(&place).then(Vec::new);
    }
    let rim = s.height_mm * 0.15;
    if area.max_y <= s.y_mm + rim || area.min_y >= s.y_mm + s.height_mm - rim {
        return None;
    }
    let under = |i: usize| {
        let (a, b) = (s.x_mm + s.offsets_mm[i], s.x_mm + s.offsets_mm[i + 1]);
        let rim = (b - a) * 0.08;
        area.min_x < b - rim && area.max_x > a + rim
    };
    if !(0..count).any(under) {
        return None;
    }
    let letters: Vec<char> = s.text.chars().collect();
    let mut out = Vec::new();
    let mut from = 0;
    for i in 0..=count {
        if i < count && !under(i) {
            continue;
        }
        let text: String = letters[from..i].iter().collect();
        if !text.trim().is_empty() {
            let start = s.offsets_mm[from];
            let offsets: Vec<f32> = s.offsets_mm[from..=i].iter().map(|o| o - start).collect();
            out.push(PdfTextSpan {
                x_mm: s.x_mm + start,
                text,
                width_mm: s.offsets_mm[i] - start,
                offsets_mm: offsets,
                ..s.clone()
            });
        }
        from = i + 1;
    }
    Some(out)
}

/// Where `words` stand: for every page, by its id, the boxes that cover them.
pub fn find(nb: &Notebook, assets: &AssetMap, words: &str) -> Vec<(Uuid, Vec<[f32; 4]>)> {
    let small = |c: char| c.to_lowercase().next().unwrap_or(c);
    let words: Vec<char> = words.trim().chars().map(small).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let text: String = words.iter().collect();
    // Large PDFs are opened without reading all their text, and a turned page has no exact places.
    let unread = |p: &Page| {
        let name = p.pdf_asset.as_deref().unwrap_or("source.pdf");
        p.pdf_page_index.is_some()
            && (p.pdf_text_spans.is_empty() || !p.rotation_deg.is_multiple_of(360))
            && assets.get_arc(name).is_some()
    };
    let mut names: Vec<&str> = nb
        .pages
        .iter()
        .filter(|p| unread(p))
        .map(|p| p.pdf_asset.as_deref().unwrap_or("source.pdf"))
        .collect();
    names.sort_unstable();
    names.dedup();
    let open = |n| Some((n, super::open(assets.get_arc(n)?)?));
    let files: Vec<_> = names.into_iter().filter_map(open).collect();
    let found = super::each(&nb.pages, |page| {
        let name = page.pdf_asset.as_deref().unwrap_or("source.pdf");
        let file = files.iter().find(|f| f.0 == name).filter(|_| unread(page));
        let mut out = match (file, page.pdf_page_index) {
            (Some((_, pdf)), Some(index)) => {
                let size = (page.width_mm, page.height_mm);
                let read = || super::super::pdf_text::extract_spans(pdf, index, size);
                let spans = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read));
                let mut rects = in_lines(&spans.unwrap_or_default(), &words, small);
                rects.iter_mut().for_each(|r| turn(page, r));
                rects
            }
            _ => in_lines(&page.pdf_text_spans, &words, small),
        };
        let has = |t: &str| t.chars().map(small).collect::<String>().contains(&text);
        let all = |b: &Aabb| [b.min_x, b.min_y, b.max_x, b.max_y];
        let boxes = page.text_boxes.iter().filter(|t| has(&t.text));
        out.extend(boxes.map(|t| [t.x, t.y, t.x + t.width, t.y + t.height]));
        let notes = page
            .sticky_notes
            .iter()
            .filter(|n| has(&n.text) || has(&n.title));
        out.extend(notes.map(|n| [n.x, n.y, n.x + n.width, n.y + n.height]));
        let read = page.ocr_spans.iter().filter(|s| has(&s.text));
        out.extend(read.map(|s| all(&s.bounds)));
        let ink = page.recognized_ink.iter().filter(|s| has(&s.text));
        out.extend(ink.map(|s| all(&s.bounds)));
        (page.id, out)
    });
    found.into_iter().filter(|f| !f.1.is_empty()).collect()
}

/// A box on the unturned page, turned with it.
fn turn(page: &Page, r: &mut [f32; 4]) {
    let mut h = page.height_mm;
    let mut w = page.width_mm;
    for _ in 0..page.rotation_deg % 360 / 90 {
        let [x0, y0, x1, y1] = *r;
        *r = [h - y1, x0, h - y0, x1];
        (w, h) = (h, w);
    }
}

/// The places of `words` in lines of text. A change of font splits a line into several runs.
fn in_lines(spans: &[PdfTextSpan], words: &[char], small: impl Fn(char) -> char) -> Vec<[f32; 4]> {
    let mut line: Vec<(char, Option<[f32; 4]>)> = Vec::new();
    let mut out = Vec::new();
    let search = |line: &mut Vec<(char, Option<[f32; 4]>)>, out: &mut Vec<[f32; 4]>| {
        let mut at = 0;
        while at + words.len() <= line.len() {
            let part = &line[at..at + words.len()];
            if !part.iter().map(|p| p.0).eq(words.iter().copied()) {
                at += 1;
                continue;
            }
            let places = part.iter().filter_map(|p| p.1);
            out.extend(places.reduce(|a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            }));
            at += words.len();
        }
        line.clear();
    };
    let mut last: Option<&PdfTextSpan> = None;
    for s in spans {
        let count = s.text.chars().count();
        let known = s.width_mm > 0.0 && s.offsets_mm.len() == count + 1;
        let size = (s.font_size_pt * 0.352_8).max(1.0);
        let gap = last.map(|l| s.x_mm - l.x_mm - l.width_mm);
        let level =
            |l: &PdfTextSpan| (s.y_mm + s.height_mm - l.y_mm - l.height_mm).abs() < size * 0.5;
        let goes_on =
            known && last.is_some_and(level) && gap.is_some_and(|g| g > -size && g < size * 3.0);
        if !goes_on {
            search(&mut line, &mut out);
        } else if gap.is_some_and(|g| g > size * 0.15)
            && line.last().is_some_and(|l| l.0 != ' ')
            && !s.text.starts_with(' ')
        {
            line.push((' ', None));
        }
        for (i, c) in s.text.chars().enumerate() {
            let place = if known {
                let x = |i: usize| s.x_mm + s.offsets_mm[i];
                [x(i), s.y_mm, x(i + 1), s.y_mm + s.height_mm]
            } else {
                // The whole line, whose place was guessed in older notebooks
                let h = (s.font_size_pt * 0.3527).max(3.0);
                let w = (count as f32 * h * 0.55).max(4.0);
                [s.x_mm, (s.y_mm - h).max(0.0), s.x_mm + w, s.y_mm + 0.5]
            };
            line.push((small(c), Some(place)));
        }
        last = known.then_some(s);
    }
    search(&mut line, &mut out);
    out
}
