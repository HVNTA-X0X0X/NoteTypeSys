//! Makes pages of the app from what `onenote_parser` read. OneNote counts in half inches from the
//! top left corner of the page, and ink in hundredths of a millimetre.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use onenote_parser::contents::{
    Content, EmbeddedFile, EmbeddedObject, Image, Ink, InkStroke, List, MathInlineObject,
    MathObjectType, Outline, OutlineItem, ParagraphStyling, RichText, Table,
};
use onenote_parser::page::PageContent;
use onenote_parser::property::common::ColorRef;
use onenote_parser::property::embedded_file::FileType;
use onenote_parser::property::rich_text::ParagraphAlignment;
use onenote_parser::section::Section;
use uuid::Uuid;

use super::flow::{Flow, Look, Place, Run, Shift};
use crate::model::document::{Page, PaperSize, PaperTemplate, PaperTheme};
use crate::model::ink::{
    Aabb, PageImage, PenTool, RgbaColor, ShapeKind, Stroke, StrokeSample, TextAlign, VectorShape,
};

/// OneNote's unit.
const HALF_INCH: f32 = 12.7;
/// Nothing that can be seen lies further out than this.
const FAR: f32 = 50_000.0;
/// A page of OneNote has no end. Longer ones become several pages.
const MAX_HIGH: f32 = 2400.0;
const MAX_WIDE: f32 = 5000.0;
const MAX_PICTURE: u64 = 512 << 20;
const INK: RgbaColor = RgbaColor {
    r: 20,
    g: 22,
    b: 26,
    a: 255,
};

pub struct Made {
    pub title: String,
    pub level: usize,
    /// More than one when it was very long.
    pub pages: Vec<Page>,
}

#[derive(Default)]
pub struct Rest {
    pub files: BTreeMap<String, Vec<u8>>,
    /// Pictures and objects that are missing.
    pub skipped: usize,
    pub recordings: bool,
}

pub fn pages(section: &Section, rest: &mut Rest) -> Vec<Made> {
    let all = section.page_series().iter().flat_map(|s| s.pages());
    all.map(|p| {
        let page = Page::new(PaperSize::A4, PaperTemplate::Blank, PaperTheme::White);
        let mut b = Builder {
            flow: Flow::new(page),
            rest,
        };
        if let Some(title) = p.title() {
            b.title(
                title.contents(),
                mm(Some(title.offset_horizontal()), 0.0),
                mm(Some(title.offset_vertical()), 0.0),
            );
        }
        // What the notes were written on lies below them.
        let below = |c: &&PageContent| c.image().is_some_and(|i| i.is_background());
        let (first, then): (Vec<_>, Vec<_>) = p.contents().iter().partition(below);
        for c in first.into_iter().chain(then) {
            b.content(c);
        }
        Made {
            title: p.title_text().unwrap_or("").trim().to_owned(),
            level: usize::try_from(p.level()).unwrap_or(1).clamp(1, 3),
            pages: fit(b.flow.page),
        }
    })
    .collect()
}

/// Half inches as millimetres.
fn mm(v: Option<f32>, otherwise: f32) -> f32 {
    let v = v.filter(|v| v.is_finite()).unwrap_or(otherwise);
    (v * HALF_INCH).clamp(-FAR, FAR)
}

struct Builder<'a> {
    flow: Flow,
    rest: &'a mut Rest,
}

/// The left edge of an outline, its width and how far each level is moved in.
struct Column<'a> {
    x: f32,
    width: f32,
    indents: &'a [f32],
}

