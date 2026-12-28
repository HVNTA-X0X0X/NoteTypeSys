//! Paper template geometry: the one place that knows what ruled paper, a calendar or a guitar tab
//! looks like.
//!
//! Every renderer (the canvas, the PDF exporter, the SVG exporter, thumbnails and the template
//! picker) draws the same [`Prim`] list, so a template can never look different in the app and in
//! an export. All coordinates are millimetres from the page's top-left corner and every primitive
//! is kept inside the page, in any paper size and either orientation.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use super::document::{PaperTemplate, PaperTheme};
use super::ink::RgbaColor;

/// One drawable element of a template.
#[derive(Debug, Clone, PartialEq)]
pub enum Prim {
    /// A straight line. `heavy` lines (margins, column borders) use the stronger template colour.
    Line {
        a: (f32, f32),
        b: (f32, f32),
        heavy: bool,
    },
    /// A filled dot of radius `r` mm.
    Dot { p: (f32, f32), r: f32 },
    /// A rectangle outline, `min` to `max`.
    Rect {
        min: (f32, f32),
        max: (f32, f32),
        heavy: bool,
    },
    /// Label text with its left-baseline-ish anchor at `p` (left, vertically centred), `size` mm tall.
    Text { p: (f32, f32), s: String, size: f32 },
    /// A thin line in its own tone.
    Rule {
        a: (f32, f32),
        b: (f32, f32),
        tone: Tone,
    },
    /// A box with round corners; with `round` at half its size it is a circle.
    Panel {
        min: (f32, f32),
        max: (f32, f32),
        round: f32,
        fill: Option<Tone>,
        edge: Option<Tone>,
    },
    /// Text of `size` mm (the height of the font), centred on `p.1`.
    Label {
        p: (f32, f32),
        s: String,
        size: f32,
        align: Align,
        tone: Tone,
        bold: bool,
    },
}

