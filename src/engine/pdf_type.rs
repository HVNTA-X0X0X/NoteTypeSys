//! Text in PDFs with real fonts: measured and shaped as on the screen, and only the letters that
//! are used go into the file. It can be searched and copied.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::rc::Rc;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use rustc_hash::FxHashMap;
use subsetter::GlyphRemapper;

use super::text_outline::{Face, Stack};

/// How letters look, apart from their size and colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Look {
    /// A font of `richtext::font_name`.
    pub font: u16,
    pub bold: bool,
    pub italic: bool,
}

/// One glyph of a word. Lengths are in units of the text size.
#[derive(Debug, Clone, Copy)]
pub struct Set {
    /// Which font of the PDF, and the number of the glyph in it.
    font: u16,
    glyph: u16,
    pub advance: f32,
    offset: (f32, f32),
    slant: f32,
    thick: bool,
}

struct Font {
    face: Face2,
    glyphs: GlyphRemapper,
    /// What each glyph stands for, and its width in thousandths.
    known: BTreeMap<u16, (String, f32)>,
}

/// What of a face is needed to write it.
struct Face2 {
    bytes: std::sync::Arc<Vec<u8>>,
    index: u32,
    axes: Vec<(&'static str, f32)>,
}

/// The fonts of one PDF.
#[derive(Default)]
pub struct Letters {
    stacks: FxHashMap<Look, Option<Rc<Stack>>>,
    fonts: Vec<Font>,
    words: FxHashMap<(Look, String), Rc<[Set]>>,
}

/// Fonts whose makers forbid putting them into documents.
fn forbidden(face: &Face) -> bool {
    use skrifa::raw::{FontRef, TableProvider as _};
    FontRef::from_index(&face.bytes, face.index)
        .and_then(|f| f.os2())
        .is_ok_and(|os2| os2.fs_type() & 0xf == 2)
}

impl Letters {
    fn stack(&mut self, look: Look) -> Option<Rc<Stack>> {
        let make = || {
            let name = super::richtext::font_name(look.font);
            let family = (look.font != 0).then_some(name);
            let own = Stack::new(family, look.bold, look.italic)?;
            if forbidden(own.face(0)) {
                return Stack::new(None, look.bold, look.italic).map(Rc::new);
            }
            Some(Rc::new(own))
        };
        self.stacks.entry(look).or_insert_with(make).clone()
    }

    /// Height above and below the line, in units of the text size.
    pub fn height(&mut self, look: Look) -> (f32, f32) {
        self.stack(look).map_or((0.93, 0.25), |s| {
            let face = s.face(0);
            (face.ascent / face.units, -face.descent / face.units)
        })
    }

    fn font_of(&mut self, face: &Face) -> u16 {
        let same = |f: &Font| {
            std::sync::Arc::ptr_eq(&f.face.bytes, &face.bytes)
                && f.face.index == face.index
                && f.face.axes == face.axes
        };
        let at = self.fonts.iter().position(same).unwrap_or_else(|| {
            self.fonts.push(Font {
                face: Face2 {
                    bytes: face.bytes.clone(),
                    index: face.index,
                    axes: face.axes.clone(),
                },
                glyphs: GlyphRemapper::new(),
                known: BTreeMap::new(),
            });
            self.fonts.len() - 1
        });
        at as u16
    }