impl Builder<'_> {
    /// The title, and below it the date and the time in one line.
    fn title(&mut self, outlines: &[Outline], dx: f32, dy: f32) {
        self.flow.y = dy + 0.5 * HALF_INCH;
        let mut dates: Vec<Run> = Vec::new();
        let mut place = None;
        for (i, o) in outlines.iter().enumerate() {
            let column = Column {
                x: dx + HALF_INCH,
                width: mm(o.layout_max_width(), 13.0).max(20.0),
                indents: o.indents(),
            };
            if i == 0 {
                self.items(o.items(), &column, 1);
                continue;
            }
            place = Some(self.place(&column, 1, TextAlign::Left));
            let elements = o.items().iter().filter_map(OutlineItem::element);
            for text in elements
                .flat_map(|e| e.contents())
                .filter_map(Content::rich_text)
            {
                let runs = runs(text);
                if let (Some(last), false) = (dates.last(), runs.is_empty()) {
                    let look = last.look.clone();
                    let text = "   ".to_owned();
                    dates.push(Run { text, look });
                }
                dates.extend(runs);
            }
        }
        if let Some(place) = place {
            self.flow.paragraph(&dates, place);
        }
        self.flow.close();
    }

    fn content(&mut self, c: &PageContent) {
        match c {
            PageContent::Outline(o) => {
                let below = self.flow.y / HALF_INCH + 0.5;
                self.flow.y = mm(o.offset_vertical(), below.max(2.4));
                let column = Column {
                    x: mm(o.offset_horizontal(), 1.0),
                    width: mm(o.layout_max_width(), 13.0).clamp(10.0, MAX_WIDE),
                    indents: o.indents(),
                };
                self.items(o.items(), &column, 1);
                self.flow.close();
            }
            PageContent::Image(i) => {
                let (x, y) = (mm(i.offset_horizontal(), 0.0), mm(i.offset_vertical(), 0.0));
                self.image(i, x, y);
            }
            PageContent::Ink(i) => {
                self.ink(i, 0.0, 0.0);
            }
            PageContent::EmbeddedFile(f) => {
                self.flow.y = mm(f.offset_vertical(), 2.4);
                let column = Column {
                    x: mm(f.offset_horizontal(), 1.0),
                    width: 80.0,
                    indents: &[],
                };
                let place = self.place(&column, 1, TextAlign::Left);
                self.file(f, place);
                self.flow.close();
            }
            PageContent::Unknown => self.rest.skipped += 1,
        }
    }

    /// The room for a paragraph on a level. The first level is 1.
    fn place(&self, column: &Column, level: usize, align: TextAlign) -> Place {
        let indent: f32 = (2..=level)
            .map(|l| mm(column.indents.get(l).copied(), 0.75).clamp(0.0, 60.0))
            .sum();
        let indent = indent.min(column.width * 0.75);
        Place {
            x: column.x + indent,
            width: column.width - indent,
            align,
            line: None,
        }
    }

    /// The parser lets nothing be nested deeper than 64 levels.
    fn items(&mut self, items: &[OutlineItem], column: &Column, level: usize) {
        let mut number = 0;
        for item in items {
            let e = match item {
                OutlineItem::Group(g) => {
                    self.items(g.outlines(), column, level);
                    continue;
                }
                OutlineItem::Element(e) => e,
            };
            let mark = e.list_contents().first().map(|l| list_mark(l, &mut number));
            if mark.is_none() {
                number = 0;
            }
            self.contents(e.contents(), mark.as_deref(), column, level);
            self.items(e.children(), column, level + 1);
        }
    }

    fn contents(&mut self, all: &[Content], mark: Option<&str>, column: &Column, level: usize) {
        let mut mark = mark;
        for c in all {
            let place = self.place(column, level, TextAlign::Left);
            match c {
                Content::RichText(t) => self.text(t, mark.take(), place),
                Content::Table(t) => self.table(t, place),
                Content::Image(i) => {
                    self.flow.close();
                    let high = self.image(i, place.x, self.flow.y);
                    self.flow.y += high;
                }
                Content::Ink(i) => {
                    self.flow.close();
                    let area = self.ink(i, place.x, self.flow.y);
                    if area.is_valid() {
                        self.flow.y = self.flow.y.max(area.max_y);
                    }
                }
                Content::EmbeddedFile(f) => self.file(f, place),
                Content::Unknown => self.rest.skipped += 1,
            }
        }
    }

    fn text(&mut self, t: &RichText, mark: Option<&str>, mut place: Place) {
        let gap = |v: f32| mm(Some(v), 0.0).clamp(0.0, 100.0);
        let mut mark = mark.unwrap_or("").to_owned();
        for tag in t.note_tags() {
            if tag.definition().is_some_and(|d| d.shape().is_checkable()) {
                mark += match tag.item_status().completed() {
                    true => "☑ ",
                    false => "☐ ",
                };
            }
        }
        self.flow.y += gap(t.paragraph_space_before());
        if !t.embedded_objects().is_empty() {
            self.flow.close();
            self.handwriting(t.embedded_objects(), place);
        } else {
            place.align = match t.paragraph_alignment() {
                ParagraphAlignment::Center => TextAlign::Center,
                ParagraphAlignment::Right => TextAlign::Right,
                _ => TextAlign::Left,
            };
            place.line = t
                .paragraph_line_spacing_exact()
                .map(gap)
                .filter(|v| *v > 0.5);
            let mut runs = runs(t);
            if !mark.is_empty()
                && let Some(first) = runs.first()
            {
                let look = first.look.plain();
                runs.insert(0, Run { text: mark, look });
            }
            self.flow.paragraph(&runs, place);
        }
        self.flow.y += gap(t.paragraph_space_after());
    }

    /// Words written by hand in a line of text. Each says how large it is, but not reliably where.
    fn handwriting(&mut self, all: &[EmbeddedObject], place: Place) {
        let first = all.iter().find_map(|o| match o {
            EmbeddedObject::Ink(i) => i.bounding_box().map(|b| b.x()),
            _ => None,
        });
        // The first word may stand out to the left.
        let start = mm(first.filter(|x| (-20.0..0.0).contains(x)), 0.0);
        let (mut at, mut high) = (start, 0.0_f32);
        for o in all {
            match o {
                EmbeddedObject::Ink(i) => {
                    let area = ink_area(i.ink(), 0);
                    if !area.is_valid() {
                        continue;
                    }
                    let shown = i.bounding_box();
                    let wide = shown.map_or(area.width(), |b| mm(Some(b.width()), 0.0));
                    let tall = shown.map_or(area.height(), |b| mm(Some(b.height()), 0.0));
                    if at > 0.0 && at + wide > place.width {
                        self.flow.y += high;
                        (at, high) = (0.0, 0.0);
                    }
                    let corner = i.ink().bounding_box().filter(|b| b.x().is_finite());
                    let (left, top) =
                        corner.map_or((area.min_x, area.min_y), |b| (b.x() / 100.0, b.y() / 100.0));
                    let (dx, dy) = (place.x + at - left, self.flow.y - top);
                    for s in i.ink().ink_strokes() {
                        self.stroke(s, dx, dy);
                    }
                    at += wide.max(0.0);
                    high = high.max(tall);
                }
                EmbeddedObject::InkSpace(s) => {
                    at += mm(Some(s.width()), 0.0).max(0.0);
                    high = high.max(mm(Some(s.height()), 0.0));
                }
                EmbeddedObject::InkLineBreak => {
                    self.flow.y += high.max(5.0);
                    (at, high) = (0.0, 0.0);
                }
            }
        }
        self.flow.y += high;
    }

    /// Strokes with the corner they are measured from at `dx`, `dy`. Gives the area they cover.
    fn ink(&mut self, ink: &Ink, dx: f32, dy: f32) -> Aabb {
        let dx = dx + mm(ink.offset_horizontal(), 0.0);
        let dy = dy + mm(ink.offset_vertical(), 0.0);
        let mut area = Aabb::empty();
        for s in ink.ink_strokes() {
            if let Some(a) = self.stroke(s, dx, dy) {
                area.merge(&a);
            }
        }
        // The parser lets groups be nested 16 levels deep.
        for i in ink.child_groups() {
            area.merge(&self.ink(i, dx, dy));
        }
        area
    }

    fn stroke(&mut self, s: &InkStroke, dx: f32, dy: f32) -> Option<Aabb> {
        let points = s.absolute_path();
        let stroke = stroke(
            points.iter().map(|p| (p.x(), p.y())),
            (dx, dy),
            s.width().max(s.height()),
            s.color(),
            // A marker has a square tip or is not opaque.
            s.pen_tip() == Some(1) || s.transparency().unwrap_or(0) > 0,
            255 - s.transparency().unwrap_or(0),
        );
        let Some(stroke) = stroke else {
            self.rest.skipped += 1;
            return None;
        };
        let area = stroke.aabb;
        self.flow.page.strokes.push(stroke);
        Some(area)
    }

    /// Puts a picture down and gives its height.
    fn image(&mut self, i: &Image, x: f32, y: f32) -> f32 {
        let bytes = i.read().and_then(read_picture).or_else(|| {
            // Drawings that only Windows can read come with a copy for the web.
            i.web_picture().and_then(|p| read_picture(p.read()))
        });
        let Some((ext, bytes, pixels)) = bytes else {
            self.rest.skipped += 1;
            return 0.0;
        };
        let side = |given: Option<f32>, other: Option<f32>, pixels: u32| {
            let given = [given, other].into_iter().flatten();
            let given = given.map(|v| mm(Some(v), 0.0)).find(|v| *v > 0.2);
            given.unwrap_or(pixels as f32 * 25.4 / 96.0).min(MAX_WIDE)
        };
        let width = side(i.layout_max_width(), i.picture_width(), pixels.0);
        let height = side(i.layout_max_height(), i.picture_height(), pixels.1);
        let id = Uuid::new_v4();
        let asset_name = format!("img_{id}.{ext}");
        self.rest.files.insert(asset_name.clone(), bytes);
        self.flow.page.images.push(PageImage {
            id,
            asset_name,
            x,
            y,
            width,
            height,
            ocr_text: i.text().filter(|t| !t.trim().is_empty()).map(Into::into),
            locked: i.is_background(),
            ..PageImage::default()
        });
        height
    }

    /// Only the name of an attached file can be shown on a page.
    fn file(&mut self, f: &EmbeddedFile, place: Place) {
        match f.file_type() {
            FileType::Audio | FileType::Video => self.rest.recordings = true,
            _ => self.rest.skipped += 1,
        }
        let look = Look {
            size_pt: 11.0,
            color: INK,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            marker: None,
            font: None,
            shift: Shift::None,
            link: None,
        };
        let text = f.filename().to_owned();
        self.flow.paragraph(&[Run { text, look }], place);
    }

    fn table(&mut self, t: &Table, place: Place) {
        const PAD: f32 = 0.8;
        self.flow.close();
        for row in t.contents() {
            let top = self.flow.y;
            let mut bottom = top + 4.0;
            let mut x = place.x;
            let mut cells = Vec::new();
            for (n, cell) in row.contents().iter().enumerate() {
                let width = t.col_widths().get(n).or(t.col_widths().last()).copied();
                let width = mm(width, 1.0).clamp(4.0, MAX_WIDE);
                let column = Column {
                    x: x + PAD,
                    width: width - 2.0 * PAD,
                    indents: cell.outline_indent_distance().value(),
                };
                self.flow.y = top + PAD;
                let mut number = 0;
                for e in cell.contents() {
                    let mark = e.list_contents().first().map(|l| list_mark(l, &mut number));
                    self.contents(e.contents(), mark.as_deref(), &column, 1);
                    self.items(e.children(), &column, 2);
                }
                self.flow.close();
                bottom = bottom.max(self.flow.y + PAD);
                let paper = cell.background_color().filter(|c| c.alpha() > 0);
                cells.push((x, x + width, paper));
                x = (x + width).min(FAR);
            }
            for (left, right, paper) in cells {
                let paper = paper.map(|c| RgbaColor {
                    r: c.r(),
                    g: c.g(),
                    b: c.b(),
                    a: c.alpha(),
                });
                let line = t.borders_visible().then_some(RgbaColor::rgb(163, 163, 163));
                if let Some(color) = line.or(paper) {
                    self.flow.page.shapes.push(VectorShape::simple(
                        ShapeKind::Rectangle,
                        vec![(left, top), (right, bottom)],
                        color,
                        paper,
                        0.25,
                    ));
                }
            }
            self.flow.y = bottom;
        }
    }
}

