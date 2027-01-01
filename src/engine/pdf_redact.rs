//! Taking out of a PDF what lies under a redaction box, not only covering it.
//!
//! The drawing commands of a marked page are written again without the letters, lines and pixels
//! under its marks; everything else stays where it was. Then the result is read once more, with the
//! program that draws the pages as well. If a page has something this cannot take apart, or anything
//! is still found, the page becomes a picture with the boxes painted in. Pages without marks are not
//! touched. The file is written new, so that no older state of it stays inside.

#[path = "pdf_redact/content.rs"]
mod content;
#[path = "pdf_redact/font.rs"]
mod font;
#[path = "pdf_redact/image.rs"]
mod image;
#[path = "pdf_redact/notebook.rs"]
mod notebook;
#[path = "pdf_redact/widths.rs"]
mod widths;

pub(super) use notebook::on_sheet;
pub use notebook::{Cleaned, Mark, clean, find, forget, marks_of, safe, safe_draft, strip_text};

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use hayro::hayro_interpret::font::Glyph;
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Device, GlyphDrawMode, Image, InterpreterCache, Paint, PathDrawMode,
    SoftMask,
};
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::kurbo::{Affine, BezPath, Point};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use rustc_hash::{FxHashMap, FxHashSet};

use super::pdf_files::{Source, entry, follow, list, save, sub};
use super::pdf_io::render_open_page;
use super::pdf_objects::{Geometry, inherited};

/// A rectangle, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Area {
    pub fn new(a: (f64, f64), b: (f64, f64)) -> Self {
        Self {
            x0: a.0.min(b.0),
            y0: a.1.min(b.1),
            x1: a.0.max(b.0),
            y1: a.1.max(b.1),
        }
    }

    fn corners(&self) -> [Point; 4] {
        let Self { x0, y0, x1, y1 } = *self;
        [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(Point::from)
    }

    fn inset2(&self, x: f64, y: f64) -> Self {
        Self {
            x0: self.x0 + x,
            y0: self.y0 + y,
            x1: self.x1 - x,
            y1: self.y1 - y,
        }
    }

    fn inset(&self, by: f64) -> Self {
        self.inset2(by, by)
    }

    fn holds(&self, p: Point) -> bool {
        p.x > self.x0 && p.x < self.x1 && p.y > self.y0 && p.y < self.y1
    }

    fn covers(&self, o: &Self) -> bool {
        self.x0 <= o.x0 && self.y0 <= o.y0 && self.x1 >= o.x1 && self.y1 >= o.y1
    }

    fn meets(&self, o: &Self) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }

    /// How far along the line from `a` to `b` it goes into this area and out again.
    fn crossed(&self, a: Point, b: Point) -> Vec<f64> {
        let (mut from, mut to) = (0.0_f64, 1.0_f64);
        let ways = [
            (a.x, b.x - a.x, self.x0, self.x1),
            (a.y, b.y - a.y, self.y0, self.y1),
        ];
        for (start, way, low, high) in ways {
            if way.abs() < 1e-12 {
                if start <= low || start >= high {
                    return Vec::new();
                }
                continue;
            }
            let (t0, t1) = ((low - start) / way, (high - start) / way);
            from = from.max(t0.min(t1));
            to = to.min(t0.max(t1));
        }
        if from >= to {
            return Vec::new();
        }
        let inner = |t: &f64| *t > 1e-9 && *t < 1.0 - 1e-9;
        [from, to].into_iter().filter(inner).collect()
    }
}

/// Where a box is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// In the coordinates of the PDF page.
    #[cfg_attr(not(test), allow(dead_code))]
    Page(Area),
    /// On a sheet of this size, on which the page lies upright, from its lower left corner.
    Sheet(Area, [f64; 2]),
}

/// A box over a page of a PDF; pages count from 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cover {
    pub page: usize,
    pub place: Place,
    pub fill: [u8; 3],
}

/// What was done.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Whether there was anything to take out.
    pub changed: bool,
    /// Pages that had to become pictures.
    pub pictures: Vec<usize>,
    /// Words that were taken out, as far as they could be read.
    pub words: Vec<String>,
    /// Names of form fields that were taken out.
    pub fields: Vec<String>,
}

