//! New pages from those of a PDF file: words and numbers at the edge, room for notes beside the page,
//! and several pages on one sheet of paper. The pages keep their text and drawings; nothing is turned
//! into a picture.

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

use super::pdf_files::{Source, entry, list, save, sub, unpack};
use super::pdf_io::PT_PER_MM;
use super::pdf_io::{UNICODE_FONT, add_unicode_font};
use super::pdf_objects::{Geometry, inherited};
use super::text_outline::{Segment, Style, layout};
use crate::model::ink::TextAlign;

/// A text at the edge of every page.
#[derive(Clone, Debug)]
pub struct Stamp {
    /// Left, middle and right at the top, then the same at the bottom. `{page}`, `{pages}`, `{date}`
    /// and `{file}` are filled in.
    pub texts: [String; 6],
    pub size_pt: f32,
    /// The number of the first page.
    pub first: usize,
    /// Numbers get zeros in front up to this many digits, as lawyers want them.
    pub digits: usize,
    /// The first page has no text, but counts.
    pub skip_first: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Right,
    Left,
    Below,
    Around,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ruling {
    Blank,
    Lines,
    Dots,
    Grid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    /// This many pages on each side of the paper.
    Pages(usize),
    /// Two on each side, in the order that makes a booklet once the paper is folded.
    Booklet,
}

fn op(name: &str, numbers: &[f32]) -> Operation {
    Operation::new(name, numbers.iter().map(|n| (*n).into()).collect())
}

fn encode(ops: Vec<Operation>) -> Result<Vec<u8>, String> {
    let content = Content { operations: ops };
    content.encode().map_err(|e| e.to_string())
}

/// What a page draws, unpacked.
fn content(doc: &Document, id: ObjectId) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    for part in doc.get_page_contents(id) {
        let Ok(stream) = doc.get_object(part).and_then(Object::as_stream) else {
            continue;
        };
        if stream.dict.has(b"Filter") {
            data.extend(unpack(stream)?);
        } else {
            data.extend_from_slice(&stream.content);
        }
        data.push(b'\n');
    }
    Ok(data)
}

fn resources(doc: &Document, id: ObjectId) -> Dictionary {
    let own = inherited(doc, id, b"Resources").and_then(|o| doc.dereference(o).ok());
    own.and_then(|(_, o)| o.as_dict().ok().cloned())
        .unwrap_or_default()
}

/// Takes a page's own coordinates to those of the page as it is seen, and back.
fn back([a, b, c, d, e, f]: [f32; 6]) -> [f32; 6] {
    let det = a * d - b * c;
    [
        d / det,
        -b / det,
        -c / det,
        a / det,
        (c * f - d * e) / det,
        (b * e - a * f) / det,
    ]
}

/// Draws `form` over a page. Its coordinates are those of the page as it is seen, in points from the
/// lower left corner. With `within`, the old content is cut off there.
pub(super) fn paint_over(
    doc: &mut Document,
    id: ObjectId,
    form: ObjectId,
    within: Option<[f32; 4]>,
) -> Result<(), String> {
    let place = Geometry::read(doc, id).ok_or("A page has no size")?;
    let mut res = resources(doc, id);
    let mut objects = sub(doc, &res, b"XObject").cloned().unwrap_or_default();
    let mut name = "NTS".to_owned();
    while objects.has(name.as_bytes()) {
        name.push('x');
    }
    objects.set(name.as_bytes(), form);
    res.set("XObject", objects);

    // Some files leave a state open at the end of a page, which would move what comes after it.
    let old = content(doc, id)?;
    let open = Content::decode(&old).map_or(0, |c| {
        c.operations
            .iter()
            .fold(0i32, |n, o| match o.operator.as_str() {
                "q" => n + 1,
                "Q" => (n - 1).max(0),
                _ => n,
            })
    });
    let mut before = vec![op("q", &[])];
    if let Some([x0, y0, x1, y1]) = within {
        before.push(op("re", &[x0, y0, x1 - x0, y1 - y0]));
        before.extend([op("W", &[]), op("n", &[])]);
    }
    let mut after: Vec<Operation> = (0..=open).map(|_| op("Q", &[])).collect();
    after.extend([
        op("q", &[]),
        op("cm", &back(place.matrix)),
        Operation::new("Do", vec![Object::Name(name.into_bytes())]),
        op("Q", &[]),
    ]);
    let before = doc.add_object(Stream::new(Dictionary::new(), encode(before)?));
    let mut after = encode(after)?;
    after.insert(0, b'\n');
    let after = doc.add_object(Stream::new(Dictionary::new(), after));
    let mut parts: Vec<Object> = vec![before.into()];
    parts.extend(doc.get_page_contents(id).into_iter().map(Object::from));
    parts.push(after.into());
    let page = doc.get_dictionary_mut(id).map_err(|e| e.to_string())?;
    page.set("Contents", parts);
    page.set("Resources", res);
    Ok(())
}

