//! Text boxes as glyph outlines for export: the lines break, align and shape as on the canvas, in
//! the app's own font, with system fonts for the scripts it does not cover.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use harfrust::font::Blob;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};

use crate::model::ink::{TextAlign, TextBox};

/// Allo 1.2.5 (SIL OFL 1.1) as one variable font: weight, optical size and letter roundness.
pub static SANS: &[u8] = include_bytes!("../../assets/fonts/AlloVariable.ttf");

const PT_TO_MM: f32 = 25.4 / 72.0;
/// Space between a text box's edge and its text.
pub const PAD_MM: f32 = 1.6;
/// Height of a line for text of size 1.
pub const LINE_HEIGHT: f32 = 1.28;
/// How far slanted letters lean for each unit of height.
const SLANT: f32 = 0.2;

/// A font file and the face to use in it.
pub type FontFile = (Arc<Vec<u8>>, u32);

/// The font of a family that comes closest to a style.
pub struct NamedFont {
    pub file: FontFile,
    /// The letters of this file are bold or slanted themselves.
    pub bold: bool,
    pub italic: bool,
}

/// Finds a font by the name of its family, for bold and italic.
type FindFont = fn(&str, bool, bool) -> Option<NamedFont>;
static NAMED_FONTS: OnceLock<FindFont> = OnceLock::new();

/// Where fonts chosen by name come from. Without it every box uses the app's font.
pub fn set_named_fonts(source: FindFont) {
    let _ = NAMED_FONTS.set(source);
}

/// Whose shapes Chinese characters take, as Japan and China write many of them differently:
/// 0 Japanese, 1 simplified Chinese, 2 traditional Chinese.
pub static HAN_SHAPES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// System fonts for the scripts the app's font does not cover.
pub fn wide_fallback_files() -> Vec<PathBuf> {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    // Arabic and Hebrew, then the one for the language in use. The Japanese font lacks most
    // simplified characters, and the Chinese ones lack some Japanese, so the second fills in.
    let east = match HAN_SHAPES.load(std::sync::atomic::Ordering::Relaxed) {
        1 => ["msyh.ttc", "YuGothR.ttc"],
        2 => ["msjh.ttc", "msyh.ttc"],
        _ => ["YuGothR.ttc", "msyh.ttc"],
    };
    // Nirmala has every script of India (a collection since Windows 11 24H2), Malgun Gothic Korean.
    let windows = [
        "segoeui.ttf",
        "Nirmala.ttf",
        "Nirmala.ttc",
        "malgun.ttf",
        east[0],
        east[1],
    ]
    .into_iter()
    .map(|f| PathBuf::from(&win).join("Fonts").join(f));
    let others = [
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansHebrew-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansBengali-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansTamil-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansTelugu-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansGujarati-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansGurmukhi-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansEthiopic-Regular.ttf",
        "/System/Library/Fonts/PingFang.ttc",
    ];
    windows
        .chain(others.into_iter().map(PathBuf::from))
        .collect()
}