/// A stream unpacked, also when its settings are written elsewhere in the file.
fn plain(doc: &Document, s: &Stream) -> Result<Vec<u8>, String> {
    if entry(doc, &s.dict, b"Filter").is_none() {
        return Ok(s.content.clone());
    }
    let deep = |o: &Object| match follow(doc, o) {
        Object::Array(a) => Object::Array(a.iter().map(|o| follow(doc, o).clone()).collect()),
        o => o.clone(),
    };
    let mut dict = Dictionary::new();
    for key in [&b"Filter"[..], b"DecodeParms"] {
        if let Some(o) = entry(doc, &s.dict, key) {
            dict.set(key, deep(o));
        }
    }
    let new = Stream::new(dict, s.content.clone());
    // Far more than any page has, but a file made to fill the memory stops here.
    let most = 1 << 30;
    let data = new.decompressed_content_with_limit(most);
    data.map_err(|_| "a part that cannot be unpacked".to_owned())
}

fn pack(raw: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut out = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    // Writing to memory does not fail.
    let _ = out.write_all(raw);
    out.finish().unwrap_or_default()
}

/// The boxes of one page.
struct Marked {
    index: usize,
    id: ObjectId,
    geometry: Geometry,
    areas: Vec<Area>,
    fills: Vec<[u8; 3]>,
}

impl Marked {
    /// Sorts the boxes by page. Boxes that lie in others are left out.
    fn all(doc: &Document, pages: &[ObjectId], covers: &[Cover]) -> Result<Vec<Self>, String> {
        let mut out: Vec<Self> = Vec::new();
        for c in covers {
            let id = *pages.get(c.page).ok_or("A page is missing in the PDF")?;
            let at = match out.iter().position(|m| m.index == c.page) {
                Some(i) => i,
                None => {
                    out.push(Self {
                        index: c.page,
                        id,
                        geometry: Geometry::read(doc, id).ok_or("A page has no size")?,
                        areas: Vec::new(),
                        fills: Vec::new(),
                    });
                    out.len() - 1
                }
            };
            let page = &mut out[at];
            let mut add = |a: Area| {
                if page.areas.iter().any(|o| o.covers(&a)) {
                    return;
                }
                let kept: Vec<bool> = page.areas.iter().map(|o| !a.covers(o)).collect();
                let mut keep = kept.iter();
                page.areas.retain(|_| *keep.next().unwrap_or(&true));
                let mut keep = kept.iter();
                page.fills.retain(|_| *keep.next().unwrap_or(&true));
                page.areas.push(a);
                page.fills.push(c.fill);
            };
            match c.place {
                Place::Page(a) => add(a),
                Place::Sheet(a, [w, h]) => {
                    let size = page.geometry.size.map(f64::from);
                    let back = page.geometry.upright().inverse();
                    let there = |x: f64, y: f64| {
                        let p = back * Point::new(x, y);
                        (p.x, p.y)
                    };
                    let on_page = |a: &Area| Area::new(there(a.x0, a.y0), there(a.x1, a.y1));
                    let first = on_page(&a);
                    // The page is stretched to the sheet on the screen, but not in an exported file.
                    let (x, y) = (size[0] / w.max(1.0), size[1] / h.max(1.0));
                    let other = ((size[0] - w).abs() > 1.0 || (size[1] - h).abs() > 1.0)
                        .then(|| on_page(&Area::new((a.x0 * x, a.y0 * y), (a.x1 * x, a.y1 * y))));
                    add(first);
                    other.into_iter().for_each(add);
                }
            }
        }
        Ok(out)
    }

    /// The boxes on the upright page, with y down.
    fn seen(&self) -> Vec<Area> {
        let up = self.geometry.upright();
        let h = f64::from(self.geometry.size[1]);
        let there = |x: f64, y: f64| {
            let p = up * Point::new(x, y);
            (p.x, h - p.y)
        };
        let turn = |a: &Area| Area::new(there(a.x0, a.y0), there(a.x1, a.y1));
        self.areas.iter().map(turn).collect()
    }
}

impl Geometry {
    fn upright(&self) -> Affine {
        Affine::new(self.matrix.map(f64::from))
    }
}

/// The letters under the boxes of a page as the program that draws it sees them.
struct Reader {
    areas: Vec<Area>,
    found: Vec<String>,
}

