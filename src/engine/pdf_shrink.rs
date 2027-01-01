//! Makes a PDF smaller. Pictures that are finer than anyone can see where they stand on the page are
//! scaled down and saved again; text, lines and everything else stay exactly as they are. Data that
//! is in the file twice is kept once, and the rest is packed tightly.

use std::io::Write;

use image::{DynamicImage, GrayImage, RgbImage, imageops::FilterType};
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat, dictionary};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};

use super::pdf_files::{Source, entry, follow, list, sub, unpack, unpack_within};

/// How much detail pictures keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Detail {
    /// Dots per inch where the picture stands on the page.
    pub dpi: u16,
    /// Of the JPEG, up to 100.
    pub quality: u8,
}

impl Detail {
    const fn new(dpi: u16, quality: u8) -> Self {
        Self { dpi, quality }
    }

    pub const FINE: Self = Self::new(220, 88);
    pub const MIDDLE: Self = Self::new(150, 78);
    pub const SMALL: Self = Self::new(100, 60);

    /// What is tried, in turn, to reach a size.
    const STEPS: [Self; 7] = [
        Self::FINE,
        Self::new(180, 82),
        Self::MIDDLE,
        Self::new(125, 70),
        Self::SMALL,
        Self::new(80, 50),
        Self::new(60, 38),
    ];
}

/// The file with pictures of this `detail`, or with all of theirs.
pub fn shrink(file: &Source, detail: Option<Detail>) -> Vec<u8> {
    let mut doc = file.doc.clone();
    if let Some(detail) = detail {
        let mut pictures = pictures(&file.doc, &file.pages);
        replace(&mut doc, &mut pictures, detail);
    }
    smaller(file, doc)
}

/// The best-looking version of the file that takes at most `limit` bytes, or else the smallest.
pub fn shrink_to(file: &Source, limit: usize) -> Vec<u8> {
    let plain = smaller(file, file.doc.clone());
    if plain.len() <= limit {
        return plain;
    }
    let mut pictures = pictures(&file.doc, &file.pages);
    let mut best = plain;
    for detail in Detail::STEPS {
        let mut doc = file.doc.clone();
        replace(&mut doc, &mut pictures, detail);
        let bytes = pack(doc);
        if bytes.len() < best.len() {
            best = bytes;
        }
        if best.len() <= limit {
            break;
        }
    }
    best
}

fn smaller(file: &Source, doc: Document) -> Vec<u8> {
    let packed = pack(doc);
    if packed.len() < file.bytes.len() {
        packed
    } else {
        file.bytes.clone()
    }
}

// ---- pictures ----

struct Picture {
    id: ObjectId,
    /// The largest size it has on a page, in points.
    shown: [f32; 2],
    /// A mask that says where the picture is see-through.
    mask: Option<ObjectId>,
    gray: bool,
    lossless: bool,
    pixels: Option<DynamicImage>,
}

type Matrix = [f32; 6];

fn times(a: Matrix, b: Matrix) -> Matrix {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn matrix(doc: &Document, numbers: &[Object]) -> Option<Matrix> {
    let numbers: Vec<f32> = numbers
        .iter()
        .filter_map(|o| follow(doc, o).as_float().ok())
        .collect();
    numbers.try_into().ok()
}

const PLAIN: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// So many bytes of drawing commands a page may have in the forms it draws, counted each time.
const MAX_WORK: usize = 1 << 30;

/// Follows what a page draws and notes how large each picture gets.
struct Walk<'a> {
    doc: &'a Document,
    shown: FxHashMap<ObjectId, [f32; 2]>,
    /// The forms being drawn, each inside the one before, and what the page may still draw.
    open: Vec<ObjectId>,
    left: usize,
}

