//! Follows the drawing commands of a page, and writes them again without what lies under a mark.

use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use hayro::vello_cpu::kurbo::{Affine, Point};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use rustc_hash::{FxHashMap, FxHashSet};

use super::super::pdf_files::{entry, follow, list, sub};
use super::font::Font;
use super::{Area, image, pack, plain};

/// Forms may lie in forms, but not without end.
const DEEPEST: usize = 24;
/// A corner this close to the edge of a mark lies on it, in points.
const ON_EDGE: f64 = 0.05;

#[derive(Clone)]
struct State {
    at: Affine,
    font: Option<Rc<Font>>,
    size: f64,
    letters: f64,
    words: f64,
    wide: f64,
    line: f64,
    rise: f64,
    mode: i64,
    /// Whether the colour for filling and for lines is a pattern with words or pictures in it.
    pattern: [bool; 2],
}

/// One page, or rather what is drawn on it.
pub(super) struct Cutter<'a> {
    pub doc: &'a Document,
    pub marks: &'a [Area],
    pub ids: &'a AtomicU32,
    /// What the new commands need, besides what the file has.
    pub new: Vec<(ObjectId, Object)>,
    /// Numbers of the tagged parts something was taken from.
    pub tags: FxHashSet<i64>,
    fonts: FxHashMap<ObjectId, Rc<Font>>,
    text_only: bool,
}

pub(super) struct Cut {
    pub data: Vec<u8>,
    pub resources: Dictionary,
    /// How many saved states were never brought back.
    pub open: usize,
}

fn matrix(m: &[Object], doc: &Document) -> Option<Affine> {
    let mut v = [0.0; 6];
    for (i, v) in v.iter_mut().enumerate() {
        *v = follow(doc, m.get(i)?).as_float_f64().ok()?;
    }
    Some(Affine::new(v))
}

fn num(op: &Operation, i: usize) -> f64 {
    op.operands
        .get(i)
        .and_then(|o| o.as_float_f64().ok())
        .unwrap_or(0.0)
}

fn name(o: Option<&Object>) -> &[u8] {
    o.and_then(|o| o.as_name().ok()).unwrap_or_default()
}

/// Four corners, first to last around it, against an upright rectangle.
fn meets(quad: &[Point; 4], mark: &Area) -> bool {
    let apart = |axis: Point| {
        let side = |all: &[Point; 4]| {
            let on = all.map(|p| p.x * axis.x + p.y * axis.y);
            let low = on.iter().copied().fold(f64::INFINITY, f64::min);
            (low, on.iter().copied().fold(f64::NEG_INFINITY, f64::max))
        };
        let ((a0, a1), (b0, b1)) = (side(quad), side(&mark.corners()));
        a1 <= b0 || b1 <= a0
    };
    let edge = |i: usize| {
        let (a, b) = (quad[i], quad[i + 1]);
        Point::new(a.y - b.y, b.x - a.x)
    };
    let flat = |p: Point| p.x.abs() + p.y.abs() < 1e-9;
    let sides = [Point::new(1.0, 0.0), Point::new(0.0, 1.0), edge(0), edge(1)];
    !sides.into_iter().filter(|a| !flat(*a)).any(apart)
}

fn unit(at: Affine) -> [Point; 4] {
    [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|p| at * Point::from(p))
}

impl<'a> Cutter<'a> {
    pub fn new(doc: &'a Document, marks: &'a [Area], ids: &'a AtomicU32) -> Self {
        Self {
            doc,
            marks,
            ids,
            new: Vec::new(),
            tags: FxHashSet::default(),
            fonts: FxHashMap::default(),
            text_only: false,
        }
    }

    /// Preserve all non-text painting when replacing editable PDF text.
    pub fn text_only(mut self) -> Self {
        self.text_only = true;
        self
    }

    /// The commands of a page without what is under its marks; `None` if there is nothing.
    pub fn page(&mut self, data: &[u8], resources: &Dictionary) -> Result<Option<Cut>, String> {
        let state = State {
            at: Affine::IDENTITY,
            font: None,
            size: 0.0,
            letters: 0.0,
            words: 0.0,
            wide: 1.0,
            line: 0.0,
            rise: 0.0,
            mode: 0,
            pattern: [false; 2],
        };
        self.run(data, resources, state, 0)
    }