/// Draws `form` beneath a page's existing content, in visible page coordinates (points).
pub(super) fn paint_under(doc: &mut Document, id: ObjectId, form: ObjectId) -> Result<(), String> {
    let place = Geometry::read(doc, id).ok_or("A page has no size")?;
    let mut res = resources(doc, id);
    let mut objects = sub(doc, &res, b"XObject").cloned().unwrap_or_default();
    let mut name = "NTSBg".to_owned();
    while objects.has(name.as_bytes()) {
        name.push('x');
    }
    objects.set(name.as_bytes(), form);
    res.set("XObject", objects);

    let before_ops = vec![
        op("q", &[]),
        op("cm", &back(place.matrix)),
        Operation::new("Do", vec![Object::Name(name.into_bytes())]),
        op("Q", &[]),
    ];
    let mut before_bytes = encode(before_ops)?;
    before_bytes.push(b'\n');
    let before = doc.add_object(Stream::new(Dictionary::new(), before_bytes));
    let mut parts: Vec<Object> = vec![before.into()];
    parts.extend(doc.get_page_contents(id).into_iter().map(Object::from));
    let page = doc.get_dictionary_mut(id).map_err(|e| e.to_string())?;
    page.set("Contents", parts);
    page.set("Resources", res);
    Ok(())
}

pub(super) fn add_form(
    doc: &mut Document,
    size: [f32; 2],
    res: Dictionary,
    ops: Vec<Operation>,
) -> Result<ObjectId, String> {
    let dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Form", "Resources" => res,
        "BBox" => [0.0, 0.0, size[0], size[1]].map(Object::from).to_vec(),
    };
    let mut form = Stream::new(dict, encode(ops)?);
    let _ = form.compress();
    Ok(doc.add_object(form))
}

/// Words that cannot be seen but found and copied, `width` wide from `x` on, all in points.
pub(super) fn hidden_words(
    ops: &mut Vec<Operation>,
    text: &str,
    at: [f32; 2],
    size: f32,
    width: f32,
) {
    let units: Vec<u16> = text.encode_utf16().collect();
    // Every character of the invisible font is half as wide as it is high.
    let plain = units.len() as f32 * 0.5 * size;
    let bytes = units.iter().flat_map(|u| u.to_be_bytes()).collect();
    let font = Object::Name(UNICODE_FONT.as_bytes().to_vec());
    ops.extend([
        op("BT", &[]),
        Operation::new("Tr", vec![3.into()]),
        Operation::new("Tf", vec![font, size.into()]),
        op("Tz", &[width / plain.max(0.01) * 100.0]),
        op("Td", &at),
        Operation::new(
            "Tj",
            vec![Object::String(bytes, lopdf::StringFormat::Hexadecimal)],
        ),
        op("ET", &[]),
    ]);
}