impl<'a> Device<'a> for Reader {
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
        let m = transform * glyph_transform;
        let middle = match glyph {
            Glyph::Outline(g) => {
                m * Point::new(f64::from(g.advance_width().unwrap_or(500.0)) / 2.0, 250.0)
            }
            // The scale of these is their own, so only where they begin is known.
            Glyph::Type3(_) => m * Point::ZERO,
        };
        let edge = if matches!(glyph, Glyph::Type3(_)) {
            1.0
        } else {
            0.1
        };
        for (area, found) in self.areas.iter().zip(&mut self.found) {
            if area.inset(edge).holds(middle) {
                match glyph.as_unicode() {
                    Some(BfString::Char(c)) => found.push(c),
                    Some(BfString::String(s)) => found.push_str(&s),
                    None => found.push('\u{fffd}'),
                }
            }
        }
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: Affine) {}
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

fn open(bytes: &Arc<Vec<u8>>) -> Option<Pdf> {
    let made = || Pdf::new(Arc::clone(bytes)).ok();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(made)).ok()?
}

/// What can be read under each box of a page. `None` if the page cannot be read at all.
fn read_under(pdf: Option<&Pdf>, page: &Marked) -> Option<Vec<String>> {
    let sheet = pdf?.pages().get(page.index)?;
    let areas = page.seen();
    // Some files count in a unit of their own, and the reader does not.
    let scale = f64::from(sheet.render_dimensions().0) / f64::from(page.geometry.size[0]);
    let areas = areas.iter().map(|a| Area {
        x0: a.x0 * scale,
        y0: a.y0 * scale,
        x1: a.x1 * scale,
        y1: a.y1 * scale,
    });
    let areas: Vec<Area> = areas.collect();
    let mut reader = Reader {
        found: vec![String::new(); areas.len()],
        areas,
    };
    let go = || super::pdf_text::walk(sheet, (1.0, 1.0), &InterpreterCache::new(), &mut reader);
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(go)).ok()?;
    Some(reader.found)
}

/// The commands of a page and its resources.
fn drawing(doc: &Document, id: ObjectId) -> Result<(Vec<u8>, Dictionary), String> {
    let mut data = Vec::new();
    for part in doc.get_page_contents(id) {
        if let Ok(s) = doc.get_object(part).and_then(Object::as_stream) {
            data.extend(plain(doc, s)?);
            data.push(b'\n');
        }
    }
    let resources = inherited(doc, id, b"Resources").map(|o| follow(doc, o));
    let resources = resources.and_then(|o| o.as_dict().ok()).cloned();
    Ok((data, resources.unwrap_or_default()))
}

/// What became of the commands of a page.
enum Done {
    /// Nothing was under the boxes.
    Same,
    New(Box<New>),
    /// They have something that cannot be taken apart.
    #[cfg_attr(not(test), allow(dead_code))]
    Closed(String),
}

struct New {
    data: Vec<u8>,
    resources: Dictionary,
    objects: Vec<(ObjectId, Object)>,
    tags: FxHashSet<i64>,
}

fn cut(doc: &Document, page: &Marked, ids: &AtomicU32) -> Done {
    cut_mode(doc, page, ids, false)
}

fn cut_mode(doc: &Document, page: &Marked, ids: &AtomicU32, text_only: bool) -> Done {
    let mut cutter = content::Cutter::new(doc, &page.areas, ids);
    if text_only {
        cutter = cutter.text_only();
    }
    let made = drawing(doc, page.id).and_then(|(d, r)| cutter.page(&d, &r));
    match made {
        Ok(None) => Done::Same,
        Ok(Some(made)) => {
            let mut data = b"q\n".to_vec();
            data.extend(made.data);
            // The boxes come last, and nothing the page did before them may move them.
            data.extend(b"\nQ".repeat(made.open + 1));
            data.push(b'\n');
            if !text_only {
                data.extend(boxes(page));
            }
            Done::New(Box::new(New {
                data,
                resources: made.resources,
                objects: cutter.new,
                tags: cutter.tags,
            }))
        }
        Err(e) => Done::Closed(e),
    }
}

/// The boxes themselves, so that a gap in the text is no riddle in other programs either.
fn boxes(page: &Marked) -> Vec<u8> {
    let mut out = String::from("q\n");
    for (a, fill) in page.areas.iter().zip(&page.fills) {
        let [r, g, b] = fill.map(|v| f32::from(v) / 255.0);
        let (w, h) = (a.x1 - a.x0, a.y1 - a.y0);
        out += &format!("{r} {g} {b} rg {} {} {w} {h} re f\n", a.x0, a.y0);
    }
    out += "Q\n";
    out.into_bytes()
}