pub(super) struct Face {
    pub bytes: Arc<Vec<u8>>,
    pub index: u32,
    /// Where a variable font is set to.
    pub axes: Vec<(&'static str, f32)>,
    shaper: harfrust::Font,
    location: skrifa::instance::Location,
    pub units: f32,
    pub ascent: f32,
    pub descent: f32,
}

impl Face {
    fn new(bytes: Arc<Vec<u8>>, index: u32, axes: &[(&'static str, f32)]) -> Option<Self> {
        let font = FontRef::from_index(&bytes, index).ok()?;
        let location = font.axes().location(axes.iter().copied());
        let metrics = font.metrics(Size::unscaled(), &location);
        let shared: Arc<dyn AsRef<[u8]> + Send + Sync> = bytes.clone();
        let base = harfrust::Font::new(Blob::from(shared), index)?;
        let shaper = if axes.is_empty() {
            base
        } else {
            let tags = axes.iter().filter_map(|(tag, v)| {
                Some((harfrust::Tag::new(tag.as_bytes().try_into().ok()?), *v))
            });
            base.instance_builder().variations(tags).build()
        };
        Some(Self {
            units: f32::from(metrics.units_per_em).max(1.0),
            ascent: metrics.ascent,
            descent: metrics.descent,
            index,
            axes: axes.to_vec(),
            shaper,
            location,
            bytes,
        })
    }

    fn has(&self, c: char) -> bool {
        FontRef::from_index(&self.bytes, self.index)
            .is_ok_and(|f| f.charmap().map(c).is_some_and(|g| g.to_u32() != 0))
    }
}

fn sans(bold: bool) -> Option<&'static Face> {
    static FACES: OnceLock<[Option<Face>; 2]> = OnceLock::new();
    FACES.get_or_init(|| {
        let bytes = Arc::new(SANS.to_vec());
        [400.0, 600.0].map(|weight| Face::new(Arc::clone(&bytes), 0, &[("wght", weight)]))
    })[usize::from(bold)]
    .as_ref()
}

fn fallbacks() -> &'static [Face] {
    static FACES: OnceLock<Vec<Face>> = OnceLock::new();
    FACES.get_or_init(|| {
        wide_fallback_files()
            .into_iter()
            .filter_map(|path| Face::new(Arc::new(std::fs::read(path).ok()?), 0, &[]))
            .collect()
    })
}

/// One piece of a glyph outline, in millimetres with y down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    Move(f32, f32),
    Line(f32, f32),
    Curve(f32, f32, f32, f32, f32, f32),
    Close,
}

/// A laid-out line, relative to the top left corner of the text.
#[derive(Debug, Default, Clone)]
pub struct Line {
    pub text: String,
    pub x: f32,
    pub baseline: f32,
    pub width: f32,
    pub outline: Vec<Segment>,
}

pub(super) struct Glyph {
    pub face: usize,
    pub id: u32,
    /// Where its letters begin in the text.
    pub cluster: usize,
    pub advance: f32,
    pub offset: (f32, f32),
}

struct Pen<'a> {
    out: &'a mut Vec<Segment>,
    at: (f32, f32),
    scale: f32,
    slant: f32,
    last: (f32, f32),
}

impl Pen<'_> {
    fn place(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.at.0 + (x + y * self.slant) * self.scale,
            self.at.1 - y * self.scale,
        )
    }
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.last = self.place(x, y);
        self.out.push(Segment::Move(self.last.0, self.last.1));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.last = self.place(x, y);
        self.out.push(Segment::Line(self.last.0, self.last.1));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let (from, ctrl, to) = (self.last, self.place(cx, cy), self.place(x, y));
        let toward = |end: (f32, f32)| {
            (
                end.0 + (ctrl.0 - end.0) * 2.0 / 3.0,
                end.1 + (ctrl.1 - end.1) * 2.0 / 3.0,
            )
        };
        let (a, b) = (toward(from), toward(to));
        self.last = to;
        self.out
            .push(Segment::Curve(a.0, a.1, b.0, b.1, to.0, to.1));
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let (a, b) = (self.place(ax, ay), self.place(bx, by));
        self.last = self.place(x, y);
        self.out
            .push(Segment::Curve(a.0, a.1, b.0, b.1, self.last.0, self.last.1));
    }
    fn close(&mut self) {
        self.out.push(Segment::Close);
    }
}

/// Fonts for one text: the chosen one first, then what covers the rest.
pub(super) struct Stack {
    named: Option<Arc<Face>>,
    sans: &'static Face,
    /// Letters that have to be slanted by us, as the font has no such style.
    named_slant: bool,
    /// Letters that have to be made bold by us.
    named_plain: bool,
}

type Kept = std::sync::Mutex<Vec<(String, bool, bool, Arc<Face>, bool, bool)>>;

