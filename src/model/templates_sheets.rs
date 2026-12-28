//! Planners, study sheets, trackers and work sheets.
//!
//! Every sheet is put together from the same few parts (a heading, tinted cards, ruled lines, check
//! boxes, tables), so they belong together and a change to a part reaches all of them. Sizes are in
//! millimetres and everything is divided from the page, so each sheet fits every paper size.

use super::super::document::PaperTemplate as T;
use super::{Align, G, Hue, Prim, Tone, text_width};

const RULE: Tone = Tone(Hue::Ink, 17);
const FAINT: Tone = Tone(Hue::Ink, 9);
const EDGE: Tone = Tone(Hue::Ink, 34);
const MUTED: Tone = Tone(Hue::Ink, 50);
const STRONG: Tone = Tone(Hue::Ink, 84);

use Hue::{Blue, Gray, Green, Indigo, Orange, Pink, Purple, Red, Teal, Yellow};

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const DAYS_SUN: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const FULL_DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const FULL_DAYS_SUN: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const HUES: [Hue; 8] = [Blue, Green, Orange, Pink, Purple, Teal, Yellow, Red];

/// A part of the page.
#[derive(Clone, Copy, Debug)]
struct R {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl R {
    fn w(self) -> f32 {
        self.x1 - self.x0
    }
    fn h(self) -> f32 {
        self.y1 - self.y0
    }
    fn mid(self) -> (f32, f32) {
        ((self.x0 + self.x1) * 0.5, (self.y0 + self.y1) * 0.5)
    }
    fn inset(self, d: f32) -> R {
        R {
            x0: self.x0 + d,
            y0: self.y0 + d,
            x1: self.x1 - d,
            y1: self.y1 - d,
        }
    }
    /// Columns side by side; `parts` are their shares.
    fn across(self, parts: &[f32], gap: f32) -> Vec<R> {
        let total: f32 = parts.iter().sum();
        let free = self.w() - gap * (parts.len() - 1) as f32;
        let mut x = self.x0;
        parts
            .iter()
            .map(|p| {
                let w = free * p / total;
                let r = R {
                    x0: x,
                    x1: x + w,
                    ..self
                };
                x += w + gap;
                r
            })
            .collect()
    }
    /// Rows one below the other; `parts` are their shares.
    fn down(self, parts: &[f32], gap: f32) -> Vec<R> {
        let total: f32 = parts.iter().sum();
        let free = self.h() - gap * (parts.len() - 1) as f32;
        let mut y = self.y0;
        parts
            .iter()
            .map(|p| {
                let h = free * p / total;
                let r = R {
                    y0: y,
                    y1: y + h,
                    ..self
                };
                y += h + gap;
                r
            })
            .collect()
    }
    /// `cols` x `rows` equal cells, row by row.
    fn cells(self, cols: usize, rows: usize, gap: f32) -> Vec<R> {
        self.down(&vec![1.0; rows], gap)
            .into_iter()
            .flat_map(|r| r.across(&vec![1.0; cols], gap))
            .collect()
    }
}

/// Space between cards.
const GAP: f32 = 4.0;

// ---- parts ---------------------------------------------------------------------------------------

fn say(g: &mut G, p: (f32, f32), s: &str, size: f32, align: Align, tone: Tone, bold: bool) {
    g.out.push(Prim::Label {
        p,
        s: s.to_owned(),
        size,
        align,
        tone,
        bold,
    });
}

#[allow(clippy::too_many_arguments)]
/// Text made smaller until it fits `max` mm.
fn say_in(
    g: &mut G,
    p: (f32, f32),
    s: &str,
    size: f32,
    max: f32,
    align: Align,
    tone: Tone,
    bold: bool,
) {
    let s = super::own(s);
    // The fonts on screen run a little wider than the one in PDF files.
    let wide = text_width(s, size, bold) * 1.08;
    let size = if wide > max { size * max / wide } else { size };
    if size > 0.9 {
        say(g, p, s, size, align, tone, bold);
    }
}

fn rule(g: &mut G, a: (f32, f32), b: (f32, f32), tone: Tone) {
    g.out.push(Prim::Rule { a, b, tone });
}

fn panel(g: &mut G, r: R, round: f32, fill: Option<Tone>, edge: Option<Tone>) {
    g.out.push(Prim::Panel {
        min: (r.x0, r.y0),
        max: (r.x1, r.y1),
        round: round.min(r.w() * 0.5).min(r.h() * 0.5),
        fill,
        edge,
    });
}

fn ring(g: &mut G, c: (f32, f32), r: f32, fill: Option<Tone>, edge: Option<Tone>) {
    let r2 = R {
        x0: c.0 - r,
        y0: c.1 - r,
        x1: c.0 + r,
        y1: c.1 + r,
    };
    panel(g, r2, r, fill, edge);
}

/// Title with fields to fill in beside it. Returns the page below.
fn head(g: &mut G, title: &str, fields: &[(&str, f32)]) -> R {
    let m = (g.w.min(g.h) * 0.05).clamp(5.0, 12.0);
    let size = (g.w * 0.027).clamp(3.8, 6.0);
    let y = m + size * 0.5 + 1.0;
    let title_w = text_width(super::own(title), size, true);
    let mut below = y + size * 0.5 + 5.0;
    say_in(
        g,
        (m, y),
        title,
        size,
        g.w - 2.0 * m,
        Align::Left,
        STRONG,
        true,
    );
    if !fields.is_empty() {
        let total: f32 = fields.iter().map(|f| f.1).sum();
        let free = g.w - 2.0 * m - title_w - 8.0;
        let want = total.min(g.w - 2.0 * m);
        let (r, fy) = if free >= total * 0.62 {
            let w = want.min(free);
            (g.w - m - w, y)
        } else {
            below += 8.0;
            (m, y + size * 0.5 + 6.0)
        };
        let line = R {
            x0: r,
            x1: g.w - m,
            y0: fy,
            y1: fy,
        };
        let shares: Vec<f32> = fields.iter().map(|f| f.1).collect();
        for (cell, (name, _)) in line.across(&shares, 4.0).into_iter().zip(fields) {
            let nw = text_width(super::own(name), 2.7, false).min(cell.w() * 0.6);
            say_in(g, (cell.x0, fy), name, 2.7, nw, Align::Left, MUTED, false);
            rule(g, (cell.x0 + nw + 1.5, fy + 2.2), (cell.x1, fy + 2.2), EDGE);
        }
    }
    R {
        x0: m,
        y0: below,
        x1: g.w - m,
        y1: g.h - m,
    }
}

/// A softly tinted card with its name in the corner. Returns the room inside.
fn card(g: &mut G, r: R, name: &str, hue: Hue) -> R {
    let depth = if hue == Gray { 4 } else { 8 };
    panel(g, r, 2.6, Some(Tone(hue, depth)), None);
    let pad = 3.2_f32.min(r.w() * 0.12);
    let tone = if hue == Gray { MUTED } else { Tone(hue, 88) };
    if !name.is_empty() {
        let max = r.w() - 2.0 * pad;
        say_in(
            g,
            (r.x0 + pad, r.y0 + 4.4),
            name,
            2.8,
            max,
            Align::Left,
            tone,
            true,
        );
    }
    R {
        x0: r.x0 + pad,
        y0: r.y0 + if name.is_empty() { pad } else { 7.4 },
        x1: r.x1 - pad,
        y1: r.y1 - pad,
    }
}

/// Four cards around something in the middle, so their names sit in the outer corners.
fn around(g: &mut G, r: R, names: [&str; 4], hues: [Hue; 4]) {
    for (i, (c, (name, hue))) in r
        .cells(2, 2, GAP)
        .into_iter()
        .zip(names.into_iter().zip(hues))
        .enumerate()
    {
        panel(g, c, 2.6, Some(Tone(hue, 8)), None);
        let (x, align) = if i % 2 == 0 {
            (c.x0 + 3.2, Align::Left)
        } else {
            (c.x1 - 3.2, Align::Right)
        };
        let y = if i < 2 { c.y0 + 4.4 } else { c.y1 - 4.4 };
        say_in(
            g,
            (x, y),
            name,
            2.8,
            c.w() * 0.6,
            align,
            Tone(hue, 88),
            true,
        );
    }
}

/// Rows of about `step` mm that fill `r` exactly.
fn rows_of(r: R, step: f32) -> Vec<R> {
    let n = ((r.h() + 0.01) / step).floor().max(1.0) as usize;
    if r.h() < 2.0 {
        return Vec::new();
    }
    r.down(&vec![1.0; n], 0.0)
}

fn lines(g: &mut G, r: R, step: f32) {
    for row in rows_of(r, step) {
        rule(g, (row.x0, row.y1), (row.x1, row.y1), RULE);
    }
}

fn tick_box(g: &mut G, x: f32, cy: f32) {
    let r = R {
        x0: x,
        y0: cy - 1.8,
        x1: x + 3.6,
        y1: cy + 1.8,
    };
    panel(g, r, 1.1, Some(Tone(Hue::Paper, 100)), Some(EDGE));
}

/// Check boxes with a line each.
fn checks(g: &mut G, r: R, step: f32) {
    for row in rows_of(r, step) {
        tick_box(g, row.x0, row.mid().1 + 0.6);
        rule(g, (row.x0 + 6.0, row.y1), (row.x1, row.y1), RULE);
    }
}

/// Numbered lines.
fn numbers(g: &mut G, r: R, n: usize, hue: Hue) {
    for (i, row) in r.down(&vec![1.0; n], 0.0).into_iter().enumerate() {
        let rad = 2.4_f32.min(row.h() * 0.36);
        let c = (row.x0 + rad, row.mid().1);
        ring(g, c, rad, Some(Tone(hue, 20)), None);
        let s = (i + 1).to_string();
        say(g, c, &s, rad * 1.15, Align::Center, Tone(hue, 90), true);
        rule(
            g,
            (row.x0 + rad * 2.0 + 2.4, row.y1),
            (row.x1, row.y1),
            RULE,
        );
    }
}

fn dots(g: &mut G, r: R, step: f32) {
    let (nx, ny) = ((r.w() / step) as usize, (r.h() / step) as usize);
    let (ox, oy) = (
        r.x0 + (r.w() - nx as f32 * step) * 0.5,
        r.y0 + (r.h() - ny as f32 * step) * 0.5,
    );
    for j in 0..=ny {
        for i in 0..=nx {
            g.dot((ox + i as f32 * step, oy + j as f32 * step), 0.32);
        }
    }
}

fn squares(g: &mut G, r: R, step: f32) {
    let (nx, ny) = ((r.w() / step) as usize, (r.h() / step) as usize);
    let (w, h) = (nx as f32 * step, ny as f32 * step);
    let (x, y) = (r.x0 + (r.w() - w) * 0.5, r.y0 + (r.h() - h) * 0.5);
    for i in 0..=nx {
        let x = x + i as f32 * step;
        rule(g, (x, y), (x, y + h), RULE);
    }
    for j in 0..=ny {
        let y = y + j as f32 * step;
        rule(g, (x, y), (x + w, y), RULE);
    }
}

/// A table with a tinted heading. `side` names the rows; without it the rows are about `step` high.
/// Returns the cells of the first column's rows, for extras.
fn table(g: &mut G, r: R, cols: &[(&str, f32)], step: f32, side: &[&str], hue: Hue) -> Vec<R> {
    let shares: Vec<f32> = cols.iter().map(|c| c.1).collect();
    let top = R {
        y1: r.y0 + 7.0,
        ..r
    };
    panel(g, top, 2.2, Some(Tone(hue, 16)), None);
    let col = r.across(&shares, 0.0);
    for (i, (c, (name, _))) in col.iter().zip(cols).enumerate() {
        let p = (c.x0 + 1.8, top.mid().1);
        say_in(
            g,
            p,
            name,
            2.7,
            c.w() - 2.8,
            Align::Left,
            Tone(hue, 90),
            true,
        );
        if i > 0 {
            rule(g, (c.x0, top.y1 + 1.0), (c.x0, r.y1), FAINT);
        }
    }
    let body = R { y0: top.y1, ..r };
    let rows = if side.is_empty() {
        rows_of(body, step)
    } else {
        body.down(&vec![1.0; side.len()], 0.0)
    };
    for (i, row) in rows.iter().enumerate() {
        rule(g, (row.x0, row.y1), (row.x1, row.y1), RULE);
        if let Some(s) = side.get(i) {
            let p = (col[0].x0 + 1.8, row.mid().1);
            say_in(g, p, s, 2.7, col[0].w() - 2.8, Align::Left, MUTED, true);
        }
    }
    rows.into_iter()
        .map(|row| R {
            x0: col[0].x0,
            x1: col[0].x1,
            ..row
        })
        .collect()
}

/// Circles in a row, with text inside when given.
fn bubbles(g: &mut G, r: R, n: usize, max: f32, hue: Hue, names: &[&str]) {
    for (i, c) in r.across(&vec![1.0; n], 0.0).into_iter().enumerate() {
        let rad = (c.w() * 0.42).min(r.h() * 0.5).min(max);
        ring(
            g,
            c.mid(),
            rad,
            Some(Tone(Hue::Paper, 100)),
            Some(Tone(hue, 55)),
        );
        if let Some(s) = names.get(i) {
            say_in(
                g,
                c.mid(),
                s,
                rad * 0.95,
                rad * 1.5,
                Align::Center,
                Tone(hue, 80),
                false,
            );
        }
    }
}

/// An hour per row, with a lighter half hour.
fn hours(g: &mut G, r: R, from: usize, to: usize) {
    for (i, row) in r.down(&vec![1.0; to - from + 1], 0.0).iter().enumerate() {
        let s = format!("{:02}", from + i);
        let size = 2.6_f32.min(row.h() * 0.42);
        rule(g, (row.x0 + 6.0, row.y0), (row.x1, row.y0), RULE);
        if row.h() > 6.0 {
            rule(g, (row.x0 + 6.0, row.mid().1), (row.x1, row.mid().1), FAINT);
        }
        say(
            g,
            (row.x0, row.y0 + size * 0.75),
            &s,
            size,
            Align::Left,
            MUTED,
            false,
        );
    }
}

/// An empty month: weekday names over six weeks.
fn month(g: &mut G, r: R, days: &[&str; 7], hue: Hue, small: bool) {
    let top = if small { 4.0 } else { 7.0 };
    let bar = R {
        y1: r.y0 + top,
        ..r
    };
    if !small {
        panel(g, bar, 2.2, Some(Tone(hue, 16)), None);
    }
    for (i, c) in bar.across(&[1.0; 7], 0.0).into_iter().enumerate() {
        let (s, size) = if small {
            (&days[i][..1], 1.9)
        } else {
            (days[i], 2.8)
        };
        say_in(
            g,
            c.mid(),
            s,
            size,
            c.w() * 0.9,
            Align::Center,
            Tone(hue, 88),
            true,
        );
    }
    let body = R {
        y0: bar.y1 + 1.0,
        ..r
    };
    panel(g, body, if small { 1.0 } else { 2.2 }, None, Some(RULE));
    for c in body.across(&[1.0; 7], 0.0).iter().skip(1) {
        rule(g, (c.x0, body.y0), (c.x0, body.y1), FAINT);
    }
    for c in body.down(&[1.0; 6], 0.0).iter().skip(1) {
        rule(g, (body.x0, c.y0), (body.x1, c.y0), RULE);
    }
}

/// Cards in columns, each with its own hue and lines.
fn board(g: &mut G, r: R, cols: usize, names: &[&str], hues: &[Hue], step: f32) -> Vec<R> {
    let rows = names.len().div_ceil(cols);
    r.cells(cols, rows, GAP)
        .into_iter()
        .zip(names)
        .enumerate()
        .map(|(i, (c, name))| {
            let inside = card(g, c, name, hues[i % hues.len()]);
            if step > 0.0 {
                lines(g, inside, step);
            }
            inside
        })
        .collect()
}

fn arrow(g: &mut G, a: (f32, f32), b: (f32, f32), tone: Tone) {
    rule(g, a, b, tone);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx.hypot(dy).max(0.01);
    let (ux, uy) = (dx / l * 2.2, dy / l * 2.2);
    rule(g, b, (b.0 - ux - uy * 0.6, b.1 - uy + ux * 0.6), tone);
    rule(g, b, (b.0 - ux + uy * 0.6, b.1 - uy - ux * 0.6), tone);
}

/// Points of a logarithmic scale over `decades`, as a share of the length, and whether they start one.
fn log_marks(decades: usize) -> Vec<(f32, bool)> {
    (0..decades)
        .flat_map(|d| {
            (1..10).map(move |k| {
                let at = (d as f32 + (k as f32).log10()) / decades as f32;
                (at, k == 1)
            })
        })
        .chain([(1.0, true)])
        .collect()
}

// ---- sheets --------------------------------------------------------------------------------------

/// `false` when `t` is not one of the sheets here.
pub fn build(t: T, g: &mut G) -> bool {
    let date = ("Date", 34.0);
    let wide = g.w > g.h;
    match t {
        // ---- writing ---------------------------------------------------------------------------
        T::LinedTitle => {
            let r = head(g, "", &[("Title", 100.0), date]);
            lines(g, r, 8.0);
        }
        T::CornellGrid | T::CornellDotted => {
            let r = head(g, "", &[("Topic", 90.0), date]);
            let v = r.down(&[4.4, 1.0], GAP);
            let c = v[0].across(&[1.0, 2.7], GAP);
            card(g, c[0], "Cues", Blue);
            if t == T::CornellGrid {
                squares(g, c[1], 5.0);
            } else {
                dots(g, c[1], 5.0);
            }
            let s = card(g, v[1], "Summary", Gray);
            lines(g, s, 8.0);
        }
        T::SideNotes => {
            let r = head(g, "", &[("Topic", 90.0), date]);
            let c = r.across(&[2.6, 1.0], GAP);
            lines(g, c[0], 7.5);
            card(g, c[1], "Remarks", Yellow);
        }
        T::OutlineNotes => {
            let r = head(g, "", &[("Topic", 90.0), date]);
            lines(g, r, 7.5);
            for (i, hue) in [Blue, Teal, Purple].into_iter().enumerate() {
                let x = r.x0 + 8.0 * (i + 1) as f32;
                rule(g, (x, r.y0), (x, r.y1), Tone(hue, 30));
            }
        }
        T::LinesAndGrid => {
            let r = head(g, "", &[("Topic", 90.0), date]);
            let c = r.across(&[1.0, 1.0], GAP * 1.5);
            lines(g, c[0], 7.5);
            squares(g, c[1], 5.0);
        }
        T::SlideNotes => {
            let r = head(g, "Slides and notes", &[("Lecture", 60.0), date]);
            for row in r.down(&[1.0; 3], GAP + 2.0) {
                let c = row.across(&[1.15, 1.0], GAP + 2.0);
                let h = (c[0].w() * 0.75).min(row.h());
                let slide = R {
                    y1: c[0].y0 + h,
                    x1: c[0].x0 + h / 0.75,
                    ..c[0]
                };
                panel(g, slide, 2.0, Some(Tone(Hue::Ink, 3)), Some(RULE));
                lines(g, c[1], 7.5);
            }
        }
        // ---- study -----------------------------------------------------------------------------
        T::ClassSchedule => {
            let r = head(g, "Class schedule", &[("Term", 50.0)]);
            let n = if r.h() > 180.0 { 11 } else { 9 };
            let names: Vec<String> = (1..=n).map(|i| i.to_string()).collect();
            let side: Vec<&str> = names.iter().map(String::as_str).collect();
            let cols = [
                ("", 0.55),
                ("Mon", 1.0),
                ("Tue", 1.0),
                ("Wed", 1.0),
                ("Thu", 1.0),
                ("Fri", 1.0),
            ];
            for (c, hue) in r.across(&cols.map(|c| c.1), 0.0)[1..].iter().zip(HUES) {
                let c = R {
                    y0: c.y0 + 7.0,
                    ..*c
                };
                panel(g, c, 0.0, Some(Tone(hue, 5)), None);
            }
            table(g, r, &cols, 0.0, &side, Blue);
        }
        T::AssignmentTracker => {
            let r = head(g, "Assignments", &[("Term", 50.0)]);
            let cols = [
                ("", 0.35),
                ("Assignment", 3.0),
                ("Subject", 1.6),
                ("Due", 1.0),
                ("Result", 1.0),
            ];
            for row in table(g, r, &cols, 8.5, &[], Purple) {
                tick_box(g, row.x0 + 0.6, row.mid().1);
            }
        }
        T::GradeTracker => {
            let r = head(g, "Grades", &[("Subject", 50.0), ("Goal", 24.0)]);
            let v = r.down(&[2.2, 1.0], GAP);
            table(
                g,
                v[0],
                &[
                    ("Test or paper", 2.6),
                    ("Date", 1.0),
                    ("Weight", 0.9),
                    ("Points", 0.9),
                    ("Grade", 0.9),
                ],
                8.0,
                &[],
                Green,
            );
            let c = card(g, v[1], "How it is going", Gray);
            squares(g, c, 5.0);
        }
        T::SemesterOverview => {
            let r = head(g, "Term at a glance", &[("Term", 50.0)]);
            let weeks: Vec<String> = (1..=18).map(|i| format!("Week {i}")).collect();
            let side: Vec<&str> = weeks.iter().map(String::as_str).collect();
            table(
                g,
                r,
                &[("", 0.8), ("Topics", 2.6), ("Hand in", 1.4), ("Exams", 1.2)],
                0.0,
                &side,
                Indigo,
            );
        }
        T::VocabularyList => {
            let r = head(g, "Vocabulary", &[("Unit", 50.0), date]);
            table(
                g,
                r,
                &[("Word", 1.2), ("Meaning", 1.6), ("Example", 2.2), ("", 0.4)],
                8.5,
                &[],
                Teal,
            );
        }
        T::LabReport => {
            let r = head(g, "Lab report", &[("Experiment", 60.0), date]);
            let v = r.down(&[0.7, 1.1, 1.5, 0.9], GAP);
            let top = v[0].across(&[1.0, 1.0], GAP);
            for (c, n) in top.into_iter().zip(["Question", "Hypothesis"]) {
                let c = card(g, c, n, Blue);
                lines(g, c, 7.5);
            }
            let mid = v[1].across(&[1.0, 1.7], GAP);
            let c = card(g, mid[0], "Materials", Teal);
            lines(g, c, 7.5);
            let c = card(g, mid[1], "Method", Teal);
            lines(g, c, 7.5);
            let c = card(g, v[2], "Measurements and sketch", Gray);
            squares(g, c, 5.0);
            let c = card(g, v[3], "Conclusion", Green);
            lines(g, c, 7.5);
        }
        T::EssayPlanner => {
            let r = head(g, "Essay planner", &[("Title", 60.0), ("Due", 26.0)]);
            let v = r.down(&[0.7, 1.0, 1.0, 1.0, 0.7], GAP);
            let c = card(g, v[0], "Introduction and claim", Purple);
            lines(g, c, 7.5);
            for i in 0..3 {
                let c = card(g, v[i + 1], &format!("Argument {}", i + 1), HUES[i]);
                let k = c.across(&[1.0, 1.0], GAP);
                for (k, n) in k.into_iter().zip(["Point", "Evidence and source"]) {
                    say_in(
                        g,
                        (k.x0, k.y0 + 1.6),
                        n,
                        2.4,
                        k.w(),
                        Align::Left,
                        MUTED,
                        false,
                    );
                    lines(
                        g,
                        R {
                            y0: k.y0 + 3.0,
                            ..k
                        },
                        7.5,
                    );
                }
            }
            let c = card(g, v[4], "Conclusion", Gray);
            lines(g, c, 7.5);
        }
        T::ProblemSet => {
            let r = head(g, "Problem set", &[("Topic", 50.0), date]);
            for (i, c) in r.down(&[1.0; 4], GAP).into_iter().enumerate() {
                let c = card(g, c, &format!("Problem {}", i + 1), Blue);
                let k = c.across(&[3.4, 1.0], GAP);
                squares(g, k[0], 5.0);
                panel(g, k[1], 2.0, Some(Tone(Hue::Paper, 100)), Some(RULE));
                say_in(
                    g,
                    (k[1].x0 + 2.0, k[1].y0 + 3.4),
                    "Answer",
                    2.4,
                    k[1].w() - 4.0,
                    Align::Left,
                    MUTED,
                    false,
                );
            }
        }
        T::MistakeLog => {
            let r = head(g, "Mistakes to learn from", &[("Subject", 46.0)]);
            for c in r.down(&[1.0; 3], GAP) {
                let k = c.across(&[1.0, 1.0], 0.0);
                panel(g, c, 2.6, None, Some(RULE));
                let left = card(g, k[0], "Question and my answer", Red);
                lines(g, left, 7.5);
                let right = card(g, k[1], "Right answer and why", Green);
                lines(g, right, 7.5);
            }
        }
        T::KwlChart => {
            let r = head(g, "Know, wonder, learned", &[("Topic", 50.0)]);
            board(
                g,
                r,
                3,
                &["What I know", "What I want to know", "What I learned"],
                &[Blue, Orange, Green],
                8.0,
            );
        }
        T::FrayerModel => {
            let r = head(g, "Word map", &[date]);
            around(
                g,
                r,
                ["Definition", "Characteristics", "Examples", "Not examples"],
                [Blue, Purple, Green, Red],
            );
            let c = r.mid();
            let (rx, ry) = (r.w() * 0.15, 11.0_f32.min(r.h() * 0.08));
            let oval = R {
                x0: c.0 - rx,
                y0: c.1 - ry,
                x1: c.0 + rx,
                y1: c.1 + ry,
            };
            panel(g, oval, ry, Some(Tone(Hue::Paper, 100)), Some(EDGE));
            say_in(
                g,
                (c.0, oval.y0 + 3.6),
                "Word",
                2.6,
                rx,
                Align::Center,
                MUTED,
                false,
            );
        }
        T::FormulaSheet => {
            let r = head(g, "Formulas", &[("Subject", 50.0)]);
            for (i, c) in r.cells(2, 5, GAP).into_iter().enumerate() {
                let c = card(g, c, "Name", HUES[i / 2 % 5]);
                let k = c.down(&[1.6, 1.0], 2.0);
                panel(g, k[0], 1.8, Some(Tone(Hue::Paper, 100)), None);
                lines(g, k[1], 6.5);
            }
        }
        T::BookNotes => {
            let r = head(g, "Book notes", &[("Title", 56.0), ("Author", 40.0)]);
            let v = r.down(&[1.0, 1.6, 1.0], GAP);
            let a = v[0].across(&[1.0, 1.0], GAP);
            let c = card(g, a[0], "In three sentences", Purple);
            numbers(g, c, 3, Purple);
            let c = card(g, a[1], "People and places", Teal);
            lines(g, c, 7.5);
            let c = card(g, v[1], "Notes, with page number", Gray);
            for row in rows_of(c, 8.0) {
                rule(
                    g,
                    (row.x0, row.y1),
                    (row.x0 + 9.0, row.y1),
                    Tone(Purple, 40),
                );
                rule(g, (row.x0 + 12.0, row.y1), (row.x1, row.y1), RULE);
            }
            let c = card(g, v[2], "Lines worth keeping", Yellow);
            lines(g, c, 8.0);
        }
        T::TenMinutePlanner => {
            let r = head(g, "10-minute planner", &[date]);
            let k = r.across(&[1.0, 1.0], GAP);
            let l = k[0].down(&[0.55, 1.5, 0.55, 0.9], GAP);
            card(g, l[0], "Goal of the day", Pink);
            let c = card(g, l[1], "Tasks", Gray);
            checks(g, c, 7.5);
            let c = card(g, l[2], "Total time", Blue);
            say(
                g,
                (c.x0 + c.w() * 0.36, c.mid().1),
                "h",
                3.4,
                Align::Center,
                MUTED,
                false,
            );
            say(
                g,
                (c.x0 + c.w() * 0.86, c.mid().1),
                "min",
                3.4,
                Align::Center,
                MUTED,
                false,
            );
            let c = card(g, l[3], "Note to myself", Yellow);
            lines(g, c, 7.5);
            let c = card(g, k[1], "Time", Gray);
            for (i, row) in c.down(&[1.0; 20], 0.0).iter().enumerate() {
                let hour = (6 + i) % 24;
                let s = format!("{hour:02}");
                let size = 2.5_f32.min(row.h() * 0.5);
                say(
                    g,
                    (row.x0, row.mid().1),
                    &s,
                    size,
                    Align::Left,
                    MUTED,
                    false,
                );
                let slots = R {
                    x0: row.x0 + 6.0,
                    ..*row
                };
                for s in slots.across(&[1.0; 6], 0.0) {
                    panel(g, s, 0.0, Some(Tone(Hue::Paper, 100)), Some(RULE));
                }
            }
        }
        T::PomodoroPlanner => {
            let r = head(g, "Focus rounds", &[date]);
            let v = r.down(&[2.6, 1.0], GAP);
            let cols = [("Task", 3.0), ("Rounds of 25 minutes", 2.4), ("Done", 0.6)];
            let rows = table(g, v[0], &cols, 11.0, &[], Red);
            for row in rows {
                let all = R { x1: v[0].x1, ..row }.across(&cols.map(|c| c.1), 0.0);
                bubbles(g, all[1].inset(1.0), 6, 2.8, Red, &[]);
                tick_box(g, all[2].mid().0 - 1.8, row.mid().1);
            }
            let k = v[1].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "What pulled me away", Orange);
            lines(g, c, 7.5);
            let c = card(g, k[1], "Next time", Green);
            lines(g, c, 7.5);
        }
        T::StudyPlanner => {
            let r = head(g, "Study planner", &[("Week of", 40.0)]);
            let v = r.down(&[2.2, 1.0], GAP);
            for row in table(
                g,
                v[0],
                &[
                    ("", 0.35),
                    ("Subject", 1.5),
                    ("Topic or task", 3.0),
                    ("Due", 1.0),
                    ("Time", 0.8),
                ],
                8.5,
                &[],
                Indigo,
            ) {
                tick_box(g, row.x0 + 0.6, row.mid().1);
            }
            let k = v[1].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "Difficult, look at again", Orange);
            lines(g, c, 7.5);
            let c = card(g, k[1], "Questions to ask", Teal);
            lines(g, c, 7.5);
        }
        T::ExamPrep => {
            let r = head(g, "Exam prep", &[("Exam", 44.0), date]);
            let v = r.down(&[1.5, 1.0], GAP);
            let k = v[0].across(&[1.6, 1.0], GAP);
            let c = card(g, k[0], "Topics", Blue);
            for row in rows_of(c, 8.5) {
                rule(g, (row.x0, row.y1), (row.x1 - 22.0, row.y1), RULE);
                let rate = R {
                    x0: row.x1 - 20.0,
                    ..row
                };
                bubbles(g, rate.inset(1.4), 4, 1.9, Blue, &["1", "2", "3", "4"]);
            }
            let s = k[1].down(&[1.0, 1.0], GAP);
            let c = card(g, s[0], "Bring along", Gray);
            checks(g, c, 7.5);
            let c = card(g, s[1], "Weak spots", Red);
            lines(g, c, 7.5);
            table(
                g,
                v[1],
                &[("Day", 0.8), ("Revise", 2.4), ("Practise", 2.4)],
                0.0,
                &DAYS,
                Purple,
            );
        }
        T::DissertationPlanner => {
            let r = head(g, "Thesis milestones", &[("Hand in", 40.0)]);
            let v = r.down(&[1.8, 1.0], GAP);
            table(
                g,
                v[0],
                &[
                    ("Chapter or task", 2.8),
                    ("Start", 1.0),
                    ("Finish", 1.0),
                    ("Status", 1.0),
                ],
                9.0,
                &[],
                Purple,
            );
            let c = card(g, v[1], "Words per week", Blue);
            squares(g, c, 5.0);
        }
        T::FlashcardGrid => {
            let m = (g.w.min(g.h) * 0.05).clamp(5.0, 12.0);
            let page = R {
                x0: 0.0,
                y0: 0.0,
                x1: g.w,
                y1: g.h,
            }
            .inset(m);
            let (cols, rows) = if wide { (3, 3) } else { (2, 5) };
            for c in page.cells(cols, rows, GAP) {
                panel(g, c, 2.8, None, Some(RULE));
                let k = c.down(&[1.0, 1.4], 0.0);
                let q = card(g, k[0], "Question", Blue);
                let a = R {
                    y0: k[1].y0 + 7.0,
                    x0: q.x0,
                    x1: q.x1,
                    y1: k[1].y1 - 3.0,
                };
                say(
                    g,
                    (q.x0, k[1].y0 + 4.4),
                    "Answer",
                    2.8,
                    Align::Left,
                    Tone(Green, 88),
                    true,
                );
                lines(g, a, 7.0);
            }
        }
        // ---- planners --------------------------------------------------------------------------
        T::DailyPlanner | T::DailyTimeBlock => {
            let r = head(
                g,
                if t == T::DailyPlanner {
                    "Daily planner"
                } else {
                    "Time blocks"
                },
                &[date],
            );
            let k = r.across(
                if t == T::DailyPlanner {
                    &[1.1, 1.0]
                } else {
                    &[2.0, 1.0]
                },
                GAP,
            );
            let c = card(g, k[0], "Schedule", Blue);
            let c = R {
                y0: c.y0 + 1.0,
                ..c
            };
            hours(g, c, 6, if c.h() > 150.0 { 22 } else { 20 });
            let l = k[1].down(&[0.8, 1.6, 1.0], GAP);
            let c = card(g, l[0], "Top three", Orange);
            numbers(g, c, 3, Orange);
            let c = card(g, l[1], "To do", Gray);
            checks(g, c, 7.5);
            let c = card(g, l[2], "Notes", Gray);
            dots(g, c, 5.0);
        }
        T::DailyActionItems => {
            let r = head(g, "Today", &[date]);
            let v = r.down(&[0.75, 2.4, 0.8], GAP);
            let c = card(g, v[0], "Three things that matter", Orange);
            numbers(g, c, 3, Orange);
            let k = v[1].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "Tasks", Blue);
            checks(g, c, 8.0);
            let s = k[1].down(&[1.0, 1.0], GAP);
            let c = card(g, s[0], "Calls and messages", Teal);
            checks(g, c, 8.0);
            let c = card(g, s[1], "Waiting for", Purple);
            checks(g, c, 8.0);
            let c = card(g, v[2], "Notes", Gray);
            lines(g, c, 8.0);
        }
        T::AdhdFocus => {
            let r = head(g, "Focus day", &[date]);
            let v = r.down(&[1.0, 1.3, 0.55], GAP);
            let k = v[0].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "Everything on my mind", Yellow);
            dots(g, c, 5.0);
            let c = card(g, k[1], "Only these three", Pink);
            numbers(g, c, 3, Pink);
            let k = v[1].across(&[1.3, 1.0], GAP);
            let c = card(g, k[0], "One block at a time", Blue);
            for row in c.down(&[1.0; 5], 1.6) {
                panel(g, row, 1.8, Some(Tone(Hue::Paper, 100)), None);
                let y = row.mid().1;
                say_in(
                    g,
                    (row.x0 + 2.0, y),
                    "from            to",
                    2.5,
                    24.0,
                    Align::Left,
                    MUTED,
                    false,
                );
                tick_box(g, row.x1 - 6.0, y);
            }
            let s = k[1].down(&[1.0, 1.0, 1.0], GAP);
            for (c, (name, hue)) in s.into_iter().zip([
                ("Water", Teal),
                ("Breaks and moving", Green),
                ("Medication", Purple),
            ]) {
                let c = card(g, c, name, hue);
                bubbles(g, c, 6, 3.6, hue, &[]);
            }
            let c = card(g, v[2], "What went well", Green);
            lines(g, c, 7.5);
        }
        T::WeeklyPlannerMon | T::WeeklyPlannerSun => {
            let days = if t == T::WeeklyPlannerMon {
                &FULL_DAYS
            } else {
                &FULL_DAYS_SUN
            };
            let r = head(g, "Weekly planner", &[("Week of", 44.0)]);
            let cells = r.cells(if wide { 4 } else { 2 }, if wide { 2 } else { 4 }, GAP);
            for (i, c) in cells.into_iter().enumerate() {
                let (name, hue) = days.get(i).map_or(("Goals and notes", Yellow), |d| {
                    (*d, if d.starts_with('S') { Teal } else { Blue })
                });
                let c = card(g, c, name, hue);
                lines(g, c, 7.5);
            }
        }
        T::WeeklyPlanner => {
            let r = head(g, "Week", &[("Week of", 44.0)]);
            for (row, d) in r.down(&[1.0; 7], 2.4).into_iter().zip(FULL_DAYS) {
                let hue = if d.starts_with('S') { Teal } else { Blue };
                panel(g, row, 2.6, Some(Tone(hue, 6)), None);
                let k = row.inset(2.6).across(&[0.9, 3.4, 1.6], GAP);
                say_in(
                    g,
                    (k[0].x0 + 0.6, k[0].y0 + 2.4),
                    d,
                    3.0,
                    k[0].w(),
                    Align::Left,
                    Tone(hue, 88),
                    true,
                );
                lines(g, k[1], 7.5);
                checks(g, k[2], 7.5);
            }
        }
        T::WeeklyColumns => {
            let r = head(g, "Week in columns", &[("Week of", 44.0)]);
            let v = r.down(&[4.4, 1.0], GAP);
            let gap = 2.4;
            for (c, d) in v[0].across(&[1.0; 7], gap).into_iter().zip(DAYS) {
                let hue = if d.starts_with('S') { Teal } else { Blue };
                let c = card(g, c, d, hue);
                let k = c.down(&[1.6, 1.0], 3.0);
                lines(g, k[0], 7.5);
                checks(g, k[1], 7.5);
            }
            let c = card(g, v[1], "Notes", Gray);
            lines(g, c, 7.5);
        }
        T::WeeklyHours => {
            let r = head(g, "Weekly schedule", &[("Week of", 44.0)]);
            let mut cols = vec![("", 0.6)];
            cols.extend(DAYS.map(|d| (d, 1.0)));
            let names: Vec<String> = (6..=22).map(|h| format!("{h:02}:00")).collect();
            let side: Vec<&str> = names.iter().map(String::as_str).collect();
            let c = r.across(&cols.iter().map(|c| c.1).collect::<Vec<_>>(), 0.0);
            let weekend = R {
                x0: c[6].x0,
                y0: r.y0 + 7.0,
                ..r
            };
            panel(g, weekend, 0.0, Some(Tone(Teal, 6)), None);
            table(g, r, &cols, 0.0, &side, Blue);
        }
        T::MonthlyCalendar | T::MonthlyPlannerSun => {
            let r = head(g, "Month", &[("", 44.0)]);
            let days = if t == T::MonthlyCalendar {
                &DAYS
            } else {
                &DAYS_SUN
            };
            if t == T::MonthlyCalendar {
                month(g, r, days, Blue, false);
            } else {
                let v = r.down(&[4.6, 1.0], GAP);
                month(g, v[0], days, Blue, false);
                let c = card(g, v[1], "Notes", Gray);
                lines(g, c, 7.5);
            }
        }
        T::AllInOnePlanner => {
            let r = head(g, "Everything on one page", &[("Month", 40.0)]);
            let v = r.down(&[1.2, 1.3], GAP);
            month(g, v[0], &DAYS, Purple, false);
            let k = v[1].across(&[1.0, 1.0, 1.0], GAP);
            let c = card(g, k[0], "This week", Blue);
            for (row, d) in c.down(&[1.0; 7], 0.0).into_iter().zip(DAYS) {
                say(g, (row.x0, row.mid().1), d, 2.4, Align::Left, MUTED, false);
                rule(g, (row.x0 + 8.0, row.y1), (row.x1, row.y1), RULE);
            }
            let c = card(g, k[1], "To do", Orange);
            checks(g, c, 7.5);
            let c = card(g, k[2], "Notes", Gray);
            dots(g, c, 5.0);
        }
        T::YearOverview => {
            let r = head(g, "Year at a glance", &[("Year", 30.0)]);
            let (cols, rows) = if wide { (4, 3) } else { (3, 4) };
            for (i, c) in r.cells(cols, rows, GAP).into_iter().enumerate() {
                let hue = [Blue, Green, Orange, Purple][i / 3];
                let c = card(g, c, MONTHS[i], hue);
                month(g, c, &DAYS, hue, true);
            }
        }
        T::QuarterPlanner => {
            let r = head(g, "Quarter planner", &[("Quarter", 30.0)]);
            let v = r.down(&[0.8, 2.2, 1.0], GAP);
            let c = card(g, v[0], "What this quarter is for", Purple);
            numbers(g, c, 3, Purple);
            for (i, c) in v[1].across(&[1.0; 3], GAP).into_iter().enumerate() {
                let hue = HUES[i];
                let c = card(g, c, &format!("Month {}", i + 1), hue);
                let k = c.down(&[1.0, 1.4], 3.0);
                month(g, k[0], &DAYS, hue, true);
                checks(g, k[1], 7.5);
            }
            let c = card(g, v[2], "Looking back", Gray);
            lines(g, c, 7.5);
        }
        T::FutureLog => {
            let r = head(g, "Future log", &[("Year", 30.0)]);
            for (i, c) in r.cells(2, 6, GAP).into_iter().enumerate() {
                let c = card(g, c, MONTHS[i], [Blue, Green, Orange, Purple][i / 3]);
                lines(g, c, 7.0);
            }
        }
        T::MonthlyLog => {
            let r = head(g, "Monthly log", &[("Month", 40.0)]);
            let k = r.across(&[1.2, 1.0], GAP);
            let c = card(g, k[0], "Days", Blue);
            for (i, row) in c.down(&[1.0; 31], 0.0).into_iter().enumerate() {
                let size = 2.5_f32.min(row.h() * 0.6);
                let p = (row.x0 + 3.0, row.mid().1);
                say(g, p, &(i + 1).to_string(), size, Align::Right, MUTED, false);
                rule(g, (row.x0 + 5.0, row.y1), (row.x1, row.y1), RULE);
            }
            let s = k[1].down(&[1.6, 1.0, 1.0], GAP);
            let c = card(g, s[0], "Tasks", Orange);
            checks(g, c, 7.5);
            let c = card(g, s[1], "Move to next month", Purple);
            checks(g, c, 7.5);
            let c = card(g, s[2], "Notes", Gray);
            dots(g, c, 5.0);
        }
        T::WeeklyReview => {
            let r = head(g, "Weekly review", &[("Week of", 44.0)]);
            board(
                g,
                r,
                2,
                &[
                    "Went well",
                    "Was hard",
                    "What I learned",
                    "Still open",
                    "Next week",
                    "Something to look forward to",
                ],
                &[Green, Red, Blue, Orange, Purple, Yellow],
                8.0,
            );
        }
        T::BrainDump => {
            let r = head(g, "Brain dump", &[date]);
            let v = r.down(&[1.7, 1.0], GAP);
            let c = card(g, v[0], "Get it out of your head", Yellow);
            dots(g, c, 5.0);
            for (c, (n, h)) in v[1].across(&[1.0; 3], GAP).into_iter().zip([
                ("Do now", Red),
                ("Do later", Blue),
                ("Let go", Gray),
            ]) {
                let c = card(g, c, n, h);
                checks(g, c, 7.5);
            }
        }
        T::TodoPriority => {
            let r = head(g, "To-do by priority", &[date]);
            let v = r.down(&[1.0, 1.2, 1.4], GAP);
            for (c, (n, h)) in
                v.into_iter()
                    .zip([("Must", Red), ("Should", Orange), ("Could", Green)])
            {
                let c = card(g, c, n, h);
                checks(g, c, 8.0);
            }
        }
        T::Todos => {
            let r = head(g, "To-do", &[date]);
            let c = card(g, r, "", Gray);
            checks(g, c, 8.5);
        }
        // ---- home and money --------------------------------------------------------------------
        T::MealPlanner => {
            let r = head(g, "Meal planner", &[("Week of", 44.0)]);
            let v = r.down(&[3.2, 1.0], GAP);
            table(
                g,
                v[0],
                &[
                    ("", 0.7),
                    ("Breakfast", 1.3),
                    ("Lunch", 1.3),
                    ("Dinner", 1.3),
                    ("Snacks", 1.0),
                ],
                0.0,
                &DAYS,
                Green,
            );
            let c = card(g, v[1], "To buy", Orange);
            for k in c.across(&[1.0; 3], GAP) {
                checks(g, k, 7.5);
            }
        }
        T::GroceryList => {
            let r = head(g, "Shopping list", &[date]);
            let names = [
                "Fruit and vegetables",
                "Dairy and eggs",
                "Bread",
                "Meat and fish",
                "Pantry",
                "Frozen",
                "Drinks",
                "Household",
            ];
            for (c, (n, h)) in r
                .cells(2, 4, GAP)
                .into_iter()
                .zip(names.into_iter().zip(HUES))
            {
                let c = card(g, c, n, h);
                checks(g, c, 7.5);
            }
        }
        T::RecipeCard => {
            let r = head(g, "Recipe", &[("Name", 70.0)]);
            let v = r.down(&[0.3, 2.0, 0.6], GAP);
            for (c, n) in v[0]
                .across(&[1.0; 4], GAP)
                .into_iter()
                .zip(["Serves", "Prep", "Cooking", "Oven"])
            {
                card(g, c, n, Orange);
            }
            let k = v[1].across(&[1.0, 1.7], GAP);
            let c = card(g, k[0], "Ingredients", Green);
            checks(g, c, 7.5);
            let c = card(g, k[1], "Steps", Gray);
            numbers(g, c, 8, Orange);
            let c = card(g, v[2], "Notes for next time", Yellow);
            lines(g, c, 7.5);
        }
        T::BakingLog => {
            let r = head(g, "Baking log", &[("Name", 50.0), date]);
            let v = r.down(&[1.4, 0.5, 0.9], GAP);
            let k = v[0].across(&[1.0, 1.0], GAP);
            table(
                g,
                k[0],
                &[("Ingredient", 2.0), ("Weight", 1.0), ("%", 0.6)],
                8.0,
                &[],
                Orange,
            );
            table(
                g,
                k[1],
                &[("Step", 2.0), ("Start", 1.0), ("End", 1.0)],
                8.0,
                &[],
                Teal,
            );
            for (c, n) in v[1].across(&[1.0; 4], GAP).into_iter().zip([
                "Room temperature",
                "Oven",
                "Baked for",
                "Weight after",
            ]) {
                card(g, c, n, Gray);
            }
            let k = v[2].across(&[1.4, 1.0], GAP);
            let c = card(g, k[0], "How it turned out", Yellow);
            lines(g, c, 7.5);
            card(g, k[1], "Picture", Gray);
        }
        T::BudgetPlanner => {
            let r = head(g, "Monthly budget", &[("Month", 40.0)]);
            let v = r.down(&[1.0, 1.7, 0.35], GAP);
            let k = v[0].across(&[1.0, 1.0], GAP);
            table(
                g,
                k[0],
                &[("Income", 2.0), ("Planned", 1.0), ("Actual", 1.0)],
                8.0,
                &[],
                Green,
            );
            table(
                g,
                k[1],
                &[("Savings", 2.0), ("Goal", 1.0), ("Saved", 1.0)],
                8.0,
                &[],
                Blue,
            );
            table(
                g,
                v[1],
                &[
                    ("Spending", 2.4),
                    ("Planned", 1.0),
                    ("Actual", 1.0),
                    ("Left", 1.0),
                ],
                8.0,
                &[],
                Orange,
            );
            for (c, (n, h)) in v[2].across(&[1.0; 3], GAP).into_iter().zip([
                ("In", Green),
                ("Out", Orange),
                ("Left over", Purple),
            ]) {
                card(g, c, n, h);
            }
        }
        T::ExpenseTracker => {
            let r = head(g, "Expenses", &[("Month", 40.0)]);
            let v = r.down(&[7.0, 1.0], GAP);
            table(
                g,
                v[0],
                &[
                    ("Date", 0.9),
                    ("What", 2.6),
                    ("Category", 1.3),
                    ("Paid with", 1.1),
                    ("Amount", 1.0),
                ],
                8.0,
                &[],
                Orange,
            );
            card(g, v[1], "Total", Green);
        }
        T::BillTracker => {
            let r = head(g, "Bills", &[("Year", 30.0)]);
            let mut cols = vec![("Bill", 3.4), ("Day", 0.9), ("Amount", 1.4)];
            cols.extend(MONTHS.map(|m| (&m[..1], 0.6)));
            let shares: Vec<f32> = cols.iter().map(|c| c.1).collect();
            for row in table(g, r, &cols, 9.0, &[], Purple) {
                let all = R { x1: r.x1, ..row }.across(&shares, 0.0);
                for c in &all[3..] {
                    let rad = (c.w() * 0.3).min(1.8);
                    ring(g, c.mid(), rad, None, Some(EDGE));
                }
            }
        }
        T::SubscriptionTracker => {
            let r = head(g, "Subscriptions", &[("Year", 30.0)]);
            for row in table(
                g,
                r,
                &[
                    ("", 0.35),
                    ("Name", 2.4),
                    ("Price", 1.0),
                    ("How often", 1.1),
                    ("Renews", 1.1),
                    ("Keep it?", 1.0),
                ],
                8.5,
                &[],
                Pink,
            ) {
                tick_box(g, row.x0 + 0.6, row.mid().1);
            }
        }
        T::SavingsTracker => {
            let r = head(g, "Savings goal", &[("Saving for", 60.0), ("Goal", 26.0)]);
            let v = r.down(&[3.0, 1.0], GAP);
            let c = card(g, v[0], "Colour one circle each time", Green);
            let across = if wide { 14 } else { 10 };
            for row in c.down(&vec![1.0; if wide { 7 } else { 10 }], 0.0) {
                bubbles(g, row.inset(0.8), across, 7.0, Green, &[]);
            }
            table(
                g,
                v[1],
                &[("Date", 1.0), ("Amount", 1.2), ("Total so far", 1.4)],
                8.0,
                &[],
                Blue,
            );
        }
        T::DebtPayoff => {
            let r = head(g, "Paying off debt", &[("Free by", 40.0)]);
            for (i, c) in r.down(&[1.0; 4], GAP).into_iter().enumerate() {
                let hue = HUES[i];
                let c = card(g, c, "Owed to", hue);
                let k = c.down(&[1.0, 0.5, 1.2], 2.0);
                for (f, n) in k[0].across(&[1.0; 4], GAP).into_iter().zip([
                    "Total",
                    "Interest",
                    "Each month",
                    "Paid off on",
                ]) {
                    say_in(
                        g,
                        (f.x0, f.y0 + 1.4),
                        n,
                        2.4,
                        f.w(),
                        Align::Left,
                        MUTED,
                        false,
                    );
                    rule(g, (f.x0, f.y1), (f.x1, f.y1), RULE);
                }
                let bar = k[1].inset(0.4);
                panel(
                    g,
                    bar,
                    2.0,
                    Some(Tone(Hue::Paper, 100)),
                    Some(Tone(hue, 45)),
                );
                for s in bar.across(&[1.0; 10], 0.0).iter().skip(1) {
                    rule(g, (s.x0, bar.y0), (s.x0, bar.y1), Tone(hue, 25));
                }
                lines(g, k[2], 7.5);
            }
        }
        T::PackingList => {
            let r = head(g, "Packing list", &[("Trip", 50.0), date]);
            let names = [
                "Documents and money",
                "Clothes",
                "Wash bag",
                "Electronics",
                "Health",
                "For the way",
                "Before I leave",
                "Last minute",
            ];
            for (c, (n, h)) in r
                .cells(2, 4, GAP)
                .into_iter()
                .zip(names.into_iter().zip(HUES))
            {
                let c = card(g, c, n, h);
                checks(g, c, 7.5);
            }
        }
        T::CleaningPlanner => {
            let r = head(g, "Cleaning plan", &[("Month", 40.0)]);
            let v = r.down(&[1.0, 1.5], GAP);
            let c = card(g, v[0], "Every day", Teal);
            for row in rows_of(c, 8.0) {
                let k = row.across(&[1.5, 1.0], GAP);
                rule(g, (k[0].x0, row.y1), (k[0].x1, row.y1), RULE);
                bubbles(
                    g,
                    k[1].inset(0.8),
                    7,
                    2.6,
                    Teal,
                    &["M", "T", "W", "T", "F", "S", "S"],
                );
            }
            for (c, (n, h)) in v[1].cells(2, 2, GAP).into_iter().zip([
                ("Every week", Blue),
                ("Every month", Purple),
                ("Every season", Orange),
                ("Once a year", Green),
            ]) {
                let c = card(g, c, n, h);
                checks(g, c, 7.5);
            }
        }
        T::EventPlanner => {
            let r = head(g, "Event planner", &[("Event", 46.0), date]);
            let v = r.down(&[1.0, 1.2, 0.9], GAP);
            let k = v[0].across(&[1.3, 1.0], GAP);
            table(
                g,
                k[0],
                &[("Guest", 2.4), ("Coming", 1.0), ("Food", 1.2)],
                7.5,
                &[],
                Pink,
            );
            let c = card(g, k[1], "Running order", Blue);
            for row in rows_of(c, 7.5) {
                rule(g, (row.x0, row.y1), (row.x0 + 10.0, row.y1), Tone(Blue, 40));
                rule(g, (row.x0 + 13.0, row.y1), (row.x1, row.y1), RULE);
            }
            let k = v[1].across(&[1.0; 3], GAP);
            for (c, (n, h)) in k.into_iter().zip([
                ("To do", Orange),
                ("Food and drinks", Green),
                ("Decoration", Purple),
            ]) {
                let c = card(g, c, n, h);
                checks(g, c, 7.5);
            }
            table(
                g,
                v[2],
                &[("Cost", 2.4), ("Planned", 1.0), ("Paid", 1.0)],
                7.5,
                &[],
                Teal,
            );
        }
        T::TravelItinerary => {
            let r = head(g, "Trip plan", &[("Where", 46.0), ("From, to", 40.0)]);
            let v = r.down(&[0.7, 2.6, 0.7], GAP);
            for (c, (n, h)) in v[0].across(&[1.0; 3], GAP).into_iter().zip([
                ("Getting there", Blue),
                ("Staying at", Purple),
                ("Getting back", Teal),
            ]) {
                let c = card(g, c, n, h);
                lines(g, c, 7.5);
            }
            let names = [
                "Day 1", "Day 2", "Day 3", "Day 4", "Day 5", "Day 6", "Day 7",
            ];
            table(
                g,
                v[1],
                &[
                    ("", 0.7),
                    ("Morning", 1.4),
                    ("Afternoon", 1.4),
                    ("Evening", 1.4),
                    ("Booked", 0.9),
                ],
                0.0,
                &names,
                Orange,
            );
            let k = v[2].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "Must see", Yellow);
            checks(g, c, 7.5);
            let c = card(g, k[1], "Numbers and addresses", Gray);
            lines(g, c, 7.5);
        }
        T::Ledger => {
            let r = head(g, "Ledger", &[("Account", 46.0), ("Page", 20.0)]);
            table(
                g,
                r,
                &[
                    ("Date", 0.9),
                    ("Description", 2.8),
                    ("Debit", 1.1),
                    ("Credit", 1.1),
                    ("Balance", 1.2),
                ],
                7.0,
                &[],
                Green,
            );
        }
        // ---- trackers and journals -------------------------------------------------------------
        T::HabitTracker => {
            let r = head(g, "Habits", &[("Month", 40.0)]);
            let side_w = (r.w() * 0.24).max(26.0);
            let top = 6.0;
            let days = R {
                x0: r.x0 + side_w,
                ..r
            }
            .across(&[1.0; 31], 0.0);
            for (i, d) in days.iter().enumerate() {
                let p = (d.mid().0, r.y0 + 2.4);
                say_in(
                    g,
                    p,
                    &(i + 1).to_string(),
                    2.2,
                    d.w() * 0.9,
                    Align::Center,
                    MUTED,
                    false,
                );
            }
            let body = R {
                y0: r.y0 + top,
                ..r
            };
            let n = (body.h() / 11.0).floor().clamp(8.0, 20.0) as usize;
            for (i, row) in body.down(&vec![1.0; n], 1.4).into_iter().enumerate() {
                let hue = HUES[i % 8];
                panel(g, row, 2.2, Some(Tone(hue, 7)), None);
                rule(
                    g,
                    (row.x0 + 2.5, row.y1 - 2.0),
                    (r.x0 + side_w - 3.0, row.y1 - 2.0),
                    RULE,
                );
                for d in &days {
                    let rad = (d.w() * 0.36).min(row.h() * 0.36);
                    let c = (d.mid().0 - 0.4, row.mid().1);
                    ring(g, c, rad, Some(Tone(Hue::Paper, 100)), Some(Tone(hue, 45)));
                }
            }
        }
        T::YearInPixels => {
            let r = head(g, "Year in pixels", &[("Year", 30.0)]);
            let k = r.across(&[3.0, 1.0], GAP);
            let cols = k[0].across(
                &[
                    0.7, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
                ],
                0.0,
            );
            let rows = k[0].down(&[1.0; 32], 0.0);
            for (m, c) in cols[1..].iter().enumerate() {
                say_in(
                    g,
                    (c.mid().0, rows[0].mid().1),
                    &MONTHS[m][..1],
                    2.6,
                    c.w(),
                    Align::Center,
                    MUTED,
                    true,
                );
                let len = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m];
                for row in &rows[1..=len] {
                    let cell = R {
                        y0: row.y0,
                        y1: row.y1,
                        ..*c
                    }
                    .inset(0.4);
                    panel(g, cell, 0.9, Some(Tone(Hue::Ink, 3)), Some(RULE));
                }
            }
            for (i, row) in rows[1..].iter().enumerate() {
                let size = 2.2_f32.min(row.h() * 0.6);
                say(
                    g,
                    (cols[0].x1 - 1.0, row.mid().1),
                    &(i + 1).to_string(),
                    size,
                    Align::Right,
                    MUTED,
                    false,
                );
            }
            let c = card(g, k[1], "What the colours mean", Gray);
            for (i, row) in c.down(&[1.0; 12], 0.0).into_iter().take(8).enumerate() {
                let y = row.mid().1;
                ring(g, (row.x0 + 2.4, y), 2.2, Some(Tone(HUES[i], 35)), None);
                rule(g, (row.x0 + 7.0, y + 2.4), (row.x1, y + 2.4), RULE);
            }
        }
        T::MoodTracker => {
            let r = head(g, "Mood", &[("Month", 40.0)]);
            let v = r.down(&[2.4, 1.0], GAP);
            let faces = ["Great", "Good", "Okay", "Low", "Bad"];
            let mut cells = v[0].cells(7, 5, 2.4).into_iter();
            for (i, c) in cells.by_ref().take(31).enumerate() {
                panel(g, c, 2.4, Some(Tone(HUES[i / 7], 7)), None);
                say(
                    g,
                    (c.x0 + 2.0, c.y0 + 3.0),
                    &(i + 1).to_string(),
                    2.4,
                    Align::Left,
                    MUTED,
                    false,
                );
                ring(
                    g,
                    (c.mid().0, c.mid().1 + 1.6),
                    (c.w().min(c.h()) * 0.28).max(1.0),
                    Some(Tone(Hue::Paper, 100)),
                    Some(EDGE),
                );
            }
            let k = v[1].across(&[1.0, 1.6], GAP);
            let c = card(g, k[0], "Key", Gray);
            for ((row, f), h) in c
                .down(&[1.0; 5], 0.0)
                .into_iter()
                .zip(faces)
                .zip([Green, Teal, Yellow, Orange, Red])
            {
                let rad = 2.2_f32.min(row.h() * 0.4);
                ring(g, (row.x0 + rad, row.mid().1), rad, Some(Tone(h, 40)), None);
                say(
                    g,
                    (row.x0 + 7.0, row.mid().1),
                    f,
                    2.7,
                    Align::Left,
                    MUTED,
                    false,
                );
            }
            let c = card(g, k[1], "What made a difference", Blue);
            lines(g, c, 7.5);
        }
        T::SleepTracker => {
            let r = head(g, "Sleep", &[("Month", 40.0)]);
            let names: Vec<String> = (1..=31).map(|d| d.to_string()).collect();
            let hrs = ["20", "22", "0", "2", "4", "6", "8", "10"];
            let top = R {
                x0: r.x0 + 8.0,
                x1: r.x1 - 22.0,
                y1: r.y0 + 5.0,
                ..r
            };
            for (c, h) in top.across(&[1.0; 8], 0.0).into_iter().zip(hrs) {
                say(g, (c.x0, c.mid().1), h, 2.4, Align::Center, MUTED, false);
            }
            let end = (r.x1 - 9.0, r.y0 + 2.5);
            say(g, end, "How rested", 2.4, Align::Center, MUTED, false);
            let body = R {
                y0: top.y1 + 1.0,
                ..r
            };
            for (row, n) in body.down(&[1.0; 31], 0.0).into_iter().zip(&names) {
                let size = 2.4_f32.min(row.h() * 0.6);
                say(
                    g,
                    (r.x0 + 5.0, row.mid().1),
                    n,
                    size,
                    Align::Right,
                    MUTED,
                    false,
                );
                let bar = R {
                    x0: top.x0,
                    x1: top.x1,
                    ..row
                };
                for c in bar.across(&[1.0; 16], 0.0) {
                    panel(g, c, 0.0, Some(Tone(Indigo, 5)), Some(FAINT));
                }
                let rate = R {
                    x0: r.x1 - 18.0,
                    ..row
                };
                bubbles(g, rate, 5, 1.5, Indigo, &[]);
            }
        }
        T::WaterTracker => {
            let r = head(g, "Water and energy", &[("Week of", 44.0)]);
            for (row, d) in r.down(&[1.0; 7], 2.4).into_iter().zip(FULL_DAYS) {
                let c = card(g, row, d, Teal);
                let k = c.across(&[2.0, 1.0], GAP * 1.5);
                bubbles(
                    g,
                    k[0],
                    8,
                    6.0,
                    Blue,
                    &["1", "2", "3", "4", "5", "6", "7", "8"],
                );
                bubbles(g, k[1], 5, 3.4, Orange, &["1", "2", "3", "4", "5"]);
                say_in(
                    g,
                    (k[1].x0, row.y0 + 4.4),
                    "Energy",
                    2.5,
                    k[1].w(),
                    Align::Left,
                    MUTED,
                    false,
                );
            }
        }
        T::SelfCare => {
            let r = head(g, "A day for me", &[date]);
            let v = r.down(&[0.55, 1.4, 1.0], GAP);
            let k = v[0].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "Mood", Yellow);
            bubbles(g, c, 5, 5.0, Yellow, &["1", "2", "3", "4", "5"]);
            let c = card(g, k[1], "Water", Blue);
            bubbles(g, c, 8, 4.0, Blue, &[]);
            for (c, (n, h)) in v[1].across(&[1.0; 3], GAP).into_iter().zip([
                ("Body", Green),
                ("Mind", Purple),
                ("People", Pink),
            ]) {
                let c = card(g, c, n, h);
                checks(g, c, 8.0);
            }
            let k = v[2].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "Grateful for", Orange);
            numbers(g, c, 3, Orange);
            let c = card(g, k[1], "Letting go of", Gray);
            lines(g, c, 7.5);
        }
        T::MedicationLog => {
            let r = head(g, "Medication", &[("Week of", 44.0)]);
            let mut cols = vec![("Medicine and dose", 3.0), ("Time", 1.0)];
            cols.extend(DAYS.map(|d| (d, 0.7)));
            let shares: Vec<f32> = cols.iter().map(|c| c.1).collect();
            let v = r.down(&[3.0, 1.0], GAP);
            for row in table(g, v[0], &cols, 10.0, &[], Red) {
                for c in &(R { x1: r.x1, ..row }).across(&shares, 0.0)[2..] {
                    ring(g, c.mid(), 2.0_f32.min(c.w() * 0.35), None, Some(EDGE));
                }
            }
            let c = card(g, v[1], "How I felt, side effects, questions", Gray);
            lines(g, c, 7.5);
        }
        T::CycleTracker => {
            let r = head(g, "Cycle", &[("Year", 30.0)]);
            let k = r.down(&[6.0, 1.0], GAP);
            let cols = k[0].across(&[1.8].into_iter().chain([1.0; 31]).collect::<Vec<_>>(), 0.0);
            let rows = k[0].down(&[1.0; 13], 1.0);
            for (i, c) in cols[1..].iter().enumerate() {
                say_in(
                    g,
                    (c.mid().0, rows[0].y1 - 2.0),
                    &(i + 1).to_string(),
                    2.2,
                    c.w() * 0.9,
                    Align::Center,
                    MUTED,
                    false,
                );
            }
            for (row, name) in rows[1..].iter().zip(MONTHS) {
                say(
                    g,
                    (cols[0].x0, row.mid().1),
                    name,
                    2.7,
                    Align::Left,
                    Tone(Pink, 85),
                    true,
                );
                for c in &cols[1..] {
                    let cell = R {
                        y0: row.y0,
                        y1: row.y1,
                        ..*c
                    }
                    .inset(0.35);
                    panel(g, cell, 1.0, Some(Tone(Pink, 6)), None);
                }
            }
            let c = card(g, k[1], "Notes", Gray);
            lines(g, c, 7.5);
        }
        T::WorkoutLog => {
            let r = head(g, "Workout", &[("Focus", 40.0), date]);
            let v = r.down(&[0.45, 3.0, 0.8], GAP);
            for (c, (n, h)) in v[0].across(&[1.0; 3], GAP).into_iter().zip([
                ("Warm-up", Orange),
                ("Started and ended", Gray),
                ("Body weight", Gray),
            ]) {
                card(g, c, n, h);
            }
            table(
                g,
                v[1],
                &[
                    ("Exercise", 2.4),
                    ("Set 1", 1.0),
                    ("Set 2", 1.0),
                    ("Set 3", 1.0),
                    ("Set 4", 1.0),
                    ("Rest", 0.8),
                ],
                9.5,
                &[],
                Red,
            );
            let k = v[2].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "Cardio", Teal);
            lines(g, c, 7.5);
            let c = card(g, k[1], "How it felt", Yellow);
            lines(g, c, 7.5);
        }
        T::RunningLog => {
            let r = head(g, "Running log", &[("Month", 40.0), ("Goal", 26.0)]);
            let v = r.down(&[5.0, 1.0], GAP);
            table(
                g,
                v[0],
                &[
                    ("Date", 0.9),
                    ("Route", 2.0),
                    ("Distance", 1.0),
                    ("Time", 1.0),
                    ("Pace", 1.0),
                    ("Pulse", 0.8),
                    ("Felt", 0.8),
                ],
                8.5,
                &[],
                Orange,
            );
            for (c, n) in v[1].across(&[1.0; 3], GAP).into_iter().zip([
                "Total distance",
                "Longest run",
                "Best pace",
            ]) {
                card(g, c, n, Green);
            }
        }
        T::WeightChart => {
            let r = head(g, "Progress chart", &[("What", 40.0), ("Goal", 26.0)]);
            let v = r.down(&[2.2, 1.0], GAP);
            let c = card(g, v[0], "", Blue);
            squares(
                g,
                R {
                    x0: c.x0 + 10.0,
                    y1: c.y1 - 6.0,
                    ..c
                },
                5.0,
            );
            rule(g, (c.x0 + 8.0, c.y0), (c.x0 + 8.0, c.y1 - 4.0), EDGE);
            rule(g, (c.x0 + 8.0, c.y1 - 4.0), (c.x1, c.y1 - 4.0), EDGE);
            table(
                g,
                v[1],
                &[
                    ("Date", 1.0),
                    ("Value", 1.0),
                    ("Change", 1.0),
                    ("Note", 2.4),
                ],
                8.0,
                &[],
                Blue,
            );
        }
        T::FoodDiary => {
            let r = head(g, "Food diary", &[date]);
            let v = r.down(&[1.0, 1.0, 1.0, 1.0, 0.55], GAP);
            for (c, (n, h)) in v.iter().zip([
                ("Breakfast", Yellow),
                ("Lunch", Green),
                ("Dinner", Orange),
                ("Snacks", Pink),
            ]) {
                let c = card(g, *c, n, h);
                let k = c.across(&[2.4, 1.0], GAP * 1.5);
                lines(g, k[0], 7.5);
                say_in(
                    g,
                    (k[1].x0, k[1].y0 + 1.4),
                    "Hungry before, full after",
                    2.3,
                    k[1].w(),
                    Align::Left,
                    MUTED,
                    false,
                );
                let two = R {
                    y0: k[1].y0 + 3.0,
                    ..k[1]
                }
                .down(&[1.0, 1.0], 1.0);
                bubbles(g, two[0], 5, 2.8, h, &["1", "2", "3", "4", "5"]);
                bubbles(g, two[1], 5, 2.8, h, &["1", "2", "3", "4", "5"]);
            }
            let c = card(g, v[4], "Water", Blue);
            bubbles(g, c, 10, 4.4, Blue, &[]);
        }
        T::DreamJournal => {
            let r = head(g, "Dream journal", &[date]);
            let v = r.down(&[2.2, 0.8, 0.8], GAP);
            let c = card(g, v[0], "What happened", Indigo);
            lines(g, c, 8.0);
            let k = v[1].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "People and places", Purple);
            lines(g, c, 7.5);
            let c = card(g, k[1], "How it felt", Pink);
            lines(g, c, 7.5);
            let c = card(g, v[2], "Sketch", Gray);
            dots(g, c, 5.0);
        }
        T::GratitudeJournal => {
            let r = head(g, "Gratitude", &[("Week of", 44.0)]);
            for (i, (c, d)) in r
                .down(&[1.0; 7], 2.4)
                .into_iter()
                .zip(FULL_DAYS)
                .enumerate()
            {
                let hue = [Yellow, Orange, Pink, Purple, Blue, Teal, Green][i];
                let c = card(g, c, d, hue);
                numbers(g, c, 3, hue);
            }
        }
        T::FiveMinuteJournal => {
            let r = head(g, "Five-minute journal", &[date]);
            let v = r.down(&[1.0, 1.0, 0.6, 1.0, 1.0], GAP);
            for (c, (n, h)) in v.iter().zip([
                ("Morning: I am grateful for", Yellow),
                ("Would make today great", Orange),
                ("I am", Pink),
                ("Evening: good things today", Indigo),
                ("Tomorrow I will do better", Purple),
            ]) {
                let c = card(g, *c, n, h);
                if h == Pink {
                    lines(g, c, 8.0);
                } else {
                    numbers(g, c, 3, h);
                }
            }
        }
        T::TravelJournal => {
            let r = head(g, "Travel journal", &[("Place", 46.0), date]);
            let v = r.down(&[1.1, 1.3, 0.5], GAP);
            let k = v[0].across(&[1.4, 1.0], GAP);
            card(g, k[0], "Photo or sketch", Gray);
            let s = k[1].down(&[1.0, 1.0], GAP);
            let c = card(g, s[0], "Seen and done", Blue);
            lines(g, c, 7.5);
            let c = card(g, s[1], "Eaten", Orange);
            lines(g, c, 7.5);
            let c = card(g, v[1], "The day", Teal);
            lines(g, c, 8.0);
            let k = v[2].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "Moment to remember", Pink);
            lines(g, c, 7.5);
            let c = card(g, k[1], "How good was it", Yellow);
            bubbles(g, c, 5, 5.0, Yellow, &["1", "2", "3", "4", "5"]);
        }
        T::ReadingLog | T::MovieLog => {
            let (title, a, b, hue) = if t == T::ReadingLog {
                ("Reading log", "Book", "Author", Purple)
            } else {
                ("Films and series", "Title", "Where", Red)
            };
            let r = head(g, title, &[("Year", 30.0)]);
            let cols = [(a, 2.6), (b, 1.6), ("Finished", 1.0), ("Rating", 1.6)];
            for row in table(g, r, &cols, 10.0, &[], hue) {
                let all = R { x1: r.x1, ..row }.across(&cols.map(|c| c.1), 0.0);
                bubbles(g, all[3].inset(1.0), 5, 2.4, hue, &[]);
            }
        }
        T::GoalSetting => {
            let r = head(g, "Goals", &[("For", 40.0)]);
            for (i, c) in r.down(&[1.0; 3], GAP).into_iter().enumerate() {
                let hue = [Blue, Green, Purple][i];
                let c = card(g, c, &format!("Goal {}", i + 1), hue);
                let v = c.down(&[0.5, 1.6, 0.5], 3.0);
                lines(g, v[0], 7.5);
                let k = v[1].across(&[1.0, 1.0], GAP);
                for (k, n) in k.into_iter().zip(["Why it matters", "Next steps"]) {
                    say(g, (k.x0, k.y0 + 1.6), n, 2.5, Align::Left, MUTED, false);
                    let body = R {
                        y0: k.y0 + 3.0,
                        ..k
                    };
                    if n == "Next steps" {
                        checks(g, body, 7.5);
                    } else {
                        lines(g, body, 7.5);
                    }
                }
                bubbles(
                    g,
                    v[2],
                    10,
                    3.2,
                    hue,
                    &["10", "20", "30", "40", "50", "60", "70", "80", "90", "100"],
                );
            }
        }
        // ---- work ------------------------------------------------------------------------------
        T::MeetingAgenda => {
            let r = head(g, "Meeting agenda", &[("Topic", 46.0), date]);
            let v = r.down(&[0.45, 2.4, 1.0], GAP);
            for (c, n) in v[0]
                .across(&[2.0, 1.0, 1.0], GAP)
                .into_iter()
                .zip(["People", "Place", "Time"])
            {
                card(g, c, n, Gray);
            }
            table(
                g,
                v[1],
                &[
                    ("Item", 2.6),
                    ("Who", 1.0),
                    ("Minutes", 0.8),
                    ("Result", 2.4),
                ],
                10.0,
                &[],
                Blue,
            );
            let c = card(g, v[2], "Next steps", Green);
            checks(g, c, 7.5);
        }
        T::MeetingNotes => {
            let r = head(g, "Meeting notes", &[("Topic", 46.0), date]);
            let k = r.across(&[1.9, 1.0], GAP);
            let l = k[0].down(&[0.32, 3.0], GAP);
            card(g, l[0], "People", Gray);
            let c = card(g, l[1], "Notes", Gray);
            lines(g, c, 7.5);
            let s = k[1].down(&[1.0, 1.4, 0.8], GAP);
            let c = card(g, s[0], "Decided", Purple);
            lines(g, c, 7.5);
            let c = card(g, s[1], "To do", Orange);
            checks(g, c, 7.5);
            let c = card(g, s[2], "Open questions", Teal);
            lines(g, c, 7.5);
        }
        T::ProjectBrief => {
            let r = head(g, "Project brief", &[("Project", 46.0), date]);
            let v = r.down(&[0.8, 1.0, 1.1, 0.8], GAP);
            let c = card(g, v[0], "The problem and who has it", Red);
            lines(g, c, 7.5);
            let k = v[1].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "Done means", Green);
            checks(g, c, 7.5);
            let c = card(g, k[1], "Not part of it", Gray);
            lines(g, c, 7.5);
            table(
                g,
                v[2],
                &[("Milestone", 2.4), ("Who", 1.0), ("When", 1.0)],
                8.0,
                &[],
                Blue,
            );
            let k = v[3].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "Risks", Orange);
            lines(g, c, 7.5);
            let c = card(g, k[1], "Money and people", Purple);
            lines(g, c, 7.5);
        }
        T::ProductLaunchPlan => {
            let r = head(g, "Launch plan", &[("Product", 46.0), ("Launch", 30.0)]);
            let v = r.down(&[0.5, 2.2, 1.0], GAP);
            let c = card(g, v[0], "Goal", Purple);
            lines(g, c, 7.5);
            for (c, (n, h)) in v[1].across(&[1.0; 4], GAP).into_iter().zip([
                ("Plan", Blue),
                ("Build", Teal),
                ("Launch", Orange),
                ("Review", Green),
            ]) {
                let c = card(g, c, n, h);
                checks(g, c, 8.0);
            }
            table(
                g,
                v[2],
                &[
                    ("Milestone", 2.4),
                    ("Who", 1.0),
                    ("When", 1.0),
                    ("Status", 1.0),
                ],
                8.0,
                &[],
                Indigo,
            );
        }
        T::Kanban => {
            let r = head(g, "Board", &[("Project", 60.0)]);
            for (c, (n, h)) in r.across(&[1.0; 3], GAP).into_iter().zip([
                ("To do", Orange),
                ("Doing", Blue),
                ("Done", Green),
            ]) {
                let c = card(g, c, n, h);
                for s in rows_of(c, 30.0) {
                    let s = R {
                        y1: s.y1 - 2.6,
                        ..s
                    };
                    panel(g, s, 2.0, Some(Tone(Hue::Paper, 100)), Some(FAINT));
                }
            }
        }
        T::DecisionMatrix => {
            let r = head(g, "Decision matrix", &[("Decision", 60.0)]);
            let v = r.down(&[2.6, 1.0], GAP);
            table(
                g,
                v[0],
                &[
                    ("What matters", 2.2),
                    ("Weight", 0.8),
                    ("Option A", 1.1),
                    ("Option B", 1.1),
                    ("Option C", 1.1),
                    ("Option D", 1.1),
                ],
                10.0,
                &[],
                Indigo,
            );
            let c = card(g, v[1], "What we chose and why", Green);
            lines(g, c, 7.5);
        }
        T::SmartGoals => {
            let r = head(g, "SMART goal", &[("Goal", 70.0)]);
            let parts = [
                ("Specific: what exactly?", Blue),
                ("Measurable: how will I know?", Teal),
                ("Achievable: what do I need?", Green),
                ("Relevant: why does it matter?", Orange),
                ("Time-bound: by when?", Purple),
            ];
            for (c, (n, h)) in r.down(&[1.0; 5], GAP).into_iter().zip(parts) {
                let c = card(g, c, n, h);
                lines(g, c, 8.0);
            }
        }
        T::ProsCons => {
            let r = head(g, "Pros and cons", &[("Question", 60.0)]);
            let v = r.down(&[3.0, 1.0], GAP);
            board(g, v[0], 2, &["For", "Against"], &[Green, Red], 8.0);
            let c = card(g, v[1], "Decision", Blue);
            lines(g, c, 8.0);
        }
        T::FiveWhys => {
            let r = head(g, "Five whys", &[date]);
            let v = r.down(&[1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.1], 6.0);
            for (i, c) in v.iter().enumerate() {
                let (n, h) = match i {
                    0 => ("The problem".to_owned(), Red),
                    6 => ("What we change".to_owned(), Green),
                    _ => (format!("Why? {i}"), Blue),
                };
                let inside = card(g, *c, &n, h);
                lines(g, inside, 7.5);
                if i > 0 {
                    let x = c.mid().0;
                    arrow(g, (x, c.y0 - 5.2), (x, c.y0 - 0.8), EDGE);
                }
            }
        }
        T::TimeSheet => {
            let r = head(g, "Time sheet", &[("Name", 40.0), ("Week of", 36.0)]);
            let v = r.down(&[4.0, 1.0], GAP);
            let mut cols = vec![("Project", 2.6)];
            cols.extend(DAYS.map(|d| (d, 0.75)));
            cols.push(("Total", 0.95));
            table(g, v[0], &cols, 9.0, &[], Teal);
            let c = card(g, v[1], "Notes", Gray);
            lines(g, c, 7.5);
        }
        T::ContactList => {
            let r = head(g, "Contacts", &[]);
            table(
                g,
                r,
                &[
                    ("Name", 1.8),
                    ("Phone", 1.4),
                    ("Email", 2.0),
                    ("Birthday", 0.9),
                ],
                10.0,
                &[],
                Blue,
            );
        }
        T::Storyboard | T::ComicPanels => {
            if t == T::Storyboard {
                let r = head(g, "Storyboard", &[("Project", 46.0), ("Scene", 26.0)]);
                let (cols, rows) = if wide { (3, 2) } else { (2, 3) };
                for (i, c) in r.cells(cols, rows, GAP + 1.0).into_iter().enumerate() {
                    let h = (c.w() * 9.0 / 16.0).min(c.h() * 0.7);
                    let frame = R { y1: c.y0 + h, ..c };
                    panel(g, frame, 2.0, Some(Tone(Hue::Ink, 3)), Some(EDGE));
                    say(
                        g,
                        (frame.x0 + 2.4, frame.y0 + 3.4),
                        &(i + 1).to_string(),
                        2.7,
                        Align::Left,
                        MUTED,
                        true,
                    );
                    lines(
                        g,
                        R {
                            y0: frame.y1 + 1.0,
                            ..c
                        },
                        7.0,
                    );
                }
            } else {
                let m = (g.w.min(g.h) * 0.05).clamp(5.0, 12.0);
                let page = R {
                    x0: m,
                    y0: m,
                    x1: g.w - m,
                    y1: g.h - m,
                };
                let shares: [&[f32]; 4] = [&[1.0], &[1.4, 1.0], &[1.0, 1.0, 1.0], &[1.0, 1.5]];
                for (row, s) in page
                    .down(&[1.1, 1.0, 0.8, 1.1], GAP)
                    .into_iter()
                    .zip(shares)
                {
                    for c in row.across(s, GAP) {
                        panel(g, c, 0.6, None, Some(Tone(Hue::Ink, 60)));
                    }
                }
            }
        }
        T::PhoneWireframe => {
            let r = head(g, "Phone screens", &[("App", 46.0), date]);
            let n = if wide { 4 } else { 3 };
            let one = (r.w() - GAP * 2.0 * (n - 1) as f32) / n as f32;
            let tall = (one * 2.05).min(r.h() * 0.72);
            let v = r.down(&[tall, (r.h() - tall - GAP).max(1.0)], GAP);
            for c in v[0].across(&vec![1.0; n], GAP * 2.0) {
                let w = c.w().min(c.h() / 2.05);
                let x = c.mid().0 - w * 0.5;
                let phone = R {
                    x0: x,
                    x1: x + w,
                    y0: c.y0,
                    y1: c.y0 + w * 2.05,
                };
                panel(g, phone, w * 0.14, None, Some(Tone(Hue::Ink, 60)));
                let screen = phone.inset(w * 0.04);
                panel(g, screen, w * 0.1, Some(Tone(Hue::Ink, 3)), Some(FAINT));
                let pill = R {
                    x0: phone.mid().0 - w * 0.14,
                    x1: phone.mid().0 + w * 0.14,
                    y0: screen.y0 + w * 0.035,
                    y1: screen.y0 + w * 0.105,
                };
                panel(g, pill, w * 0.04, Some(Tone(Hue::Ink, 30)), None);
                dots(
                    g,
                    R {
                        y0: screen.y0 + w * 0.18,
                        y1: screen.y1 - w * 0.1,
                        x0: screen.x0 + 2.0,
                        x1: screen.x1 - 2.0,
                    },
                    5.0,
                );
            }
            let c = card(g, v[1], "What happens", Gray);
            lines(g, c, 7.5);
        }
        T::BrowserWireframe => {
            let r = head(g, "Web page", &[("Page", 46.0), date]);
            let v = r.down(&[4.0, 1.0], GAP);
            panel(g, v[0], 3.0, None, Some(Tone(Hue::Ink, 60)));
            let y = v[0].y0 + 4.5;
            for i in 0..3 {
                ring(
                    g,
                    (v[0].x0 + 5.0 + 4.6 * i as f32, y),
                    1.4,
                    Some(Tone([Red, Yellow, Green][i], 45)),
                    None,
                );
            }
            let bar = R {
                x0: v[0].x0 + 22.0,
                x1: v[0].x1 - 6.0,
                y0: y - 2.4,
                y1: y + 2.4,
            };
            panel(g, bar, 2.4, Some(Tone(Hue::Ink, 5)), Some(FAINT));
            rule(g, (v[0].x0, v[0].y0 + 9.0), (v[0].x1, v[0].y0 + 9.0), RULE);
            dots(
                g,
                R {
                    y0: v[0].y0 + 11.0,
                    ..v[0].inset(2.0)
                },
                5.0,
            );
            let c = card(g, v[1], "Notes", Gray);
            lines(g, c, 7.5);
        }
        // ---- whiteboard ------------------------------------------------------------------------
        T::SwotAnalysis => {
            let r = head(g, "SWOT", &[("Subject", 60.0)]);
            board(
                g,
                r,
                2,
                &["Strengths", "Weaknesses", "Opportunities", "Threats"],
                &[Green, Orange, Blue, Red],
                8.0,
            );
        }
        T::EisenhowerMatrix => {
            let r = head(g, "Priority matrix", &[date]);
            let names = [
                "Do now: urgent and important",
                "Plan it: important, not urgent",
                "Hand it on: urgent, not important",
                "Drop it: neither",
            ];
            for c in board(g, r, 2, &names, &[Red, Blue, Orange, Gray], 0.0) {
                checks(g, c, 8.0);
            }
        }
        T::BusinessModelCanvas | T::LeanCanvas => {
            let lean = t == T::LeanCanvas;
            let r = head(
                g,
                if lean {
                    "Lean canvas"
                } else {
                    "Business model"
                },
                &[("For", 46.0), date],
            );
            let n: [&str; 9] = if lean {
                [
                    "Problem",
                    "Solution",
                    "Key numbers",
                    "What makes it special",
                    "Head start",
                    "Channels",
                    "Customers",
                    "Costs",
                    "Income",
                ]
            } else {
                [
                    "Partners",
                    "Activities",
                    "Resources",
                    "Value we offer",
                    "Customer relations",
                    "Channels",
                    "Customers",
                    "Costs",
                    "Income",
                ]
            };
            let v = r.down(&[2.6, 1.0], 2.4);
            let k = v[0].across(&[1.0; 5], 2.4);
            card(g, k[0], n[0], Blue);
            card(g, k[2], n[3], Red);
            card(g, k[4], n[6], Purple);
            for (c, a, b, h) in [(k[1], n[1], n[2], Teal), (k[3], n[4], n[5], Orange)] {
                let s = c.down(&[1.0, 1.0], 2.4);
                card(g, s[0], a, h);
                card(g, s[1], b, h);
            }
            let k = v[1].across(&[1.0, 1.0], 2.4);
            card(g, k[0], n[7], Yellow);
            card(g, k[1], n[8], Green);
        }
        T::EmpathyMap => {
            let r = head(g, "Empathy map", &[("Who", 46.0), date]);
            let v = r.down(&[3.2, 1.0], GAP);
            around(
                g,
                v[0],
                ["Says", "Thinks", "Does", "Feels"],
                [Blue, Purple, Green, Pink],
            );
            let rad = (v[0].w().min(v[0].h()) * 0.13).min(18.0);
            ring(g, v[0].mid(), rad, Some(Tone(Hue::Paper, 100)), Some(EDGE));
            say(g, v[0].mid(), "Person", 3.0, Align::Center, MUTED, false);
            let k = v[1].across(&[1.0, 1.0], GAP);
            let c = card(g, k[0], "Pains", Red);
            lines(g, c, 7.5);
            let c = card(g, k[1], "Gains", Teal);
            lines(g, c, 7.5);
        }
        T::Retrospective => {
            let r = head(g, "Retrospective", &[("Team", 40.0), date]);
            let v = r.down(&[3.0, 1.0], GAP);
            board(
                g,
                v[0],
                3,
                &["Keep", "Change", "Try"],
                &[Green, Red, Blue],
                0.0,
            );
            let c = card(g, v[1], "Who does what until next time", Orange);
            checks(g, c, 7.5);
        }
        T::RoadmapTimeline => {
            let r = head(g, "Roadmap", &[("Year", 30.0)]);
            let names = ["Product", "Design", "Technology", "Marketing", "Team"];
            let c = r.across(&[0.8, 1.0, 1.0, 1.0, 1.0], 2.0);
            for (c, n) in c[1..].iter().zip([
                "January to March",
                "April to June",
                "July to September",
                "October to December",
            ]) {
                say_in(
                    g,
                    (c.x0 + 1.0, r.y0 + 2.4),
                    n,
                    2.8,
                    c.w() - 2.0,
                    Align::Left,
                    MUTED,
                    true,
                );
            }
            let body = R {
                y0: r.y0 + 6.0,
                ..r
            };
            for (i, row) in body.down(&[1.0; 5], 2.4).into_iter().enumerate() {
                let hue = HUES[i];
                panel(g, row, 2.6, Some(Tone(hue, 7)), None);
                say_in(
                    g,
                    (row.x0 + 3.0, row.y0 + 5.0),
                    names[i],
                    2.9,
                    c[0].w() - 4.0,
                    Align::Left,
                    Tone(hue, 88),
                    true,
                );
                for c in &c[1..] {
                    rule(
                        g,
                        (c.x0 - 1.0, row.y0 + 2.0),
                        (c.x0 - 1.0, row.y1 - 2.0),
                        Tone(hue, 25),
                    );
                }
            }
        }
        T::OkrBoard => {
            let r = head(g, "Objectives and key results", &[("Quarter", 30.0)]);
            for (i, c) in r.down(&[1.0; 3], GAP).into_iter().enumerate() {
                let hue = [Purple, Blue, Teal][i];
                let c = card(g, c, &format!("Objective {}", i + 1), hue);
                let v = c.down(&[0.7, 1.0, 1.0, 1.0], 2.0);
                lines(g, v[0], 7.5);
                for k in &v[1..] {
                    let k = k.across(&[1.7, 1.0], GAP);
                    panel(g, k[0], 1.8, Some(Tone(Hue::Paper, 100)), None);
                    bubbles(g, k[1], 10, 2.0, hue, &[]);
                }
            }
        }
        T::GanttChart => {
            let r = head(g, "Gantt chart", &[("Project", 46.0), ("Start", 30.0)]);
            let names: Vec<String> = (1..=12).map(|w| w.to_string()).collect();
            let mut cols = vec![("Task", 3.4), ("Who", 1.2)];
            cols.extend(names.iter().map(|n| (n.as_str(), 0.62)));
            table(g, r, &cols, 9.0, &[], Blue);
        }
        T::UserJourneyMap => {
            let r = head(g, "User journey", &[("Who", 46.0)]);
            table(
                g,
                r,
                &[
                    ("", 0.9),
                    ("Finds out", 1.0),
                    ("Thinks about it", 1.0),
                    ("Buys", 1.0),
                    ("Uses", 1.0),
                    ("Tells others", 1.0),
                ],
                0.0,
                &["Does", "Thinks", "Feels", "Trouble", "Ideas"],
                Purple,
            );
        }
        T::SipocMap => {
            let r = head(g, "SIPOC", &[("Process", 50.0)]);
            board(
                g,
                r,
                5,
                &["Suppliers", "Inputs", "Process", "Outputs", "Customers"],
                &[Blue, Teal, Orange, Green, Purple],
                8.0,
            );
        }
        T::MarketingFunnel => {
            let r = head(g, "Funnel", &[("Campaign", 50.0)]);
            let names = ["See it", "Get interested", "Want it", "Buy it", "Come back"];
            let c = r.across(&[2.0, 1.0], GAP * 1.5);
            for (i, row) in c[0].down(&[1.0; 5], 2.4).into_iter().enumerate() {
                let hue = HUES[i];
                let d = row.w() * 0.075 * i as f32;
                let band = R {
                    x0: row.x0 + d,
                    x1: row.x1 - d,
                    ..row
                };
                panel(g, band, 3.0, Some(Tone(hue, 13)), None);
                say(
                    g,
                    (band.mid().0, band.y0 + 5.0),
                    names[i],
                    3.0,
                    Align::Center,
                    Tone(hue, 88),
                    true,
                );
                lines(
                    g,
                    R {
                        x0: c[1].x0,
                        x1: c[1].x1,
                        ..row
                    },
                    8.0,
                );
            }
        }
        T::Fishbone => {
            let r = head(g, "Cause and effect", &[date]);
            let y = r.mid().1;
            let box_w = r.w() * 0.2;
            let end = R {
                x0: r.x1 - box_w,
                y0: y - 14.0,
                y1: y + 14.0,
                ..r
            };
            card(g, end, "Problem", Red);
            arrow(g, (r.x0, y), (end.x0 - 1.0, y), Tone(Hue::Ink, 60));
            let names = [
                "People",
                "Method",
                "Machines",
                "Material",
                "Place",
                "Measuring",
            ];
            let span = (end.x0 - r.x0 - 10.0) / 3.0;
            let rise = (r.h() * 0.38).min(span * 1.5);
            for (i, n) in names.iter().enumerate() {
                let up = i < 3;
                let hue = HUES[i];
                let foot = r.x0 + span * ((i % 3) as f32 + 1.0) + 4.0;
                let tip = (foot - span * 0.62, if up { y - rise } else { y + rise });
                rule(g, tip, (foot, y), Tone(hue, 60));
                let tag = R {
                    x0: (tip.0 - 13.0).max(r.x0),
                    x1: (tip.0 - 13.0).max(r.x0) + 26.0_f32.min(span * 0.95),
                    y0: tip.1 - if up { 8.0 } else { 0.0 },
                    y1: tip.1 + if up { 0.0 } else { 8.0 },
                };
                panel(g, tag, 2.4, Some(Tone(hue, 16)), None);
                say_in(
                    g,
                    tag.mid(),
                    n,
                    2.8,
                    tag.w() - 3.0,
                    Align::Center,
                    Tone(hue, 90),
                    true,
                );
                for k in 1..=3 {
                    let f = k as f32 / 4.0;
                    let p = (tip.0 + (foot - tip.0) * f, tip.1 + (y - tip.1) * f);
                    rule(g, ((p.0 - span * 0.42).max(r.x0), p.1), p, RULE);
                }
            }
        }
        T::VennDiagram => {
            let r = head(g, "Venn diagram", &[date]);
            let (cx, cy) = r.mid();
            let rad = (r.w() * 0.32).min(r.h() * 0.30);
            let mut names = Vec::new();
            for (i, hue) in [Blue, Pink, Yellow].into_iter().enumerate() {
                let a = (-90.0 + 120.0 * i as f32).to_radians();
                let c = (
                    cx + a.cos() * rad * 0.62,
                    cy + rad * 0.12 + a.sin() * rad * 0.62,
                );
                ring(g, c, rad, None, Some(Tone(hue, 75)));
                names.push((c, a, hue));
            }
            for (i, (c, a, hue)) in names.into_iter().enumerate() {
                let p = (c.0 + a.cos() * rad * 0.55, c.1 + a.sin() * rad * 0.62);
                say(
                    g,
                    p,
                    &format!("Set {}", ["A", "B", "C"][i]),
                    3.4,
                    Align::Center,
                    Tone(hue, 88),
                    true,
                );
            }
        }
        T::MindMapStarter => {
            let (cx, cy) = (g.w * 0.5, g.h * 0.5);
            let (dx, dy) = (g.w * 0.31, g.h * 0.32);
            for (i, hue) in HUES.into_iter().take(6).enumerate() {
                let side = if i < 3 { -1.0 } else { 1.0 };
                let c = (cx + dx * side, cy + dy * ((i % 3) as f32 - 1.0));
                let half = (g.w * 0.13, 7.0);
                let near = (c.0 - half.0 * side, c.1);
                let knee = (cx + (near.0 - cx) * 0.62, near.1);
                rule(g, (cx, cy), knee, Tone(hue, 55));
                rule(g, knee, near, Tone(hue, 55));
                let b = R {
                    x0: c.0 - half.0,
                    x1: c.0 + half.0,
                    y0: c.1 - half.1,
                    y1: c.1 + half.1,
                };
                panel(g, b, 7.0, Some(Tone(hue, 14)), None);
                for k in [-1.0, 1.0] {
                    let y = c.1 + k * 14.0;
                    rule(g, (b.x0 + 3.0, y), (b.x1 - 3.0, y), Tone(hue, 40));
                }
            }
            let b = R {
                x0: cx - 26.0_f32.min(g.w * 0.16),
                x1: cx + 26.0_f32.min(g.w * 0.16),
                y0: cy - 11.0,
                y1: cy + 11.0,
            };
            panel(
                g,
                b,
                11.0,
                Some(Tone(Hue::Paper, 100)),
                Some(Tone(Hue::Ink, 60)),
            );
            say_in(
                g,
                (cx, cy - 6.6),
                "Main idea",
                2.6,
                b.w() * 0.7,
                Align::Center,
                MUTED,
                false,
            );
        }
        T::FlowchartStarter => {
            let r = head(g, "Flowchart", &[("Process", 50.0)]);
            let k = r.down(&[1.0, 9.0], GAP);
            let shapes = k[0].across(&[1.0; 5], GAP);
            for (c, (n, hue)) in shapes.into_iter().zip([
                ("Start or end", Green),
                ("Step", Blue),
                ("Decision", Orange),
                ("Data", Purple),
                ("Note", Yellow),
            ]) {
                let h = k[0].h().min(14.0);
                let c = R { y1: c.y0 + h, ..c };
                match n {
                    "Decision" => {
                        let (mx, my) = c.mid();
                        for (a, b) in [
                            ((c.x0, my), (mx, c.y0)),
                            ((mx, c.y0), (c.x1, my)),
                            ((c.x1, my), (mx, c.y1)),
                            ((mx, c.y1), (c.x0, my)),
                        ] {
                            rule(g, a, b, Tone(hue, 70));
                        }
                    }
                    "Data" => {
                        let d = h * 0.3;
                        for (a, b) in [
                            ((c.x0 + d, c.y0), (c.x1, c.y0)),
                            ((c.x1, c.y0), (c.x1 - d, c.y1)),
                            ((c.x1 - d, c.y1), (c.x0, c.y1)),
                            ((c.x0, c.y1), (c.x0 + d, c.y0)),
                        ] {
                            rule(g, a, b, Tone(hue, 70));
                        }
                    }
                    _ => {
                        let round = if n == "Step" {
                            1.2
                        } else if n == "Note" {
                            0.0
                        } else {
                            h
                        };
                        panel(g, c, round, Some(Tone(hue, 8)), Some(Tone(hue, 70)));
                    }
                }
                say_in(
                    g,
                    c.mid(),
                    n,
                    2.6,
                    c.w() * 0.6,
                    Align::Center,
                    Tone(hue, 88),
                    true,
                );
            }
            dots(g, k[1], 5.0);
        }
        // ---- maths -----------------------------------------------------------------------------
        T::SemiLog | T::LogLog => {
            let m = (g.w.min(g.h) * 0.05).clamp(5.0, 12.0);
            let r = R {
                x0: m + 5.0,
                y0: m,
                x1: g.w - m,
                y1: g.h - m - 5.0,
            };
            let decades = ((r.h() / 60.0).round() as usize).clamp(2, 4);
            for (f, main) in log_marks(decades) {
                let y = r.y1 - r.h() * f;
                rule(g, (r.x0, y), (r.x1, y), if main { EDGE } else { RULE });
                if main {
                    let s = format!("{}", 10_i32.pow((f * decades as f32).round() as u32));
                    say(g, (r.x0 - 1.2, y), &s, 1.9, Align::Right, MUTED, false);
                }
            }
            if t == T::LogLog {
                let decades = ((r.w() / 60.0).round() as usize).clamp(2, 4);
                for (f, main) in log_marks(decades) {
                    let x = r.x0 + r.w() * f;
                    rule(g, (x, r.y0), (x, r.y1), if main { EDGE } else { RULE });
                    if main {
                        let s = format!("{}", 10_i32.pow((f * decades as f32).round() as u32));
                        let p = (x.min(r.x1 - 2.5), r.y1 + 2.6);
                        say(g, p, &s, 1.9, Align::Center, MUTED, false);
                    }
                }
            } else {
                let n = (r.w() / 5.0) as usize;
                for i in 0..=n {
                    let x = r.x0 + r.w() * i as f32 / n as f32;
                    rule(
                        g,
                        (x, r.y0),
                        (x, r.y1),
                        if i % 5 == 0 { EDGE } else { RULE },
                    );
                }
            }
        }
        T::UnitCircle => {
            let r = head(g, "Unit circle", &[date]);
            let (cx, cy) = r.mid();
            let rad = (r.w().min(r.h()) * 0.5 - 14.0).max(8.0);
            arrow(
                g,
                (cx - rad - 8.0, cy),
                (cx + rad + 8.0, cy),
                Tone(Hue::Ink, 60),
            );
            arrow(
                g,
                (cx, cy + rad + 8.0),
                (cx, cy - rad - 8.0),
                Tone(Hue::Ink, 60),
            );
            ring(g, (cx, cy), rad, None, Some(Tone(Blue, 80)));
            for deg in [
                0, 30, 45, 60, 90, 120, 135, 150, 180, 210, 225, 240, 270, 300, 315, 330,
            ] {
                let a = (deg as f32).to_radians();
                let p = (cx + rad * a.cos(), cy - rad * a.sin());
                let hue = if deg % 90 == 0 {
                    Blue
                } else if deg % 45 == 0 {
                    Orange
                } else {
                    Green
                };
                if deg % 90 != 0 {
                    rule(g, (cx, cy), p, Tone(hue, 28));
                }
                ring(g, p, 0.9, Some(Tone(hue, 90)), None);
                let off = if deg % 90 == 0 { 0.14 } else { 0.0 };
                let q = (a + off).cos();
                let far = rad + 6.0;
                say(
                    g,
                    (cx + far * q, cy - far * (a + off).sin()),
                    &format!("{deg}\u{b0}"),
                    2.6,
                    Align::Center,
                    Tone(hue, 88),
                    false,
                );
            }
        }
        T::FourGraphs => {
            let r = head(g, "Graphs", &[date]);
            for c in r.cells(2, if wide { 2 } else { 3 }, GAP * 1.5) {
                squares(g, c, 5.0);
                let (nx, ny) = ((c.w() / 5.0) as usize, (c.h() / 5.0) as usize);
                let ox = c.x0 + (c.w() - nx as f32 * 5.0) * 0.5;
                let oy = c.y0 + (c.h() - ny as f32 * 5.0) * 0.5;
                let (mx, my) = (ox + (nx / 2) as f32 * 5.0, oy + (ny / 2) as f32 * 5.0);
                let tone = Tone(Blue, 75);
                arrow(g, (ox, my), (ox + nx as f32 * 5.0, my), tone);
                arrow(g, (mx, oy + ny as f32 * 5.0), (mx, oy), tone);
            }
        }
        // ---- languages and music ---------------------------------------------------------------
        T::HangulGrid => {
            let m = (g.w.min(g.h) * 0.05).clamp(5.0, 12.0);
            let size = 13.0;
            let (cols, rows) = (
                ((g.w - 2.0 * m) / size) as usize,
                ((g.h - 2.0 * m + 3.0) / (size + 3.0)) as usize,
            );
            let x = (g.w - cols as f32 * size) * 0.5;
            for j in 0..rows {
                let y = m + j as f32 * (size + 3.0);
                for i in 0..cols {
                    let c = R {
                        x0: x + i as f32 * size,
                        y0: y,
                        x1: x + (i + 1) as f32 * size,
                        y1: y + size,
                    };
                    panel(g, c, 0.0, None, Some(EDGE));
                    let (mx, my) = c.mid();
                    rule(g, (mx, c.y0), (mx, c.y1), FAINT);
                    rule(g, (c.x0, my), (c.x1, my), FAINT);
                }
            }
        }
        T::LyricsChords => {
            let r = head(g, "", &[("Song", 70.0), ("Key", 18.0), ("Tempo", 24.0)]);
            for row in rows_of(r, 15.0) {
                let y = row.y0 + row.h() * 0.42;
                panel(
                    g,
                    R {
                        y0: row.y0 + 1.4,
                        y1: y,
                        ..row
                    },
                    1.6,
                    Some(Tone(Purple, 7)),
                    None,
                );
                rule(g, (row.x0, row.y1), (row.x1, row.y1), RULE);
            }
        }
        T::ChordCharts => {
            let r = head(g, "Chords", &[("Song", 60.0)]);
            let cols = if wide { 7 } else { 5 };
            let rows = ((r.h() + 6.0) / 46.0).floor().max(1.0) as usize;
            for c in r.cells(cols, rows, 6.0) {
                rule(g, (c.x0 + 3.0, c.y0 + 6.0), (c.x1 - 3.0, c.y0 + 6.0), EDGE);
                let f = R {
                    x0: c.x0 + 3.0,
                    x1: c.x1 - 3.0,
                    y0: c.y0 + 12.0,
                    y1: (c.y0 + 12.0 + (c.w() - 6.0) * 1.25).min(c.y1),
                };
                panel(
                    g,
                    R {
                        y1: f.y0 + 1.0,
                        ..f
                    },
                    0.0,
                    Some(Tone(Hue::Ink, 70)),
                    None,
                );
                for i in 0..6 {
                    let x = f.x0 + f.w() * i as f32 / 5.0;
                    rule(g, (x, f.y0), (x, f.y1), EDGE);
                }
                for i in 1..=5 {
                    let y = f.y0 + f.h() * i as f32 / 5.0;
                    rule(g, (f.x0, y), (f.x1, y), EDGE);
                }
            }
        }
        T::DrumTab => {
            let r = head(g, "Drums", &[("Song", 56.0), ("Tempo", 24.0)]);
            let names = ["Crash", "Hi-hat", "Snare", "Tom", "Floor tom", "Bass"];
            for row in rows_of(r, 38.0) {
                let block = R {
                    y1: row.y1 - 6.0,
                    ..row
                };
                let beats = R {
                    x0: block.x0 + 17.0,
                    ..block
                };
                for (l, n) in block.down(&[1.0; 6], 0.0).into_iter().zip(names) {
                    say_in(
                        g,
                        (l.x0, l.mid().1),
                        n,
                        2.5,
                        15.0,
                        Align::Left,
                        MUTED,
                        false,
                    );
                    rule(g, (beats.x0, l.mid().1), (beats.x1, l.mid().1), RULE);
                }
                for (i, b) in beats.across(&[1.0; 16], 0.0).into_iter().enumerate() {
                    let tone = if i % 4 == 0 { EDGE } else { FAINT };
                    rule(g, (b.x0, block.y0), (b.x0, block.y1), tone);
                }
                rule(g, (beats.x1, block.y0), (beats.x1, block.y1), EDGE);
            }
        }
        _ => return false,
    }
    true
}
