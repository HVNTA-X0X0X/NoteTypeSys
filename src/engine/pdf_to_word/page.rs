//! What stands on one page of a PDF: words with their look, ruled tables, pictures and drawings.

use hayro::hayro_interpret::font::Glyph;
use hayro::hayro_interpret::{
    BlendMode, CacheKey, ClipPath, Device, GlyphDrawMode, Image, InterpreterCache, Paint,
    PathDrawMode, SoftMask,
};
use hayro::hayro_syntax::object::{Dict, Name, Stream};
use hayro::hayro_syntax::page::Page as PdfPage;
use hayro::vello_cpu::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use rustc_hash::FxHashMap;

use crate::engine::pdf_text::{Glyphs, MM_PER_PT, Placed, into_runs, walk};
use crate::engine::richtext::{BOLD, CharStyle, ITALIC, SUB, SUPER, rgb_u32};

/// Left, top, right and bottom in millimetres.
pub type Area = [f32; 4];

pub fn inside(inner: Area, outer: Area) -> bool {
    let (x, y) = ((inner[0] + inner[2]) / 2.0, (inner[1] + inner[3]) / 2.0);
    x > outer[0] && x < outer[2] && y > outer[1] && y < outer[3]
}

/// One character, how it looks, and the link it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letter {
    pub c: char,
    /// Its middle, in millimetres from the left.
    pub x: f32,
    pub style: CharStyle,
    pub link: Option<u16>,
}

/// Part of a line without a wide gap in it.
#[derive(Clone, Debug)]
pub struct Piece {
    pub letters: Vec<Letter>,
    pub area: Area,
    pub base: f32,
    /// Font size in points.
    pub size: f32,
}

impl Piece {
    pub fn text(&self) -> String {
        self.letters.iter().map(|l| l.c).collect()
    }
}

#[derive(Clone, Debug)]
pub struct Table {
    pub area: Area,
    pub widths: Vec<f32>,
    pub rows: Vec<Vec<String>>,
    pub across: Vec<Vec<u8>>,
    pub down: Vec<Vec<u8>>,
    /// The rows as they stand on the page, if the table has no lines.
    pub loose: Vec<Vec<Piece>>,
}

#[derive(Default, Debug)]
pub struct Parts {
    pub size: (f32, f32),
    pub pieces: Vec<Piece>,
    pub tables: Vec<Table>,
    /// Where photos and drawings are.
    pub pictures: Vec<Area>,
    /// Characters in a font with serifs, and all.
    pub serifs: (usize, usize),
}

/// A straight line along an edge of the page: where it is across, and from where to where it goes.
#[derive(Clone, Copy, Debug)]
struct Rule {
    at: f32,
    from: f32,
    to: f32,
}

#[derive(Default)]
struct Reader {
    known: Glyphs,
    glyphs: Vec<(Placed, CharStyle)>,
    /// Text that runs up or down the page.
    turned: Vec<(Placed, CharStyle)>,
    fonts: FxHashMap<u128, (u8, bool)>,
    level: Vec<Rule>,
    upright: Vec<Rule>,
    images: Vec<Area>,
    shapes: Vec<Area>,
    serifs: (usize, usize),
    /// Something can be seen, or it is only the hidden text over a scan.
    visible: bool,
}

fn area_of(r: Rect) -> Area {
    [r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32]
}

/// Anything thinner is a line, not an area. In millimetres.
const THIN: f32 = 0.8;

impl Reader {
    fn rule(&mut self, a: Point, b: Point) -> bool {
        let (dx, dy) = ((a.x - b.x).abs() as f32, (a.y - b.y).abs() as f32);
        let span = |a: f64, b: f64| (a.min(b) as f32, a.max(b) as f32);
        if dy < 0.2 && dx > 2.0 {
            let (from, to) = span(a.x, b.x);
            let at = a.y as f32;
            self.level.push(Rule { at, from, to });
            return true;
        }
        if dx < 0.2 && dy > 2.0 {
            let (from, to) = span(a.y, b.y);
            let at = a.x as f32;
            self.upright.push(Rule { at, from, to });
            return true;
        }
        dx < 0.2 && dy < 0.2
    }