/// Works on all pages side by side. These are own threads, because this also runs while a lock is
/// held, and a thread of the shared pool would then take on work that waits for the same lock.
fn each<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let count = std::thread::available_parallelism().map_or(2, |n| n.get());
    let count = count.min(6).min(all.len());
    if count < 2 {
        return all.iter().map(work).collect();
    }
    let next = AtomicUsize::new(0);
    let one = || {
        let mut done = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            match all.get(i) {
                Some(x) => done.push((i, work(x))),
                None => return done,
            }
        }
    };
    let mut done: Vec<(usize, R)> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..count).map(|_| s.spawn(one)).collect();
        let parts = threads.into_iter().map(|t| match t.join() {
            Ok(part) => part,
            Err(e) => std::panic::resume_unwind(e),
        });
        parts.flatten().collect()
    });
    done.sort_unstable_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

/// Notes and form fields that lie under a box, by their numbers in the list of the page.
fn notes_under(doc: &Document, page: &Marked) -> Vec<usize> {
    let Ok(dict) = doc.get_dictionary(page.id) else {
        return Vec::new();
    };
    let under = |o: &Object| {
        let Ok(note) = follow(doc, o).as_dict() else {
            return false;
        };
        let side = |o| follow(doc, o).as_float_f64().unwrap_or(0.0);
        match list(doc, note, b"Rect") {
            [a, b, c, d] => {
                let place = Area::new((side(a), side(b)), (side(c), side(d)));
                let place = place.inset(0.3);
                page.areas.iter().any(|a| a.meets(&place))
            }
            // Without a place it cannot be told, so it goes.
            _ => true,
        }
    };
    let notes = list(doc, dict, b"Annots").iter().enumerate();
    notes.filter(|(_, o)| under(o)).map(|(i, _)| i).collect()
}

/// Takes notes and form fields off a page, with everything that belongs to them.
fn drop_notes(doc: &mut Document, id: ObjectId, gone: &[usize], fields: &mut Vec<String>) {
    let Ok(dict) = doc.get_dictionary(id) else {
        return;
    };
    let all = list(doc, dict, b"Annots").to_vec();
    let mut lost: FxHashSet<ObjectId> = gone
        .iter()
        .filter_map(|&i| all[i].as_reference().ok())
        .collect();
    // Answers to a note repeat it, and its window belongs to it.
    let belongs = |doc: &Document, o: &Object, lost: &FxHashSet<ObjectId>| {
        let Ok(d) = follow(doc, o).as_dict() else {
            return false;
        };
        [&b"IRT"[..], b"Parent"].iter().any(|k| {
            let to = d.get(k).and_then(Object::as_reference);
            to.is_ok_and(|to| lost.contains(&to))
        })
    };
    loop {
        let before = lost.len();
        let more = all.iter().filter(|o| belongs(doc, o, &lost));
        let more: Vec<ObjectId> = more.filter_map(|o| o.as_reference().ok()).collect();
        lost.extend(more);
        if lost.len() == before {
            break;
        }
    }
    let mut above = Vec::new();
    for note in gone
        .iter()
        .filter_map(|&i| follow(doc, &all[i]).as_dict().ok())
    {
        if entry(doc, note, b"Subtype").and_then(|o| o.as_name().ok()) == Some(b"Widget") {
            fields.extend(field_name(doc, note));
            above.extend(note.get(b"Parent").and_then(Object::as_reference));
        }
    }
    // The value is kept further up when a field has several places.
    let mut steps = 0;
    while let Some(up) = above.pop() {
        steps += 1;
        let Some(field) = doc.objects.get_mut(&up).and_then(|o| o.as_dict_mut().ok()) else {
            continue;
        };
        for key in [&b"V"[..], b"DV", b"RV"] {
            field.remove(key);
        }
        if steps < 1000 {
            above.extend(field.get(b"Parent").and_then(Object::as_reference));
        }
    }
    let kept = all
        .iter()
        .enumerate()
        .filter(|(i, o)| !gone.contains(i) && !o.as_reference().is_ok_and(|id| lost.contains(&id)));
    let kept: Vec<Object> = kept.map(|(_, o)| o.clone()).collect();
    if let Ok(page) = doc.get_dictionary_mut(id) {
        page.set("Annots", kept);
    }
    // Lists elsewhere may still name them, and a name for nothing means nothing.
    for id in lost {
        doc.objects.remove(&id);
    }
}