impl Walk<'_> {
    fn draw(&mut self, content: &[u8], resources: &Dictionary, start: Matrix, depth: u8) {
        let Ok(content) = Content::decode(content) else {
            return;
        };
        let things = sub(self.doc, resources, b"XObject");
        let (mut now, mut stack) = (start, Vec::new());
        for step in &content.operations {
            match step.operator.as_str() {
                "q" => stack.push(now),
                "Q" => now = stack.pop().unwrap_or(now),
                "cm" => {
                    if let Some(m) = matrix(self.doc, &step.operands) {
                        now = times(m, now);
                    }
                }
                "Do" => {
                    let name = step.operands.first().and_then(|o| o.as_name().ok());
                    let thing = name.and_then(|n| things?.get(n).ok());
                    if let Some(id) = thing.and_then(|o| o.as_reference().ok()) {
                        self.thing(id, resources, now, depth);
                    }
                }
                _ => {}
            }
        }
    }

    fn thing(&mut self, id: ObjectId, resources: &Dictionary, now: Matrix, depth: u8) {
        let Some(Object::Stream(stream)) = self.doc.objects.get(&id) else {
            return;
        };
        match stream.dict.get(b"Subtype").and_then(Object::as_name) {
            Ok(b"Image") => {
                let shown = self.shown.entry(id).or_default();
                shown[0] = shown[0].max(now[0].hypot(now[1]));
                shown[1] = shown[1].max(now[2].hypot(now[3]));
            }
            Ok(b"Form") if depth < 12 && self.left > 0 && !self.open.contains(&id) => {
                let own = matrix(self.doc, list(self.doc, &stream.dict, b"Matrix"));
                let inner = sub(self.doc, &stream.dict, b"Resources").unwrap_or(resources);
                if let Ok(content) = unpack(stream) {
                    self.left = self.left.saturating_sub(content.len() + 1024);
                    self.open.push(id);
                    self.draw(&content, inner, times(own.unwrap_or(PLAIN), now), depth + 1);
                    self.open.pop();
                }
            }
            _ => {}
        }
    }
}

/// The pictures that can be saved again without changing what they are.
fn pictures(doc: &Document, pages: &[ObjectId]) -> Vec<Picture> {
    let mut walk = Walk {
        doc,
        shown: FxHashMap::default(),
        open: Vec::new(),
        left: 0,
    };
    for page in pages {
        let Ok(dict) = doc.get_dictionary(*page) else {
            continue;
        };
        let mut above = Some(dict);
        let mut resources = None;
        for _ in 0..64 {
            let Some(node) = above.filter(|_| resources.is_none()) else {
                break;
            };
            resources = sub(doc, node, b"Resources");
            above = sub(doc, node, b"Parent");
        }
        if let Some(resources) = resources {
            walk.left = MAX_WORK;
            if let Ok(content) = doc.get_page_content_with_limit(*page, MAX_WORK) {
                walk.draw(&content, resources, PLAIN, 0);
            } else {
                walk.left = 0;
            }
            // How large the pictures are shown is not known, so they stay as they are.
            if walk.left == 0 {
                return Vec::new();
            }
        }
    }
    // A pattern or a note can show a picture at any size, and so can a page through them.
    let elsewhere = shown_elsewhere(doc);
    let shown = walk.shown.into_iter();
    let mut found: Vec<Picture> = shown
        .filter(|(id, _)| !elsewhere.contains(id))
        .filter_map(|(id, shown)| picture(doc, id, shown))
        .collect();
    found.sort_unstable_by_key(|p| p.id);
    found
}

/// Pictures named by the resources of patterns, letters and notes.
fn shown_elsewhere(doc: &Document) -> FxHashSet<ObjectId> {
    let mut out = FxHashSet::default();
    let mut note = |resources: Option<&Dictionary>| {
        let things = resources.and_then(|r| sub(doc, r, b"XObject"));
        out.extend(
            things
                .into_iter()
                .flatten()
                .filter_map(|(_, o)| o.as_reference().ok()),
        );
    };
    for o in doc.objects.values() {
        let dict = match o {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => continue,
        };
        let kind = dict.get(b"Subtype").and_then(Object::as_name);
        if dict.has(b"PatternType") || matches!(kind, Ok(b"Type3")) {
            note(sub(doc, dict, b"Resources"));
        }
        for looks in sub(doc, dict, b"AP").into_iter().flat_map(|a| a.iter()) {
            if let Object::Stream(s) = follow(doc, looks.1) {
                note(sub(doc, &s.dict, b"Resources"));
            }
        }
    }
    out
}