    fn part(&mut self, path: &BezPath, filled: bool) {
        let bounds = path.bounding_box();
        if !(bounds.is_finite()) {
            return;
        }
        let area = area_of(bounds);
        let (w, h) = (area[2] - area[0], area[3] - area[1]);
        if filled {
            let (x, y) = (bounds.center().x, bounds.center().y);
            if h < THIN && w > 2.0 {
                self.rule(Point::new(bounds.x0, y), Point::new(bounds.x1, y));
            } else if w < THIN && h > 2.0 {
                self.rule(Point::new(x, bounds.y0), Point::new(x, bounds.y1));
            } else {
                self.shapes.push(area);
            }
            return;
        }
        let (mut start, mut at, mut plain) = (Point::ZERO, Point::ZERO, true);
        for el in path.elements() {
            match *el {
                PathEl::MoveTo(p) => (start, at) = (p, p),
                PathEl::LineTo(p) => {
                    plain &= self.rule(at, p);
                    at = p;
                }
                PathEl::ClosePath => {
                    plain &= self.rule(at, start);
                    at = start;
                }
                PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => (at, plain) = (p, false),
            }
        }
        if !plain {
            self.shapes.push(area);
        }
    }
}

/// Bold or slanted, and whether it has serifs, from the name of a font.
fn look_of(name: &str) -> (u8, bool) {
    // The name of an embedded font starts with six letters of its own.
    let name = name.split_once('+').map_or(name, |n| n.1).to_lowercase();
    let named = |words: &[&str]| words.iter().any(|w| name.contains(w));
    // CMBX and SFBX are the bold ones of LaTeX, CMTI and CMSL the slanted ones.
    let bold = named(&[
        "bold",
        "black",
        "heavy",
        "cmbx",
        "sfbx",
        "-bd",
        "nimbusromno9l-medi",
    ]);
    let slant = named(&[
        "italic", "oblique", "slanted", "cmti", "cmsl", "sfti", "-it", "ital",
    ]);
    let serif = named(&[
        "times",
        "serif",
        "roman",
        "georgia",
        "garamond",
        "nimbusrom",
        "cmr",
        "cmbx",
        "cmti",
        "sfrm",
        "minion",
        "cambria",
        "palatino",
        "book",
    ]) && !named(&["sans", "arial", "helvetica"]);
    (
        if bold { BOLD } else { 0 } | if slant { ITALIC } else { 0 },
        serif,
    )
}

/// The looks of all fonts a page may use, also in the forms it draws.
fn known_fonts(
    fonts: &Dict<'_>,
    forms: &Dict<'_>,
    depth: u8,
    out: &mut FxHashMap<u128, (u8, bool)>,
) {
    for key in fonts.keys() {
        if let Some(font) = fonts.get::<Dict<'_>>(key.clone())
            && let Some(name) = font.get::<Name<'_>>(&b"BaseFont"[..])
        {
            out.insert(font.cache_key(), look_of(name.as_str()));
        }
    }
    if depth == 0 {
        return;
    }
    for key in forms.keys() {
        let form = forms.get::<Stream<'_>>(key.clone());
        let Some(res) = form.and_then(|f| f.dict().get::<Dict<'_>>(&b"Resources"[..])) else {
            continue;
        };
        let part = |k: &[u8]| res.get::<Dict<'_>>(k).unwrap_or_default();
        known_fonts(&part(b"Font"), &part(b"XObject"), depth - 1, out);
    }
}

/// White on white paper does not count.
fn colour(paint: &Paint<'_>) -> Option<[u8; 3]> {
    match paint {
        Paint::Color(c) => {
            let [r, g, b, a] = c.to_rgba().to_rgba8();
            (a > 12).then_some([r, g, b])
        }
        Paint::Pattern(_) => Some([128; 3]),
    }
}