fn fill_in(text: &str, page: usize, pages: usize, stamp: &Stamp, name: &str, date: &str) -> String {
    let number = |n: usize| format!("{n:0width$}", width = stamp.digits);
    // The name comes last: a file may be called “{page}”.
    text.replace("{pages}", &number(pages))
        .replace("{page}", &number(page))
        .replace("{date}", date)
        .replace("{file}", name)
}

/// The file with a line of text at the edges of its pages.
pub fn stamp(file: &Source, how: &Stamp) -> Result<Vec<u8>, String> {
    if how.texts.iter().all(|t| t.trim().is_empty()) {
        return Err("There is no text to add".into());
    }
    let mut doc = file.copy();
    let font = add_unicode_font(&mut doc);
    let date = crate::i18n::when::on_paper(chrono::Local::now().date_naive());
    let name = file.name.trim_end_matches(".pdf");
    let last = how.first + file.page_count() - 1;
    let size = how.size_pt.clamp(4.0, 48.0);
    for (i, id) in file.pages.iter().enumerate() {
        if i == 0 && how.skip_first {
            continue;
        }
        let place = Geometry::read(&doc, *id).ok_or("A page has no size")?;
        let [w, h] = place.size;
        let edge = (w.min(h) * 0.05).clamp(12.0, 34.0);
        let mut ops = vec![op("rg", &[0.0, 0.0, 0.0])];
        for (slot, text) in how.texts.iter().enumerate() {
            let text = fill_in(text.trim(), how.first + i, last, how, name, &date);
            if text.is_empty() {
                continue;
            }
            let style = Style {
                family: None,
                size_pt: size,
                bold: false,
                italic: false,
                underline: false,
                align: [TextAlign::Left, TextAlign::Center, TextAlign::Right][slot % 3],
                line_spacing: 1.2,
                letter_spacing: 0.0,
                width_mm: (w - 2.0 * edge) / PT_PER_MM,
            };
            let lines = layout(&text.replace('\n', " "), &style);
            // At the bottom, a long text grows upwards.
            let first = lines.first().map_or(0.0, |l| l.baseline);
            let end = lines.last().map_or(0.0, |l| l.baseline);
            let top = if slot < 3 {
                h - edge - size * 0.72 + first * PT_PER_MM
            } else {
                edge + end * PT_PER_MM
            };
            let at = |x: f32, y: f32| [edge + x * PT_PER_MM, top - y * PT_PER_MM];
            for line in &lines {
                for part in &line.outline {
                    ops.push(match *part {
                        Segment::Move(x, y) => op("m", &at(x, y)),
                        Segment::Line(x, y) => op("l", &at(x, y)),
                        Segment::Curve(ax, ay, bx, by, x, y) => {
                            op("c", &[at(ax, ay), at(bx, by), at(x, y)].concat())
                        }
                        Segment::Close => op("h", &[]),
                    });
                }
                if !line.outline.is_empty() {
                    ops.push(op("f", &[]));
                }
                if !line.text.is_empty() {
                    let start = at(line.x, line.baseline);
                    hidden_words(&mut ops, &line.text, start, size, line.width * PT_PER_MM);
                }
            }
        }
        let fonts = dictionary! { UNICODE_FONT => font };
        let form = add_form(&mut doc, [w, h], dictionary! { "Font" => fonts }, ops)?;
        paint_over(&mut doc, *id, form, None)?;
    }
    save(&mut doc)
}

/// A diagonal or straight translucent text watermark across chosen pages.
#[derive(Clone, Debug)]
pub struct Watermark {
    pub text: String,
    pub size_pt: f32,
    pub angle_deg: f32,
    pub opacity: f32,
    pub color_rgb: [u8; 3],
    pub behind: bool,
    /// Page range like `1-3, 5`; empty applies to every page.
    pub pages: String,
}