/// The area of ink as it is stored, in millimetres.
fn ink_area(ink: &Ink, depth: usize) -> Aabb {
    let mut area = Aabb::empty();
    for p in ink.ink_strokes().iter().flat_map(|s| s.absolute_path()) {
        if p.x().is_finite() && p.y().is_finite() {
            area.expand_point(p.x() / 100.0, p.y() / 100.0, 0.0);
        }
    }
    for i in ink.child_groups().iter().filter(|_| depth < 16) {
        area.merge(&ink_area(i, depth + 1));
    }
    area
}

/// One line of ink, from points in hundredths of a millimetre.
fn stroke(
    points: impl Iterator<Item = (f32, f32)>,
    (dx, dy): (f32, f32),
    width: f32,
    color: Option<u32>,
    is_marker: bool,
    alpha: u8,
) -> Option<Stroke> {
    let mut samples = Vec::new();
    for (i, (x, y)) in points.enumerate() {
        let (x, y) = (x / 100.0 + dx, y / 100.0 + dy);
        // Also not true for what is no number.
        if !(x.abs() < FAR && y.abs() < FAR) {
            return None;
        }
        samples.push(StrokeSample {
            x,
            y,
            pressure: 0.6,
            timestamp_ms: i as u64 * 8,
            ..Default::default()
        });
    }
    if samples.is_empty() {
        return None;
    }
    // Red is the lowest byte.
    let [r, g, b, _] = color.unwrap_or(0).to_le_bytes();
    let tool = match is_marker {
        true => PenTool::Highlighter,
        false => PenTool::Fineliner,
    };
    let width = Some(width / 100.0).filter(|w| w.is_finite());
    let width = width.unwrap_or(0.35).clamp(0.1, 30.0);
    let color = RgbaColor::rgb(r, g, b).with_alpha(alpha.max(20));
    Some(Stroke::new(tool, color, width, samples))
}