fn picture(doc: &Document, id: ObjectId, shown: [f32; 2]) -> Option<Picture> {
    let Object::Stream(stream) = doc.objects.get(&id)? else {
        return None;
    };
    let d = &stream.dict;
    let odd = [
        &b"ImageMask"[..],
        b"Mask",
        b"Decode",
        b"SMaskInData",
        b"Alternates",
    ];
    let bits = entry(doc, d, b"BitsPerComponent").and_then(|o| o.as_i64().ok());
    if odd.iter().any(|key| d.has(key)) || bits != Some(8) || stream.content.len() < 4096 {
        return None;
    }
    let gray = match entry(doc, d, b"ColorSpace")? {
        Object::Name(n) if n == b"DeviceGray" => true,
        Object::Name(n) if n == b"DeviceRGB" => false,
        Object::Array(a) => match follow(doc, a.first()?).as_name().ok()? {
            b"CalGray" => true,
            b"CalRGB" => false,
            b"ICCBased" => {
                let Object::Stream(profile) = follow(doc, a.get(1)?) else {
                    return None;
                };
                match entry(doc, &profile.dict, b"N")?.as_i64().ok()? {
                    1 => true,
                    3 => false,
                    _ => return None,
                }
            }
            _ => return None,
        },
        _ => return None,
    };
    let lossless = match stream.filters().ok()?.as_slice() {
        [b"DCTDecode"] if !d.has(b"DecodeParms") => false,
        [b"FlateDecode" | b"LZWDecode"] => true,
        _ => return None,
    };
    let mask = match d.get(b"SMask") {
        Ok(o) => Some(o.as_reference().ok()?),
        Err(_) => None,
    };
    if let Some(mask) = mask {
        let Object::Stream(mask) = doc.objects.get(&mask)? else {
            return None;
        };
        // The colours were prepared for exactly these pixels.
        if mask.dict.has(b"Matte") {
            return None;
        }
    }
    Some(Picture {
        id,
        shown,
        mask,
        gray,
        lossless,
        pixels: None,
    })
}

fn size_of(doc: &Document, d: &Dictionary) -> Option<[u32; 2]> {
    let side = |key| entry(doc, d, key)?.as_i64().ok()?.try_into().ok();
    Some([side(b"Width")?, side(b"Height")?]).filter(|[w, h]: &[u32; 2]| *w > 0 && *h > 0)
}

fn decode(doc: &Document, stream: &Stream, gray: bool, lossless: bool) -> Option<DynamicImage> {
    let [w, h] = size_of(doc, &stream.dict)?;
    if lossless {
        let len = (w as usize * h as usize).checked_mul(if gray { 1 } else { 3 })?;
        // A poster can be large. Of one that says so, more is only read if the file is large too.
        let most = stream.content.len().saturating_mul(100);
        let most = most.clamp(256 << 20, 1 << 30);
        let mut raw = unpack_within(stream, most).ok()?;
        if raw.len() < len {
            return None;
        }
        raw.truncate(len);
        return if gray {
            GrayImage::from_raw(w, h, raw).map(DynamicImage::from)
        } else {
            RgbImage::from_raw(w, h, raw).map(DynamicImage::from)
        };
    }
    let picture = image::load_from_memory_with_format(&stream.content, image::ImageFormat::Jpeg);
    let picture = picture.ok()?;
    match (gray, picture.color()) {
        (true, image::ColorType::L8) | (false, image::ColorType::Rgb8) => Some(picture),
        _ => None,
    }
}

fn deflate(raw: &[u8]) -> Vec<u8> {
    let mut out = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    // Writing to memory cannot fail.
    let _ = out.write_all(raw);
    out.finish().unwrap_or_default()
}