impl Stack {
    pub fn new(family: Option<&str>, bold: bool, italic: bool) -> Option<Self> {
        // Fonts are read once, not for every box and every page.
        static KEPT: Kept = Kept::new(Vec::new());
        let sans = sans(bold)?;
        let named = family.and_then(|family| {
            let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(k) = kept
                .iter()
                .find(|k| (k.0.as_str(), k.1, k.2) == (family, bold, italic))
            {
                return Some((Arc::clone(&k.3), k.4, k.5));
            }
            let found = NAMED_FONTS.get()?(family, bold, italic)?;
            let face = Arc::new(Face::new(found.file.0, found.file.1, &[])?);
            if kept.len() >= 24 {
                kept.remove(0);
            }
            let (has_bold, has_italic) = (found.bold, found.italic);
            let entry = (family.to_owned(), bold, italic, Arc::clone(&face));
            kept.push((entry.0, entry.1, entry.2, entry.3, has_bold, has_italic));
            Some((face, has_bold, has_italic))
        });
        let (named_plain, named_slant) = named
            .as_ref()
            .map_or((false, false), |n| (bold && !n.1, italic && !n.2));
        Some(Self {
            named: named.map(|n| n.0),
            sans,
            named_slant,
            named_plain,
        })
    }

    /// How letters of a face lean in slanted text, and whether they have to be drawn thicker.
    pub fn made_up(&self, face: usize, italic: bool, bold: bool) -> (f32, bool) {
        let named = face == 0 && self.named.is_some();
        let slant = if named { self.named_slant } else { italic };
        let thick = if named {
            self.named_plain
        } else {
            bold && face > 1
        };
        (if slant { SLANT } else { 0.0 }, thick)
    }

    pub fn face(&self, i: usize) -> &Face {
        match (i, &self.named) {
            (0, Some(named)) => named,
            (0 | 1, _) => self.sans,
            _ => &fallbacks()[i - 2],
        }
    }

    fn first_with(&self, c: char) -> usize {
        if self.named.as_ref().is_some_and(|f| f.has(c)) {
            0
        } else if self.sans.has(c) || c.is_whitespace() || c.is_control() {
            1
        } else {
            fallbacks()
                .iter()
                .position(|f| f.has(c))
                .map_or(1, |i| i + 2)
        }
    }