/// The kind of a picture, its bytes and its size in pixels.
fn read_picture(from: Box<dyn Read>) -> Option<(&'static str, Vec<u8>, (u32, u32))> {
    let mut bytes = Vec::new();
    from.take(MAX_PICTURE).read_to_end(&mut bytes).ok()?;
    let kind = image::guess_format(&bytes).ok()?;
    let size = image::ImageReader::with_format(Cursor::new(&bytes), kind)
        .into_dimensions()
        .ok()?;
    let ext = match kind {
        image::ImageFormat::Jpeg => "jpg",
        image::ImageFormat::Png => "png",
        image::ImageFormat::Gif => "gif",
        image::ImageFormat::WebP => "webp",
        image::ImageFormat::Tiff => {
            let mut png = Vec::new();
            image::load_from_memory_with_format(&bytes, kind)
                .ok()?
                .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
                .ok()?;
            bytes = png;
            "png"
        }
        _ => return None,
    };
    Some((ext, bytes, size))
}

/// What stands before an item of a list. `number` is that of the item before it.
fn list_mark(l: &List, number: &mut i32) -> String {
    let format = l.list_format();
    let hole = |c: &char| matches!(c, '\u{fffd}' | '\u{fffe}');
    let Some(at) = format.iter().position(hole) else {
        *number = 0;
        let sign = format.iter().copied().find(|c| !c.is_whitespace());
        let is_signs = l
            .list_font()
            .is_some_and(|f| f.starts_with("Wingdings") || f == "Symbol" || f == "Webdings");
        return match sign {
            Some('§') if is_signs => "▪ ".into(),
            Some('ü') if is_signs => "✓ ".into(),
            Some(c) if !is_signs && !c.is_control() && !matches!(c, '\u{e000}'..='\u{f8ff}') => {
                format!("{c} ")
            }
            _ => "• ".into(),
        };
    };
    *number = l.list_restart().unwrap_or(number.saturating_add(1)).max(0);
    let before = format[..at].iter().filter(|c| !c.is_control());
    let after = format[at..].iter().skip(2).filter(|c| !c.is_control());
    let kind = format.get(at + 1).map_or(0, |c| *c as u32);
    let mut text: String = before.collect();
    text += &counted(*number, kind);
    text.extend(after);
    text.push(' ');
    text
}