    fn add(&mut self, object: Object) -> Object {
        let id = (self.ids.fetch_add(1, Ordering::Relaxed), 0);
        self.new.push((id, object));
        Object::Reference(id)
    }

    fn font(&mut self, o: &Object) -> Result<Rc<Font>, String> {
        let id = o.as_reference().ok();
        if let Some(font) = id.and_then(|id| self.fonts.get(&id)) {
            return Ok(Rc::clone(font));
        }
        let dict = follow(self.doc, o).as_dict();
        let font = Rc::new(Font::read(self.doc, dict.map_err(|_| "a missing font")?)?);
        if let Some(id) = id {
            self.fonts.insert(id, Rc::clone(&font));
        }
        Ok(font)
    }

    fn run(
        &mut self,
        data: &[u8],
        resources: &Dictionary,
        mut s: State,
        depth: usize,
    ) -> Result<Option<Cut>, String> {
        if depth > DEEPEST {
            return Err("forms inside each other".into());
        }
        let doc = self.doc;
        let ops = Content::decode_strict(data).map_err(|_| "commands that cannot be read")?;
        let find = |kind: &[u8], what: &[u8]| {
            let all = sub(doc, resources, kind)?;
            all.get(what).ok()
        };
        let mut out: Vec<Operation> = Vec::with_capacity(ops.operations.len());
        let mut changed = false;
        let mut drawn = Dictionary::new();
        let mut saved: Vec<State> = Vec::new();
        let (mut text, mut line) = (Affine::IDENTITY, Affine::IDENTITY);
        let mut path = Path::default();
        // Where each tagged part begins, and whether something was taken from it.
        let mut parts: Vec<(usize, bool)> = Vec::new();
        let mut taken: Vec<usize> = Vec::new();
        for mut op in ops.operations {
            let mut cut = false;
            match op.operator.as_str() {
                "q" => saved.push(s.clone()),
                "Q" => match saved.pop() {
                    Some(old) => s = old,
                    // One too many means nothing, but would undo what is put around the page.
                    None => continue,
                },
                "cm" => {
                    let m = matrix(&op.operands, doc).ok_or("a broken command")?;
                    s.at *= m;
                }
                "BT" => (text, line) = (Affine::IDENTITY, Affine::IDENTITY),
                "Tc" => s.letters = num(&op, 0),
                "Tw" => s.words = num(&op, 0),
                "Tz" => s.wide = num(&op, 0) / 100.0,
                "TL" => s.line = num(&op, 0),
                "Ts" => s.rise = num(&op, 0),
                "Tr" => s.mode = num(&op, 0) as i64,
                "Tf" => {
                    s.size = num(&op, 1);
                    // A font that is not there matters once something is written with it.
                    let font = find(b"Font", name(op.operands.first()));
                    s.font = font.and_then(|f| self.font(f).ok());
                }
                "Td" | "TD" => {
                    if op.operator == "TD" {
                        s.line = -num(&op, 1);
                    }
                    line *= Affine::translate((num(&op, 0), num(&op, 1)));
                    text = line;
                }
                "Tm" => {
                    line = matrix(&op.operands, doc).ok_or("a broken command")?;
                    text = line;
                }
                "T*" => {
                    line *= Affine::translate((0.0, -s.line));
                    text = line;
                }
                "Tj" | "TJ" | "'" | "\"" => {
                    if op.operator != "Tj" && op.operator != "TJ" {
                        if op.operator == "\"" {
                            (s.words, s.letters) = (num(&op, 0), num(&op, 1));
                        }
                        line *= Affine::translate((0.0, -s.line));
                        text = line;
                    }
                    if let Some(rest) = self.show(&op, &s, &mut text)? {
                        cut = true;
                        let mut put = |name: &str, v| out.push(Operation::new(name, v));
                        if op.operator == "\"" {
                            put("Tw", vec![s.words.into()]);
                            put("Tc", vec![s.letters.into()]);
                        }
                        if op.operator != "Tj" && op.operator != "TJ" {
                            put("T*", Vec::new());
                        }
                        op = Operation::new("TJ", vec![rest.into()]);
                    }
                }
                "gs" => {
                    let state = find(b"ExtGState", name(op.operands.first()));
                    if let Some(state) = state.and_then(|o| follow(doc, o).as_dict().ok()) {
                        if let [font, size, ..] = list(doc, state, b"Font") {
                            s.font = self.font(font).ok();
                            s.size = follow(doc, size).as_float_f64().unwrap_or(0.0);
                        }
                        let mask = sub(doc, state, b"SMask").and_then(|m| entry(doc, m, b"G"));
                        if let Some(Object::Stream(form)) = mask
                            && self.form(form, resources, &s, depth)?.is_some()
                        {
                            return Err("a mask with something in it".into());
                        }
                    }
                }
                "g" | "rg" | "k" | "cs" => s.pattern[0] = false,
                "G" | "RG" | "K" | "CS" => s.pattern[1] = false,
                "sc" | "scn" | "SC" | "SCN" => {
                    let side = usize::from(op.operator.starts_with('S'));
                    let pattern = find(b"Pattern", name(op.operands.last()));
                    s.pattern[side] = match pattern.map(|p| follow(doc, p)) {
                        Some(Object::Stream(p)) => {
                            let data = plain(doc, p)?;
                            let has = |w: &[u8]| data.windows(w.len()).any(|d| d == w);
                            has(b"Tj") || has(b"TJ") || has(b"Do") || has(b"BI")
                        }
                        _ => false,
                    };
                }
                "m" | "l" | "c" | "v" | "y" | "h" | "re" | "W" | "W*" => {
                    path.add(op, s.at);
                    continue;
                }
                "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "n" => {
                    let kept =
                        path.finish(&op, &s, if self.text_only { &[] } else { self.marks })?;
                    cut = kept.1;
                    if cut {
                        changed = true;
                        parts.iter_mut().for_each(|p| p.1 = true);
                    }
                    out.extend(kept.0);
                    continue;
                }
                "BI" => {
                    let Some(Object::Stream(small)) = op.operands.first() else {
                        return Err("a picture that cannot be read".into());
                    };
                    let quad = unit(s.at);
                    if !self.text_only && self.marks.iter().any(|m| meets(&quad, m)) {
                        let whole = in_full(small);
                        let space = whole.dict.get(b"ColorSpace").ok();
                        let space = match space {
                            Some(Object::Name(n)) => find(b"ColorSpace", n).or(space),
                            other => other,
                        };
                        if let Some(new) = self.picture(&whole, space, s.at)? {
                            cut = true;
                            op = self.draw(new, &mut drawn);
                        }
                    }
                }
                "Do" => {
                    let key = name(op.operands.first());
                    let object = find(b"XObject", key);
                    if let Some(Object::Stream(x)) = object.map(|o| follow(doc, o)) {
                        let new = match entry(doc, &x.dict, b"Subtype").map(|o| name(Some(o))) {
                            Some(b"Form") => self.form(x, resources, &s, depth)?,
                            Some(b"Image") => {
                                let quad = unit(s.at);
                                if !self.text_only && self.marks.iter().any(|m| meets(&quad, m)) {
                                    let space = x.dict.get(b"ColorSpace").ok();
                                    self.picture(x, space, s.at)?
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        };
                        if let Some(new) = new {
                            cut = true;
                            op = self.draw(new, &mut drawn);
                        } else if let Some(object) = object {
                            drawn.set(key, object.clone());
                        }
                    }
                }
                "BMC" | "BDC" => parts.push((out.len(), false)),
                "EMC" => {
                    if let Some((at, true)) = parts.pop() {
                        taken.push(at);
                    }
                }
                _ => {}
            }
            if cut {
                changed = true;
                parts.iter_mut().for_each(|p| p.1 = true);
            }
            out.push(op);
        }
        if !changed {
            return Ok(None);
        }
        taken.extend(parts.iter().filter(|p| p.1).map(|p| p.0));
        for at in taken {
            self.untell(&mut out[at], resources);
        }
        // What is no longer drawn has to go from the list too, or it stays in the file.
        let mut resources = resources.clone();
        if resources.has(b"XObject") || !drawn.is_empty() {
            resources.set("XObject", drawn);
        }
        if let Some(all) = sub(doc, &resources, b"Properties") {
            let used = |k: &[u8]| {
                out.iter().any(|o| {
                    matches!(o.operator.as_str(), "BDC" | "DP") && name(o.operands.get(1)) == k
                })
            };
            let kept = all.iter().filter(|(k, _)| used(k));
            let kept: Dictionary = kept.map(|(k, v)| (k.clone(), v.clone())).collect();
            resources.set("Properties", kept);
        }
        let data = Content { operations: out }.encode();
        Ok(Some(Cut {
            data: data.map_err(|e| e.to_string())?,
            resources,
            open: saved.len(),
        }))
    }

    /// Tagged text can say once more what it shows. That goes when something was taken out of it.
    fn untell(&mut self, op: &mut Operation, resources: &Dictionary) {
        if name(op.operands.first()) == b"OC" || op.operands.len() < 2 {
            return;
        }
        let doc = self.doc;
        let told = match &op.operands[1] {
            Object::Name(n) => sub(doc, resources, b"Properties").and_then(|p| sub(doc, p, n)),
            o => o.as_dict().ok(),
        };
        let Some(told) = told else { return };
        if let Some(Object::Integer(tag)) = entry(doc, told, b"MCID") {
            self.tags.insert(*tag);
        }
        if SAYS.iter().any(|k| told.has(k)) {
            let mut quiet = told.clone();
            SAYS.iter().for_each(|k| drop(quiet.remove(k)));
            op.operands[1] = quiet.into();
        }
    }

    fn draw(&mut self, new: Stream, drawn: &mut Dictionary) -> Operation {
        let object = self.add(new.into());
        let id = object.as_reference().map_or(0, |id| id.0);
        let key = format!("Cut{id}");
        drawn.set(key.as_str(), object);
        Operation::new("Do", vec![Object::Name(key.into_bytes())])
    }

    fn picture(
        &mut self,
        x: &Stream,
        space: Option<&Object>,
        at: Affine,
    ) -> Result<Option<Stream>, String> {
        let (doc, marks) = (self.doc, self.marks);
        image::clear(doc, x, space, at, marks, &mut |o| self.add(o))
    }

    /// A form without what is under the marks. The one in the file stays: others may draw it too.
    fn form(
        &mut self,
        x: &Stream,
        outside: &Dictionary,
        s: &State,
        depth: usize,
    ) -> Result<Option<Stream>, String> {
        let doc = self.doc;
        let mut s = s.clone();
        if let Some(m) = matrix(list(doc, &x.dict, b"Matrix"), doc) {
            s.at *= m;
        }
        // Nothing is drawn outside its frame.
        if let [a, b, c, d] = list(doc, &x.dict, b"BBox") {
            let v = |o| follow(doc, o).as_float_f64().unwrap_or(0.0);
            let (a, b, c, d) = (v(a), v(b), v(c), v(d));
            let frame = [(a, b), (c, b), (c, d), (a, d)].map(|p| s.at * Point::from(p));
            if !self.marks.iter().any(|m| meets(&frame, m)) {
                return Ok(None);
            }
        }
        let resources = sub(doc, &x.dict, b"Resources").unwrap_or(outside);
        let Some(cut) = self.run(&plain(doc, x)?, resources, s, depth + 1)? else {
            return Ok(None);
        };
        let mut dict = x.dict.clone();
        for key in [&b"DecodeParms"[..], b"PieceInfo", b"Metadata", b"OPI"] {
            dict.remove(key);
        }
        dict.set("Filter", "FlateDecode");
        dict.set("Resources", cut.resources);
        Ok(Some(Stream::new(dict, pack(&cut.data))))
    }

    /// Goes through the letters of a string and moves on behind them. If some lie under a mark, the
    /// rest comes back, with a gap in their place that is exactly as wide.
    fn show(
        &mut self,
        op: &Operation,
        s: &State,
        text: &mut Affine,
    ) -> Result<Option<Vec<Object>>, String> {
        let single;
        let items: &[Object] = match op.operands.last() {
            Some(Object::Array(a)) => a,
            Some(o @ Object::String(..)) => {
                single = [o.clone()];
                &single
            }
            _ => return Ok(None),
        };
        let font = s.font.as_ref().ok_or("text without a font")?;
        let frame = s.at * *text;
        let tall = Affine::new([s.size * s.wide, 0.0, 0.0, s.size, 0.0, s.rise]);
        let mut x = 0.0;
        let mut out: Vec<Object> = Vec::new();
        let mut gap = 0.0;
        let mut cut = false;
        for item in items {
            let Object::String(bytes, _) = item else {
                let n = item.as_float_f64().unwrap_or(0.0);
                x -= n / 1000.0 * s.size * s.wide;
                gap += n;
                continue;
            };
            let mut rest = bytes.as_slice();
            let mut kept: Vec<u8> = Vec::new();
            while !rest.is_empty() {
                let code = font.next(rest);
                let (letter, after) = rest.split_at(code.len);
                rest = after;
                let width = code.width.ok_or("letters of unknown width")?;
                let more = s.letters + if code.space { s.words } else { 0.0 };
                // An accent has no width of its own.
                let (a, b) = if width.abs() < 1e-6 {
                    (-0.2, 0.2)
                } else {
                    (width * 0.08, width * 0.92)
                };
                let (low, high) = (font.low * 0.5, font.high * 0.9);
                let place = frame * Affine::translate((x, 0.0)) * tall;
                let quad = [(a, low), (b, low), (b, high), (a, high)];
                let quad = quad.map(|p| place * Point::from(p));
                if self.marks.iter().any(|m| meets(&quad, m)) {
                    cut = true;
                    if !kept.is_empty() {
                        flush(&mut out, &mut gap, &mut kept);
                    }
                    if s.size.abs() > 1e-9 {
                        gap -= (width + more / s.size) * 1000.0;
                    }
                } else {
                    if kept.is_empty() && gap != 0.0 {
                        out.push(gap.into());
                        gap = 0.0;
                    }
                    kept.extend_from_slice(letter);
                }
                x += (width * s.size + more) * s.wide;
            }
            if !kept.is_empty() {
                flush(&mut out, &mut gap, &mut kept);
            }
        }
        if gap != 0.0 {
            out.push(gap.into());
        }
        *text *= Affine::translate((x, 0.0));
        if cut && self.text_only && s.mode == 3 {
            return Err("Invisible OCR text cannot be edited as visible PDF text".into());
        }
        if cut && s.mode >= 4 {
            // Letters can be a window too, and without them everything behind it would show.
            return Err("text that something shows through".into());
        }
        Ok(cut.then_some(out))
    }
}

/// Other words for what is shown.
pub(super) const SAYS: [&[u8]; 4] = [b"ActualText", b"Alt", b"E", b"T"];

fn flush(out: &mut Vec<Object>, gap: &mut f64, kept: &mut Vec<u8>) {
    if *gap != 0.0 {
        out.push((*gap).into());
        *gap = 0.0;
    }
    let text = std::mem::take(kept);
    out.push(Object::String(text, StringFormat::Hexadecimal));
}

/// A picture inside the commands uses short names.
fn in_full(small: &Stream) -> Stream {
    let long = |k: &[u8]| -> Option<&'static [u8]> {
        Some(match k {
            b"W" => b"Width",
            b"H" => b"Height",
            b"BPC" => b"BitsPerComponent",
            b"CS" => b"ColorSpace",
            b"F" => b"Filter",
            b"DP" => b"DecodeParms",
            b"D" => b"Decode",
            b"IM" => b"ImageMask",
            b"I" => b"Interpolate",
            _ => return None,
        })
    };
    let space = |o: &Object| -> Object {
        match o {
            Object::Name(n) => match n.as_slice() {
                b"G" => "DeviceGray".into(),
                b"RGB" => "DeviceRGB".into(),
                b"CMYK" => "DeviceCMYK".into(),
                b"I" => "Indexed".into(),
                _ => o.clone(),
            },
            _ => o.clone(),
        }
    };
    let mut dict = Dictionary::new();
    dict.set("Type", "XObject");
    dict.set("Subtype", "Image");
    for (k, v) in &small.dict {
        let key = long(k).unwrap_or(k);
        let v = match (key, v) {
            (b"ColorSpace", Object::Array(a)) => a.iter().map(space).collect::<Vec<_>>().into(),
            (b"ColorSpace", o) => space(o),
            _ => v.clone(),
        };
        dict.set(key, v);
    }
    Stream::new(dict, small.content.clone())
}