impl<'a> Device<'a> for Reader {
    fn set_soft_mask(&mut self, _: Option<SoftMask<'a>>) {}
    fn set_blend_mode(&mut self, _: BlendMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}

    fn draw_path(&mut self, path: &BezPath, way: Affine, paint: &Paint<'a>, mode: &PathDrawMode) {
        if colour(paint).is_none_or(|c| c.iter().all(|v| *v > 250)) {
            return;
        }
        let path = way * path.clone();
        let filled = matches!(mode, PathDrawMode::Fill(_));
        let mut one = BezPath::new();
        for el in path.elements() {
            if matches!(el, PathEl::MoveTo(_)) && !one.elements().is_empty() {
                self.part(&std::mem::take(&mut one), filled);
            }
            one.push(*el);
        }
        if one.elements().len() > 1 {
            self.part(&one, filled);
        }
    }

    fn draw_image(&mut self, image: Image<'a, '_>, way: Affine) {
        let full = Rect::new(0.0, 0.0, image.width().into(), image.height().into());
        self.images.push(area_of(way.transform_rect_bbox(full)));
    }

    fn draw_glyph(
        &mut self,
        glyph: &Glyph<'a>,
        way: Affine,
        glyph_way: Affine,
        paint: &Paint<'a>,
        mode: &GlyphDrawMode,
    ) {
        let m = way * glyph_way;
        let Some(mut p) = self.known.placed(glyph, m, false) else {
            return;
        };
        let (flags, serif) = match glyph {
            Glyph::Outline(g) => {
                let known = self.fonts.entry(g.font_cache_key());
                *known.or_insert_with(|| {
                    let data = g.font_data();
                    let data = data.as_ref();
                    let name = data.and_then(|f| f.postscript_name.as_deref());
                    let (flags, serif) = look_of(name.unwrap_or_default());
                    let bold = data.is_some_and(|f| f.weight.is_some_and(|w| w >= 600));
                    let slant = data.is_some_and(|f| f.is_italic);
                    (
                        flags | if bold { BOLD } else { 0 } | if slant { ITALIC } else { 0 },
                        serif || data.is_some_and(|f| f.is_serif),
                    )
                })
            }
            Glyph::Type3(_) => (0, false),
        };
        self.serifs.0 += usize::from(serif);
        self.serifs.1 += 1;
        let seen = !matches!(mode, GlyphDrawMode::Invisible);
        self.visible |= seen && !p.text.trim().is_empty();
        // Nearly black is black, and white text needs the background that is lost.
        let color = colour(paint).filter(|c| seen && c.iter().any(|v| *v > 50));
        let color = color
            .filter(|c| c.iter().any(|v| *v < 215))
            .map_or(0, rgb_u32);
        let style = CharStyle {
            flags,
            color,
            ..Default::default()
        };
        let up = m * Point::new(0.0, 1000.0) - m * Point::ORIGIN;
        if up.x.abs() > up.y.abs() {
            let way = if up.x > 0.0 { 1.0 } else { -1.0 };
            (p.x, p.y) = (p.y * way, -p.x * way);
            (p.top, p.bottom) = (p.y - p.em * 0.78, p.y + p.em * 0.22);
            self.turned.push((p, style));
        } else {
            self.glyphs.push((p, style));
        }
    }
}

/// A gap this wide, in ems, is more than a space.
const WIDE: f64 = 1.3;

/// Glyphs in drawing order as runs of one look. A line between two of them keeps them apart.
fn pieces(glyphs: Vec<(Placed, CharStyle)>, upright: &[Rule]) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut run: Vec<Placed> = Vec::new();
    let mut look = CharStyle::default();
    let mut close = |run: &mut Vec<Placed>, look: CharStyle| {
        let base = run.first().map_or(0.0, |p| p.y as f32);
        for span in into_runs(run) {
            if span.text.trim().is_empty() {
                continue;
            }
            let size = span.font_size_pt;
            let high = size * MM_PER_PT as f32;
            let ends = span.offsets_mm.windows(2).map(|w| (w[0] + w[1]) / 2.0);
            let letters = span.text.chars().zip(ends).map(|(c, x)| Letter {
                x: span.x_mm + x,
                c: if c.is_control() { ' ' } else { c },
                style: look,
                link: None,
            });
            out.push(Piece {
                letters: letters.collect(),
                area: [
                    span.x_mm,
                    base - high * 0.78,
                    span.x_mm + span.width_mm,
                    base + high * 0.22,
                ],
                base,
                size,
            });
        }
        run.clear();
    };
    for (p, style) in glyphs {
        if let Some(last) = run.last() {
            let gap = p.x - last.x - last.adv_w;
            let same_line = (p.y - last.y).abs() < last.em * 0.1;
            let em = last.em.max(p.em);
            let ruled = gap > 0.0
                && upright.iter().any(|r| {
                    let x = f64::from(r.at);
                    x > last.x + last.adv_w * 0.6
                        && x < p.x + 0.2
                        && f64::from(r.from) < p.y
                        && f64::from(r.to) > p.y - em * 0.5
                });
            let sized = (p.em - last.em).abs() > em * 0.04;
            if style != look || !same_line || sized || ruled || gap > WIDE * em || gap < -em {
                close(&mut run, look);
            }
        }
        look = style;
        run.push(p);
    }
    close(&mut run, look);
    out
}

