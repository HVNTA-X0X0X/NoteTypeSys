//! What a font says about its letters: how a string is cut into codes, and how wide each is.

use hayro::hayro_interpret::hayro_cmap::{CMap, CMapName, WritingMode, load_embedded};
use lopdf::{Dictionary, Document, Object};
use rustc_hash::FxHashMap;

use super::super::pdf_files::{entry, follow, list, sub};
use super::widths::STANDARD;

pub(super) struct Font {
    kind: Kind,
    /// How far letters reach below and above their line, for a size of one.
    pub low: f64,
    pub high: f64,
}

enum Kind {
    /// One byte per letter. A width that is not known is `None`.
    Simple(Box<[Option<f64>; 256]>),
    Composite {
        /// `None` for two bytes that are the number of the glyph.
        map: Option<Box<CMap>>,
        widths: FxHashMap<u32, f64>,
        usual: f64,
    },
}

/// A letter in a string: its bytes, and its width for a size of one.
pub(super) struct Code {
    pub len: usize,
    pub width: Option<f64>,
    /// The spacing between words is added to it.
    pub space: bool,
}

fn number(o: &Object) -> Option<f64> {
    o.as_float_f64().ok()
}

impl Font {
    pub fn read(doc: &Document, font: &Dictionary) -> Result<Self, String> {
        match entry(doc, font, b"Subtype").and_then(|o| o.as_name().ok()) {
            Some(b"Type0") => Self::composite(doc, font),
            kind => Ok(Self::simple(doc, font, kind == Some(b"Type3"))),
        }
    }

    fn simple(doc: &Document, font: &Dictionary, drawn: bool) -> Self {
        let descriptor = sub(doc, font, b"FontDescriptor");
        // Letters that are small drawings have a scale of their own.
        let scale = |i: usize| {
            let m = list(doc, font, b"FontMatrix").get(i);
            m.and_then(|o| number(follow(doc, o))).unwrap_or(0.001)
        };
        let unit = if drawn { scale(0) } else { 0.001 };
        let given = list(doc, font, b"Widths");
        let mut widths = [None; 256];
        if given.is_empty() {
            standard(doc, font, &mut widths);
        } else {
            let first = entry(doc, font, b"FirstChar").and_then(|o| o.as_i64().ok());
            let first = usize::try_from(first.unwrap_or(0)).unwrap_or(0);
            let missing = descriptor
                .and_then(|d| number(entry(doc, d, b"MissingWidth")?))
                .unwrap_or(0.0);
            widths.fill(Some(missing * unit));
            for (slot, w) in widths.iter_mut().skip(first).zip(given) {
                *slot = number(follow(doc, w)).map(|w| w * unit);
            }
        }
        let (mut low, mut high) = heights(doc, descriptor);
        if drawn {
            let area = list(doc, font, b"FontBBox");
            let side = |i: usize| Some(number(follow(doc, area.get(i)?))? * scale(3));
            if let (Some(a), Some(b)) = (side(1), side(3))
                && (b - a).abs() > 0.05
            {
                (low, high) = (a.min(b), a.max(b));
            }
        }
        let kind = Kind::Simple(Box::new(widths));
        Self { kind, low, high }
    }

    fn composite(doc: &Document, font: &Dictionary) -> Result<Self, String> {
        let map = match entry(doc, font, b"Encoding") {
            Some(Object::Name(n)) if n == b"Identity-H" => None,
            Some(Object::Name(n)) => {
                let data = load_embedded(CMapName::from_bytes(n)).ok_or("an unknown encoding")?;
                Some(CMap::parse(data, load_embedded).ok_or("an unreadable encoding")?)
            }
            Some(Object::Stream(s)) => {
                let data = super::plain(doc, s)?;
                Some(CMap::parse(&data, load_embedded).ok_or("an unreadable encoding")?)
            }
            _ => return Err("a font without an encoding".into()),
        };
        let down = |m: &CMap| m.metadata().writing_mode == Some(WritingMode::Vertical);
        if map.as_ref().is_some_and(down) {
            return Err("text that runs from top to bottom".into());
        }
        let inner = list(doc, font, b"DescendantFonts").first();
        let inner = inner
            .and_then(|o| follow(doc, o).as_dict().ok())
            .ok_or("a font that is not complete")?;
        let mut widths = FxHashMap::default();
        let mut rest = list(doc, inner, b"W").iter().map(|o| follow(doc, o));
        while let (Some(first), Some(next)) = (rest.next(), rest.next()) {
            let first = first.as_i64().unwrap_or(0).max(0) as u32;
            if let Ok(each) = next.as_array() {
                for (i, w) in each.iter().enumerate() {
                    let w = number(follow(doc, w)).unwrap_or(0.0);
                    widths.insert(first.saturating_add(i as u32), w * 0.001);
                }
            } else {
                let last = next.as_i64().unwrap_or(0).clamp(0, 0xffff) as u32;
                let w = rest.next().and_then(number).unwrap_or(0.0);
                widths.extend((first..=last).map(|c| (c, w * 0.001)));
            }
        }
        let usual = entry(doc, inner, b"DW").and_then(number).unwrap_or(1000.0) * 0.001;
        let (low, high) = heights(doc, sub(doc, inner, b"FontDescriptor"));
        let map = map.map(Box::new);
        Ok(Self {
            kind: Kind::Composite { map, widths, usual },
            low,
            high,
        })
    }