/// Lines and curves that are drawn together, in the points of the page.
#[derive(Default)]
struct Path {
    ops: Vec<Operation>,
    parts: Vec<Part>,
    window: Option<Operation>,
}

struct Part {
    start: Point,
    steps: Vec<Step>,
    closed: bool,
    /// The commands it was made of.
    ops: Vec<Operation>,
}

#[derive(Clone, Copy)]
enum Step {
    Line(Point),
    Curve(Point, Point, Point),
}

impl Step {
    fn end(self) -> Point {
        match self {
            Step::Line(p) | Step::Curve(_, _, p) => p,
        }
    }
}

impl Path {
    fn add(&mut self, op: Operation, at: Affine) {
        let p = |i: usize| at * Point::new(num(&op, i), num(&op, i + 1));
        let last = self.parts.last();
        let here = last.map_or(Point::ZERO, |l| {
            let end = l.steps.last().map_or(l.start, |s| s.end());
            if l.closed { l.start } else { end }
        });
        let begin = |start| Part {
            start,
            steps: Vec::new(),
            closed: false,
            ops: Vec::new(),
        };
        let step = match op.operator.as_str() {
            "m" => {
                self.parts.push(begin(p(0)));
                None
            }
            "re" => {
                let (x, y, w, h) = (num(&op, 0), num(&op, 1), num(&op, 2), num(&op, 3));
                let corner = |x, y| at * Point::new(x, y);
                let mut part = begin(corner(x, y));
                let others = [(x + w, y), (x + w, y + h), (x, y + h)];
                part.steps = others.map(|(x, y)| Step::Line(corner(x, y))).to_vec();
                part.closed = true;
                self.parts.push(part);
                None
            }
            "h" => {
                if let Some(l) = self.parts.last_mut() {
                    l.closed = true;
                }
                None
            }
            "l" => Some(Step::Line(p(0))),
            "c" => Some(Step::Curve(p(0), p(2), p(4))),
            "v" => Some(Step::Curve(here, p(0), p(2))),
            "y" => Some(Step::Curve(p(0), p(2), p(2))),
            _ => {
                self.window = Some(op.clone());
                self.ops.push(op);
                return;
            }
        };
        if let Some(step) = step {
            // After closing, drawing goes on from where the part began.
            if self.parts.last().is_none_or(|l| l.closed) {
                let mut next = begin(here);
                let v = (at.inverse() * here).to_vec2();
                next.ops
                    .push(Operation::new("m", vec![v.x.into(), v.y.into()]));
                self.parts.push(next);
            }
            if let Some(l) = self.parts.last_mut() {
                l.steps.push(step);
            }
        }
        if let Some(l) = self.parts.last_mut() {
            l.ops.push(op.clone());
        }
        self.ops.push(op);
    }