/// A number as Word and OneNote write it: 1, I, i, A or a.
fn counted(n: i32, kind: u32) -> String {
    let text = match kind {
        1 | 2 if (1..4000).contains(&n) => {
            const SIGNS: [(i32, &str); 13] = [
                (1000, "M"),
                (900, "CM"),
                (500, "D"),
                (400, "CD"),
                (100, "C"),
                (90, "XC"),
                (50, "L"),
                (40, "XL"),
                (10, "X"),
                (9, "IX"),
                (5, "V"),
                (4, "IV"),
                (1, "I"),
            ];
            let mut left = n;
            let mut out = String::new();
            for (value, sign) in SIGNS {
                while left >= value {
                    out += sign;
                    left -= value;
                }
            }
            out
        }
        // After Z comes AA, then BB.
        3 | 4 if (1..=780).contains(&n) => {
            let letter = char::from(b'A' + ((n - 1) % 26) as u8);
            String::from(letter).repeat((n as usize - 1) / 26 + 1)
        }
        _ => return n.to_string(),
    };
    match kind {
        2 | 4 => text.to_lowercase(),
        _ => text,
    }
}

// ---- text ---------------------------------------------------------------------------------------

/// The stretches of a paragraph, without what OneNote hides.
fn runs(t: &RichText) -> Vec<Run> {
    let letters: Vec<u16> = t.text().encode_utf16().collect();
    let ends = t.text_run_indices();
    let base = t.paragraph_style();
    let looks = t.text_run_formatting();
    let links = t.hyperlinks();
    let mut formulas = t.math_inline_objects().iter();
    let mut formula: Vec<(String, Option<&MathInlineObject>)> = Vec::new();
    let mut out: Vec<Run> = Vec::new();
    let mut from = 0;
    for i in 0..=ends.len() {
        let end = ends.get(i).map_or(letters.len(), |e| *e as usize);
        let end = end.clamp(from, letters.len());
        let text = String::from_utf16_lossy(&letters[from..end]);
        let own = looks.get(i);
        let is_math = own.is_some_and(ParagraphStyling::math_formatting);
        let object = if is_math { formulas.next() } else { None };
        // They are in the order of the text.
        let link = links[..links.partition_point(|l| l.start() as usize <= from)]
            .last()
            .filter(|l| from < l.end() as usize)
            .map(|l| l.target());
        from = end;
        // A link begins with a hidden field.
        if own.is_some_and(ParagraphStyling::hidden) || text.starts_with('\u{fddf}') {
            continue;
        }
        let mut look = look(own, base, link);
        // OneNote gives Chinese letters and signs a font of their own by itself, which would tear the
        // text apart. The app finds a font for them anyway.
        if !is_math && !text.contains(|c: char| c.is_ascii_alphanumeric()) {
            look.font = base.font().map(Into::into);
        }
        if !is_math && !formula.is_empty() {
            finish_formula(&mut formula, &mut out);
        }
        if is_math {
            if formula.is_empty() {
                let text = String::new();
                out.push(Run { text, look });
            }
            formula.push((text, object));
            continue;
        }
        let text = text
            .replace(['\u{b}', '\r'], "\n")
            .replace(|c: char| c != '\n' && c != '\t' && c.is_control(), "");
        match out.last_mut() {
            Some(last) if last.look == look => last.text += &text,
            _ => out.push(Run { text, look }),
        }
    }
    finish_formula(&mut formula, &mut out);
    // An empty paragraph has a height too, but no empty stretch does.
    if out.iter().any(|r| !r.text.is_empty()) {
        out.retain(|r| !r.text.is_empty());
    }
    out.truncate(MAX_RUNS);
    out
}