/// Puts pieces next to each other together, as a change of font takes them apart.
fn joined(mut pieces: Vec<Piece>, upright: &[Rule]) -> Vec<Piece> {
    pieces.sort_by(|a, b| a.base.total_cmp(&b.base));
    let mut rows: Vec<Vec<Piece>> = Vec::new();
    for p in pieces {
        let fits = |row: &&mut Vec<Piece>| {
            let first = &row[0];
            let shared = p.area[3].min(first.area[3]) - p.area[1].max(first.area[1]);
            shared > 0.6 * (p.area[3] - p.area[1]).min(first.area[3] - first.area[1])
        };
        // Only the last rows can be on the same height.
        match rows.iter_mut().rev().take(3).find(fits) {
            Some(row) => row.push(p),
            None => rows.push(vec![p]),
        }
    }
    let mut out: Vec<Piece> = Vec::new();
    for mut row in rows {
        row.sort_by(|a, b| a.area[0].total_cmp(&b.area[0]));
        let mut now: Option<Piece> = None;
        for mut p in row {
            let Some(last) = now.as_mut() else {
                now = Some(p);
                continue;
            };
            let em = last.size.max(p.size) * MM_PER_PT as f32;
            let gap = p.area[0] - last.area[2];
            let ruled = upright.iter().any(|r| {
                r.at > last.area[2] - em * 0.3
                    && r.at < p.area[0] + em * 0.3
                    && r.from < p.base
                    && r.to > p.area[1]
            });
            // Bold text is sometimes the same text twice.
            let twice = gap < -0.8 * (p.area[2] - p.area[0]) && last.text().ends_with(&p.text());
            if twice {
                continue;
            }
            if ruled || gap > WIDE as f32 * em || gap < -em {
                out.extend(now.replace(p));
                continue;
            }
            let spaced = |l: Option<&Letter>| l.is_some_and(|l| l.c == ' ');
            if gap > 0.12 * em && !spaced(last.letters.last()) && !spaced(p.letters.first()) {
                let space = Letter {
                    c: ' ',
                    ..last.letters[last.letters.len() - 1]
                };
                last.letters.push(space);
            }
            let small = p.size < last.size * 0.8;
            if small && (p.base - last.base).abs() > em * 0.1 {
                let raised = if p.base < last.base { SUPER } else { SUB };
                p.letters.iter_mut().for_each(|l| l.style.flags |= raised);
            }
            if p.letters.len() > last.letters.len() {
                (last.size, last.base) = (p.size, p.base);
            }
            last.letters.extend(p.letters);
            last.area[1] = last.area[1].min(p.area[1]);
            last.area[2] = last.area[2].max(p.area[2]);
            last.area[3] = last.area[3].max(p.area[3]);
        }
        out.extend(now);
    }
    out
}

/// Lines that go on from each other, or lie on each other, as one.
fn merged(mut rules: Vec<Rule>) -> Vec<Rule> {
    rules.sort_by(|a, b| a.at.total_cmp(&b.at).then(a.from.total_cmp(&b.from)));
    let mut out: Vec<Rule> = Vec::new();
    // The same height within a hair is the same line.
    let mut start = 0;
    while start < rules.len() {
        let at = rules[start].at;
        let end = start + rules[start..].partition_point(|r| r.at < at + 0.6);
        let row = &mut rules[start..end];
        row.sort_by(|a, b| a.from.total_cmp(&b.from));
        let first = out.len();
        for r in row {
            match out[first..].last_mut() {
                Some(l) if r.from < l.to + 0.8 => l.to = l.to.max(r.to),
                _ => out.push(Rule { at, ..*r }),
            }
        }
        start = end;
    }
    out
}