    /// The glyphs of a word, or of anything else without a line break.
    pub fn set(&mut self, text: &str, look: Look) -> Rc<[Set]> {
        if let Some(known) = self.words.get(&(look, text.to_owned())) {
            return Rc::clone(known);
        }
        let mut out = Vec::new();
        if let Some(stack) = self.stack(look) {
            let glyphs = stack.shape(text);
            // The letters of a glyph go on until the next glyph's begin.
            let mut starts: Vec<usize> = glyphs.iter().map(|g| g.cluster).collect();
            starts.sort_unstable();
            starts.dedup();
            let mut last = None;
            for g in glyphs {
                let Ok(id) = u16::try_from(g.id) else {
                    continue;
                };
                let end = starts.partition_point(|s| *s <= g.cluster);
                let end = starts.get(end).copied().unwrap_or(text.len());
                // Of several glyphs for the same letters, the first one stands for them.
                let letters = if last == Some(g.cluster) {
                    ""
                } else {
                    &text[g.cluster..end]
                };
                if id == 0 && letters.chars().all(|c| matches!(c, '\u{300}'..='\u{36f}')) {
                    // No font has this accent: leave it out instead of printing a box.
                    continue;
                }
                last = Some(g.cluster);
                let face = stack.face(g.face);
                let font = self.font_of(face);
                let (slant, thick) = stack.made_up(g.face, look.italic, look.bold);
                let f = &mut self.fonts[usize::from(font)];
                let glyph = f.glyphs.remap(id);
                f.known
                    .entry(glyph)
                    .or_insert_with(|| (letters.to_owned(), g.advance * 1000.0));
                out.push(Set {
                    font,
                    glyph,
                    advance: g.advance,
                    offset: g.offset,
                    slant,
                    thick,
                });
            }
        }
        let out: Rc<[Set]> = out.into();
        self.words.insert((look, text.to_owned()), Rc::clone(&out));
        out
    }

    /// Width of glyphs in points. `spacing` is added after each.
    pub fn width(glyphs: &[Set], size: f32, spacing: f32) -> f32 {
        glyphs.iter().map(|g| g.advance * size + spacing).sum()
    }

    /// Writes glyphs from (`x`, `y`) on, the origin being at the bottom left of the page.
    pub fn draw(
        &self,
        out: &mut String,
        glyphs: &[Set],
        (x, y): (f32, f32),
        size: f32,
        spacing: f32,
    ) {
        let mut pen = x;
        for part in glyphs.chunk_by(|a, b| {
            (a.font, a.slant.to_bits(), a.thick, a.offset)
                == (b.font, b.slant.to_bits(), b.thick, b.offset)
        }) {
            let first = &part[0];
            let known = &self.fonts[usize::from(first.font)].known;
            let (dx, dy) = first.offset;
            let _ = write!(out, "BT /T{} {size:.2} Tf ", first.font);
            if first.thick {
                // Bold for a font that has none: a line around every letter, in its own colour.
                let _ = write!(out, "2 Tr {:.3} w ", size * 0.028);
            }
            let _ = write!(
                out,
                "1 0 {:.3} 1 {:.2} {:.2} Tm [<",
                first.slant,
                pen + dx * size,
                y + dy * size
            );
            // Difference between where the reader's pen is and where it should be.
            let mut off = 0.0f32;
            for g in part {
                if off.abs() >= 0.5 {
                    let _ = write!(out, "> {:.0} <", off);
                    off -= off.round();
                }
                let _ = write!(out, "{:04X}", g.glyph);
                let listed = known.get(&g.glyph).map_or(0.0, |k| k.1.round());
                off += listed - (g.advance + spacing / size.max(0.01)) * 1000.0;
                pen += g.advance * size + spacing;
            }
            out.push_str(">] TJ ");
            if first.thick {
                out.push_str("0 Tr ");
            }
            out.push_str("ET\n");
        }
    }