    /// Glyphs of one line in drawing order; advances in units of the text size.
    pub fn shape(&self, text: &str) -> Vec<Glyph> {
        // Arabic and Hebrew run from right to left, with numbers and Latin names in them.
        let from_right = |c: char| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}');
        let levels = text.chars().any(from_right).then(|| {
            let mut letters = text.chars().filter(|c| c.is_alphabetic());
            let first = letters.next().is_some_and(from_right);
            let right = letters.clone().filter(|c| from_right(*c)).count();
            let base = if first || right > letters.count() - right {
                unicode_bidi::Level::rtl()
            } else {
                unicode_bidi::Level::ltr()
            };
            unicode_bidi::ParagraphBidiInfo::new(text, Some(base)).levels
        });
        let level = |at: usize| levels.as_ref().map(|l| l[at]);
        let mut runs: Vec<(usize, std::ops::Range<usize>)> = Vec::new();
        for (at, c) in text.char_indices() {
            let end = at + c.len_utf8();
            match runs.last_mut() {
                // Spaces and joining marks stay with the letters before them.
                Some((face, range))
                    if level(at) == level(range.start)
                        && (c.is_whitespace()
                            || matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}')
                            || self.first_with(c) == *face) =>
                {
                    range.end = end;
                }
                _ => runs.push((self.first_with(c), at..end)),
            }
        }
        if let Some(levels) = &levels {
            let own: Vec<_> = runs.iter().map(|(_, r)| levels[r.start]).collect();
            let seen = unicode_bidi::BidiInfo::reorder_visual(&own);
            runs = seen.into_iter().map(|i| runs[i].clone()).collect();
        }
        let mut out = Vec::new();
        for (index, range) in runs {
            let face = self.face(index);
            let mut buffer = harfrust::Buffer::new();
            buffer.push_str(&text[range.clone()]);
            buffer.guess_segment_properties();
            if let Some(level) = level(range.start) {
                buffer.set_direction(if level.is_rtl() {
                    harfrust::Direction::RightToLeft
                } else {
                    harfrust::Direction::LeftToRight
                });
            }
            let shaper = harfrust::ShaperFont::new(&face.shaper);
            if harfrust::shape(&shaper, &mut buffer, harfrust::ShapeOptions::new()).is_err() {
                continue;
            }
            for (info, pos) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
                out.push(Glyph {
                    face: index,
                    id: info.glyph_id,
                    cluster: range.start + info.cluster as usize,
                    advance: pos.x_advance as f32 / face.units,
                    offset: (
                        pos.x_offset as f32 / face.units,
                        pos.y_offset as f32 / face.units,
                    ),
                });
            }
        }
        out
    }

    /// Byte ranges of the lines `text` (one paragraph) breaks into.
    fn wrap(&self, text: &str, width: f32, spacing: f32) -> Vec<std::ops::Range<usize>> {
        let mut advance = vec![0.0f32; text.len() + 1];
        for glyph in self.shape(text) {
            advance[glyph.cluster] += glyph.advance + spacing;
        }
        let ideograph = |c: char| matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}');
        let mut lines = Vec::new();
        let (mut start, mut used) = (0usize, 0.0f32);
        // Where the line could end, and how wide it is up to there.
        let mut chance: Option<(usize, f32)> = None;
        let mut before = ' ';
        for (at, c) in text.char_indices() {
            if at > start
                && (before.is_whitespace() || before == '-' || ideograph(before) || ideograph(c))
                && !c.is_whitespace()
            {
                chance = Some((at, used));
            }
            if used + advance[at] > width && at > start && !c.is_whitespace() {
                let (end, width_there) = chance.take().unwrap_or((at, used));
                lines.push(start..end);
                start = end;
                used -= width_there;
            }
            used += advance[at];
            before = c;
        }
        lines.push(start..text.len());
        lines
    }
}

/// How a text is set.
#[derive(Debug, Clone)]
pub struct Style<'a> {
    pub family: Option<&'a str>,
    pub size_pt: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub align: TextAlign,
    pub line_spacing: f32,
    /// Extra space between letters, in points.
    pub letter_spacing: f32,
    pub width_mm: f32,
}

impl<'a> Style<'a> {
    pub fn of(tb: &'a TextBox) -> Self {
        Self {
            family: tb.font.as_deref(),
            size_pt: tb.font_size_pt,
            bold: tb.bold,
            italic: tb.italic,
            underline: tb.underline,
            align: tb.align,
            line_spacing: tb.line_spacing.clamp(0.6, 3.0),
            letter_spacing: tb.letter_spacing.clamp(-2.0, 12.0),
            width_mm: (tb.width - 2.0 * PAD_MM).max(1.0),
        }
    }
}