    /// The commands to draw it, and whether something was cut away.
    fn finish(
        &mut self,
        paint: &Operation,
        s: &State,
        marks: &[Area],
    ) -> Result<(Vec<Operation>, bool), String> {
        let Path {
            mut ops,
            parts,
            window,
        } = std::mem::take(self);
        let kind = paint.operator.as_str();
        let used = [
            matches!(kind, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*"),
            matches!(kind, "S" | "s" | "B" | "B*" | "b" | "b*"),
        ];
        if (used[0] && s.pattern[0] || used[1] && s.pattern[1])
            && parts.iter().any(|p| marks.iter().any(|m| p.near(m)))
        {
            return Err("a pattern with something in it".into());
        }
        let cuts: Vec<Option<Vec<Point>>> = parts.iter().map(|p| p.cut(marks)).collect();
        if cuts.iter().all(Option::is_none) {
            ops.push(paint.clone());
            return Ok((ops, false));
        }
        ops.clear();
        let back = s.at.inverse();
        for (part, cut) in parts.into_iter().zip(cuts) {
            let Some(points) = cut else {
                ops.extend(part.ops);
                continue;
            };
            if points.len() < 2 || s.at.determinant().abs() < 1e-12 {
                continue;
            }
            for (i, p) in points.into_iter().enumerate() {
                let p = back * p;
                let kind = if i == 0 { "m" } else { "l" };
                ops.push(Operation::new(kind, vec![p.x.into(), p.y.into()]));
            }
            if part.closed {
                ops.push(Operation::new("h", Vec::new()));
            }
        }
        let empty = ops.is_empty();
        if let Some(window) = window {
            if empty {
                // A window that is gone altogether lets nothing through.
                ops.push(Operation::new("m", vec![0.into(), 0.into()]));
            }
            ops.push(window);
        } else if empty {
            return Ok((ops, true));
        }
        ops.push(paint.clone());
        Ok((ops, true))
    }
}

impl Part {
    fn corners(&self) -> impl Iterator<Item = Point> + '_ {
        let steps = self.steps.iter().flat_map(|s| match *s {
            Step::Line(p) => [p; 3],
            Step::Curve(a, b, c) => [a, b, c],
        });
        std::iter::once(self.start).chain(steps)
    }