/// Rows as differences to the row above and the pixel before, which pack better.
fn deflate_rows(raw: &[u8], width: usize, colors: usize) -> Vec<u8> {
    let row = (width * colors).max(1);
    let mut out = Vec::with_capacity(raw.len() + raw.len() / row + 1);
    for (y, line) in raw.chunks_exact(row).enumerate() {
        // Paeth, number 4 of PNG.
        out.push(4);
        let above = if y > 0 {
            &raw[(y - 1) * row..y * row]
        } else {
            &[][..]
        };
        for (x, value) in line.iter().enumerate() {
            let up = i16::from(above.get(x).copied().unwrap_or(0));
            let (left, corner) = match x.checked_sub(colors) {
                Some(x) => (
                    i16::from(line[x]),
                    i16::from(above.get(x).copied().unwrap_or(0)),
                ),
                None => (0, 0),
            };
            let guess = left + up - corner;
            let (a, b, c) = (
                (guess - left).abs(),
                (guess - up).abs(),
                (guess - corner).abs(),
            );
            let near = if a <= b && a <= c {
                left
            } else if b <= c {
                up
            } else {
                corner
            };
            out.push(value.wrapping_sub(near as u8));
        }
    }
    deflate(&out)
}

enum Saved {
    Jpeg(Vec<u8>),
    Rows(Vec<u8>),
}

/// The picture at `detail`, and its size, if that is worth it.
fn again(p: &Picture, before: usize, detail: Detail) -> Option<([u32; 2], Saved)> {
    let pixels = p.pixels.as_ref()?;
    let (w, h) = (pixels.width(), pixels.height());
    let needed = |points: f32| points / 72.0 * f32::from(detail.dpi);
    let scale = (needed(p.shown[0]) / w as f32).max(needed(p.shown[1]) / h as f32);
    // A little finer than needed is not worth softening the picture for.
    let scaled = (scale < 0.85).then(|| {
        let side = |n: u32| ((n as f32 * scale).ceil() as u32).max(1);
        pixels.resize_exact(side(w), side(h), FilterType::CatmullRom)
    });
    let new = scaled.as_ref().unwrap_or(pixels);
    let size = [new.width(), new.height()];
    let mut jpeg = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, detail.quality);
    new.write_with_encoder(encoder).ok()?;
    let rows = p
        .lossless
        .then(|| deflate_rows(new.as_bytes(), size[0] as usize, if p.gray { 1 } else { 3 }));
    // Drawings and screenshots stay sharp unless that costs a lot.
    let saved = match rows {
        Some(rows) if rows.len() * 3 <= jpeg.len() * 4 => Saved::Rows(rows),
        _ => Saved::Jpeg(jpeg),
    };
    let (Saved::Jpeg(bytes) | Saved::Rows(bytes)) = &saved;
    (bytes.len() < before * 9 / 10).then_some((size, saved))
}

fn replace(doc: &mut Document, pictures: &mut [Picture], detail: Detail) {
    let from = &*doc;
    pictures.par_iter_mut().for_each(|p| {
        if p.pixels.is_none()
            && let Some(Object::Stream(stream)) = from.objects.get(&p.id)
        {
            p.pixels = decode(from, stream, p.gray, p.lossless);
        }
    });
    let new: Vec<_> = pictures
        .par_iter()
        .filter_map(|p| {
            let Some(Object::Stream(stream)) = from.objects.get(&p.id) else {
                return None;
            };
            let (size, saved) = again(p, stream.content.len(), detail)?;
            Some((p.id, size, saved, p.gray))
        })
        .collect();
    // A mask that is used twice must not get two sizes, and needs no more detail than its picture.
    let mut masks: FxHashMap<ObjectId, [u32; 2]> = FxHashMap::default();
    for (id, size, ..) in &new {
        let mask = pictures.iter().find(|p| p.id == *id).and_then(|p| p.mask);
        if let Some(mask) = mask {
            let most = masks.entry(mask).or_default();
            *most = [most[0].max(size[0]), most[1].max(size[1])];
        }
    }
    let new_masks: Vec<_> = masks
        .into_par_iter()
        .filter_map(|(id, size)| Some((id, size, mask_again(from, id, size)?)))
        .collect();

    for (id, size, saved, gray) in new {
        let Some(Object::Stream(stream)) = doc.objects.get_mut(&id) else {
            continue;
        };
        match saved {
            Saved::Jpeg(bytes) => {
                stream.dict.remove(b"DecodeParms");
                stream.dict.set("Filter", "DCTDecode");
                stream.set_content(bytes);
            }
            Saved::Rows(bytes) => set_rows(stream, bytes, size[0], if gray { 1 } else { 3 }),
        }
        set_size(stream, size);
    }
    for (id, size, bytes) in new_masks {
        if let Some(Object::Stream(stream)) = doc.objects.get_mut(&id) {
            set_rows(stream, bytes, size[0], 1);
            set_size(stream, size);
        }
    }
}