/// Break `text` into lines and trace every glyph.
pub fn layout(text: &str, style: &Style) -> Vec<Line> {
    let Some(stack) = Stack::new(style.family, style.bold, style.italic) else {
        return Vec::new();
    };
    let primary = stack.face(0);
    let em = (style.size_pt * PT_TO_MM).max(0.01);
    let spacing = style.letter_spacing * PT_TO_MM / em;
    let line_height = em * LINE_HEIGHT * style.line_spacing;
    let (ascent, descent) = (
        primary.ascent / primary.units,
        primary.descent / primary.units,
    );
    // The font's own box sits in the middle of the line.
    let first_baseline = (line_height - (ascent - descent) * em) / 2.0 + ascent * em;
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let paragraph = paragraph.replace('\t', "    ");
        for range in stack.wrap(&paragraph, style.width_mm / em, spacing) {
            let words = paragraph[range].trim_end();
            let glyphs = stack.shape(words);
            let width = glyphs
                .iter()
                .map(|g| (g.advance + spacing) * em)
                .sum::<f32>();
            let x = match style.align {
                TextAlign::Left => 0.0,
                TextAlign::Center => (style.width_mm - width) / 2.0,
                TextAlign::Right => style.width_mm - width,
            };
            let mut line = Line {
                text: words.to_owned(),
                x,
                baseline: first_baseline + lines.len() as f32 * line_height,
                width,
                outline: Vec::new(),
            };
            let mut pen_x = x;
            for glyph in glyphs {
                let face = stack.face(glyph.face);
                let unknown_mark = glyph.id == 0
                    && words[glyph.cluster..]
                        .chars()
                        .next()
                        .is_some_and(|c| matches!(c, '\u{300}'..='\u{36f}'));
                if unknown_mark {
                    // No font has this accent: leave it out instead of printing a box.
                    continue;
                }
                if let Ok(font) = FontRef::from_index(&face.bytes, face.index)
                    && let Some(shape) = font.outline_glyphs().get(skrifa::GlyphId::new(glyph.id))
                {
                    let mut pen = Pen {
                        at: (
                            pen_x + glyph.offset.0 * em,
                            line.baseline - glyph.offset.1 * em,
                        ),
                        scale: em / face.units,
                        slant: stack.made_up(glyph.face, style.italic, style.bold).0,
                        last: (0.0, 0.0),
                        out: &mut line.outline,
                    };
                    let at = LocationRef::from(&face.location);
                    let _ = shape.draw(DrawSettings::unhinted(Size::unscaled(), at), &mut pen);
                }
                pen_x += (glyph.advance + spacing) * em;
            }
            if style.underline && width > 0.0 {
                let (top, thick) = (line.baseline + em * 0.11, em / 14.0);
                line.outline.extend([
                    Segment::Move(x, top),
                    Segment::Line(x + width, top),
                    Segment::Line(x + width, top + thick),
                    Segment::Line(x, top + thick),
                    Segment::Close,
                ]);
            }
            lines.push(line);
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(width_mm: f32) -> Style<'static> {
        Style {
            family: None,
            size_pt: 12.0,
            bold: false,
            italic: false,
            underline: false,
            align: TextAlign::Left,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            width_mm,
        }
    }

    #[test]
    fn lines_break_between_words_and_keep_every_word() {
        let text = "The quick brown fox jumps over the lazy dog\n\nSupercalifragilistic";
        let lines = layout(text, &style(30.0));
        assert!(lines.len() > 5);
        for line in &lines {
            assert!(line.width <= 30.01, "{} is {} mm", line.text, line.width);
        }
        let words = |t: &str| t.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
        let first: Vec<_> = lines.iter().take_while(|l| !l.text.is_empty()).collect();
        let joined = first
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(
            words(&joined),
            words("The quick brown fox jumps over the lazy dog")
        );
        // A word wider than the box is cut rather than running out of it.
        let tail: String = lines[first.len() + 1..]
            .iter()
            .map(|l| l.text.as_str())
            .collect();
        assert_eq!(tail, "Supercalifragilistic");
        let step = lines[1].baseline - lines[0].baseline;
        assert!((step - 12.0 * PT_TO_MM * LINE_HEIGHT).abs() < 1e-3);
    }

    #[test]
    fn alignment_weight_and_accents_show() {
        let right = layout(
            "Größe é",
            &Style {
                align: TextAlign::Right,
                ..style(60.0)
            },
        );
        assert!((right[0].x + right[0].width - 60.0).abs() < 1e-3);
        assert!(right[0].outline.len() > 100);
        let bold = layout(
            "Größe é",
            &Style {
                bold: true,
                ..style(60.0)
            },
        );
        assert!(bold[0].width > right[0].width);
        // Every visible glyph is traced: more letters, more pieces.
        assert!(layout("Gr", &style(60.0))[0].outline.len() < right[0].outline.len());
    }
}