/// The grids that the lines make.
fn grids(level: &[Rule], upright: &[Rule]) -> Vec<(Vec<Rule>, Vec<Rule>)> {
    const NEAR: f32 = 1.0;
    let n = level.len();
    if n > 2000 || upright.len() > 2000 {
        return Vec::new();
    }
    let mut group: Vec<usize> = (0..n + upright.len()).collect();
    fn top(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for (i, h) in level.iter().enumerate() {
        for (j, v) in upright.iter().enumerate() {
            let meets = v.at > h.from - NEAR
                && v.at < h.to + NEAR
                && h.at > v.from - NEAR
                && h.at < v.to + NEAR;
            if meets {
                let (a, b) = (top(&mut group, i), top(&mut group, n + j));
                group[a] = b;
            }
        }
    }
    let mut out: FxHashMap<usize, (Vec<Rule>, Vec<Rule>)> = FxHashMap::default();
    for i in 0..group.len() {
        let at = top(&mut group, i);
        let entry = out.entry(at).or_default();
        if i < n {
            entry.0.push(level[i]);
        } else {
            entry.1.push(upright[i - n]);
        }
    }
    let mut out: Vec<_> = out.into_values().collect();
    out.retain(|(h, v)| h.len() > 1 && !v.is_empty());
    out.sort_by(|a, b| a.0[0].at.total_cmp(&b.0[0].at));
    out
}

fn places(rules: &[Rule], ends: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut all: Vec<f32> = rules.iter().map(|r| r.at).chain(ends).collect();
    all.sort_by(f32::total_cmp);
    all.dedup_by(|b, a| *b - *a < 1.2);
    all
}

/// The table in a grid, with the text that is in its cells taken out of `pieces`.
fn table(level: &[Rule], upright: &[Rule], pieces: &mut Vec<Piece>) -> Option<Table> {
    // Many tables have no lines at their left and right.
    let ends = level.iter().flat_map(|r| [r.from, r.to]);
    let xs = places(upright, ends);
    let ys = places(level, upright.iter().flat_map(|r| [r.from, r.to]));
    let (columns, rows) = (xs.len() - 1, ys.len() - 1);
    if columns < 2 || rows < 2 || columns > 40 || rows > 400 {
        return None;
    }
    let area = [xs[0], ys[0], xs[columns], ys[rows]];
    let crosses = |rules: &[Rule], at: f32, along: f32| {
        rules
            .iter()
            .any(|r| (r.at - at).abs() < 1.2 && r.from < along && r.to > along)
    };
    let middle = |v: &[f32], i: usize| (v[i] + v[i + 1]) / 2.0;
    let wall = |r: usize, c: usize| crosses(upright, xs[c + 1], middle(&ys, r));
    let floor = |r: usize, c: usize| crosses(level, ys[r + 1], middle(&xs, c));

    let mut across = vec![vec![1u8; columns]; rows];
    let mut down = vec![vec![1u8; columns]; rows];
    let mut owner = vec![vec![None; columns]; rows];
    for r in 0..rows {
        for c in 0..columns {
            if owner[r][c].is_some() {
                continue;
            }
            let mut right = c;
            while right + 1 < columns && !wall(r, right) && owner[r][right + 1].is_none() {
                right += 1;
            }
            let mut low = r;
            while low + 1 < rows && (c..=right).all(|c| !floor(low, c)) {
                low += 1;
            }
            for y in r..=low {
                for x in c..=right {
                    owner[y][x] = Some((r, c));
                    across[y][x] = if x == c { (right - c + 1) as u8 } else { 0 };
                    down[y][x] = if y == r { (low - r + 1) as u8 } else { 0 };
                }
            }
        }
    }
    let cells = owner.iter().flatten().flatten();
    if cells.collect::<rustc_hash::FxHashSet<_>>().len() < 3 {
        return None;
    }
    let mut found: Vec<Vec<Vec<Piece>>> = vec![vec![Vec::new(); columns]; rows];
    let (within, others): (Vec<Piece>, Vec<Piece>) =
        pieces.iter().cloned().partition(|p| inside(p.area, area));
    for p in within {
        let (x, y) = ((p.area[0] + p.area[2]) / 2.0, (p.area[1] + p.area[3]) / 2.0);
        let c = xs.partition_point(|v| *v < x).clamp(1, columns) - 1;
        let r = ys.partition_point(|v| *v < y).clamp(1, rows) - 1;
        if let Some((r, c)) = owner[r][c] {
            found[r][c].push(p);
        }
    }
    // Cells with rows and columns of their own: the lines only frame the parts of a form.
    let beside = |cell: &Vec<Piece>| {
        let pair = |a: &Piece| {
            let level = |b: &&Piece| (b.base - a.base).abs() < 1.0 && b.area[0] > a.area[2];
            cell.iter().any(|b| level(&b))
        };
        cell.iter().filter(|a| pair(a)).count()
    };
    if found.iter().flatten().any(|cell| beside(cell) >= 3) {
        return None;
    }
    *pieces = others;
    let text = |mut cell: Vec<Piece>| {
        cell.sort_by(|a, b| {
            let row = |p: &Piece| (p.base / 1.5).round();
            row(a)
                .total_cmp(&row(b))
                .then(a.area[0].total_cmp(&b.area[0]))
        });
        let texts: Vec<String> = cell.iter().map(|p| p.text().trim().to_owned()).collect();
        texts.join(" ")
    };
    let rows = found.into_iter().map(|r| r.into_iter().map(text).collect());
    Some(Table {
        area,
        widths: xs.windows(2).map(|w| w[1] - w[0]).collect(),
        rows: rows.collect(),
        across,
        down,
        loose: Vec::new(),
    })
}

/// Where many shapes lie close together: charts and drawings.
fn drawings(shapes: &[Area], (w, h): (f32, f32)) -> Vec<Area> {
    const CELL: f32 = 3.0;
    let (columns, rows) = ((w / CELL) as usize + 1, (h / CELL) as usize + 1);
    if shapes.len() < 8 || columns * rows > 1_000_000 {
        return Vec::new();
    }
    let mut taken = vec![0u32; columns * rows];
    let small = |s: &&Area| s[2] - s[0] < w * 0.9 || s[3] - s[1] < h * 0.5;
    let cell = |v: f32, n: usize| ((v / CELL).max(0.0) as usize).min(n - 1);
    for s in shapes.iter().filter(small) {
        for y in cell(s[1], rows)..=cell(s[3], rows) {
            for x in cell(s[0], columns)..=cell(s[2], columns) {
                taken[y * columns + x] += 1;
            }
        }
    }
    let mut out = Vec::new();
    for start in 0..taken.len() {
        if taken[start] == 0 {
            continue;
        }
        let mut open = vec![start];
        let mut area = [f32::MAX, f32::MAX, 0.0f32, 0.0f32];
        taken[start] = 0;
        while let Some(at) = open.pop() {
            let (x, y) = (at % columns, at / columns);
            let (l, t) = (x as f32 * CELL, y as f32 * CELL);
            area = [
                area[0].min(l),
                area[1].min(t),
                area[2].max(l + CELL),
                area[3].max(t + CELL),
            ];
            for ny in y.saturating_sub(1)..(y + 2).min(rows) {
                for nx in x.saturating_sub(1)..(x + 2).min(columns) {
                    let next = ny * columns + nx;
                    if taken[next] > 0 {
                        taken[next] = 0;
                        open.push(next);
                    }
                }
            }
        }
        let parts = shapes.iter().filter(small).filter(|s| inside(**s, area));
        if parts.count() >= 8 && area[2] - area[0] > 25.0 && area[3] - area[1] > 15.0 {
            out.push([area[0], area[1], area[2].min(w), area[3].min(h)]);
        }
    }
    out
}

/// What overlaps is one picture; scans often come in strips.
fn together(mut pictures: Vec<Area>) -> Vec<Area> {
    let mut i = 0;
    while i < pictures.len() {
        let a = pictures[i];
        let touching = (i + 1..pictures.len()).find(|j| {
            let b = pictures[*j];
            a[0] < b[2] + 0.5 && b[0] < a[2] + 0.5 && a[1] < b[3] + 0.5 && b[1] < a[3] + 0.5
        });
        match touching {
            Some(j) => {
                let b = pictures.swap_remove(j);
                pictures[i] = [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ];
                i = 0;
            }
            None => i += 1,
        }
    }
    pictures
}

/// `links` are the places of links on the page, by number.
/// What the pages of a document share, so it is worked out once.
#[derive(Default)]
pub struct Shared<'a> {
    cache: InterpreterCache<'a>,
    glyphs: Glyphs,
}