impl Default for Watermark {
    fn default() -> Self {
        Self {
            text: String::new(),
            size_pt: 52.0,
            angle_deg: 45.0,
            opacity: 0.22,
            color_rgb: [120, 120, 128],
            behind: true,
            pages: String::new(),
        }
    }
}

/// Stamp a Bates number (`{prefix}{page}{suffix}`, zero-padded) onto every page.
// Exposed as part of the notesys-core library API and covered by unit tests; the UI calls `stamp()`.
#[allow(dead_code)]
pub fn bates(
    file: &Source,
    prefix: &str,
    suffix: &str,
    first: usize,
    digits: usize,
    slot: usize,
    size_pt: f32,
) -> Result<Vec<u8>, String> {
    let mut texts: [String; 6] = Default::default();
    texts[slot.min(5)] = format!("{prefix}{{page}}{suffix}");
    let how = Stamp {
        texts,
        size_pt,
        first,
        digits: digits.clamp(1, 10),
        skip_first: false,
    };
    stamp(file, &how)
}

/// The file with a translucent rotated watermark behind or over the chosen pages.
pub fn watermark(file: &Source, how: &Watermark) -> Result<Vec<u8>, String> {
    let label = how.text.trim();
    if label.is_empty() {
        return Err("There is no watermark text to add".into());
    }
    let count = file.page_count();
    let targets = if how.pages.trim().is_empty() {
        (0..count).collect::<Vec<_>>()
    } else {
        let picked = super::pdf_crop::parse_page_range(&how.pages, count);
        if picked.is_empty() {
            return Err("No matching pages for this watermark".into());
        }
        picked
    };
    let opacity = how.opacity.clamp(0.05, 1.0);
    let size = how.size_pt.clamp(8.0, 180.0);
    let (sin, cos) = how.angle_deg.clamp(-180.0, 180.0).to_radians().sin_cos();
    let rgb = how.color_rgb.map(|c| f32::from(c) / 255.0);

    let mut doc = file.copy();
    let gs_id = doc.add_object(dictionary! {
        "Type" => "ExtGState",
        "ca" => opacity,
        "CA" => opacity,
    });
    for idx in targets {
        let id = file.pages[idx];
        let place = Geometry::read(&doc, id).ok_or("A page has no size")?;
        let [w, h] = place.size;
        let (cx, cy) = (w * 0.5, h * 0.5);
        let style = Style {
            family: None,
            size_pt: size,
            bold: true,
            italic: false,
            underline: false,
            align: TextAlign::Center,
            line_spacing: 1.15,
            letter_spacing: 0.0,
            width_mm: ((w.max(h) * 1.1) / PT_PER_MM).max(40.0),
        };
        let lines = layout(label, &style);
        let first_base = lines.first().map_or(0.0, |l| l.baseline);
        let last_base = lines.last().map_or(0.0, |l| l.baseline);
        let box_w_pt = style.width_mm * PT_PER_MM;
        let origin_x = cx - box_w_pt * 0.5;
        let text_mid = (first_base + last_base) * 0.5 * PT_PER_MM;
        let origin_top = cy + text_mid + size * 0.34;
        let at =
            |x_mm: f32, y_mm: f32| [origin_x + x_mm * PT_PER_MM, origin_top - y_mm * PT_PER_MM];
        let mut ops = vec![
            op("q", &[]),
            Operation::new("gs", vec![Object::Name(b"GS1".to_vec())]),
            op("rg", &rgb),
            op(
                "cm",
                &[
                    cos,
                    sin,
                    -sin,
                    cos,
                    cx - cos * cx + sin * cy,
                    cy - sin * cx - cos * cy,
                ],
            ),
        ];
        for line in &lines {
            for seg in &line.outline {
                ops.push(match *seg {
                    Segment::Move(x, y) => op("m", &at(x, y)),
                    Segment::Line(x, y) => op("l", &at(x, y)),
                    Segment::Curve(ax, ay, bx, by, x, y) => {
                        op("c", &[at(ax, ay), at(bx, by), at(x, y)].concat())
                    }
                    Segment::Close => op("h", &[]),
                });
            }
            if !line.outline.is_empty() {
                ops.push(op("f", &[]));
            }
        }
        ops.push(op("Q", &[]));
        let res = dictionary! { "ExtGState" => dictionary! { "GS1" => gs_id } };
        let form = add_form(&mut doc, [w, h], res, ops)?;
        if how.behind {
            paint_under(&mut doc, id, form)?;
        } else {
            paint_over(&mut doc, id, form, None)?;
        }
    }
    save(&mut doc)
}