fn mask_again(doc: &Document, id: ObjectId, size: [u32; 2]) -> Option<Vec<u8>> {
    let Some(Object::Stream(stream)) = doc.objects.get(&id) else {
        return None;
    };
    let bits = entry(doc, &stream.dict, b"BitsPerComponent").and_then(|o| o.as_i64().ok());
    let [w, h] = size_of(doc, &stream.dict)?;
    let larger = w > size[0] && h > size[1];
    if !larger || bits != Some(8) || !matches!(stream.filters().ok()?[..], [b"FlateDecode"]) {
        return None;
    }
    let mask = decode(doc, stream, true, true)?;
    let mask = mask.resize_exact(size[0], size[1], FilterType::Triangle);
    let bytes = deflate_rows(mask.as_bytes(), size[0] as usize, 1);
    (bytes.len() < stream.content.len()).then_some(bytes)
}

fn set_rows(stream: &mut Stream, bytes: Vec<u8>, width: u32, colors: i64) {
    let rows = dictionary! {
        "Predictor" => 15, "Colors" => colors, "BitsPerComponent" => 8,
        "Columns" => i64::from(width),
    };
    stream.dict.set("Filter", "FlateDecode");
    stream.dict.set("DecodeParms", rows);
    stream.set_content(bytes);
}

fn set_size(stream: &mut Stream, [w, h]: [u32; 2]) {
    stream.dict.set("Width", i64::from(w));
    stream.dict.set("Height", i64::from(h));
}

// ---- packing ----

/// Keeps data that is in the file twice only once.
fn join_twins(doc: &mut Document) {
    // Twice, because two fonts are the same only once their data is.
    for _ in 0..2 {
        let mut known: FxHashMap<Vec<u8>, ObjectId> = FxHashMap::default();
        let mut twins: FxHashMap<ObjectId, ObjectId> = FxHashMap::default();
        for (id, o) in &doc.objects {
            let Object::Stream(stream) = o else { continue };
            if stream.content.len() < 256 {
                continue;
            }
            use sha2::Digest;
            let mut key = Vec::new();
            write_dictionary(&mut key, &stream.dict);
            key.extend(sha2::Sha256::digest(&stream.content));
            let first = *known.entry(key).or_insert(*id);
            if first != *id {
                twins.insert(*id, first);
            }
        }
        if twins.is_empty() {
            return;
        }
        for o in doc.objects.values_mut() {
            point_to(o, &twins);
        }
        doc.objects.retain(|id, _| !twins.contains_key(id));
    }
}

fn point_to(o: &mut Object, twins: &FxHashMap<ObjectId, ObjectId>) {
    match o {
        Object::Reference(id) => *id = twins.get(id).copied().unwrap_or(*id),
        Object::Array(a) => a.iter_mut().for_each(|o| point_to(o, twins)),
        Object::Dictionary(d) => d.iter_mut().for_each(|(_, o)| point_to(o, twins)),
        Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| point_to(o, twins)),
        _ => {}
    }
}

fn write_name(out: &mut Vec<u8>, name: &[u8]) {
    out.push(b'/');
    for &b in name {
        if b.is_ascii_graphic() && !b"#/%()<>[]{}".contains(&b) {
            out.push(b);
        } else {
            let _ = write!(out, "#{b:02X}");
        }
    }
}

fn write_dictionary(out: &mut Vec<u8>, d: &Dictionary) {
    out.extend(b"<<");
    for (key, value) in d {
        write_name(out, key);
        // Values that start with their own sign need no space before them.
        if !matches!(
            value,
            Object::Name(_) | Object::String(..) | Object::Array(_) | Object::Dictionary(_)
        ) {
            out.push(b' ');
        }
        write_object(out, value);
    }
    out.extend(b">>");
}