pub fn read<'a>(page: &'a PdfPage<'a>, links: &[(Area, u16)], shared: &mut Shared<'a>) -> Parts {
    let (w, h) = page.render_dimensions();
    let size = (w * MM_PER_PT as f32, h * MM_PER_PT as f32);
    let mut reader = Reader {
        known: std::mem::take(&mut shared.glyphs),
        ..Default::default()
    };
    // Also the fonts that the page takes over from the tree of pages.
    let mut from = Some(page.resources());
    while let Some(all) = from {
        known_fonts(&all.fonts, &all.x_objects, 3, &mut reader.fonts);
        from = all.parent();
    }
    walk(page, (MM_PER_PT, MM_PER_PT), &shared.cache, &mut reader);
    shared.glyphs = reader.known;
    let on_page = |a: Area| {
        [
            a[0].max(0.0),
            a[1].max(0.0),
            a[2].min(size.0),
            a[3].min(size.1),
        ]
    };
    let (level, upright) = (merged(reader.level), merged(reader.upright));

    let mut all = pieces(reader.glyphs, &upright);
    all.retain(|p| inside(p.area, [0.0, 0.0, size.0, size.1]));
    for p in &mut all {
        for (area, link) in links {
            if area[1] < p.base && area[3] > p.area[1] {
                let under = |l: &&mut Letter| l.x > area[0] && l.x < area[2];
                let hit = p.letters.iter_mut().filter(under);
                hit.for_each(|l| l.link = Some(*link));
            }
        }
    }
    let mut all = joined(all, &upright);
    let mut tables: Vec<Table> = Vec::new();
    for (h, v) in grids(&level, &upright) {
        // A table in a cell of another one is part of it.
        let area = [h[0].from, h[0].at, h[0].to, h[h.len() - 1].at];
        if !tables.iter().any(|t| inside(area, t.area)) {
            tables.extend(table(&h, &v, &mut all));
        }
    }
    tables.retain(|t| t.rows.iter().flatten().any(|c| !c.is_empty()));

    let mut shapes = reader.shapes;
    shapes.retain(|s| !tables.iter().any(|t| inside(*s, t.area)));
    let scan = |a: &Area| (a[2] - a[0]) * (a[3] - a[1]) > size.0 * size.1 * 0.8;
    let hidden_text = !reader.visible && !all.is_empty();
    let mut pictures: Vec<Area> = reader.images.into_iter().map(on_page).collect();
    pictures.retain(|a| a[2] - a[0] > 6.0 && a[3] - a[1] > 6.0);
    // A picture under a whole page of text is its background, and one with hidden text is a scan.
    pictures.retain(|a| !scan(a) || !hidden_text && all.len() < 5);
    let photos = pictures.len();
    pictures.extend(drawings(&shapes, size));
    // The words and numbers right beside a drawing are its labels.
    for area in &mut pictures[photos..] {
        for _ in 0..3 {
            for p in &all {
                let a = p.area;
                let near = a[0] < area[2] + 4.0
                    && a[2] > area[0] - 4.0
                    && a[1] < area[3] + 4.0
                    && a[3] > area[1] - 4.0;
                if near && p.letters.len() < 14 && p.text().split_whitespace().count() < 3 {
                    *area = [
                        area[0].min(a[0] - 0.5),
                        area[1].min(a[1] - 0.5),
                        area[2].max(a[2] + 0.5),
                        area[3].max(a[3] + 0.5),
                    ];
                }
            }
        }
    }
    let pictures = together(pictures);
    // Words in a picture are part of it.
    all.retain(|p| !pictures.iter().any(|a| inside(p.area, *a)));

    let turned = pieces(reader.turned, &[]);
    for mut p in joined(turned, &[]) {
        // Read after everything else on the page.
        p.area = [0.0, size.1, size.0, size.1 + 4.0];
        p.base = size.1 + 3.0;
        all.push(p);
    }
    Parts {
        size,
        pieces: all,
        tables,
        pictures,
        serifs: reader.serifs,
    }
}