fn field_name(doc: &Document, field: &Dictionary) -> Option<String> {
    let mut parts = Vec::new();
    let mut at = Some(field);
    while let (Some(d), true) = (at, parts.len() < 32) {
        if let Some(Object::String(raw, _)) = entry(doc, d, b"T") {
            parts.push(super::pdf_files::text(&Object::string_literal(raw.clone())));
        }
        at = sub(doc, d, b"Parent");
    }
    parts.reverse();
    (!parts.is_empty()).then(|| parts.join("."))
}

/// Descriptions for screen readers say again what is on the page.
fn untell(doc: &mut Document, tags: &FxHashMap<ObjectId, Option<FxHashSet<i64>>>) {
    fn walk(
        doc: &Document,
        o: &Object,
        page: Option<ObjectId>,
        tags: &FxHashMap<ObjectId, Option<FxHashSet<i64>>>,
        seen: &mut FxHashSet<ObjectId>,
        out: &mut Vec<ObjectId>,
        depth: usize,
    ) -> bool {
        let id = o.as_reference().ok();
        if depth > 200 || id.is_some_and(|id| !seen.insert(id)) {
            return false;
        }
        let hit = |tag: Option<i64>, page: Option<ObjectId>| match page.and_then(|p| tags.get(&p)) {
            Some(Some(all)) => tag.is_some_and(|t| all.contains(&t)),
            // The whole page is a picture now.
            Some(None) => true,
            None => false,
        };
        match follow(doc, o) {
            Object::Integer(tag) => hit(Some(*tag), page),
            Object::Array(a) => {
                let one = |o| walk(doc, o, page, tags, seen, out, depth + 1);
                a.iter().map(one).fold(false, |a, b| a | b)
            }
            Object::Dictionary(d) => {
                let page = d.get(b"Pg").and_then(Object::as_reference).ok().or(page);
                if let Some(Object::Integer(tag)) = entry(doc, d, b"MCID") {
                    return hit(Some(*tag), page);
                }
                let below = d
                    .get(b"K")
                    .is_ok_and(|k| walk(doc, k, page, tags, seen, out, depth + 1));
                let hit = below || (!d.has(b"K") && hit(None, page));
                if hit {
                    out.extend(id);
                }
                hit
            }
            _ => false,
        }
    }
    let root = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"StructTreeRoot").ok());
    let Some(root) = root.cloned() else { return };
    let mut out = Vec::new();
    let mut seen = FxHashSet::default();
    walk(doc, &root, None, tags, &mut seen, &mut out, 0);
    for id in out {
        if let Ok(d) = doc.get_dictionary_mut(id) {
            content::SAYS.iter().for_each(|k| drop(d.remove(k)));
        }
    }
}