/// Lines, dots or a grid in one part of the new page.
fn rule(ops: &mut Vec<Operation>, [x0, y0, x1, y1]: [f32; 4], ruling: Ruling) {
    const GAP: f32 = 8.0 * PT_PER_MM;
    const DOTS: f32 = 5.0 * PT_PER_MM;
    let steps = |from: f32, to: f32, gap: f32| {
        let n = ((to - from) / gap + 0.01).floor().max(0.0) as usize;
        (0..=n).map(move |i| from + i as f32 * gap)
    };
    match ruling {
        Ruling::Blank => {}
        Ruling::Lines => {
            for y in steps(0.0, y1 - y0, GAP) {
                ops.extend([op("m", &[x0, y1 - y]), op("l", &[x1, y1 - y])]);
            }
            ops.push(op("S", &[]));
        }
        Ruling::Grid => {
            let (w, h) = (((x1 - x0) / DOTS).floor(), ((y1 - y0) / DOTS).floor());
            for x in steps(x0, x1, DOTS) {
                ops.extend([op("m", &[x, y1]), op("l", &[x, y1 - h * DOTS])]);
            }
            for y in steps(0.0, y1 - y0, DOTS) {
                ops.extend([op("m", &[x0, y1 - y]), op("l", &[x0 + w * DOTS, y1 - y])]);
            }
            ops.push(op("S", &[]));
        }
        Ruling::Dots => {
            // A line of no length with round ends is a dot.
            for y in steps(0.0, y1 - y0, DOTS) {
                for x in steps(x0, x1, DOTS) {
                    ops.extend([op("m", &[x, y1 - y]), op("l", &[x, y1 - y])]);
                }
            }
            ops.push(op("S", &[]));
        }
    }
}

/// The file with paper added to its pages, `room_mm` wide. Links and forms stay where they are.
pub fn margins(file: &Source, side: Side, room_mm: f32, ruling: Ruling) -> Result<Vec<u8>, String> {
    let room = room_mm.clamp(5.0, 400.0) * PT_PER_MM;
    let [left, below, right, above] = match side {
        Side::Right => [0.0, 0.0, room, 0.0],
        Side::Left => [room, 0.0, 0.0, 0.0],
        Side::Below => [0.0, room, 0.0, 0.0],
        Side::Around => [room; 4],
    };
    let mut doc = file.copy();
    for id in &file.pages {
        let old = Geometry::read(&doc, *id).ok_or("A page has no size")?;
        let [w, h] = old.size;
        // The larger page in the coordinates of the old one.
        let [a, b, c, d, e, f] = back(old.matrix);
        let point = |x: f32, y: f32| [a * x + c * y + e, b * x + d * y + f];
        let ([ax, ay], [bx, by]) = (point(-left, -below), point(w + right, h + above));
        let frame = [ax.min(bx), ay.min(by), ax.max(bx), ay.max(by)];

        let grey = 0.72;
        let mut ops = vec![op("RG", &[grey; 3]), op("w", &[0.5])];
        if ruling == Ruling::Dots {
            ops.extend([op("w", &[1.1]), op("J", &[1.0])]);
        }
        const AIR: f32 = 6.0 * PT_PER_MM;
        let (tw, th) = (w + left + right, h + below + above);
        // Fifty metres. Lines and dots for more would fill all memory.
        if !tw.is_finite() || !th.is_finite() || tw.max(th) > 144_000.0 {
            return Err("A page of this file is larger than any paper".into());
        }
        let parts: Vec<[f32; 4]> = match side {
            Side::Right => vec![[w + AIR, AIR, tw - AIR, th - 2.0 * AIR]],
            Side::Left => vec![[AIR, AIR, left - AIR, th - 2.0 * AIR]],
            Side::Below => vec![[AIR, AIR, tw - AIR, below - AIR]],
            Side::Around => vec![
                [AIR, th - above + AIR, tw - AIR, th - AIR],
                [AIR, AIR, tw - AIR, below - AIR],
                [AIR, below, left - AIR, th - above],
                [tw - right + AIR, below, tw - AIR, th - above],
            ],
        };
        for part in parts.into_iter().filter(|p| p[2] > p[0] && p[3] > p[1]) {
            rule(&mut ops, part, ruling);
        }
        let boxes = [&b"MediaBox"[..], b"CropBox"];
        let page = doc.get_dictionary_mut(*id).map_err(|e| e.to_string())?;
        for key in boxes {
            page.set(key, frame.map(Object::from).to_vec());
        }
        for key in [&b"TrimBox"[..], b"BleedBox", b"ArtBox"] {
            page.remove(key);
        }
        let form = add_form(&mut doc, [tw, th], Dictionary::new(), ops)?;
        // What lay outside the old page must not show up on the new paper.
        paint_over(&mut doc, *id, form, Some(old.bbox))?;
    }
    save(&mut doc)
}