    fn near(&self, mark: &Area) -> bool {
        let (mut low, mut high) = (self.start, self.start);
        for p in self.corners() {
            low = Point::new(low.x.min(p.x), low.y.min(p.y));
            high = Point::new(high.x.max(p.x), high.y.max(p.y));
        }
        low.x < mark.x1 && high.x > mark.x0 && low.y < mark.y1 && high.y > mark.y0
    }

    /// An upright rectangle, such as a frame, a background or the box of another mark.
    fn upright(&self) -> bool {
        if self.steps.iter().any(|s| matches!(s, Step::Curve(..))) {
            return false;
        }
        let step = |a: Point, b: Point| (a.x - b.x).abs() < 0.01 || (a.y - b.y).abs() < 0.01;
        let mut all = vec![self.start];
        all.extend(self.steps.iter().map(|s| s.end()));
        all.dedup();
        if all.len() == 5 && all[0].distance(all[4]) < 0.01 {
            all.pop();
        }
        all.len() == 4 && (0..4).all(|i| step(all[i], all[(i + 1) % 4]))
    }

    /// The corners that are left when what lies under the marks goes, or `None` if nothing does. A
    /// line that only passes below a mark says nothing that its ends do not say.
    fn cut(&self, marks: &[Area]) -> Option<Vec<Point>> {
        let marks: Vec<Area> = marks.iter().filter(|m| self.near(m)).copied().collect();
        if marks.is_empty() || self.steps.is_empty() {
            return None;
        }
        let under = |p: &Point| marks.iter().any(|m| m.inset(ON_EDGE).holds(*p));
        if self.upright() {
            let inside = |m: &Area| self.corners().all(|p| m.inset(ON_EDGE).holds(p));
            return marks.iter().any(inside).then(Vec::new);
        }
        let mut all = vec![self.start];
        for step in &self.steps {
            let from = all[all.len() - 1];
            match *step {
                Step::Line(p) => all.push(p),
                Step::Curve(a, b, c) => {
                    let points = (1..=16).map(|i| {
                        let t = f64::from(i) / 16.0;
                        let u = 1.0 - t;
                        let mix = |f: fn(Point) -> f64| {
                            u * u * u * f(from)
                                + 3.0 * u * u * t * f(a)
                                + 3.0 * u * t * t * f(b)
                                + t * t * t * f(c)
                        };
                        Point::new(mix(|p| p.x), mix(|p| p.y))
                    });
                    all.extend(points);
                }
            }
        }
        if !all.iter().any(under) {
            return None;
        }
        // Where a line meets the edge of a mark, it now has a corner.
        let mut full = vec![all[0]];
        for pair in all.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let mut at: Vec<f64> = marks.iter().flat_map(|m| m.crossed(a, b)).collect();
            at.sort_by(f64::total_cmp);
            full.extend(at.into_iter().map(|t| a.lerp(b, t)));
            full.push(b);
        }
        full.retain(|p| !under(p));
        Some(full)
    }
}