fn write_object(out: &mut Vec<u8>, o: &Object) {
    // Writing to memory cannot fail.
    let _ = match o {
        Object::Null => write!(out, "null"),
        Object::Boolean(b) => write!(out, "{b}"),
        Object::Integer(i) => write!(out, "{i}"),
        Object::Real(r) => write!(out, "{r}"),
        Object::Reference((id, generation)) => write!(out, "{id} {generation} R"),
        Object::Name(n) => {
            write_name(out, n);
            Ok(())
        }
        Object::String(s, StringFormat::Hexadecimal) => {
            out.push(b'<');
            for b in s {
                let _ = write!(out, "{b:02X}");
            }
            out.push(b'>');
            Ok(())
        }
        Object::String(s, StringFormat::Literal) => {
            out.push(b'(');
            for &b in s {
                match b {
                    b'(' | b')' | b'\\' => out.extend([b'\\', b]),
                    b'\r' => out.extend(b"\\r"),
                    _ => out.push(b),
                }
            }
            out.push(b')');
            Ok(())
        }
        Object::Array(a) => {
            out.push(b'[');
            for (i, o) in a.iter().enumerate() {
                if i > 0 {
                    out.push(b' ');
                }
                write_object(out, o);
            }
            out.push(b']');
            Ok(())
        }
        Object::Dictionary(d) | Object::Stream(Stream { dict: d, .. }) => {
            write_dictionary(out, d);
            Ok(())
        }
    };
}

fn write_stream(out: &mut Vec<u8>, id: u32, mut dict: Dictionary, content: &[u8]) {
    dict.set("Length", content.len() as i64);
    let _ = write!(out, "{id} 0 obj");
    write_dictionary(out, &dict);
    out.extend(b"stream\n");
    out.extend(content);
    out.extend(b"\nendstream\nendobj\n");
}