/// The page as something that can be drawn elsewhere, with its notes and filled in fields.
fn as_form(doc: &mut Document, id: ObjectId) -> Result<(ObjectId, [f32; 2]), String> {
    let place = Geometry::read(doc, id).ok_or("A page has no size")?;
    let mut res = resources(doc, id);
    // A form starts with the colours of whatever is drawn around it.
    let mut data = b"q 0 g 0 G 1 w 0 J 0 j 10 M [] 0 d\n".to_vec();
    data.extend(content(doc, id)?);

    let mut objects = sub(doc, &res, b"XObject").cloned().unwrap_or_default();
    let page = doc.get_dictionary(id).map_err(|e| e.to_string())?.clone();
    let mut after = Vec::new();
    for (n, note) in list(doc, &page, b"Annots").iter().enumerate() {
        let Some((look, moved)) = look_of(doc, note) else {
            continue;
        };
        let name = format!("NTSNote{n}");
        objects.set(name.as_bytes(), look);
        after.extend([
            op("q", &[]),
            op("cm", &moved),
            Operation::new("Do", vec![Object::Name(name.into_bytes())]),
            op("Q", &[]),
        ]);
    }
    if !after.is_empty() {
        let open = Content::decode(&data).map_or(1, |c| {
            let count = |what| c.operations.iter().filter(|o| o.operator == what).count();
            count("q").saturating_sub(count("Q"))
        });
        data.extend(b"Q\n".repeat(open));
        data.extend(encode(after)?);
        res.set("XObject", objects);
    }
    let mut dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Form", "Resources" => res,
        "BBox" => place.bbox.map(Object::from).to_vec(),
        "Matrix" => place.matrix.map(Object::from).to_vec(),
    };
    if let Ok(group) = page.get(b"Group") {
        dict.set("Group", group.clone());
    }
    let mut form = Stream::new(dict, data);
    let _ = form.compress();
    Ok((doc.add_object(form), place.size))
}