impl Prim {
    fn scale(&mut self, k: f32) {
        let on = |p: &mut (f32, f32)| *p = (p.0 * k, p.1 * k);
        match self {
            Prim::Line { a, b, .. } | Prim::Rule { a, b, .. } => {
                on(a);
                on(b);
            }
            Prim::Rect { min, max, .. } => {
                on(min);
                on(max);
            }
            Prim::Panel {
                min, max, round, ..
            } => {
                on(min);
                on(max);
                *round *= k;
            }
            Prim::Dot { p, r } => {
                on(p);
                *r *= k;
            }
            Prim::Text { p, size, .. } | Prim::Label { p, size, .. } => {
                on(p);
                *size *= k;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hue {
    /// The paper itself, to cut a clear field out of a tinted card.
    Paper,
    /// What one writes with on this paper: dark on light, light on dark.
    Ink,
    Gray,
    Blue,
    Indigo,
    Purple,
    Pink,
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
}

/// A colour as a share of a hue laid over the paper, in percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tone(pub Hue, pub u8);

impl Tone {
    pub fn on(self, theme: PaperTheme) -> RgbaColor {
        let paper = theme.bg_color();
        let dark = theme.dark_paper();
        let pick = |light: [u8; 3], night: [u8; 3]| {
            let c = if dark { night } else { light };
            RgbaColor::rgb(c[0], c[1], c[2])
        };
        let hue = match self.0 {
            Hue::Paper => return paper,
            Hue::Ink | Hue::Gray => match theme {
                // Lines take the line colour that was chosen for the paper, which is a light one
                // already; words stay as dark as elsewhere.
                PaperTheme::Custom { foreground, .. } if self.1 < 50 => {
                    let share = (f32::from(self.1) * 0.04).min(1.0);
                    return blend(paper, foreground, share);
                }
                _ => pick([28, 32, 44], [236, 239, 246]),
            },
            Hue::Blue => pick([24, 104, 219], [104, 168, 255]),
            Hue::Indigo => pick([78, 80, 200], [146, 150, 255]),
            Hue::Purple => pick([130, 76, 204], [192, 148, 255]),
            Hue::Pink => pick([208, 52, 120], [255, 134, 184]),
            Hue::Red => pick([208, 56, 50], [255, 128, 120]),
            Hue::Orange => pick([206, 102, 10], [255, 172, 88]),
            Hue::Yellow => pick([168, 122, 0], [240, 204, 92]),
            Hue::Green => pick([38, 134, 66], [112, 212, 140]),
            Hue::Teal => pick([10, 128, 146], [92, 208, 222]),
        };
        // A light tint needs a little more colour to be seen on dark paper.
        let share = f32::from(self.1) / 100.0;
        let share = if dark && self.1 < 30 {
            share * 1.35
        } else {
            share
        };
        blend(paper, hue, share)
    }
}

/// Colour of the stronger lines: the margin of a writing paper is red as in any notebook, the main
/// lines of graph, character and music papers are a deeper shade of the fine ones.
pub fn strong_line(t: PaperTemplate, look: u8, theme: PaperTheme) -> RgbaColor {
    use TemplateCategory as C;
    let tinted = look > 0
        && matches!(t.category(), C::Math | C::Languages | C::Music)
        && !matches!(theme, PaperTheme::Custom { .. });
    if tinted {
        Tone(Hue::Blue, 48).on(theme)
    } else {
        theme.margin_color()
    }
}

/// `over` laid on `paper` with `share` between 0 and 1.
fn blend(paper: RgbaColor, over: RgbaColor, share: f32) -> RgbaColor {
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
    RgbaColor::rgb(
        mix(paper.r, over.r),
        mix(paper.g, over.g),
        mix(paper.b, over.b),
    )
}

/// Width of `s` in mm when set in Helvetica at `size` mm. Every renderer uses a face of about these
/// proportions, so this is what decides whether a label fits.
/// Gives the words that papers print in the language of the app. Without it they are English.
pub static OWN_WORDS: std::sync::OnceLock<fn(&str) -> &str> = std::sync::OnceLock::new();

pub(crate) fn own(word: &str) -> &str {
    OWN_WORDS.get().map_or(word, |f| f(word))
}

/// The same for a text of several lines. What Markdown puts before a line stays.
pub(crate) fn own_lines(text: &str) -> String {
    let line = |l: &str| {
        let mark = ["- [ ] ", "## ", "> ", "- "]
            .iter()
            .find(|m| l.starts_with(**m))
            .map_or(0, |m| m.len());
        format!("{}{}", &l[..mark], own(&l[mark..]))
    };
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

pub fn text_width(s: &str, size: f32, bold: bool) -> f32 {
    /// Advance widths of the characters from space to tilde, in thousandths of the size.
    const W: [u16; 95] = [
        278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556,
        556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722,
        722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722,
        667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556,
        556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500,
        500, 334, 260, 334, 584,
    ];
    let sum: f32 = s
        .chars()
        .map(|c| f32::from(*W.get((c as usize).wrapping_sub(32)).unwrap_or(&556)))
        .sum();
    sum / 1000.0 * size * if bold { 1.06 } else { 1.0 }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TemplateCategory {
    Essentials,
    WritingPapers,
    Study,
    Planner,
    Home,
    Trackers,
    Work,
    Whiteboard,
    Math,
    Languages,
    Music,
}

impl TemplateCategory {
    pub const ALL: [TemplateCategory; 11] = [
        Self::Essentials,
        Self::WritingPapers,
        Self::Study,
        Self::Planner,
        Self::Trackers,
        Self::Home,
        Self::Work,
        Self::Whiteboard,
        Self::Math,
        Self::Languages,
        Self::Music,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Essentials => "Essentials",
            Self::WritingPapers => "Writing",
            Self::Study => "Study",
            Self::Planner => "Planners",
            Self::Home => "Home and money",
            Self::Trackers => "Journals and trackers",
            Self::Work => "Work",
            Self::Whiteboard => "Whiteboard",
            Self::Math => "Maths and graphs",
            Self::Languages => "Languages",
            Self::Music => "Music",
        }
    }
}

#[path = "templates_catalog.rs"]
mod catalog;
#[path = "templates_extra.rs"]
mod extra;
#[path = "templates_sheets.rs"]
mod sheets;
#[path = "templates_v0.rs"]
mod v0;

struct G {
    w: f32,
    h: f32,
    out: Vec<Prim>,
}

impl G {
    fn new(w: f32, h: f32) -> Self {
        Self {
            w,
            h,
            out: Vec::new(),
        }
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32), heavy: bool) {
        self.out.push(Prim::Line { a, b, heavy });
    }
    fn hline(&mut self, y: f32, x0: f32, x1: f32, heavy: bool) {
        self.line((x0, y), (x1, y), heavy);
    }
    fn vline(&mut self, x: f32, y0: f32, y1: f32, heavy: bool) {
        self.line((x, y0), (x, y1), heavy);
    }
    fn rect(&mut self, min: (f32, f32), max: (f32, f32), heavy: bool) {
        self.out.push(Prim::Rect { min, max, heavy });
    }
    fn text(&mut self, p: (f32, f32), s: &str, size: f32) {
        self.out.push(Prim::Text {
            p,
            s: own(s).to_owned(),
            size,
        });
    }
    /// A small heading on a writing paper.
    fn name(&mut self, p: (f32, f32), s: &str) {
        self.out.push(Prim::Label {
            p,
            s: own(s).to_owned(),
            size: 3.0,
            align: Align::Left,
            tone: Tone(Hue::Ink, 50),
            bold: true,
        });
    }
    fn shade(&mut self, min: (f32, f32), max: (f32, f32), tone: Tone) {
        self.out.push(Prim::Panel {
            min,
            max,
            round: 0.0,
            fill: Some(tone),
            edge: None,
        });
    }
    fn dot(&mut self, p: (f32, f32), r: f32) {
        self.out.push(Prim::Dot { p, r });
    }
    /// Horizontal rules from `y0` while `y <= y1`, every `step`.
    fn rules(&mut self, y0: f32, y1: f32, step: f32, x0: f32, x1: f32) {
        let mut y = y0;
        while y <= y1 + 1e-3 {
            self.hline(y, x0, x1, false);
            y += step;
        }
    }
    fn dots(&mut self, step: f32) {
        let mut y = step;
        while y < self.h - 0.5 {
            let mut x = step;
            while x < self.w - 0.5 {
                self.dot((x, y), 0.35);
                x += step;
            }
            y += step;
        }
    }
    /// A staff of `n` lines `gap` mm apart starting at `y`; returns its bottom y.
    fn staff(&mut self, y: f32, n: usize, gap: f32, x0: f32, x1: f32) -> f32 {
        for i in 0..n {
            self.hline(y + i as f32 * gap, x0, x1, false);
        }
        y + (n - 1) as f32 * gap
    }
}

/// Clip the segment `a`-`b` to `[0, w] x [0, h]` (Liang-Barsky). `None` when nothing is inside.
pub fn clip_segment(
    a: (f32, f32),
    b: (f32, f32),
    w: f32,
    h: f32,
) -> Option<((f32, f32), (f32, f32))> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
    for (p, q) in [(-dx, a.0), (dx, w - a.0), (-dy, a.1), (dy, h - a.1)] {
        if p.abs() < 1e-9 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
            if t0 > t1 {
                return None;
            }
        }
    }
    Some((
        (a.0 + t0 * dx, a.1 + t0 * dy),
        (a.0 + t1 * dx, a.1 + t1 * dy),
    ))
}

/// Lines of a family with direction `deg` (from the x axis, y down), perpendicular spacing
/// `step`, clipped to the page.
fn line_family(g: &mut G, deg: f32, step: f32) {
    let th = deg.to_radians();
    let (dir, n) = ((th.cos(), th.sin()), (-th.sin(), th.cos()));
    let corners = [(0.0, 0.0), (g.w, 0.0), (0.0, g.h), (g.w, g.h)];
    let offs: Vec<f32> = corners.iter().map(|c| c.0 * n.0 + c.1 * n.1).collect();
    let (lo, hi) = (
        offs.iter().cloned().fold(f32::MAX, f32::min),
        offs.iter().cloned().fold(f32::MIN, f32::max),
    );
    let reach = (g.w + g.h) * 2.0;
    let mut k = (lo / step).ceil();
    while k * step <= hi {
        let c = k * step;
        let mid = (n.0 * c, n.1 * c);
        let a = (mid.0 - dir.0 * reach, mid.1 - dir.1 * reach);
        let b = (mid.0 + dir.0 * reach, mid.1 + dir.1 * reach);
        if let Some((p, q)) = clip_segment(a, b, g.w, g.h)
            && (p.0 - q.0).hypot(p.1 - q.1) > 0.5
        {
            g.line(p, q, false);
        }
        k += 1.0;
    }
}

fn key(p: (f32, f32)) -> (i32, i32) {
    ((p.0 * 100.0).round() as i32, (p.1 * 100.0).round() as i32)
}

fn draw_grid_mm(g: &mut G, margin: f32, step: f32, major_every: usize, border: bool) {
    let x0 = margin;
    let y0 = margin;
    let x1 = g.w - margin;
    let y1 = g.h - margin;
    if border {
        g.rect((x0, y0), (x1, y1), true);
    }
    let mut ix = 1usize;
    let mut x = x0 + step;
    while x < x1 - 0.1 {
        let heavy = major_every > 0 && ix.is_multiple_of(major_every);
        g.vline(x, y0, y1, heavy);
        ix += 1;
        x = x0 + ix as f32 * step;
    }
    let mut iy = 1usize;
    let mut y = y0 + step;
    while y < y1 - 0.1 {
        let heavy = major_every > 0 && iy.is_multiple_of(major_every);
        g.hline(y, x0, x1, heavy);
        iy += 1;
        y = y0 + iy as f32 * step;
    }
}

fn draw_hex_grid(g: &mut G, s: f32) {
    let (cw, rh) = (3.0_f32.sqrt() * s, 1.5 * s);
    let margin = 6.0_f32.min((g.w * 0.05).max(3.0));
    let mut seen: HashSet<((i32, i32), (i32, i32))> = HashSet::new();
    let mut row = 0;
    loop {
        let cy = margin + s + row as f32 * rh;
        if cy + s > g.h - margin {
            break;
        }
        let off = if row % 2 == 1 { cw * 0.5 } else { 0.0 };
        let mut col = 0;
        loop {
            let cx = margin + cw * 0.5 + off + col as f32 * cw;
            if cx + cw * 0.5 > g.w - margin {
                break;
            }
            let v: Vec<(f32, f32)> = (0..6)
                .map(|i| {
                    let a = (60.0 * i as f32 - 90.0).to_radians();
                    (cx + s * a.cos(), cy + s * a.sin())
                })
                .collect();
            for i in 0..6 {
                let (p, q) = (v[i], v[(i + 1) % 6]);
                let k = if key(p) <= key(q) {
                    (key(p), key(q))
                } else {
                    (key(q), key(p))
                };
                if seen.insert(k) {
                    g.line(p, q, false);
                }
            }
            col += 1;
        }
        row += 1;
    }
}

/// Which generation of drawings a page uses. Pages made before the sheets were redrawn have 0 and
/// keep their old layout, so that nothing written on them ends up beside its box.
pub const LOOK: u8 = 1;

/// Build the geometry of `t` for a page of `w` x `h` mm.
fn build(t: PaperTemplate, look: u8, w: f32, h: f32) -> Vec<Prim> {
    use PaperTemplate as T;
    if look == 0 {
        let mut g = G::new(w, h);
        if v0::build(t, &mut g) {
            return g.out;
        }
    } else {
        // On a whiteboard, which is metres wide, a sheet is drawn larger instead of finer.
        let k = (w.max(h) / 420.0).max(1.0);
        let mut g = G::new(w / k, h / k);
        if sheets::build(t, &mut g) {
            if k > 1.0 {
                g.out.iter_mut().for_each(|p| p.scale(k));
            }
            return g.out;
        }
    }
    let mut g = G::new(w, h);
    match t {
        T::Blank => {}
        T::RuledNarrow | T::RuledWide => {
            let step = t.line_spacing_mm();
            g.rules(24.0, h - 12.0, step, 10.0, w - 10.0);
            g.vline(28.0, 0.0, h, true);
        }
        T::RuledPlain => g.rules(7.0, h, t.line_spacing_mm(), 0.0, w),
        T::RuledMedium => {
            g.rules(20.0, h - 10.0, 7.0, 8.0, w - 8.0);
            g.hline(20.0, 8.0, w - 8.0, true);
            g.vline(22.0, 0.0, h, true);
        }
        T::RuledMini => {
            g.rules(18.0, h - 8.0, 5.0, 8.0, w - 8.0);
            g.vline(19.0, 0.0, h, true);
        }
        T::GreggRuled => {
            g.hline(20.0, 8.0, w - 8.0, true);
            g.rules(20.0, h - 10.0, 8.5, 8.0, w - 8.0);
            g.vline(w * 0.5, 12.0, h - 10.0, true);
        }
        T::PitmanRuled => {
            g.hline(18.0, 8.0, w - 8.0, true);
            g.rules(18.0, h - 10.0, 8.0, 8.0, w - 8.0);
            g.vline(w / 3.0, 12.0, h - 10.0, true);
            g.vline(w * 2.0 / 3.0, 12.0, h - 10.0, true);
        }
        T::Grid => {
            draw_grid_mm(&mut g, 0.0, 5.0, 0, false);
        }
        T::EngineeringGrid => {
            let m = 10.0;
            g.hline(m + 10.0, m, w - m, true);
            g.rect((m, m), (w - m, h - m), true);
            let y0 = m + 10.0;
            let mut ix = 1usize;
            let mut x = m + 5.0;
            while x < w - m - 0.1 {
                g.vline(x, y0, h - m, ix.is_multiple_of(5));
                ix += 1;
                x = m + ix as f32 * 5.0;
            }
            let mut iy = 1usize;
            let mut y = y0 + 5.0;
            while y < h - m - 0.1 {
                g.hline(y, m, w - m, iy.is_multiple_of(5));
                iy += 1;
                y = y0 + iy as f32 * 5.0;
            }
        }
        T::Graph1mm => draw_grid_mm(&mut g, 10.0, 1.0, 10, true),
        T::Graph5mm => draw_grid_mm(&mut g, 8.0, 5.0, 5, true),
        T::Graph10mm => draw_grid_mm(&mut g, 8.0, 10.0, 5, true),
        T::GraphEighthIn => draw_grid_mm(&mut g, 8.0, 3.175, 8, true),
        T::GraphQuarterIn => draw_grid_mm(&mut g, 8.0, 6.35, 4, true),
        T::Dotted => g.dots(6.0),
        T::DottedFive => g.dots(5.0),
        T::DottedSeven => g.dots(7.0),
        T::Dotted10mm => {
            let mut y = 10.0;
            while y < h - 0.6 {
                let mut x = 10.0;
                while x < w - 0.6 {
                    g.dot((x, y), 0.52);
                    x += 10.0;
                }
                y += 10.0;
            }
        }
        T::Isometric => {
            let d = 6.0;
            line_family(&mut g, 90.0, d);
            line_family(&mut g, 30.0, d);
            line_family(&mut g, 150.0, d);
        }
        T::IsometricDotted => {
            let d = 6.0_f32;
            let dy = d * 0.8660254;
            let mut row = 0usize;
            let mut y = d;
            while y < h - 0.6 {
                let off = if row % 2 == 1 { d * 0.5 } else { 0.0 };
                let mut x = d + off;
                while x < w - 0.6 {
                    g.dot((x, y), 0.48);
                    x += d;
                }
                row += 1;
                y = d + row as f32 * dy;
            }
        }
        T::Hexagonal => draw_hex_grid(&mut g, 7.0),
        T::HexEighthIn => draw_hex_grid(&mut g, 3.175),
        T::HexQuarterIn => draw_hex_grid(&mut g, 6.35),
        T::HexHalfIn => draw_hex_grid(&mut g, 12.7),
        T::HexOneIn => draw_hex_grid(&mut g, 25.4),
        T::LegalPad => {
            g.hline(26.0, 0.0, w, true);
            g.rules(34.0, h - 12.0, 8.7, 0.0, w);
            g.vline(24.0, 0.0, h, true);
            g.vline(26.0, 0.0, h, true);
        }
        T::Cornell => {
            let (cue_x, sum_y) = (w * 0.28, h * 0.80);
            g.shade((0.0, 22.0), (cue_x, sum_y), Tone(Hue::Blue, 5));
            g.shade((0.0, sum_y), (w, h), Tone(Hue::Ink, 3));
            g.rules(28.0, sum_y, 8.0, cue_x + 4.0, w - 10.0);
            g.hline(22.0, 0.0, w, true);
            g.vline(cue_x, 22.0, sum_y, true);
            g.hline(sum_y, 0.0, w, true);
            g.name((8.0, 15.0), "Topic and date");
            g.name((8.0, 28.0), "Cues");
            g.name((8.0, sum_y + 6.0), "Summary");
        }
        T::TwoColumn => {
            let mid = w * 0.5;
            g.hline(24.0, 0.0, w, true);
            g.vline(mid, 24.0, h - 10.0, true);
            g.rules(32.0, h - 12.0, 8.0, 10.0, mid - 5.0);
            g.rules(32.0, h - 12.0, 8.0, mid + 5.0, w - 10.0);
            g.name((10.0, 15.0), "Lecture and date");
            g.name((mid + 5.0, 28.0), "Notes");
            g.name((10.0, 28.0), "Terms");
        }
        T::MusicStaff => {
            let mut y = 22.0;
            while y + 10.0 < h - 14.0 {
                g.staff(y, 5, 2.2, 16.0, w - 16.0);
                y += 22.0;
            }
        }
        T::GrandStaff => {
            let (x0, x1) = (16.0, w - 16.0);
            let mut y = 20.0;
            while y + 36.0 < h - 12.0 {
                let top_end = g.staff(y, 5, 2.0, x0, x1);
                let bass_start = top_end + 12.0;
                let bass_end = g.staff(bass_start, 5, 2.0, x0, x1);
                g.vline(x0, y, bass_end, true);
                g.vline(x1, y, bass_end, false);
                y += 48.0;
            }
        }
        T::GuitarTab => {
            let (x0, x1) = (22.0, w - 12.0);
            let mut y = 24.0;
            while y + 14.0 < h - 12.0 {
                let end = g.staff(y, 6, 2.6, x0, x1);
                g.vline(x0, y, end, true);
                g.vline(x1, y, end, false);
                g.name((10.0, y + 6.5), "TAB");
                y += 24.0;
            }
        }
        T::GuitarScore => {
            let (x0, x1) = (22.0, w - 12.0);
            let mut y = 20.0;
            while y + 40.0 < h - 12.0 {
                let staff_end = g.staff(y, 5, 2.0, x0, x1);
                let tab_start = staff_end + 9.0;
                let tab_end = g.staff(tab_start, 6, 2.4, x0, x1);
                g.vline(x0, y, tab_end, true);
                g.name((10.0, tab_start + 6.0), "TAB");
                y += 46.0;
            }
        }
        T::SingleColumnMix => {
            let m = (w * 0.06).clamp(4.0, 14.0);
            let mid = h * 0.45;
            g.hline(mid, m, w - m, true);
            g.rules(mid + 7.5, h - m, 7.5, m, w - m);
        }
        T::SingleColumn => {
            let m = (w * 0.06).clamp(4.0, 14.0);
            let y0 = m + 6.0;
            let y1 = h - m;
            g.vline(m, y0, y1, false);
            g.vline(w - m, y0, y1, false);
            g.rules(y0, y1, 8.0, m, w - m);
        }
        T::ThreeColumn => {
            let m = (w * 0.06).clamp(4.0, 14.0);
            let top = (h * 0.10).clamp(8.0, 20.0);
            let inner_w = w - 2.0 * m;
            let x1 = m + inner_w / 3.0;
            let x2 = m + inner_w * 2.0 / 3.0;
            g.hline(top, m, w - m, true);
            g.vline(x1, top, h - m, true);
            g.vline(x2, top, h - m, true);
            g.rules(top + 7.5, h - m, 7.5, m, w - m);
        }
        other => extra::build(other, &mut g),
    }
    g.out
}

type CacheKey = (PaperTemplate, u8, i32, i32);

/// `build`, memoised: pages are redrawn every frame and some templates (hexagons) are not free.
pub fn geometry(t: PaperTemplate, look: u8, w: f32, h: f32) -> Arc<Vec<Prim>> {
    static CACHE: Mutex<Option<HashMap<CacheKey, Arc<Vec<Prim>>>>> = Mutex::new(None);
    let key = (
        t,
        look,
        (w * 10.0).round() as i32,
        (h * 10.0).round() as i32,
    );
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if map.len() > 64 {
        map.clear();
    }
    map.entry(key)
        .or_insert_with(|| Arc::new(build(t, look, w, h)))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(f32, f32); 5] = [
        (210.0, 297.0),
        (297.0, 210.0),
        (215.9, 279.4),
        (148.0, 210.0),
        (279.4, 215.9),
    ];

    fn bounds(p: &Prim) -> Vec<(f32, f32)> {
        match p {
            Prim::Line { a, b, .. } => vec![*a, *b],
            Prim::Dot { p, r } => vec![(p.0 - r, p.1 - r), (p.0 + r, p.1 + r)],
            Prim::Rect { min, max, .. } => vec![*min, *max],
            Prim::Text { p, size, .. } => vec![(p.0, p.1 - size * 0.5)],
            Prim::Rule { a, b, .. } => vec![*a, *b],
            Prim::Panel { min, max, .. } => vec![*min, *max],
            Prim::Label { .. } => label_box(p).into(),
        }
    }

    /// Corners of a label: top left and bottom right.
    fn label_box(p: &Prim) -> [(f32, f32); 2] {
        let Prim::Label {
            p,
            s,
            size,
            align,
            bold,
            ..
        } = p
        else {
            return [(0.0, 0.0); 2];
        };
        let w = text_width(s, *size, *bold);
        let x = match align {
            Align::Left => p.0,
            Align::Center => p.0 - w * 0.5,
            Align::Right => p.0 - w,
        };
        [(x, p.1 - size * 0.36), (x + w, p.1 + size * 0.36)]
    }

    #[test]
    fn labels_never_run_into_each_other() {
        for t in PaperTemplate::ALL {
            for (w, h) in SIZES {
                let g = build(t, LOOK, w, h);
                let l: Vec<_> = g
                    .iter()
                    .filter(|p| matches!(p, Prim::Label { .. }))
                    .map(|p| (label_box(p), p))
                    .collect();
                for (i, (a, pa)) in l.iter().enumerate() {
                    for (b, pb) in &l[i + 1..] {
                        let apart = a[1].0 <= b[0].0 + 0.01
                            || b[1].0 <= a[0].0 + 0.01
                            || a[1].1 <= b[0].1 + 0.01
                            || b[1].1 <= a[0].1 + 0.01;
                        assert!(apart, "{t:?} {w}x{h}: {pa:?} and {pb:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn pages_from_before_the_sheets_were_redrawn_keep_their_boxes() {
        let old = build(PaperTemplate::Kanban, 0, 210.0, 297.0);
        assert!(old.contains(&Prim::Rect {
            min: (10.0, 30.0),
            max: (10.0 + (210.0 - 32.0) / 3.0, 287.0),
            heavy: true,
        }));
        assert_ne!(old, build(PaperTemplate::Kanban, LOOK, 210.0, 297.0));
        // Papers that are written on line by line are the same in both.
        for t in [
            PaperTemplate::RuledNarrow,
            PaperTemplate::Grid,
            PaperTemplate::Cornell,
        ] {
            assert_eq!(build(t, 0, 210.0, 297.0), build(t, LOOK, 210.0, 297.0));
        }
    }

    #[test]
    fn sheets_grow_with_a_whiteboard() {
        let g = build(PaperTemplate::Kanban, LOOK, 2400.0, 1600.0);
        let biggest = g.iter().filter_map(|p| match p {
            Prim::Label { size, .. } => Some(*size),
            _ => None,
        });
        assert!(biggest.fold(0.0, f32::max) > 20.0);
    }

    #[test]
    fn every_template_stays_inside_every_page_in_both_orientations() {
        for t in PaperTemplate::ALL {
            for (w, h) in SIZES {
                for p in build(t, LOOK, w, h) {
                    for (x, y) in bounds(&p) {
                        assert!(
                            x >= -0.01 && y >= -0.01 && x <= w + 0.01 && y <= h + 0.01,
                            "{t:?} {w}x{h}: {p:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn blank_is_empty_and_everything_else_draws() {
        for t in PaperTemplate::ALL {
            let n = build(t, LOOK, 210.0, 297.0).len();
            assert_eq!(
                n == 0,
                t == PaperTemplate::Blank,
                "{t:?} has {n} primitives"
            );
        }
    }

    #[test]
    fn no_two_templates_produce_the_same_drawing() {
        let all: Vec<(PaperTemplate, Vec<Prim>)> = PaperTemplate::ALL
            .iter()
            .map(|t| (*t, build(*t, LOOK, 210.0, 297.0)))
            .collect();
        for (i, (a, ga)) in all.iter().enumerate() {
            for (b, gb) in &all[i + 1..] {
                assert!(ga != gb, "{a:?} and {b:?} are identical");
            }
        }
    }

    #[test]
    fn every_template_has_a_category_label_and_unique_name() {
        let mut names = HashSet::new();
        for t in PaperTemplate::ALL {
            assert!(names.insert(t.label()), "duplicate label {}", t.label());
            assert!(!t.details().is_empty());
            let _ = t.category();
        }
        // The brief's four groups are all populated.
        for c in TemplateCategory::ALL {
            assert!(
                PaperTemplate::ALL.iter().any(|t| t.category() == c),
                "{c:?} is empty"
            );
        }
        assert!(
            PaperTemplate::ALL.len() >= 24,
            "the library covers the full list"
        );
    }

    #[test]
    fn hexagons_share_edges_without_drawing_them_twice() {
        let g = build(PaperTemplate::Hexagonal, LOOK, 210.0, 297.0);
        let mut seen = HashSet::new();
        for p in &g {
            if let Prim::Line { a, b, .. } = p {
                let k = if key(*a) <= key(*b) {
                    (key(*a), key(*b))
                } else {
                    (key(*b), key(*a))
                };
                assert!(seen.insert(k), "duplicate edge {a:?}-{b:?}");
            }
        }
        // Every edge is the 7 mm side.
        for p in &g {
            if let Prim::Line { a, b, .. } = p {
                let len = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
                assert!((len - 7.0).abs() < 0.05, "edge length {len}");
            }
        }
        assert!(g.len() > 400);
    }

    #[test]
    fn isometric_paper_has_three_line_directions_at_sixty_degrees() {
        let g = build(PaperTemplate::Isometric, LOOK, 210.0, 297.0);
        let mut dirs = HashSet::new();
        for p in &g {
            if let Prim::Line { a, b, .. } = p {
                let ang =
                    ((b.1 - a.1).atan2(b.0 - a.0).to_degrees().rem_euclid(180.0)).round() as i32;
                dirs.insert(ang);
            }
        }
        assert_eq!(dirs, [30, 90, 150].into_iter().collect(), "{dirs:?}");
    }

    #[test]
    fn dotted_densities_follow_their_spacing() {
        let count = |t| {
            build(t, LOOK, 210.0, 297.0)
                .iter()
                .filter(|p| matches!(p, Prim::Dot { .. }))
                .count()
        };
        let (five, six, seven) = (
            count(PaperTemplate::DottedFive),
            count(PaperTemplate::Dotted),
            count(PaperTemplate::DottedSeven),
        );
        assert!(five > six && six > seven, "{five} {six} {seven}");
    }

    #[test]
    fn music_and_tab_templates_have_the_right_line_counts() {
        let lines = |t: PaperTemplate| {
            build(t, LOOK, 210.0, 297.0)
                .iter()
                .filter(|p| matches!(p, Prim::Line { .. }))
                .count()
        };
        // Staves are five lines, tab staves six, so per-system counts are multiples of those.
        let g = build(PaperTemplate::GuitarTab, LOOK, 210.0, 297.0);
        let horizontal = g
            .iter()
            .filter(|p| matches!(p, Prim::Line { a, b, .. } if (a.1 - b.1).abs() < 1e-3))
            .count();
        assert_eq!(horizontal % 6, 0, "tab systems are six lines");
        let grand = build(PaperTemplate::GrandStaff, LOOK, 210.0, 297.0);
        let h = grand
            .iter()
            .filter(|p| matches!(p, Prim::Line { a, b, .. } if (a.1 - b.1).abs() < 1e-3))
            .count();
        assert_eq!(h % 10, 0, "a grand staff is two five-line staves");
        assert!(lines(PaperTemplate::GuitarScore) > lines(PaperTemplate::GuitarTab) / 2);
    }

    #[test]
    fn clipping_keeps_only_the_part_inside() {
        let c = clip_segment((-10.0, 5.0), (30.0, 5.0), 20.0, 10.0).unwrap();
        assert_eq!(c, ((0.0, 5.0), (20.0, 5.0)));
        assert!(clip_segment((-5.0, -5.0), (-1.0, 50.0), 20.0, 10.0).is_none());
        assert!(clip_segment((5.0, 20.0), (15.0, 20.0), 20.0, 10.0).is_none());
    }

    #[test]
    fn the_memoised_geometry_matches_a_fresh_build() {
        let a = geometry(PaperTemplate::Kanban, LOOK, 210.0, 297.0);
        let b = geometry(PaperTemplate::Kanban, LOOK, 210.0, 297.0);
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(*a, build(PaperTemplate::Kanban, LOOK, 210.0, 297.0));
    }
}