/// Whether a title repeats what was taken out.
fn repeats(title: &str, words: &[String]) -> bool {
    let bare = |s: &str| -> String {
        let letters = s.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    let title = bare(title);
    words.iter().map(|w| bare(w)).any(|w| {
        let long = |s: &str| s.chars().count() >= 4;
        long(&w) && title.contains(&w) || long(&title) && w.contains(&title)
    })
}

/// The outline and the facts about the file can repeat what was taken out.
fn unname(doc: &mut Document, words: &[String]) {
    let says = |doc: &Document, o: &Object| match follow(doc, o) {
        s @ Object::String(..) => repeats(&super::pdf_files::text(s), words),
        _ => false,
    };
    let mut quiet: Vec<(ObjectId, Vec<u8>)> = Vec::new();
    let info = doc.trailer.get(b"Info").and_then(Object::as_reference);
    if let Ok(info) = info
        && let Ok(d) = doc.get_dictionary(info)
    {
        let told = d.iter().filter(|(_, v)| says(doc, v));
        quiet.extend(told.map(|(k, _)| (info, k.clone())));
    }
    let outlines = doc.catalog().ok();
    let outlines = outlines.and_then(|c| c.get(b"Outlines").and_then(Object::as_reference).ok());
    let mut todo: Vec<ObjectId> = outlines.into_iter().collect();
    let mut seen = FxHashSet::default();
    while let Some(id) = todo.pop() {
        let Some(d) = doc.get_dictionary(id).ok().filter(|_| seen.insert(id)) else {
            continue;
        };
        if d.get(b"Title").is_ok_and(|t| says(doc, t)) {
            quiet.push((id, b"Title".to_vec()));
        }
        let next = [&b"First"[..], b"Next"].map(|k| d.get(k).and_then(Object::as_reference));
        todo.extend(next.into_iter().flatten());
    }
    let facts = doc.catalog().ok().and_then(|c| entry(doc, c, b"Metadata"));
    let told = facts.and_then(|m| plain(doc, m.as_stream().ok()?).ok());
    let told = told.is_some_and(|m| repeats(&String::from_utf8_lossy(&m), words));
    if told && let Ok(c) = doc.catalog_mut() {
        c.remove(b"Metadata");
    }
    for (id, key) in quiet {
        if let Ok(d) = doc.get_dictionary_mut(id) {
            // Black squares, as on the page
            d.set(key, super::pdf_files::pdf_text(notebook::BLACKED));
        }
    }
}

/// Turns a page into a picture of itself with the boxes painted in. Nothing it had stays.
fn picture(
    doc: &mut Document,
    pdf: Option<&Pdf>,
    page: &Marked,
    fields: &mut Vec<String>,
) -> Result<(), String> {
    const DPI: f32 = 300.0;
    let broken = "A page can neither be taken apart nor drawn";
    let sheet = pdf.and_then(|p| p.pages().get(page.index)).ok_or(broken)?;
    let wide = (sheet.render_dimensions().0 / 72.0 * DPI) as u32;
    let photo = render_open_page(sheet, page.index, wide).map_err(|_| broken)?;
    let mut photo = ::image::DynamicImage::ImageRgb8(photo);
    let [w, h] = page.geometry.size.map(f64::from);
    let (pw, ph) = (photo.width(), photo.height());
    let up = page.geometry.upright();
    let whole = Affine::new([w, 0.0, 0.0, h, 0.0, 0.0]);
    let place = up.inverse() * whole;
    for (area, fill) in page.areas.iter().zip(&page.fills) {
        for rows in image::covered(place, (pw, ph), &[*area]) {
            image::paint(&mut photo, &rows, *fill);
        }
    }
    let shown = Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(pw),
            "Height" => i64::from(ph), "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB",
            "Filter" => "DCTDecode",
        },
        image::jpeg(&photo)?,
    );
    let shown = doc.add_object(shown);
    let m = place.as_coeffs().map(|v| v.to_string()).join(" ");
    let data = format!("q {m} cm /Page Do Q\n");
    let data = doc.add_object(Stream::new(Dictionary::new(), data.into_bytes()));
    let notes = doc
        .get_dictionary(page.id)
        .map_or(0, |d| list(doc, d, b"Annots").len());
    drop_notes(doc, page.id, &(0..notes).collect::<Vec<_>>(), fields);
    let old = doc.get_dictionary_mut(page.id).map_err(|e| e.to_string())?;
    let mut new = Dictionary::new();
    let kept = [
        "Type", "Parent", "MediaBox", "CropBox", "Rotate", "UserUnit",
    ];
    for key in kept {
        if let Ok(o) = old.get(key.as_bytes()) {
            new.set(key, o.clone());
        }
    }
    new.set("Contents", data);
    new.set(
        "Resources",
        dictionary! { "XObject" => dictionary! { "Page" => shown } },
    );
    *old = new;
    Ok(())
}

/// Older states of a file stay in it when a program only adds its changes at the end.
fn has_history(bytes: &[u8]) -> bool {
    let ends = bytes.windows(9).filter(|w| *w == b"startxref");
    ends.count() > 1
}