/// What a note or field looks like, and the way from there to its place on the page (ISO 32000, 12.5.5).
fn look_of(doc: &Document, note: &Object) -> Option<(ObjectId, [f32; 6])> {
    let note = doc.dereference(note).ok()?.1.as_dict().ok()?;
    let flags = note.get(b"F").and_then(Object::as_i64).unwrap_or(0);
    let popup = note.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Popup");
    if flags & (2 | 32) != 0 || popup {
        return None;
    }
    let looks = sub(doc, note, b"AP")?;
    let mut look = looks.get(b"N").ok()?;
    if let Some(Object::Dictionary(states)) = entry(doc, looks, b"N") {
        look = states.get(note.get(b"AS").ok()?.as_name().ok()?).ok()?;
    }
    let id = look.as_reference().ok()?;
    let form = &doc.get_object(id).ok()?.as_stream().ok()?.dict;
    let four = |o: &Dictionary, key: &[u8]| -> Option<[f32; 4]> {
        let v: Vec<f32> = list(doc, o, key)
            .iter()
            .filter_map(|n| doc.dereference(n).ok()?.1.as_float().ok())
            .collect();
        v.try_into().ok()
    };
    let [x0, y0, x1, y1] = four(note, b"Rect")?;
    let [l, b, r, t] = four(form, b"BBox")?;
    let m: Vec<f32> = list(doc, form, b"Matrix")
        .iter()
        .filter_map(|n| n.as_float().ok())
        .collect();
    let m: [f32; 6] = m.try_into().unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let corners = [(l, b), (r, b), (l, t), (r, t)];
    let corners = corners.map(|(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]));
    let span = |v: [f32; 4]| {
        let low = v.iter().copied().fold(f32::INFINITY, f32::min);
        (
            low,
            v.iter().copied().fold(f32::NEG_INFINITY, f32::max) - low,
        )
    };
    let (left, width) = span(corners.map(|c| c.0));
    let (low, height) = span(corners.map(|c| c.1));
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let (sx, sy) = ((x1 - x0).abs() / width, (y1 - y0).abs() / height);
    let (x, y) = (x0.min(x1), y0.min(y1));
    Some((id, [sx, 0.0, 0.0, sy, x - left * sx, y - low * sy]))
}

/// Which pages go on each side, `None` for an empty place.
pub fn sheets(count: usize, how: Sheet) -> Vec<Vec<Option<usize>>> {
    let there = |i: usize| (i < count).then_some(i);
    match how {
        Sheet::Pages(n) => (0..count.div_ceil(n.max(1)))
            .map(|s| (s * n..(s + 1) * n).map(there).collect())
            .collect(),
        Sheet::Booklet => {
            let all = count.next_multiple_of(4);
            (0..all / 2)
                .map(|s| {
                    let (outer, inner) = (all - 1 - s, s);
                    // The left page of a front is the last one, that of a back the first.
                    let pair = if s % 2 == 0 {
                        [outer, inner]
                    } else {
                        [inner, outer]
                    };
                    pair.map(there).to_vec()
                })
                .collect()
        }
    }
}

/// Columns and rows for `n` pages of the shape `page` on the paper, and whether the paper lies on its
/// side: whatever shows the pages largest.
fn grid(n: usize, page: [f32; 2], paper: [f32; 2]) -> (usize, usize, bool) {
    let mut best = (0.0, (1, n.max(1), false));
    for columns in (1..=n.max(1)).filter(|c| n.is_multiple_of(*c)) {
        for turned in [false, true] {
            let [w, h] = if turned { [paper[1], paper[0]] } else { paper };
            let rows = n / columns;
            let fit = (w / columns as f32 / page[0]).min(h / rows as f32 / page[1]);
            if fit > best.0 * 1.001 {
                best = (fit, (columns, rows, turned));
            }
        }
    }
    best.1
}