const MAX_RUNS: usize = 20_000;

fn finish_formula(parts: &mut Vec<(String, Option<&MathInlineObject>)>, out: &mut [Run]) {
    let parts: Vec<_> = std::mem::take(parts)
        .into_iter()
        .map(|(text, o)| (text, o.map(|o| (o.object_type(), o.char()))))
        .collect();
    if let (Some(run), false) = (out.last_mut(), parts.is_empty()) {
        run.text += &in_one_line(&parts);
    }
}

fn look(own: Option<&ParagraphStyling>, base: &ParagraphStyling, link: Option<&str>) -> Look {
    let is = |f: fn(&ParagraphStyling) -> bool| own.is_some_and(f) || f(base);
    let color = |c: Option<ColorRef>| match c {
        Some(ColorRef::Manual { r, g, b }) => Some(RgbaColor::rgb(r, g, b)),
        _ => None,
    };
    let link = link.filter(|l| {
        let l = l.to_ascii_lowercase();
        ["https://", "http://", "mailto:"]
            .iter()
            .any(|s| l.starts_with(s))
    });
    let own_color = own.and_then(ParagraphStyling::font_color);
    let blue = link.map(|_| RgbaColor::rgb(5, 99, 193));
    let size = own.and_then(ParagraphStyling::font_size);
    let font = own.and_then(ParagraphStyling::font).or(base.font());
    Look {
        size_pt: (f32::from(size.or(base.font_size()).unwrap_or(22)) / 2.0).clamp(4.0, 400.0),
        color: color(own_color)
            .or(blue)
            .or(color(base.font_color()).filter(|_| own_color.is_none()))
            .unwrap_or(INK),
        bold: is(ParagraphStyling::bold),
        italic: is(ParagraphStyling::italic),
        underline: is(ParagraphStyling::underline) || link.is_some(),
        strike: is(ParagraphStyling::strikethrough),
        marker: color(
            own.and_then(ParagraphStyling::highlight)
                .or(base.highlight()),
        ),
        font: font
            .filter(|f| !f.is_empty() && f.len() < 100)
            .map(Into::into),
        shift: match () {
            () if is(ParagraphStyling::superscript) => Shift::Up,
            () if is(ParagraphStyling::subscript) => Shift::Down,
            () => Shift::None,
        },
        link: link.map(Into::into),
    }
}

/// A formula as text. In OneNote each part begins with a sign that has the kind of the part, and two
/// other signs stand between and after what belongs to it.
fn in_one_line(parts: &[(String, Option<(MathObjectType, Option<char>)>)]) -> String {
    type Kind = Option<(MathObjectType, Option<char>)>;
    let mut open: Vec<(Kind, Vec<String>)> = vec![(None, vec![String::new()])];
    let finish = |open: &mut Vec<(Kind, Vec<String>)>| {
        if open.len() > 1
            && let Some((kind, all)) = open.pop()
            && let Some(text) = open.last_mut().and_then(|o| o.1.last_mut())
        {
            *text += &joined(kind, &all);
        }
    };
    for (text, kind) in parts {
        for c in text.chars() {
            match c {
                '\u{fdd0}' if open.len() < 64 => open.push((*kind, vec![String::new()])),
                '\u{fdef}' => finish(&mut open),
                '\u{fdee}' if open.len() > 1 => {
                    if let Some(o) = open.last_mut() {
                        o.1.push(String::new());
                    }
                }
                '\u{fdd0}'..='\u{fdef}' => {}
                '\u{b}' | '\r' => {}
                c => {
                    if let Some(text) = open.last_mut().and_then(|o| o.1.last_mut()) {
                        text.push(common(c));
                    }
                }
            }
        }
    }
    while open.len() > 1 {
        finish(&mut open);
    }
    open.pop().map(|o| o.1.concat()).unwrap_or_default()
}