    /// Adds the fonts to a document. The result belongs into the resources of its pages.
    pub fn finish(self, doc: &mut Document) -> Dictionary {
        let mut all = Dictionary::new();
        for (i, font) in self.fonts.into_iter().enumerate() {
            if let Some(id) = write_font(doc, &font) {
                all.set(format!("T{i}"), id);
            }
        }
        all
    }
}

fn write_font(doc: &mut Document, font: &Font) -> Option<ObjectId> {
    use skrifa::instance::Size;
    use skrifa::{FontRef, MetadataProvider as _, string::StringId};
    let face = &font.face;
    let axes: Vec<(subsetter::Tag, f32)> = face
        .axes
        .iter()
        .filter_map(|(tag, v)| Some((tag.parse().ok()?, *v)))
        .collect();
    let bytes = if axes.is_empty() {
        subsetter::subset(&face.bytes, face.index, &font.glyphs)
    } else {
        subsetter::subset_with_variations(&face.bytes, face.index, &axes, &font.glyphs)
    }
    .ok()?;
    let whole = FontRef::from_index(&face.bytes, face.index).ok()?;
    let at = whole.axes().location(face.axes.iter().copied());
    let m = whole.metrics(Size::unscaled(), &at);
    let k = 1000.0 / f32::from(m.units_per_em).max(1.0);
    let name: String = whole
        .localized_strings(StringId::POSTSCRIPT_NAME)
        .english_or_first()
        .map(|s| {
            s.chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect()
        })
        .filter(|s: &String| !s.is_empty())
        .unwrap_or_else(|| "Font".into());
    // Six letters tell that this is a part of a font, different for each part.
    let mut n = font
        .known
        .iter()
        .fold(font.glyphs.num_gids() as u32, |h, (g, k)| {
            k.0.bytes().fold(h ^ u32::from(*g), |h, b| {
                (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
            })
        });
    let tag: String = (0..6)
        .map(|_| {
            let c = char::from(b'A' + (n % 26) as u8);
            n /= 26;
            c
        })
        .collect();
    let name = format!("{tag}+{name}");
    let cff = bytes.starts_with(b"OTTO");
    let packed = |s: Stream| {
        let mut s = s;
        let _ = s.compress();
        s
    };
    let program = if cff {
        // A PDF wants the outlines alone.
        let sub = FontRef::new(&bytes).ok()?;
        let table = sub.table_data(skrifa::Tag::new(b"CFF "))?;
        let dict = dictionary! { "Subtype" => "CIDFontType0C" };
        doc.add_object(packed(Stream::new(dict, table.as_bytes().to_vec())))
    } else {
        let dict = dictionary! { "Length1" => bytes.len() as i64 };
        doc.add_object(packed(Stream::new(dict, bytes)))
    };
    let num = |v: f32| Object::Integer((v * k).round() as i64);
    let bounds = m.bounds.unwrap_or_default();
    let mut descriptor = dictionary! {
        "Type" => "FontDescriptor",
        "FontName" => Object::Name(name.clone().into_bytes()),
        "Flags" => 4,
        "FontBBox" => vec![num(bounds.x_min), num(bounds.y_min), num(bounds.x_max), num(bounds.y_max)],
        "ItalicAngle" => m.italic_angle as i64,
        "Ascent" => num(m.ascent),
        "Descent" => num(m.descent),
        "CapHeight" => num(m.cap_height.unwrap_or(m.ascent * 0.7)),
        "StemV" => 80,
    };
    descriptor.set(if cff { "FontFile3" } else { "FontFile2" }, program);
    let descriptor = doc.add_object(descriptor);

    let mut widths: Vec<Object> = Vec::new();
    let known: Vec<_> = font.known.iter().collect();
    for run in known.chunk_by(|a, b| a.0 + 1 == *b.0) {
        widths.push(i64::from(*run[0].0).into());
        let list = run.iter().map(|(_, k)| Object::Integer(k.1.round() as i64));
        widths.push(Object::Array(list.collect()));
    }
    let mut inner = dictionary! {
        "Type" => "Font",
        "Subtype" => if cff { "CIDFontType0" } else { "CIDFontType2" },
        "BaseFont" => Object::Name(name.clone().into_bytes()),
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"),
            "Supplement" => 0,
        },
        "FontDescriptor" => descriptor,
        "DW" => 0,
        "W" => widths,
    };
    if !cff {
        inner.set("CIDToGIDMap", "Identity");
    }
    let inner = doc.add_object(inner);
    let unicode = doc.add_object(packed(Stream::new(
        Dictionary::new(),
        unicode_map(&font.known).into_bytes(),
    )));
    Some(doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => Object::Name(name.into_bytes()),
        "Encoding" => "Identity-H",
        "DescendantFonts" => vec![inner.into()],
        "ToUnicode" => unicode,
    }))
}

/// Which letters each glyph stands for, so that text can be found and copied.
fn unicode_map(known: &BTreeMap<u16, (String, f32)>) -> String {
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapType 2 def\n\
         /CMapName /NTS-Letters def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let named: Vec<_> = known.iter().filter(|(_, k)| !k.0.is_empty()).collect();
    for part in named.chunks(100) {
        let _ = writeln!(out, "{} beginbfchar", part.len());
        for (glyph, (letters, _)) in part {
            let _ = write!(out, "<{glyph:04X}> <");
            for unit in letters.encode_utf16() {
                let _ = write!(out, "{unit:04X}");
            }
            out.push_str(">\n");
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    out
}