/// Several pages on one side of paper `paper_mm` large, with a thin frame around each if wanted.
pub fn on_sheets(
    file: &Source,
    how: Sheet,
    paper_mm: [f32; 2],
    frames: bool,
) -> Result<Vec<u8>, String> {
    let mut doc = file.copy();
    let mut forms = Vec::with_capacity(file.pages.len());
    for id in &file.pages {
        forms.push(as_form(&mut doc, *id)?);
    }
    let paper = paper_mm.map(|v| v.max(20.0) * PT_PER_MM);
    let paper = [paper[0].min(paper[1]), paper[0].max(paper[1])];
    let booklet = how == Sheet::Booklet;
    let (columns, rows, turned) = match how {
        Sheet::Booklet => (2, 1, true),
        Sheet::Pages(n) => grid(n, forms[0].1, paper),
    };
    let [w, h] = if turned { [paper[1], paper[0]] } else { paper };
    let edge = if booklet { 0.0 } else { 5.0 * PT_PER_MM };
    let gap = if booklet { 0.0 } else { 4.0 * PT_PER_MM };
    let cell = [
        (w - 2.0 * edge - gap * (columns - 1) as f32) / columns as f32,
        (h - 2.0 * edge - gap * (rows - 1) as f32) / rows as f32,
    ];
    let root = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for side in sheets(forms.len(), how) {
        let mut ops = Vec::new();
        let mut objects = Dictionary::new();
        for (slot, page) in side.iter().enumerate() {
            let Some(page) = page else { continue };
            let (form, [pw, ph]) = forms[*page];
            let scale = (cell[0] / pw).min(cell[1] / ph);
            let (column, row) = (slot % columns, slot / columns);
            let mut x = edge + column as f32 * (cell[0] + gap) + (cell[0] - pw * scale) / 2.0;
            if booklet {
                // The pages meet at the fold.
                x = w / 2.0 - if column == 0 { pw * scale } else { 0.0 };
            }
            let y = h - edge - row as f32 * (cell[1] + gap) - (cell[1] + ph * scale) / 2.0;
            let name = format!("P{slot}");
            objects.set(name.as_bytes(), form);
            ops.extend([
                op("q", &[]),
                op("cm", &[scale, 0.0, 0.0, scale, x, y]),
                Operation::new("Do", vec![Object::Name(name.into_bytes())]),
                op("Q", &[]),
            ]);
            if frames {
                ops.extend([
                    op("G", &[0.6]),
                    op("w", &[0.5]),
                    op("re", &[x, y, pw * scale, ph * scale]),
                    op("S", &[]),
                ]);
            }
        }
        let drawn = doc.add_object(Stream::new(Dictionary::new(), encode(ops)?));
        kids.push(
            doc.add_object(dictionary! {
                "Type" => "Page", "Parent" => root, "Contents" => drawn,
                "MediaBox" => [0.0, 0.0, w, h].map(Object::from).to_vec(),
                "Resources" => dictionary! { "XObject" => objects },
            })
            .into(),
        );
    }
    let count = kids.len() as i64;
    let node = dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count };
    doc.objects.insert(root, node.into());
    let catalog = doc.catalog_mut().map_err(|e| e.to_string())?;
    // All of this speaks of the old pages.
    for key in [
        &b"Outlines"[..],
        b"AcroForm",
        b"Dests",
        b"Names",
        b"StructTreeRoot",
        b"MarkInfo",
        b"PageLabels",
        b"OpenAction",
        b"PageMode",
        b"PageLayout",
        b"Threads",
    ] {
        catalog.remove(key);
    }
    catalog.set("Pages", root);
    doc.prune_objects();
    save(&mut doc)
}

/// The order of the pages when the fronts of a pile were scanned into one file and the backs into
/// another. A pile that was simply turned over gives the backs from the last to the first.
pub fn fronts_and_backs(fronts: usize, backs: usize, backwards: bool) -> Vec<(usize, usize)> {
    let back = |i: usize| if backwards { backs - 1 - i } else { i };
    // A page that has no back is the last one of the pile.
    (0..fronts.max(backs))
        .flat_map(|i| {
            [
                (i < fronts).then_some((0, i)),
                (i < backs).then(|| (1, back(i))),
            ]
        })
        .flatten()
        .collect()
}

#[cfg(test)]
#[path = "pdf_layout/tests.rs"]
mod tests;