/// The file without what lies under `covers`. If there is nothing under them, it comes back as it is.
pub fn redact(bytes: &Arc<Vec<u8>>, covers: &[Cover]) -> Result<(Arc<Vec<u8>>, Report), String> {
    let mut report = Report::default();
    if covers.is_empty() {
        return Ok((Arc::clone(bytes), report));
    }
    let Source { mut doc, pages, .. } = Source::open("PDF", bytes.to_vec())?;
    doc.trailer.remove(b"Encrypt");
    let marked = Marked::all(&doc, &pages, covers)?;
    let pdf = open(bytes);
    let ids = AtomicU32::new(doc.max_id + 1);
    let work = |page: &Marked| {
        let read = read_under(pdf.as_ref(), page);
        let done = match cut(&doc, page, &ids) {
            // The two do not agree on where things are.
            Done::Same
                if read
                    .as_ref()
                    .is_none_or(|v| v.iter().any(|w| !w.trim().is_empty())) =>
            {
                Done::Closed("text in an unexpected place".into())
            }
            done => done,
        };
        (read, notes_under(&doc, page), done)
    };
    let done = each(&marked, work);
    let same = |d: &(_, Vec<usize>, Done)| matches!(d.2, Done::Same) && d.1.is_empty();
    if done.iter().all(same) && !has_history(bytes) {
        return Ok((Arc::clone(bytes), report));
    }
    report.changed = true;
    doc.max_id = ids.into_inner();
    // A plain table at the end, which "Save a copy of the PDF" can add to by the rules.
    doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    for key in [
        &b"Type"[..],
        b"W",
        b"Index",
        b"Filter",
        b"DecodeParms",
        b"Length",
        b"XRefStm",
    ] {
        doc.trailer.remove(key);
    }
    let mut tags: FxHashMap<ObjectId, Option<FxHashSet<i64>>> = FxHashMap::default();
    let mut closed = Vec::new();
    for (page, (read, notes, done)) in marked.iter().zip(done) {
        report.words.extend(read.into_iter().flatten());
        if !notes.is_empty() {
            drop_notes(&mut doc, page.id, &notes, &mut report.fields);
        }
        match done {
            Done::Same => {}
            Done::New(new) => {
                doc.objects.extend(new.objects);
                let data = doc.add_object(Stream::new(
                    dictionary! { "Filter" => "FlateDecode" },
                    pack(&new.data),
                ));
                let dict = doc.get_dictionary_mut(page.id).map_err(|e| e.to_string())?;
                dict.set("Contents", data);
                dict.set("Resources", new.resources);
                // A small picture of the page, and what programs note about it
                for key in [&b"Thumb"[..], b"PieceInfo", b"Metadata"] {
                    dict.remove(key);
                }
                tags.insert(page.id, Some(new.tags));
            }
            Done::Closed(_) => closed.push(page),
        }
    }
    report.words.retain(|w| !w.trim().is_empty());
    let none = AtomicU32::new(doc.max_id + 1);
    let still = each(&marked, |page| {
        !matches!(cut(&doc, page, &none), Done::Same)
    });
    for (page, still) in marked.iter().zip(still) {
        if still && !closed.iter().any(|c| c.index == page.index) {
            closed.push(page);
        }
    }
    let mut out = Arc::default();
    // Once to write it, and once more if something is still found then.
    for round in 0..2 {
        for page in &closed {
            picture(&mut doc, pdf.as_ref(), page, &mut report.fields)?;
            report.pictures.push(page.index);
            tags.insert(page.id, None);
        }
        untell(&mut doc, &tags);
        if !report.words.is_empty() {
            unname(&mut doc, &report.words);
        }
        if !report.fields.is_empty() {
            drop_form_copy(&mut doc);
        }
        doc.prune_objects();
        out = Arc::new(save(&mut doc)?);
        let new = open(&out);
        let clear = |page: &Marked| {
            let read = read_under(new.as_ref(), page);
            read.is_some_and(|r| r.iter().all(|w| w.trim().is_empty()))
        };
        let clear = each(&marked, clear);
        closed = marked
            .iter()
            .zip(clear)
            .filter(|c| !c.1)
            .map(|c| c.0)
            .collect();
        if closed.is_empty() {
            break;
        }
        if round == 1 || closed.iter().any(|p| report.pictures.contains(&p.index)) {
            return Err("Something is still readable under a box".into());
        }
    }
    report.pictures.sort_unstable();
    Ok((out, report))
}