/// Writes the file with everything small packed together, as PDF has allowed since 1.5.
fn pack(mut doc: Document) -> Vec<u8> {
    doc.trailer.remove(b"Encrypt");
    doc.prune_objects();
    join_twins(&mut doc);
    doc.prune_objects();
    doc.compress();
    doc.renumber_objects();

    let mut out = Vec::new();
    let version = doc.version.as_str().max("1.5");
    let _ = write!(out, "%PDF-{version}\n%");
    out.extend([0xe2, 0xe3, 0xcf, 0xd3, b'\n']);
    let mut next = doc.max_id + 1;
    // For every object: 1 and where it is, or 2, what it is packed in and its place there.
    let mut places: Vec<(u32, [u32; 3])> = Vec::with_capacity(doc.objects.len() + 8);
    let mut small: Vec<(u32, &Object)> = Vec::new();
    for ((id, _), o) in &doc.objects {
        match o {
            Object::Stream(s) => {
                places.push((*id, [1, out.len() as u32, 0]));
                write_stream(&mut out, *id, s.dict.clone(), &s.content);
            }
            o => small.push((*id, o)),
        }
    }
    for part in small.chunks(200) {
        let (mut index, mut body) = (Vec::new(), Vec::new());
        for (i, (id, o)) in part.iter().enumerate() {
            let _ = write!(index, "{id} {} ", body.len());
            write_object(&mut body, o);
            body.push(b' ');
            places.push((*id, [2, next, i as u32]));
        }
        let first = index.len() as i64;
        index.append(&mut body);
        let dict = dictionary! {
            "Type" => "ObjStm", "N" => part.len() as i64, "First" => first,
            "Filter" => "FlateDecode",
        };
        places.push((next, [1, out.len() as u32, 0]));
        write_stream(&mut out, next, dict, &deflate(&index));
        next += 1;
    }
    let start = out.len();
    places.push((next, [1, start as u32, 0]));
    places.sort_unstable();
    let (mut rows, mut ranges): (Vec<u8>, Vec<Object>) = (vec![0; 7], vec![0.into(), 1.into()]);
    for (id, [kind, a, b]) in &places {
        let end = ranges.len();
        match (&ranges[end - 2], &ranges[end - 1]) {
            (Object::Integer(from), Object::Integer(n)) if from + n == i64::from(*id) => {
                ranges[end - 1] = (n + 1).into();
            }
            _ => ranges.extend([i64::from(*id).into(), 1.into()]),
        }
        rows.push(*kind as u8);
        rows.extend(a.to_be_bytes());
        rows.extend((*b as u16).to_be_bytes());
    }
    let mut dict = dictionary! {
        "Type" => "XRef", "Size" => i64::from(next + 1), "Index" => ranges,
        "W" => vec![1.into(), 4.into(), 2.into()], "Filter" => "FlateDecode",
    };
    for key in [&b"Root"[..], b"Info", b"ID"] {
        if let Ok(o) = doc.trailer.get(key) {
            dict.set(key, o.clone());
        }
    }
    write_stream(&mut out, next, dict, &deflate(&rows));
    let _ = write!(out, "startxref\n{start}\n%%EOF\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page with a photo and a drawing, both far finer than they are shown, the photo with a mask,
    /// and the same photo a second time as a copy.
    fn sample() -> Source {
        let mut doc = Document::with_version("1.4");
        let photo = RgbImage::from_fn(1600, 1200, |x, y| {
            let noise = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 27;
            image::Rgb([
                (x / 8 + noise) as u8,
                (y / 6 + noise) as u8,
                90 + noise as u8,
            ])
        });
        let mut jpeg = Vec::new();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 96);
        DynamicImage::from(photo)
            .write_with_encoder(encoder)
            .unwrap();
        let mask = deflate(&vec![200; 1600 * 1200]);
        let gray = |w: i64, h: i64| {
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h,
                "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray", "Filter" => "FlateDecode",
            }
        };
        let mask = doc.add_object(Stream::new(gray(1600, 1200), mask));
        let look = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 1600, "Height" => 1200,
            "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB", "Filter" => "DCTDecode",
            "SMask" => mask,
        };
        let first = doc.add_object(Stream::new(look.clone(), jpeg.clone()));
        let twin = doc.add_object(Stream::new(look, jpeg));
        let lines: Vec<u8> = (0..1000 * 1000u32)
            .map(|i| (i % 1000, i / 1000))
            .map(|(x, y)| {
                if (x * x + y * y) / 9000 % 4 == 0 {
                    0
                } else {
                    255
                }
            })
            .collect();
        let drawing = doc.add_object(Stream::new(gray(1000, 1000), deflate(&lines)));
        let draw =
            b"BT /F1 12 Tf 72 700 Td (Caf\xe9 \\(1\\)) Tj ET q 288 0 0 216 50 300 cm /P Do Q \
                     q 2 0 0 2 0 0 cm 72 0 0 72 10 10 cm /D Do Q q 144 0 0 108 50 50 cm /T Do Q";
        let content = doc.add_object(Stream::new(Dictionary::new(), draw.to_vec()));
        let things = dictionary! { "P" => first, "T" => twin, "D" => drawing };
        let root = doc.new_object_id();
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => root, "Contents" => content,
            "Resources" => dictionary! { "XObject" => things },
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), Object::Real(841.89)],
        });
        doc.objects.insert(
            root,
            dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
        doc.trailer.set("Root", catalog);
        let info = doc.add_object(dictionary! { "Title" => Object::string_literal("A (b) \\ c") });
        doc.trailer.set("Info", info);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        Source::open("sample.pdf", bytes).unwrap()
    }

    fn sizes(file: &Source) -> Vec<[u32; 2]> {
        let things = pictures(&file.doc, &file.pages);
        let size = |p: &Picture| match &file.doc.objects[&p.id] {
            Object::Stream(s) => size_of(&file.doc, &s.dict).unwrap(),
            _ => unreachable!(),
        };
        things.iter().map(size).collect()
    }

    #[test]
    fn nothing_is_lost_without_a_loss_of_detail() {
        let file = sample();
        let small = Source::open("small.pdf", shrink(&file, None)).unwrap();
        // The photo that was there twice is there once.
        assert!(small.bytes.len() * 10 < file.bytes.len() * 6);
        assert_eq!(small.page_count(), 1);
        let text = |f: &Source| f.doc.get_page_content(f.pages[0]);
        assert_eq!(text(&small), text(&file));
        let info = sub(&small.doc, &small.doc.trailer, b"Info").unwrap();
        assert_eq!(info.get(b"Title").unwrap().as_str().unwrap(), b"A (b) \\ c");
        let mut before = pictures(&file.doc, &file.pages);
        let mut after = pictures(&small.doc, &small.pages);
        for (doc, all) in [(&file.doc, &mut before), (&small.doc, &mut after)] {
            for p in all.iter_mut() {
                let Object::Stream(s) = &doc.objects[&p.id] else {
                    unreachable!()
                };
                p.pixels = decode(doc, s, p.gray, p.lossless);
                assert!(p.pixels.is_some());
            }
        }
        assert_eq!((before.len(), after.len()), (3, 2));
        assert!(
            after
                .iter()
                .all(|a| before.iter().any(|b| a.pixels == b.pixels))
        );
    }

    #[test]
    fn pictures_get_the_detail_of_the_size_they_are_shown_at() {
        let file = sample();
        assert_eq!(sizes(&file), [[1600, 1200], [1600, 1200], [1000, 1000]]);
        let small = Source::open("small.pdf", shrink(&file, Some(Detail::MIDDLE))).unwrap();
        // 288 points are 4 inches, 144 are 2. The drawing is so small already that it stays.
        assert_eq!(sizes(&small), [[600, 450], [300, 225], [1000, 1000]]);
        assert!(small.bytes.len() * 8 < file.bytes.len());
        // The mask fits its picture.
        let kinds: Vec<bool> = pictures(&small.doc, &small.pages)
            .iter()
            .map(|p| p.lossless)
            .collect();
        assert_eq!(kinds, [false, false, true]);
        let found = pictures(&small.doc, &small.pages);
        let Object::Stream(mask) = &small.doc.objects[&found[0].mask.unwrap()] else {
            unreachable!()
        };
        assert_eq!(size_of(&small.doc, &mask.dict), Some([600, 450]));
        let mask = decode(&small.doc, mask, true, true).unwrap();
        assert!(mask.as_bytes().iter().all(|&a| a == 200));
        // And another program can read it.
        let page = crate::engine::pdf_io::render_pdf_asset_thumb_png(small.bytes.into(), 0, 600);
        assert!(page.is_ok_and(|png| png.len() > 20_000));
    }

    #[test]
    fn forms_that_draw_forms_without_end_leave_the_pictures_alone() {
        let mut file = sample();
        let doc = &mut file.doc;
        let mut inner = None;
        for _ in 0..12 {
            let id = doc.new_object_id();
            let mut things = dictionary! { "Own" => id };
            if let Some(inner) = inner {
                things.set("In", Object::Reference(inner));
            }
            let form = dictionary! {
                "Type" => "XObject", "Subtype" => "Form",
                "Resources" => dictionary! { "XObject" => things },
            };
            let draw = "/Own Do ".to_owned() + &"/In Do ".repeat(20);
            let form = Stream::new(form, draw.into_bytes());
            doc.objects.insert(id, form.into());
            inner = Some(id);
        }
        let page = file.pages[0];
        assert_eq!(pictures(&file.doc, &file.pages).len(), 3);
        let page = file.doc.get_dictionary_mut(page).unwrap();
        let things = page.get_mut(b"Resources").unwrap().as_dict_mut().unwrap();
        let things = things.get_mut(b"XObject").unwrap().as_dict_mut().unwrap();
        things.set("P", inner.unwrap());
        assert!(pictures(&file.doc, &file.pages).is_empty());
    }

    #[test]
    fn a_size_is_reached_with_as_much_detail_as_fits() {
        let file = sample();
        let all = shrink(&file, None).len();
        assert_eq!(shrink_to(&file, all).len(), all);
        let fine = shrink(&file, Some(Detail::FINE)).len();
        assert_eq!(shrink_to(&file, fine).len(), fine);
        let least = shrink_to(&file, 1);
        assert!(least.len() < shrink(&file, Some(Detail::SMALL)).len());
        assert!(Source::open("least.pdf", least).is_ok());
    }

    #[test]
    fn a_file_never_grows() {
        let file = sample();
        let once = Source::open("once.pdf", shrink(&file, Some(Detail::SMALL))).unwrap();
        let twice = shrink(&once, Some(Detail::SMALL));
        assert!(twice.len() <= once.bytes.len());
    }
}