/// The common letter for one from the slanted alphabet of formulas, which few fonts have. The text is
/// slanted anyway.
fn common(c: char) -> char {
    let from = |first: u32, to: char| char::from_u32(u32::from(c) - first + u32::from(to));
    match c {
        '\u{1d434}'..='\u{1d44d}' => from(0x1d434, 'A'),
        '\u{1d44e}'..='\u{1d467}' => from(0x1d44e, 'a'),
        '\u{1d6fc}'..='\u{1d714}' => from(0x1d6fc, 'α'),
        'ℎ' => Some('h'),
        _ => None,
    }
    .unwrap_or(c)
}

fn joined(kind: Option<(MathObjectType, Option<char>)>, all: &[String]) -> String {
    use MathObjectType as M;
    let at = |i: usize| all.get(i).map_or("", String::as_str);
    let group = |i: usize| match at(i) {
        t if t.chars().count() > 1 => format!("({t})"),
        t => t.to_owned(),
    };
    match kind {
        Some((M::Fraction | M::SlashedFraction, _)) => format!("{}/{}", group(0), group(1)),
        Some((M::Superscript | M::UpperLimit, _)) => format!("{}^{}", at(0), group(1)),
        Some((M::Subscript | M::LowerLimit, _)) => format!("{}_{}", at(0), group(1)),
        Some((M::SubSup, _)) => format!("{}_{}^{}", at(0), group(1), group(2)),
        Some((M::Radical, _)) if all.len() > 1 => format!("{}√{}", at(0), group(1)),
        Some((M::Radical, _)) => format!("√{}", group(0)),
        Some((M::Nary, sign)) => {
            let sign = sign.filter(|c| !c.is_control()).unwrap_or('∫');
            let mut out = String::from(sign);
            for (mark, i) in [('_', 0), ('^', 1)] {
                if !at(i).is_empty() {
                    out.push(mark);
                    out += &group(i);
                }
            }
            format!("{out} {}", at(2))
        }
        Some((M::Brackets, _)) => format!("({})", all.join(", ")),
        _ => all.join(" "),
    }
}

// ---- the size of the page ------------------------------------------------------------------------

/// Makes the page as large as what is on it, and cuts one that is very long.
fn fit(mut page: Page) -> Vec<Page> {
    let mut area = Aabb::empty();
    for (_, a) in page.object_areas() {
        if a.is_valid() {
            area.merge(&a);
        }
    }
    if !area.is_valid() {
        return vec![page];
    }
    // Ink may begin left of the page or above it.
    let away = |v: f32| if v < 0.0 { 5.0 - v } else { 0.0 };
    let (dx, dy) = (away(area.min_x), away(area.min_y));
    if dx > 0.0 || dy > 0.0 {
        shift(&mut page, dx, dy);
    }
    page.width_mm = (area.max_x + dx + 10.0).clamp(page.width_mm, MAX_WIDE);
    let high = (area.max_y + dy + 10.0).max(page.height_mm);
    if high <= MAX_HIGH {
        page.height_mm = high;
        return vec![page];
    }
    let mut out: Vec<Page> = Vec::new();
    // Each object goes to the page its middle is on.
    let mut parts: BTreeMap<usize, Page> = BTreeMap::new();
    let mut blank = Page::new(PaperSize::A4, page.template, page.theme);
    (blank.width_mm, blank.height_mm) = (page.width_mm, MAX_HIGH);
    macro_rules! deal {
        ($($list:ident: $middle:expr;)*) => {$(
            for o in std::mem::take(&mut page.$list) {
                let n = ($middle(&o) / MAX_HIGH).max(0.0) as usize;
                parts.entry(n).or_insert_with(|| blank.clone()).$list.push(o);
            }
        )*};
    }
    let middle = |a: Aabb| a.center().1;
    deal! {
        strokes: |o: &Stroke| middle(o.aabb);
        shapes: |o: &VectorShape| middle(o.aabb());
        text_boxes: |o: &crate::model::ink::TextBox| middle(o.aabb());
        images: |o: &PageImage| middle(o.aabb());
        text_markups: |o: &crate::model::ink::TextMarkup| middle(o.aabb());
        hyperlinks: |o: &crate::model::ink::PageHyperlink| (o.rect_mm[1] + o.rect_mm[3]) / 2.0;
    }
    for (n, mut part) in parts {
        shift(&mut part, 0.0, -(n as f32 * MAX_HIGH));
        part.id = Uuid::new_v4();
        out.push(part);
    }
    out
}