/// Remove editable glyphs from a private copy of a PDF, preserving graphics and images.
///
/// Unlike redaction this never rasterizes, paints a box, or deletes annotations. If the source
/// cannot be edited and independently read back, fail rather than leave the original words
/// underneath a replacement. The original notebook asset is not mutated.
pub(super) fn remove_text(
    bytes: &Arc<Vec<u8>>,
    covers: &[Cover],
    expected: &[String],
) -> Result<Arc<Vec<u8>>, String> {
    if covers.len() != expected.len() {
        return Err("Invalid PDF replacement plan".into());
    }
    if covers.is_empty() {
        return Ok(Arc::clone(bytes));
    }
    let Source { mut doc, pages, .. } = Source::open("PDF", bytes.to_vec())?;
    let marked = Marked::all(&doc, &pages, covers)?;
    let pdf = open(bytes).ok_or("The PDF text cannot be read")?;
    let ids = AtomicU32::new(doc.max_id + 1);
    let jobs = each(&marked, |page| {
        let before = read_under(Some(&pdf), page).ok_or("The PDF text cannot be read")?;
        if !before.iter().any(|text| !text.trim().is_empty()) {
            return Err("No editable PDF text was found in the selection".to_owned());
        }
        // Do not remove additional words if an old selection box covered more than the user
        // selected. Whitespace is ignored because PDF extractors infer gaps differently.
        let normalize = |s: &str| -> String { s.chars().filter(|c| !c.is_whitespace()).collect() };
        let mut actual: Vec<_> = before.iter().map(|t| normalize(t)).collect();
        let mut intended: Vec<_> = covers
            .iter()
            .zip(expected)
            .filter(|(cover, _)| cover.page == page.index)
            .map(|(_, text)| normalize(text))
            .collect();
        actual.sort_unstable();
        intended.sort_unstable();
        if actual != intended {
            return Err(
                "The selected PDF text does not match the original; select it again".to_owned(),
            );
        }
        match cut_mode(&doc, page, &ids, true) {
            Done::New(new) => Ok(new),
            Done::Same => Err("The selected PDF text could not be removed".to_owned()),
            Done::Closed(e) => Err(e),
        }
    });
    doc.max_id = ids.into_inner();
    let mut tags = FxHashMap::default();
    for (page, job) in marked.iter().zip(jobs) {
        let new = job?;
        doc.objects.extend(new.objects);
        let data = doc.add_object(Stream::new(
            dictionary! { "Filter" => "FlateDecode" },
            pack(&new.data),
        ));
        let dict = doc.get_dictionary_mut(page.id).map_err(|e| e.to_string())?;
        dict.set("Contents", data);
        dict.set("Resources", new.resources);
        for key in [b"Thumb".as_slice(), b"PieceInfo", b"Metadata"] {
            dict.remove(key);
        }
        tags.insert(page.id, Some(new.tags));
    }
    untell(&mut doc, &tags);
    doc.trailer.remove(b"Encrypt");
    doc.prune_objects();
    let out = Arc::new(save(&mut doc)?);
    let reopened = open(&out).ok_or("The edited PDF could not be read back")?;
    for page in &marked {
        let clear = read_under(Some(&reopened), page)
            .is_some_and(|lines| lines.iter().all(|text| text.trim().is_empty()));
        if !clear {
            return Err("Original PDF text is still readable in the selection".into());
        }
    }
    Ok(out)
}

/// Forms made with some programs keep all values a second time.
fn drop_form_copy(doc: &mut Document) {
    let form = doc.catalog().and_then(|c| c.get(b"AcroForm")).cloned();
    match form {
        Ok(Object::Reference(id)) => {
            if let Ok(form) = doc.get_dictionary_mut(id) {
                form.remove(b"XFA");
            }
        }
        Ok(Object::Dictionary(mut form)) => {
            form.remove(b"XFA");
            if let Ok(c) = doc.catalog_mut() {
                c.set("AcroForm", form);
            }
        }
        _ => {}
    }
}

/// What is still there under `covers`, in words for a developer or a test. Empty when all is gone.
#[cfg(test)]
pub fn verify(bytes: &Arc<Vec<u8>>, covers: &[Cover]) -> Result<Vec<String>, String> {
    let Source { doc, pages, .. } = Source::open("PDF", bytes.to_vec())?;
    let marked = Marked::all(&doc, &pages, covers)?;
    let pdf = open(bytes);
    let ids = AtomicU32::new(doc.max_id + 1);
    let mut out = Vec::new();
    if has_history(bytes) {
        out.push("the file still has an older state of itself".to_owned());
    }
    for page in &marked {
        let n = page.index + 1;
        match read_under(pdf.as_ref(), page) {
            Some(words) => {
                let words = words.into_iter().filter(|w| !w.trim().is_empty());
                out.extend(words.map(|w| format!("page {n}: the words “{w}”")));
            }
            None => out.push(format!("page {n} cannot be read")),
        }
        match cut(&doc, page, &ids) {
            Done::Same => {}
            Done::New(_) => out.push(format!("page {n}: something is drawn there")),
            Done::Closed(e) => out.push(format!("page {n}: {e}")),
        }
        if !notes_under(&doc, page).is_empty() {
            out.push(format!("page {n}: a note or a form field"));
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "pdf_redact/tests.rs"]
mod tests;