    /// The letter at the start of `text`, which is not empty.
    pub fn next(&self, text: &[u8]) -> Code {
        match &self.kind {
            Kind::Simple(widths) => Code {
                len: 1,
                width: widths[usize::from(text[0])],
                space: text[0] == b' ',
            },
            Kind::Composite { map, widths, usual } => {
                let code = |n: usize| text[..n].iter().fold(0, |c, b| c << 8 | u32::from(*b));
                let (len, glyph) = match map {
                    None => (2.min(text.len()), None),
                    Some(m) => (1..=4.min(text.len()))
                        .find_map(|n| Some((n, Some(m.lookup_cid_code(code(n), n as u8)?))))
                        .unwrap_or((2.min(text.len()), Some(0))),
                };
                let glyph = glyph.unwrap_or_else(|| code(len));
                Code {
                    len,
                    width: Some(widths.get(&glyph).copied().unwrap_or(*usual)),
                    space: len == 1 && text[0] == b' ',
                }
            }
        }
    }
}

fn heights(doc: &Document, descriptor: Option<&Dictionary>) -> (f64, f64) {
    let read = |key: &[u8]| number(entry(doc, descriptor?, key)?).map(|v| v * 0.001);
    // Many files have nonsense here.
    let low = read(b"Descent").filter(|v| (-0.4..-0.1).contains(v));
    let high = read(b"Ascent").filter(|v| (0.6..1.0).contains(v));
    (low.unwrap_or(-0.22), high.unwrap_or(0.75))
}

/// The widths of a font that every reader has, as far as they are known.
fn standard(doc: &Document, font: &Dictionary, widths: &mut [Option<f64>; 256]) {
    let name = entry(doc, font, b"BaseFont").and_then(|o| o.as_name().ok());
    let name = String::from_utf8_lossy(name.unwrap_or_default()).to_lowercase();
    if name.contains("courier") {
        widths.fill(Some(0.6));
        return;
    }
    let bold = usize::from(name.contains("bold"));
    let slanted = name.contains("italic") || name.contains("oblique");
    let table = if name.contains("helvetica") || name.contains("arial") {
        &STANDARD[bold]
    } else if name.contains("times") {
        &STANDARD[2 + bold + 2 * usize::from(slanted)]
    } else {
        return;
    };
    let encoding = entry(doc, font, b"Encoding");
    let base = match encoding {
        Some(Object::Name(n)) => n.as_slice(),
        Some(Object::Dictionary(d)) => {
            let base = entry(doc, d, b"BaseEncoding").and_then(|o| o.as_name().ok());
            base.unwrap_or_default()
        }
        _ => b"",
    };
    let windows = base == b"WinAnsiEncoding";
    // All encodings agree on the first half, but for two quotation marks.
    let end = if windows { 256 } else { 127 };
    for code in 32..end {
        widths[code] = Some(f64::from(table[code - 32]) * 0.001);
    }
    if base.is_empty() {
        widths[0x27] = Some(f64::from(table[0x92 - 32]) * 0.001);
        widths[0x60] = Some(f64::from(table[0x91 - 32]) * 0.001);
    }
    if let Some(Object::Dictionary(d)) = encoding {
        let mut at = 0;
        for o in list(doc, d, b"Differences") {
            match follow(doc, o) {
                Object::Integer(n) => at = usize::try_from(*n).unwrap_or(256),
                Object::Name(n) => {
                    if let Some(slot) = widths.get_mut(at) {
                        // Letters are named after themselves.
                        *slot = match n.as_slice() {
                            [c] if c.is_ascii_alphabetic() => {
                                Some(f64::from(table[usize::from(*c) - 32]) * 0.001)
                            }
                            b"space" => Some(f64::from(table[0]) * 0.001),
                            _ => None,
                        };
                    }
                    at += 1;
                }
                _ => {}
            }
        }
    }
}