fn shift(page: &mut Page, dx: f32, dy: f32) {
    page.strokes.iter_mut().for_each(|o| o.translate(dx, dy));
    page.shapes.iter_mut().for_each(|o| o.translate(dx, dy));
    page.text_boxes.iter_mut().for_each(|o| o.translate(dx, dy));
    page.images.iter_mut().for_each(|o| o.translate(dx, dy));
    let quads = page.text_markups.iter_mut().flat_map(|m| &mut m.quads_mm);
    for r in quads.chain(page.hyperlinks.iter_mut().map(|h| &mut h.rect_mm)) {
        *r = [r[0] + dx, r[1] + dy, r[2] + dx, r[3] + dy];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ink_becomes_strokes_that_can_be_edited() {
        let points = [(100.0, 200.0), (300.0, 200.0), (300.0, 500.0)];
        let red = Some(0x00_24_1c_ed);
        let s = stroke(points.into_iter(), (10.0, 0.0), 70.0, red, false, 255).unwrap();
        assert_eq!((s.samples[2].x, s.samples[2].y), (13.0, 5.0));
        assert_eq!(s.color, RgbaColor::rgb(0xed, 0x1c, 0x24));
        assert_eq!((s.tool, s.base_width_mm), (PenTool::Fineliner, 0.7));
        let marker = stroke(points.into_iter(), (0.0, 0.0), 400.0, None, true, 128).unwrap();
        assert_eq!(marker.tool, PenTool::Highlighter);
        assert!(marker.color.a < 128 && marker.base_width_mm == 4.0);
        for bad in [f32::NAN, f32::INFINITY, 1.0e30] {
            let at = (0.0, 0.0);
            assert!(stroke([(0.0, bad)].into_iter(), at, 1.0, None, false, 255).is_none());
        }
        let odd = stroke(points.into_iter(), (0.0, 0.0), f32::NAN, None, false, 0).unwrap();
        assert!(odd.base_width_mm > 0.0 && odd.color.a > 0);
    }

    #[test]
    fn numbers_of_lists_are_written_as_in_onenote() {
        let all: Vec<_> = (0..=4).map(|kind| counted(29, kind)).collect();
        assert_eq!(all, ["29", "XXIX", "xxix", "CC", "cc"]);
        assert_eq!(counted(i32::MAX, 3), i32::MAX.to_string());
    }

    #[test]
    fn formulas_keep_their_meaning_in_one_line() {
        let part = |t: &str, k| (t.to_owned(), Some((k, None)));
        use MathObjectType as M;
        let text = in_one_line(&[
            part("\u{fdd0}", M::Fraction),
            part("a+b\u{fdee}", M::SimpleText),
            part("\u{fdd0}", M::Superscript),
            part("𝑐\u{fdee}2\u{fdef}\u{fdef}=𝛾", M::SimpleText),
        ]);
        assert_eq!(text, "(a+b)/(c^2)=γ");
        // Too many ends, and none at all.
        assert_eq!(in_one_line(&[part("\u{fdef}\u{fdee}a", M::Nary)]), "a");
        let deep = "\u{fdd0}".repeat(50_000);
        assert!(in_one_line(&[part(&deep, M::Box)]).trim().is_empty());
    }

    #[test]
    fn a_page_grows_and_a_very_long_one_is_cut() {
        let line = |x: f32, y: f32| {
            let points = [(x * 100.0, y * 100.0), (x * 100.0 + 50.0, y * 100.0)];
            stroke(points.into_iter(), (0.0, 0.0), 35.0, None, false, 255).unwrap()
        };
        let mut page = Page::default();
        page.strokes = vec![line(-30.0, 20.0), line(400.0, 700.0)];
        let pages = fit(page.clone());
        assert_eq!(pages.len(), 1);
        assert!(pages[0].width_mm > 440.0 && pages[0].height_mm > 700.0);
        assert!(pages[0].strokes.iter().all(|s| s.aabb.min_x > 0.0));
        page.strokes.push(line(10.0, 10_000.0));
        let pages = fit(page);
        assert_eq!(pages.len(), 2);
        assert!(pages[1].strokes[0].samples[0].y < MAX_HIGH);
        assert_ne!(pages[0].id, pages[1].id);
    }
}
