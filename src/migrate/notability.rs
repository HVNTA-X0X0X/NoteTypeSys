//! Notes from Notability: the `.note` file of its "Note" export.
//!
//! It is a ZIP with the whole document in `Session.plist`, the pictures and the PDFs beside it.
//! The document is one long sheet; its pages lie on it without gaps. The format is not published:
//! what is known comes from people who looked at their own files (see THIRD_PARTY_NOTICES).

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Arc;

use plist::{Dictionary, Value};

use crate::model::archive::NotebookAssets;
use crate::model::document::{CoverStyle, Notebook, Page, PaperSize, PaperTemplate, PaperTheme};
use crate::model::ink::{
    Aabb, DashStyle, OcrSpan, PageImage, PenTool, RgbaColor, ShapeKind, StickyNote, Stroke,
    StrokeSample, TextBox, VectorShape,
};

/// One file of a note may be this large, and all of them together.
const MAX_FILE: u64 = 512 << 20;
const MAX_ALL: u64 = 2 << 30;
/// Plain pages of a letter: 612 x 803.25 points.
const PAGE_MM: f32 = 215.9;
const PAGE_RATIO: f64 = 1.3125;
const MAX_PAGES: usize = 5000;

pub struct Converted {
    pub notebook: Notebook,
    pub assets: NotebookAssets,
    pub warnings: Vec<String>,
}

// ---- the archive --------------------------------------------------------------------------------

struct Doc {
    objects: Vec<Value>,
    root: Value,
}

impl Doc {
    fn read(bytes: &[u8]) -> Option<Self> {
        let mut all = Value::from_reader(Cursor::new(bytes))
            .ok()?
            .into_dictionary()?;
        let root = all.get("$top")?.as_dictionary()?.values().next()?.clone();
        let objects = all.remove("$objects")?.into_array()?;
        Some(Self { objects, root })
    }

    fn real<'a>(&'a self, mut v: &'a Value) -> &'a Value {
        for _ in 0..16 {
            let Value::Uid(u) = v else { break };
            match self.objects.get(u.get() as usize) {
                Some(next) => v = next,
                None => break,
            }
        }
        v
    }

    fn get<'a>(&'a self, v: &'a Value, key: &str) -> Option<&'a Value> {
        let found = self.real(self.real(v).as_dictionary()?.get(key)?);
        (found.as_string() != Some("$null")).then_some(found)
    }

    fn path<'a>(&'a self, v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
        keys.iter().try_fold(v, |v, k| self.get(v, k))
    }

    /// The things in an array; older notes number them.
    fn list<'a>(&'a self, v: Option<&'a Value>) -> Vec<&'a Value> {
        let Some(v) = v.map(|v| self.real(v)) else {
            return Vec::new();
        };
        if let Some(a) = v.as_array() {
            return a.iter().map(|x| self.real(x)).collect();
        }
        let Some(d) = v.as_dictionary() else {
            return Vec::new();
        };
        if let Some(a) = d.get("NS.objects").and_then(Value::as_array) {
            return a.iter().map(|x| self.real(x)).collect();
        }
        (0..)
            .map_while(|i| d.get(&format!("NS.object.{i}")))
            .map(|x| self.real(x))
            .collect()
    }

    /// The value of `key` in an archived dictionary.
    fn entry<'a>(&'a self, v: &'a Value, key: &str) -> Option<&'a Value> {
        let d = self.real(v).as_dictionary()?;
        let same = |k: &Value| self.text(k).as_deref() == Some(key);
        if let (Some(keys), Some(vals)) = (
            d.get("NS.keys").and_then(Value::as_array),
            d.get("NS.objects").and_then(Value::as_array),
        ) {
            let i = keys.iter().position(same)?;
            return Some(self.real(vals.get(i)?));
        }
        let mut i = 0;
        while let Some(k) = d.get(&format!("NS.key.{i}")) {
            if same(k) {
                return Some(self.real(d.get(&format!("NS.object.{i}"))?));
            }
            i += 1;
        }
        self.get(v, key)
    }

    fn text(&self, v: &Value) -> Option<String> {
        let v = self.real(v);
        if let Some(s) = v.as_string() {
            return (s != "$null").then(|| s.to_owned());
        }
        let d = v.as_dictionary()?;
        if let Some(s) = d.get("NS.string").and_then(|s| self.real(s).as_string()) {
            return Some(s.to_owned());
        }
        Some(String::from_utf8_lossy(d.get("NS.bytes")?.as_data()?).into_owned())
    }

    fn data<'a>(&'a self, v: &'a Value, key: &str) -> &'a [u8] {
        let Some(v) = self.get(v, key) else {
            return &[];
        };
        v.as_data()
            .or_else(|| v.as_dictionary()?.get("NS.data")?.as_data())
            .unwrap_or_default()
    }

    fn class(&self, v: &Value) -> String {
        let name = self
            .path(v, &["$class", "$classname"])
            .and_then(|v| self.text(v));
        name.map_or(String::new(), |n| {
            n.rsplit('.').next().unwrap_or("").to_owned()
        })
    }

    fn number(&self, v: &Value, key: &str) -> Option<f64> {
        number(self.get(v, key)?)
    }

    fn color(&self, v: &Value) -> Option<RgbaColor> {
        let part = |k: &str| self.number(v, k);
        let a = part("UIAlpha").unwrap_or(1.0);
        if let Some(w) = part("UIWhite") {
            return Some(rgba([w, w, w, a]));
        }
        Some(rgba([part("UIRed")?, part("UIGreen")?, part("UIBlue")?, a]))
    }
}

fn number(v: &Value) -> Option<f64> {
    v.as_real()
        .or_else(|| v.as_signed_integer().map(|i| i as f64))
        .or_else(|| v.as_unsigned_integer().map(|i| i as f64))
        .filter(|n| n.is_finite())
}

fn rgba(c: [f64; 4]) -> RgbaColor {
    let [r, g, b, a] = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
    RgbaColor::rgb(r, g, b).with_alpha(a)
}

/// The numbers in `{12, 3.5}` or `{{1, 2}, {3, 4}}`.
fn numbers(s: &str) -> Vec<f64> {
    s.split(['{', '}', ',', ' '])
        .filter_map(|p| p.parse().ok())
        .filter(|n: &f64| n.is_finite())
        .collect()
}

fn floats(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

fn points(v: Option<&Value>) -> Vec<(f64, f64)> {
    let pair = |p: &Value| {
        let p = p.as_array()?;
        Some((number(p.first()?)?, number(p.get(1)?)?))
    };
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(pair).collect())
        .unwrap_or_default()
}

// ---- pages --------------------------------------------------------------------------------------

/// Where a page lies on the long sheet.
struct Slot {
    top: f64,
    end: f64,
    /// Empty space above a PDF page.
    gap: f64,
    scale: f64,
}

struct Sheet {
    width: f64,
    slots: Vec<Slot>,
}

impl Sheet {
    fn page_at(&self, y: f64) -> usize {
        self.slots
            .iter()
            .position(|s| y < s.end)
            .unwrap_or(self.slots.len().saturating_sub(1))
    }

    fn put(&self, page: usize, x: f64, y: f64) -> (f32, f32) {
        let s = &self.slots[page];
        // The paper begins a little to the left of zero.
        let x = (x + self.width * 20.0 / 768.0) * s.scale;
        (x as f32, ((y - s.top - s.gap) * s.scale) as f32)
    }
}

/// Something on the sheet that has no page yet.
enum Mark {
    /// Points with their widths.
    Line {
        points: Vec<(f64, f64, f64)>,
        color: RgbaColor,
        marker: bool,
        pencil: Option<f32>,
        dash: DashStyle,
    },
    Shape {
        kind: ShapeKind,
        points: Vec<(f64, f64)>,
        color: RgbaColor,
        fill: Option<RgbaColor>,
        width: f64,
        dash: DashStyle,
    },
}

type Transform = [f64; 6];
const SAME: Transform = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn moved(t: &Transform, (x, y): (f64, f64)) -> (f64, f64) {
    (t[0] * x + t[2] * y + t[4], t[1] * x + t[3] * y + t[5])
}

fn growth(t: &Transform) -> f64 {
    (t[0] * t[3] - t[1] * t[2]).abs().sqrt()
}

fn dash_of(v: Option<&Value>) -> DashStyle {
    match v
        .and_then(Value::as_dictionary)
        .and_then(|d| number(d.get("pattern")?))
    {
        Some(1.0) => DashStyle::Dashed,
        Some(2.0) => DashStyle::Dotted,
        _ => DashStyle::Solid,
    }
}

fn plain(bytes: &[u8]) -> Option<Dictionary> {
    Value::from_reader(Cursor::new(bytes))
        .ok()?
        .into_dictionary()
}

/// Everything drawn in one part of the overlay. Groups hold parts of their own.
fn drawn(doc: &Doc, hash: &Value, t: &Transform, depth: usize, out: &mut Vec<Mark>) {
    let xy = floats(doc.data(hash, "curvespoints"));
    let counts = doc.data(hash, "curvesnumpoints").as_chunks::<4>().0;
    let widths = floats(doc.data(hash, "curveswidth"));
    let part = floats(doc.data(hash, "curvesfractionalwidths"));
    let colors = doc.data(hash, "curvescolors").as_chunks::<4>().0;
    let styles = doc.data(hash, "curvesstyles");
    let forces = floats(doc.data(hash, "curvesforces"));
    let ids = doc.data(hash, "curveUUIDs").as_chunks::<16>().0;
    let dashes = plain(doc.data(hash, "dashStyles"));
    let dashes = dashes
        .as_ref()
        .and_then(|d| d.get("objectPatterns")?.as_dictionary());
    // The eraser leaves several curves of one stroke; the tools are counted by stroke.
    let by_stroke = ids.len() == counts.len() && styles.len() != counts.len();
    let (mut at, mut anchor, mut stroke) = (0usize, 0usize, 0usize);
    for (i, n) in counts.iter().enumerate() {
        let n = i32::from_le_bytes(*n).max(0) as usize;
        if by_stroke && i > 0 && ids[i] != ids[i - 1] {
            stroke += 1;
        } else if !by_stroke {
            stroke = i;
        }
        let Some(p) = xy.get(at * 2..(at + n) * 2) else {
            break;
        };
        at += n;
        let p: Vec<(f64, f64)> = p
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| moved(t, (f64::from(c[0]), f64::from(c[1]))))
            .collect();
        let curved = n % 3 == 1;
        let anchors = if curved { n / 3 + 1 } else { n };
        let own: Vec<f64> = (anchor..anchor + anchors)
            .map(|k| f64::from(part.get(k).copied().unwrap_or(1.0)).clamp(0.0, 8.0))
            .collect();
        let force = forces.get(anchor..anchor + anchors).unwrap_or_default();
        let force = force.iter().sum::<f32>() / force.len().max(1) as f32;
        anchor += anchors;
        if p.is_empty() || p.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
            continue;
        }
        let width = f64::from(widths.get(i).copied().unwrap_or(1.0)).clamp(0.05, 500.0) * growth(t);
        let [r, g, b, a] = colors.get(i).copied().unwrap_or([0, 0, 0, 255]);
        let style = styles.get(stroke).copied();
        if style == Some(6) {
            continue; // Notability does not show these either.
        }
        let marker = style == Some(4) || style.is_none() && a < 200;
        let mut line = vec![(p[0].0, p[0].1, own[0] * width)];
        if curved {
            for (k, c) in p[1..].as_chunks::<3>().0.iter().enumerate() {
                let from = p[k * 3];
                let size = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
                let long = size(from, c[0]) + size(c[0], c[1]) + size(c[1], c[2]);
                let steps = (long / 3.0).ceil().clamp(1.0, 24.0) as usize;
                for s in 1..=steps {
                    let u = s as f64 / steps as f64;
                    let v = 1.0 - u;
                    let w = [v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u];
                    let of = |g: fn(&(f64, f64)) -> f64| {
                        w[0] * g(&from) + w[1] * g(&c[0]) + w[2] * g(&c[1]) + w[3] * g(&c[2])
                    };
                    let wide = own[k] * v + own[k + 1] * u;
                    line.push((of(|p| p.0), of(|p| p.1), wide * width));
                }
            }
        } else {
            line.extend(
                p.iter()
                    .zip(&own)
                    .skip(1)
                    .map(|(p, w)| (p.0, p.1, w * width)),
            );
        }
        let dash = dash_of(dashes.and_then(|d| d.get(&stroke.to_string())));
        let color = RgbaColor::rgb(r, g, b).with_alpha(a);
        out.push(Mark::Line {
            points: line,
            color,
            marker,
            pencil: (style == Some(5)).then_some(force),
            dash,
        });
    }
    if let Some(all) = plain(doc.data(hash, "shapes")) {
        shapes(&all, t, out);
    }
    if depth > 8 {
        return;
    }
    for g in doc.list(doc.get(hash, "groupsArrays")) {
        let bytes = g.as_data().or_else(|| {
            g.as_dictionary()
                .and_then(|d| doc.real(d.get("NS.data")?).as_data())
        });
        let Some(g) = bytes.and_then(plain) else {
            continue;
        };
        let Some(g) = g.get("inkGroup").and_then(Value::as_dictionary) else {
            continue;
        };
        let own: Vec<f64> = g
            .get("transform")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(number).collect())
            .unwrap_or_default();
        let own: Transform = own.try_into().unwrap_or(SAME);
        // First the group's own place, then the one around it.
        let (a, b) = (moved(t, (own[4], own[5])), |x: f64, y: f64| {
            (t[0] * x + t[2] * y, t[1] * x + t[3] * y)
        });
        let ((p, q), (r, s)) = (b(own[0], own[1]), b(own[2], own[3]));
        let t = [p, q, r, s, a.0, a.1];
        for member in g
            .get("inkGroupObjects")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            members(member, &t, depth + 1, out);
        }
    }
}

/// A member of a group is an archive or a list of shapes, in a field whose name varies.
fn members(v: &Value, t: &Transform, depth: usize, out: &mut Vec<Mark>) {
    match v {
        Value::Data(b) => {
            if let Some(doc) = Doc::read(b) {
                drawn(&doc, &doc.root, t, depth, out);
            } else if let Some(d) = plain(b) {
                shapes(&d, t, out);
            }
        }
        Value::Dictionary(d) if d.contains_key("shapes") && d.contains_key("kinds") => {
            shapes(d, t, out);
        }
        Value::Dictionary(d) => d.values().for_each(|v| members(v, t, depth, out)),
        _ => {}
    }
}

fn shapes(all: &Dictionary, t: &Transform, out: &mut Vec<Mark>) {
    let of = |k: &str| {
        all.get(k)
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
    };
    for (kind, s) in of("kinds").iter().zip(of("shapes")) {
        let (Some(kind), Some(s)) = (kind.as_string(), s.as_dictionary()) else {
            continue;
        };
        let look = s.get("appearance").and_then(Value::as_dictionary);
        let color = |k: &str| {
            let c = look?.get(k)?.as_dictionary()?.get("rgba")?.as_array()?;
            let c: Vec<f64> = c.iter().filter_map(number).collect();
            Some(rgba(c.try_into().ok()?))
        };
        let ink = color("strokeColor").unwrap_or(RgbaColor::rgb(0, 0, 0));
        let width = look
            .and_then(|l| number(l.get("strokeWidth")?))
            .unwrap_or(1.0);
        let width = width.clamp(0.05, 500.0) * growth(t);
        let dash = dash_of(look.and_then(|l| l.get("dashStyle")));
        let marker = look.and_then(|l| number(l.get("style")?)) == Some(4.0);
        let mut shape = |kind: ShapeKind, points: Vec<(f64, f64)>| {
            let points = points.into_iter().map(|p| moved(t, p)).collect();
            let fill = color("fillColor");
            out.push(Mark::Shape {
                kind,
                points,
                color: ink,
                fill,
                width,
                dash,
            });
        };
        let corners = || {
            points(
                s.get("rotatedRect")
                    .and_then(|r| r.as_dictionary()?.get("corners")),
            )
        };
        match kind {
            "line" => {
                let end = |k: &str| {
                    let a = s.get(k)?.as_array()?;
                    Some((number(a.first()?)?, number(a.get(1)?)?))
                };
                let (Some(a), Some(b)) = (end("startPt"), end("endPt")) else {
                    continue;
                };
                if let Some(c) = end("controlPoint1") {
                    let line = (0..=24).map(|i| {
                        let u = f64::from(i) / 24.0;
                        let v = 1.0 - u;
                        let f = |a: f64, c: f64, b: f64| v * v * a + 2.0 * v * u * c + u * u * b;
                        let p = moved(t, (f(a.0, c.0, b.0), f(a.1, c.1, b.1)));
                        (p.0, p.1, width)
                    });
                    out.push(Mark::Line {
                        points: line.collect(),
                        color: ink,
                        marker,
                        pencil: None,
                        dash,
                    });
                } else {
                    shape(ShapeKind::Line, vec![a, b]);
                }
            }
            "circle" | "ellipse" => {
                let c = corners();
                let [a, b, c, d] = c[..] else { continue };
                let straight = (a.0 - b.0).abs() < 0.01 || (a.1 - b.1).abs() < 0.01;
                if straight && t[1].abs() < 1e-6 {
                    let kind = if kind == "circle" {
                        ShapeKind::Circle
                    } else {
                        ShapeKind::Ellipse
                    };
                    let low = (a.0.min(c.0), a.1.min(c.1));
                    shape(kind, vec![low, (a.0.max(c.0), a.1.max(c.1))]);
                } else {
                    let mid = ((a.0 + c.0) / 2.0, (a.1 + c.1) / 2.0);
                    let (u, v) = (
                        ((b.0 - a.0) / 2.0, (b.1 - a.1) / 2.0),
                        ((d.0 - a.0) / 2.0, (d.1 - a.1) / 2.0),
                    );
                    let ring = (0..48).map(|i| {
                        let (s, c) = (f64::from(i) * std::f64::consts::TAU / 48.0).sin_cos();
                        (mid.0 + u.0 * c + v.0 * s, mid.1 + u.1 * c + v.1 * s)
                    });
                    shape(ShapeKind::Polygon, ring.collect());
                }
            }
            // What the eraser left of a shape.
            "partialshape" => {
                let path = s
                    .get("outlinePath")
                    .and_then(Value::as_data)
                    .unwrap_or_default();
                for piece in pieces(path) {
                    let points = piece
                        .into_iter()
                        .map(|p| moved(t, p))
                        .map(|p| (p.0, p.1, width));
                    out.push(Mark::Line {
                        points: points.collect(),
                        color: ink,
                        marker,
                        pencil: None,
                        dash,
                    });
                }
            }
            _ => {
                let p = points(s.get("points"));
                if p.len() > 1 {
                    shape(ShapeKind::Polygon, p);
                }
            }
        }
    }
}

/// The lines of an archived path.
fn pieces(b: &[u8]) -> Vec<Vec<(f64, f64)>> {
    let mut out: Vec<Vec<(f64, f64)>> = Vec::new();
    let Some(n) = b.get(4..8) else { return out };
    let n = u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize;
    let Some((kinds, rest)) = b[8..].split_at_checked(n) else {
        return out;
    };
    let mut at = rest
        .as_chunks::<16>()
        .0
        .iter()
        .map(|c| {
            let f = |i: usize| f64::from_le_bytes(std::array::from_fn(|k| c[i + k]));
            (f(0), f(8))
        })
        .filter(|p| p.0.is_finite() && p.1.is_finite());
    for kind in kinds {
        let mut next = || at.next();
        match kind {
            0 => out.push(next().into_iter().collect()),
            1 => {
                if let (Some(l), Some(p)) = (out.last_mut(), next()) {
                    l.push(p);
                }
            }
            2 | 3 => {
                let (a, b) = (next(), next());
                let c = if *kind == 3 { next() } else { b };
                if let (Some(l), Some(a), Some(b), Some(c)) = (out.last_mut(), a, b, c)
                    && let Some(&from) = l.last()
                {
                    for i in 1..=12 {
                        let u = f64::from(i) / 12.0;
                        let v = 1.0 - u;
                        let f = |f: f64, a: f64, b: f64, c: f64| {
                            if *kind == 3 {
                                v * v * v * f
                                    + 3.0 * v * v * u * a
                                    + 3.0 * v * u * u * b
                                    + u * u * u * c
                            } else {
                                v * v * f + 2.0 * v * u * a + u * u * c
                            }
                        };
                        l.push((f(from.0, a.0, b.0, c.0), f(from.1, a.1, b.1, c.1)));
                    }
                }
            }
            _ => {
                if let Some(l) = out.last_mut()
                    && let Some(&first) = l.first()
                {
                    l.push(first);
                }
            }
        }
    }
    out.retain(|l| !l.is_empty());
    out
}

// ---- text ---------------------------------------------------------------------------------------

/// One line, with the look of its first letter.
#[derive(Clone, PartialEq)]
struct Look {
    size: f32,
    color: RgbaColor,
    bold: bool,
    italic: bool,
    font: Option<String>,
    level: usize,
}

struct Line {
    text: String,
    look: Look,
}

/// The number of a point in a list: 1. A. a. 1. A. a.
fn point(level: usize, n: usize) -> String {
    let letter = |first: u8| char::from(first + ((n.max(1) - 1) % 26) as u8);
    match level % 3 {
        0 => format!("{n}. "),
        1 => format!("{}. ", letter(b'A')),
        _ => format!("{}. ", letter(b'a')),
    }
}

fn typed(doc: &Doc, rich: &Value) -> Vec<Line> {
    let Some(a) = doc.get(rich, "attributedString") else {
        return Vec::new();
    };
    let Some(text) = doc.entry(a, "stringKey").and_then(|t| doc.text(t)) else {
        return Vec::new();
    };
    // Where each run begins, counted as Apple does.
    let mut runs: Vec<(usize, &Value)> = doc
        .list(doc.entry(a, "subRangesKey"))
        .into_iter()
        .filter_map(|r| {
            let at = numbers(&doc.text(doc.entry(r, "subRangeRangeKey")?)?);
            Some((*at.first()? as usize, r))
        })
        .collect();
    runs.sort_by_key(|r| r.0);
    let mut at = 0;
    let mut out = Vec::new();
    for l in text.split('\n') {
        let run = runs
            .partition_point(|r| r.0 <= at)
            .checked_sub(1)
            .map(|i| runs[i].1);
        at += l.encode_utf16().count() + 1;
        let of = |part: &str, key: &str| {
            let run = run?;
            doc.entry(run, part)
                .and_then(|p| doc.entry(p, key))
                .or_else(|| doc.entry(run, key))
        };
        let number = |k: &str| {
            of("subRangeOtherAttributesKey", k)
                .and_then(number)
                .unwrap_or(0.0)
        };
        let color = run
            .and_then(|r| doc.text(doc.entry(r, "subRangeColorCrossPlatformKey")?))
            .and_then(|s| Some(rgba(numbers(&s).try_into().ok()?)))
            .or_else(|| doc.color(doc.entry(run?, "subRangeColorKey")?));
        let font = of("subRangeFontKey", "NSFontNameAttribute")
            .and_then(|v| doc.text(v))
            .unwrap_or_default();
        let look = font.to_lowercase();
        let family = font.split('-').next().unwrap_or("").to_owned();
        let level = number("indent-level").clamp(0.0, 12.0) as usize;
        let sign = match number("indent-decoration-style") as i32 {
            _ if l.trim().is_empty() => String::new(),
            1 => ["• ", "○ ", "▪ "][level % 3].to_owned(),
            2 => point(
                level,
                number("indent-decoration-number").clamp(1.0, 9999.0) as usize,
            ),
            3 if of("subRangeOtherAttributesKey", "checklist-checked")
                .is_some_and(|v| v.as_boolean() == Some(true) || self::number(v) == Some(1.0)) =>
            {
                "☑ ".to_owned()
            }
            3 => "☐ ".to_owned(),
            _ => String::new(),
        };
        out.push(Line {
            text: format!("{sign}{}", l.trim_end()),
            look: Look {
                size: of("subRangeFontKey", "NSFontSizeAttribute")
                    .and_then(self::number)
                    .unwrap_or(14.0)
                    .clamp(4.0, 400.0) as f32,
                color: color.unwrap_or(RgbaColor::rgb(20, 22, 26)),
                bold: look.contains("bold"),
                italic: look.contains("italic") || look.contains("oblique"),
                // The font of the iPad's own menus has the look of the app's own.
                font: Some(family)
                    .filter(|f| !f.is_empty() && !f.starts_with('.') && f != "HelveticaNeue"),
                level,
            },
        });
    }
    out
}

/// Boxes for lines of the same look, from `top` down. Gives the box and the page it is on.
fn boxes(
    lines: &[Line],
    sheet: &Sheet,
    left: f64,
    top: f64,
    wide: f64,
    grid: Option<f64>,
) -> Vec<(usize, TextBox)> {
    let mut out: Vec<(usize, TextBox)> = Vec::new();
    let mut y = top;
    let mut last: Option<(usize, &Look)> = None;
    for l in lines {
        let size = f64::from(l.look.size);
        let step = grid.map_or(size * 1.2, |g| (size * 1.2 / g).ceil() * g);
        let inside = left + l.look.level as f64 * 20.0;
        let per_line = ((wide - inside + left) / (size * 0.5)).max(4.0) as usize;
        let rows = l.text.chars().count().div_ceil(per_line).max(1) as f64;
        let n = sheet.page_at(y);
        let scale = sheet.slots[n].scale;
        // On ruled paper the letters stand on the line.
        let from = y + if grid.is_some() {
            step - size * 1.2
        } else {
            0.0
        };
        y += step * rows;
        if l.text.trim().is_empty() {
            last = None;
            continue;
        }
        if last == Some((n, &l.look))
            && let Some((_, b)) = out.last_mut()
        {
            b.text += "\n";
            b.text += &l.text;
            b.height += (step * rows * scale) as f32;
            if b.line_spacing == 1.0 {
                // The room between lines is above the letters.
                b.line_spacing = (step / (size * 1.2)) as f32;
                b.y -= ((step - size * 1.2) * scale) as f32;
            }
            continue;
        }
        last = Some((n, &l.look));
        let (x, top) = sheet.put(n, inside, from);
        out.push((
            n,
            TextBox {
                x,
                y: top,
                width: ((wide - inside + left) * scale) as f32,
                height: (size * 1.2 * rows * scale) as f32,
                text: l.text.clone(),
                font_size_pt: (size * scale * 72.0 / 25.4) as f32,
                line_spacing: 1.0,
                color: l.look.color,
                bold: l.look.bold,
                italic: l.look.italic,
                font: l.look.font.clone(),
                ..TextBox::default()
            },
        ));
    }
    out
}

// ---- what Notability read in the handwriting -----------------------------------------------------

/// A number of two bytes.
fn half(b: [u8; 2]) -> f64 {
    let v = u16::from_le_bytes(b);
    let sign = if v >> 15 == 1 { -1.0 } else { 1.0 };
    let (exponent, part) = (i32::from(v >> 10 & 31), f64::from(v & 1023));
    match exponent {
        0 => sign * part * 2f64.powi(-24),
        31 => f64::NAN,
        e => sign * (1.0 + part / 1024.0) * 2f64.powi(e - 15),
    }
}

/// A line as one would type it: formulas come as LaTeX between dollars.
fn typed_line(line: &str) -> String {
    let mut out = String::new();
    for (i, part) in line.split('$').enumerate() {
        if i % 2 == 0 {
            out += part;
            continue;
        }
        let mut tex = part.to_owned();
        for (from, to) in [
            ("\\rightarrow", "→"),
            ("\\left", ""),
            ("\\right", ""),
            ("\\cdot", "·"),
            ("\\times", "×"),
            ("\\ominus", "−"),
            ("\\oplus", "+"),
        ] {
            tex = tex.replace(from, to);
        }
        tex.retain(|c| !matches!(c, ' ' | '{' | '}' | '_' | '^' | '\\'));
        out += &tex;
    }
    out.trim().to_owned()
}

/// The lines of the handwriting index: page, words and where they are on it.
fn written(index: &[u8]) -> Vec<(usize, String, [f64; 4])> {
    let mut out = Vec::new();
    let Ok(all) = Value::from_reader(Cursor::new(index)) else {
        return out;
    };
    let pages = all
        .as_dictionary()
        .and_then(|d| d.get("pages")?.as_dictionary());
    for (key, page) in pages.into_iter().flatten() {
        // The first page is 1.
        let Some(n) = key.parse::<usize>().ok().and_then(|n| n.checked_sub(1)) else {
            continue;
        };
        let page = page.as_dictionary();
        let get = |k: &str| page.and_then(|p| p.get(k));
        let Some(text) = get("text").and_then(Value::as_string) else {
            continue;
        };
        let from: Vec<f64> = get("pageContentOrigin")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(number).collect())
            .unwrap_or_default();
        let &[left, top] = &from[..] else { continue };
        let places = get("characterRects").and_then(Value::as_data);
        let (places, _) = places.unwrap_or_default().as_chunks::<8>();
        let mut at = 0;
        for line in text.split('\n') {
            let end = at + line.encode_utf16().count();
            let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for r in places.get(at..end.min(places.len())).unwrap_or_default() {
                let [x, y, w, h] = [0, 2, 4, 6].map(|i| half([r[i], r[i + 1]]));
                if (x + y + w + h).is_finite() {
                    area[0] = area[0].min(left + x);
                    area[1] = area[1].min(top + y);
                    area[2] = area[2].max(left + x + w);
                    area[3] = area[3].max(top + y + h);
                }
            }
            at = end + 1;
            let line = typed_line(line);
            if area[2] > area[0] && !line.is_empty() {
                out.push((n, line, area));
            }
        }
    }
    out
}

// ---- all together -------------------------------------------------------------------------------

fn files(src: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let file = std::fs::File::open(src).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|_| "This is not a note from Notability".to_owned())?;
    let mut all = BTreeMap::new();
    let mut left = MAX_ALL;
    for i in 0..zip.len() {
        let Ok(f) = zip.by_index(i) else { continue };
        let name = crate::model::zip_names::text(f.name(), f.name_raw());
        let wanted = name.ends_with("Session.plist")
            || name.ends_with("HandwritingIndex/index.plist")
            || ["Images/", "PDFs/"].iter().any(|d| name.contains(d)) && !name.ends_with('/');
        if !wanted {
            continue;
        }
        let mut bytes = Vec::new();
        f.take(MAX_FILE.min(left) + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "The note is damaged".to_owned())?;
        if bytes.len() as u64 > MAX_FILE.min(left) {
            return Err("The note is too large".into());
        }
        left -= bytes.len() as u64;
        all.insert(name, bytes);
    }
    Ok(all)
}

pub fn convert(src: &Path, title: &str) -> Result<Converted, String> {
    if src
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ntb"))
    {
        return Err("Export it from Notability as “Note”: NTB files cannot be read yet".into());
    }
    let mut files = files(src)?;
    let session = files
        .keys()
        .filter(|n| n.rsplit('/').next() == Some("Session.plist"))
        .min_by_key(|n| n.matches('/').count())
        .cloned()
        .ok_or("This is not a note from Notability")?;
    let base = session.trim_end_matches("Session.plist").to_owned();
    let doc = Doc::read(&files[&session]).ok_or("The note is damaged")?;
    let rich = doc.get(&doc.root, "richText").ok_or("The note is empty")?;
    let mut warnings = Vec::new();
    let mut assets = NotebookAssets::default();

    let model = doc.get(&doc.root, "NBNoteTakingSessionDocumentPaperLayoutModelKey");
    let paper = model.and_then(|m| {
        let key = "documentPaperAttributes";
        doc.get(m, key).or_else(|| doc.get(m, "paperAttributes"))
    });
    let paper_text = |k: &str| {
        paper
            .and_then(|p| doc.text(doc.get(p, k)?))
            .unwrap_or_default()
    };
    let locked = paper_text("paperSizingBehavior");
    let locked = locked
        .strip_prefix("lockedWidth:")
        .and_then(|r| r.split(':').next()?.parse().ok());
    let width = doc
        .path(rich, &["reflowState", "pageWidthInDocumentCoordsKey"])
        .and_then(number)
        .or(locked)
        .filter(|w| (16.0..20_000.0).contains(w))
        .unwrap_or(if doc.get(rich, "reflowState").is_some() {
            565.0
        } else {
            768.0
        });

    // The PDFs, each once.
    let mut pdfs: BTreeMap<String, (String, Vec<(f32, f32)>)> = BTreeMap::new();
    let mut old_pdfs = std::collections::HashSet::new();
    for f in doc.list(doc.get(rich, "pdfFiles")) {
        let Some(name) = doc.get(f, "pdfFileName").and_then(|n| doc.text(n)) else {
            continue;
        };
        if doc.number(f, "version").unwrap_or(1.0) < 2.0 {
            old_pdfs.insert(name.clone());
        }
    }
    let layout = model
        .map(|m| doc.list(doc.get(m, "pageLayoutArray")))
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| doc.list(doc.get(rich, "pageLayoutArray")));
    let entries: Vec<Option<(String, usize)>> = layout
        .iter()
        .take(MAX_PAGES)
        .map(|e| {
            let page = doc
                .entry(e, "kPageLayoutPDFPageNumberKey")
                .and_then(number)?;
            let name = doc
                .entry(e, "kPageLayoutPDFFileNameKey")
                .and_then(|n| doc.text(n))
                .or_else(|| {
                    let f = doc.entry(e, "kPageLayoutPDFFileKey")?;
                    doc.text(doc.get(f, "pdfFileName")?)
                })?;
            (1.0..1e6)
                .contains(&page)
                .then_some((name, page as usize - 1))
        })
        .collect();
    for (name, _) in entries.iter().flatten() {
        if pdfs.contains_key(name) {
            continue;
        }
        let Some(bytes) = files.remove(&format!("{base}PDFs/{name}")) else {
            warnings.push(format!("The PDF {name} is not in the file"));
            continue;
        };
        let (sizes, bytes) = super::goodnotes::pdf_page_dims_mm(Arc::new(bytes));
        let key = if pdfs.is_empty() {
            "source.pdf".to_owned()
        } else {
            format!("notability_pdf_{}.pdf", pdfs.len())
        };
        assets.files.insert(key.clone(), bytes);
        pdfs.insert(name.clone(), (key, sizes));
    }

    let mut marks = Vec::new();
    if let Some(h) = doc
        .get(rich, "Handwriting Overlay")
        .and_then(|h| doc.get(h, "SpatialHash"))
    {
        drawn(&doc, h, &SAME, 0, &mut marks);
    }
    let mut media = doc.list(doc.get(rich, "mediaObjects"));
    media.sort_by_key(|m| doc.number(m, "zIndex").unwrap_or(0.0) as i64);
    let frame = |m: &Value| {
        let pair = |k: &str| {
            let v = numbers(&doc.text(doc.get(m, k)?)?);
            Some((*v.first()?, *v.get(1)?))
        };
        let (at, size) = (pair("documentOrigin")?, pair("unscaledContentSize")?);
        let ok = at.0.abs() < 1e7 && at.1.abs() < 1e7;
        (ok && size.0 > 0.0 && size.1 > 0.0).then_some((at, size))
    };
    let middle = |m: &Mark| {
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        let mut see = |y: f64| (lo, hi) = (lo.min(y), hi.max(y));
        match m {
            Mark::Line { points, .. } => points.iter().for_each(|p| see(p.1)),
            Mark::Shape { points, .. } => points.iter().for_each(|p| see(p.1)),
        }
        (lo + hi) / 2.0
    };
    let end = marks
        .iter()
        .map(&middle)
        .chain(
            media
                .iter()
                .filter_map(|m| frame(m))
                .map(|(at, size)| at.1 + size.1 / 2.0),
        )
        .fold(0.0, f64::max);

    // The pages: those that are listed, and as many more as the content needs.
    let plain_high = width * PAGE_RATIO;
    let plain_scale = f64::from(PAGE_MM) / width;
    let mut sheet = Sheet {
        width,
        slots: Vec::new(),
    };
    let mut pages = Vec::new();
    let theme = {
        let id = paper_text("paperIdentifier");
        let hex = id
            .rsplit('#')
            .next()
            .filter(|h| h.len() == 6 && id.contains('#'));
        match hex.and_then(|h| u32::from_str_radix(h, 16).ok()) {
            Some(0xff_ffff) | None => PaperTheme::White,
            Some(c) => {
                let [_, r, g, b] = c.to_be_bytes();
                let background = RgbaColor::rgb(r, g, b);
                let dark = u32::from(r) + u32::from(g) + u32::from(b) < 330;
                let ink = if dark { 235 } else { 25 };
                PaperTheme::Custom {
                    background,
                    foreground: RgbaColor::rgb(ink, ink, ink),
                }
            }
        }
    };
    let ruled = paper_text("lineStyle2");
    let legacy = paper_text("paperIdentifier");
    let legacy = legacy.strip_prefix("Legacy:").is_some_and(|n| n != "12");
    let template = {
        let mut parts = ruled.strip_prefix("Lines:").unwrap_or("").split(':');
        match (parts.next(), parts.next()) {
            (Some("true" | "1" | "YES"), Some("true" | "1" | "YES")) => PaperTemplate::Grid,
            (Some("true" | "1" | "YES"), _) => PaperTemplate::RuledWide,
            (_, Some("true" | "1" | "YES")) => PaperTemplate::RuledPlain,
            _ if legacy => PaperTemplate::RuledPlain,
            _ => PaperTemplate::Blank,
        }
    };
    let has_lines = template != PaperTemplate::Blank;
    let mut top = 0.0;
    let mut i = 0;
    while i < entries.len() || pages.is_empty() || (top < end && pages.len() < MAX_PAGES) {
        let mut page = Page::new(PaperSize::Custom, template, theme);
        let pdf = entries.get(i).and_then(Option::as_ref);
        let found = pdf.and_then(|(name, n)| {
            let (key, sizes) = pdfs.get(name)?;
            Some((name, key, *n, *sizes.get(*n)?))
        });
        let (high, gap, scale);
        if let Some((name, key, n, (w, h))) = found {
            page.set_template(PaperTemplate::Blank);
            page.theme = PaperTheme::White;
            (page.width_mm, page.height_mm) = (w, h);
            page.pdf_page_index = Some(n);
            page.pdf_asset = (key != "source.pdf").then(|| key.clone());
            let (w, h) = (f64::from(w), f64::from(h));
            // Old notes draw a PDF page as wide as it is on a sheet of 8.5 inches.
            let part = if old_pdfs.contains(name) {
                (w / 215.9).min(1.0)
            } else {
                1.0
            };
            scale = w / (width * part);
            (high, gap) = ((h / scale).ceil(), (h / scale).ceil() - h / scale);
        } else {
            (page.width_mm, page.height_mm) = (PAGE_MM, PAGE_MM * PAGE_RATIO as f32);
            (high, gap, scale) = (plain_high, 0.0, plain_scale);
        }
        sheet.slots.push(Slot {
            top,
            end: top + high,
            gap,
            scale,
        });
        top += high;
        pages.push(page);
        i += 1;
    }

    for m in marks {
        let n = sheet.page_at(middle(&m));
        let scale = sheet.slots[n].scale;
        let page = &mut pages[n];
        match m {
            Mark::Line {
                points,
                color,
                marker,
                pencil,
                dash,
            } => {
                let sum: f64 = points.iter().map(|p| p.2).sum();
                let mean = (sum / points.len() as f64).max(0.05);
                let varies = points.iter().any(|p| (p.2 / mean - 1.0).abs() > 0.15);
                let tool = match () {
                    () if marker => PenTool::Highlighter,
                    () if pencil.is_some() => PenTool::Pencil,
                    () if varies => PenTool::FountainPen,
                    () => PenTool::Fineliner,
                };
                let samples = points
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let (x, y) = sheet.put(n, p.0, p.1);
                        // The pressure with which the fountain pen writes this wide.
                        let pressure = ((p.2 / mean / 1.06 - 0.52) / 0.8).clamp(0.02, 1.0) as f32;
                        let pressure = match pencil {
                            Some(f) if f > 0.0 => (f / 2.0).clamp(0.08, 0.9),
                            _ if varies => pressure,
                            _ => 0.6,
                        };
                        StrokeSample {
                            x,
                            y,
                            pressure,
                            timestamp_ms: i as u64 * 8,
                            ..Default::default()
                        }
                    })
                    .collect();
                let mut s = Stroke::new(tool, color, (mean * scale) as f32, samples);
                s.dash = dash;
                page.strokes.push(s);
            }
            Mark::Shape {
                kind,
                points,
                color,
                fill,
                width,
                dash,
            } => {
                page.shapes.push(VectorShape {
                    kind,
                    points: points.iter().map(|p| sheet.put(n, p.0, p.1)).collect(),
                    stroke_color: color,
                    fill_color: fill.filter(|f| f.a > 0),
                    stroke_width_mm: (width * scale) as f32,
                    dash,
                    ..VectorShape::default()
                });
            }
        }
    }

    let mut skipped = 0;
    for (z, m) in media.iter().enumerate() {
        let Some((at, size)) = frame(m) else { continue };
        let n = sheet.page_at(at.1 + size.1 / 2.0);
        let scale = sheet.slots[n].scale;
        let (x, y) = sheet.put(n, at.0, at.1);
        let (w, h) = ((size.0 * scale) as f32, (size.1 * scale) as f32);
        // It says degrees, but they are radians.
        let turn = doc.number(m, "rotationDegrees").unwrap_or(0.0).to_degrees() as f32;
        let is_locked = doc
            .get(m, "locked")
            .and_then(Value::as_boolean)
            .unwrap_or(false);
        let page = &mut pages[n];
        match doc.class(m).as_str() {
            "ImageMediaObject" | "GifMediaObject" => match picture(&doc, m, &base, &files) {
                Some((ext, bytes, crop_uv)) => {
                    let id = uuid::Uuid::new_v4();
                    let asset_name = format!("img_{id}.{ext}");
                    assets.files.insert(asset_name.clone(), bytes);
                    page.images.push(PageImage {
                        id,
                        asset_name,
                        x,
                        y,
                        width: w,
                        height: h,
                        rotation_deg: turn,
                        crop_uv,
                        locked: is_locked,
                        ..PageImage::default()
                    });
                }
                None => skipped += 1,
            },
            "TextBlockMediaObject" => {
                let lines = doc
                    .get(m, "textStore")
                    .map(|s| typed(&doc, s))
                    .unwrap_or_default();
                let paper = doc.path(m, &["paperStyleObject", "paperColor"]);
                let paper = paper.and_then(|c| doc.color(c)).filter(|c| c.a > 0);
                let mut all = boxes(&lines, &sheet, at.0 + 5.0, at.1 + 2.0, size.0 - 10.0, None);
                if all.len() == 1 {
                    let b = &mut all[0].1;
                    (b.x, b.y, b.width, b.height, b.rotation_deg) = (x, y, w, h, turn);
                    b.background = paper;
                } else if let Some(color) = paper {
                    page.shapes.push(VectorShape {
                        kind: ShapeKind::Rectangle,
                        points: vec![(x, y), (x + w, y + h)],
                        stroke_color: color,
                        fill_color: Some(color),
                        ..VectorShape::default()
                    });
                }
                for (n, mut b) in all {
                    b.z = z as i32;
                    pages[n].text_boxes.push(b);
                }
            }
            "CanvasMediaObject" => {
                let paper = doc.path(m, &["paperStyleObject", "paperColor"]);
                page.sticky_notes.push(StickyNote {
                    x,
                    y,
                    width: w,
                    height: h,
                    color: paper
                        .and_then(|c| doc.color(c))
                        .unwrap_or(RgbaColor::rgb(255, 244, 142)),
                    ..StickyNote::default()
                });
            }
            "MathMediaObject" => {
                let Some(text) = doc.get(m, "latex").and_then(|t| doc.text(t)) else {
                    continue;
                };
                page.text_boxes.push(TextBox {
                    x,
                    y,
                    width: w,
                    height: h,
                    text: format!("${text}$"),
                    ..TextBox::default()
                });
            }
            _ => skipped += 1,
        }
    }
    // Text typed on the page itself begins at its top.
    let grid = has_lines.then(|| {
        let inches = ruled
            .rsplit(':')
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.25);
        f64::clamp(inches, 0.1, 2.0) * width / 8.5
    });
    let edge = width * 20.0 / 768.0;
    let top = if grid.is_some() { 0.0 } else { edge };
    for (n, b) in boxes(
        &typed(&doc, rich),
        &sheet,
        0.0,
        top,
        width - 2.0 * edge,
        grid,
    ) {
        pages[n].text_boxes.push(b);
    }
    if let Some(index) = files.get(&format!("{base}HandwritingIndex/index.plist")) {
        for (n, line, at) in written(index) {
            let (Some(page), Some(slot)) = (pages.get_mut(n), sheet.slots.get(n)) else {
                continue;
            };
            let at = at.map(|v| (v * slot.scale) as f32);
            page.ocr_spans.push(OcrSpan {
                text: line,
                bounds: Aabb {
                    min_x: at[0],
                    min_y: at[1],
                    max_x: at[2],
                    max_y: at[3],
                },
                confidence: 0.5,
            });
        }
    }
    if skipped > 0 {
        warnings.push(format!("{skipped} pictures or objects could not be read"));
    }
    if doc.get(&doc.root, "contentPlaybackEventManager").is_some()
        && !doc
            .list(doc.path(&doc.root, &["contentPlaybackEventManager", "recordings"]))
            .is_empty()
    {
        warnings.push("Recordings are not taken over".into());
    }

    // Notability adds empty pages at the end.
    let empty = |p: &Page| {
        p.pdf_page_index.is_none()
            && p.strokes.is_empty()
            && p.shapes.is_empty()
            && p.images.is_empty()
            && p.text_boxes.is_empty()
            && p.sticky_notes.is_empty()
    };
    while pages.len() > 1 && pages.last().is_some_and(empty) {
        pages.pop();
    }
    let mut nb = Notebook::new(
        title,
        None,
        CoverStyle::NoCover,
        PaperSize::Custom,
        template,
        theme,
    );
    nb.is_pdf_document = !pdfs.is_empty();
    nb.pages = pages;
    Ok(Converted {
        notebook: nb,
        assets,
        warnings,
    })
}

/// The file of a picture, and which part of it is shown.
#[allow(clippy::type_complexity)]
fn picture(
    doc: &Doc,
    m: &Value,
    base: &str,
    files: &BTreeMap<String, Vec<u8>>,
) -> Option<(&'static str, Vec<u8>, Option<[f32; 4]>)> {
    let figure = doc.get(m, "figure")?;
    let whole = doc.path(
        figure,
        &["FigureBackgroundObjectKey", "kImageObjectSnapshotKey"],
    );
    let copy = doc
        .get(figure, "contentSnapshot")
        .or_else(|| doc.get(m, "contentSnapshot"));
    let (is_whole, bytes) = [(true, whole), (false, copy)]
        .into_iter()
        .find_map(|(w, s)| {
            let name = doc.text(doc.get(s?, "relativePath")?)?;
            let bytes = files.get(&format!("{base}{name}")).or_else(|| {
                let last = name.rsplit('/').next()?;
                files.get(&format!("{base}Images/{last}"))
            })?;
            Some((w, bytes))
        })?;
    let kind = image::guess_format(bytes).ok()?;
    let size = image::ImageReader::with_format(Cursor::new(bytes), kind)
        .into_dimensions()
        .ok()?;
    let crop = doc
        .get(figure, "FigureCropRectKey")
        .and_then(|c| doc.text(c))
        .map(|c| numbers(&c))
        .filter(|c| is_whole && c.len() == 4 && c[2] > 0.5 && c[3] > 0.5)
        .map(|c| {
            let (w, h) = (f64::from(size.0), f64::from(size.1));
            [c[0] / w, c[1] / h, (c[0] + c[2]) / w, (c[1] + c[3]) / h]
                .map(|v| v.clamp(0.0, 1.0) as f32)
        })
        .filter(|c| c[2] > c[0] && c[3] > c[1])
        .filter(|c| c[0] > 0.002 || c[1] > 0.002 || c[2] < 0.998 || c[3] < 0.998);
    let flip = |k: &str| doc.get(m, k).and_then(Value::as_boolean).unwrap_or(false);
    let (across, down) = (flip("isFlippedHorizontal"), flip("isFlippedVertical"));
    let ext = match kind {
        image::ImageFormat::Jpeg => "jpg",
        image::ImageFormat::Png => "png",
        image::ImageFormat::Gif => "gif",
        image::ImageFormat::WebP => "webp",
        _ => "",
    };
    if !across && !down && !ext.is_empty() {
        return Some((ext, bytes.clone(), crop));
    }
    let mut img = image::load_from_memory_with_format(bytes, kind).ok()?;
    if across {
        img = img.fliph();
    }
    if down {
        img = img.flipv();
    }
    let crop = crop.map(|[a, b, c, d]| {
        let (a, c) = if across { (1.0 - c, 1.0 - a) } else { (a, c) };
        let (b, d) = if down { (1.0 - d, 1.0 - b) } else { (b, d) };
        [a, b, c, d]
    });
    let mut out = Vec::new();
    let opaque = !img.color().has_alpha();
    let (ext, format) = if opaque {
        ("jpg", image::ImageFormat::Jpeg)
    } else {
        ("png", image::ImageFormat::Png)
    };
    img.write_to(&mut Cursor::new(&mut out), format).ok()?;
    Some((ext, out, crop))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn uid(n: u64) -> Value {
        Value::Uid(plist::Uid::new(n))
    }

    fn dict(items: Vec<(&str, Value)>) -> Value {
        Value::Dictionary(items.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }

    fn f32s(v: &[f32]) -> Value {
        Value::Data(v.iter().flat_map(|f| f.to_le_bytes()).collect())
    }

    fn i32s(v: &[i32]) -> Value {
        Value::Data(v.iter().flat_map(|f| f.to_le_bytes()).collect())
    }

    fn packed(v: &Value) -> Vec<u8> {
        let mut out = Vec::new();
        v.to_writer_binary(&mut out).unwrap();
        out
    }

    /// A note with two strokes on the first two pages, a shape and a text box.
    fn note() -> Vec<u8> {
        let shape = dict(vec![
            ("kinds", Value::Array(vec!["line".into()])),
            (
                "shapes",
                Value::Array(vec![dict(vec![
                    ("startPt", Value::Array(vec![10.0.into(), 10.0.into()])),
                    ("endPt", Value::Array(vec![110.0.into(), 10.0.into()])),
                ])]),
            ),
        ]);
        let hash = dict(vec![
            (
                "curvespoints",
                f32s(&[
                    100.0, 100.0, 110.0, 100.0, 120.0, 100.0, 130.0, 100.0, 100.0, 835.0, 110.0,
                    835.0,
                ]),
            ),
            ("curvesnumpoints", i32s(&[4, 2])),
            ("curveswidth", f32s(&[2.0, 3.0])),
            ("curvesfractionalwidths", f32s(&[1.0, 0.5, 1.0, 1.0])),
            (
                "curvescolors",
                Value::Data(vec![255, 0, 0, 255, 255, 255, 0, 107]),
            ),
            ("curvesstyles", Value::Data(vec![3, 4])),
            ("shapes", Value::Data(packed(&shape))),
        ]);
        let objects = vec![
            "$null".into(),
            dict(vec![("richText", uid(2))]),
            dict(vec![
                ("Handwriting Overlay", dict(vec![("SpatialHash", uid(3))])),
                (
                    "reflowState",
                    dict(vec![("pageWidthInDocumentCoordsKey", 565.0.into())]),
                ),
                ("mediaObjects", dict(vec![("NS.object.0", uid(4))])),
            ]),
            hash,
            dict(vec![
                (
                    "$class",
                    dict(vec![("$classname", "TextBlockMediaObject".into())]),
                ),
                ("documentOrigin", "{50, 200}".into()),
                ("unscaledContentSize", "{200, 40}".into()),
                ("textStore", dict(vec![("attributedString", uid(5))])),
            ]),
            dict(vec![
                ("NS.keys", Value::Array(vec![uid(6)])),
                ("NS.objects", Value::Array(vec![uid(7)])),
            ]),
            "stringKey".into(),
            dict(vec![("NS.bytes", Value::Data("Grüezi 👋".into()))]),
        ];
        let all = dict(vec![
            ("$top", dict(vec![("$0", uid(1))])),
            ("$objects", Value::Array(objects)),
        ]);
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(
            "My note/Session.plist",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(&packed(&all)).unwrap();
        zip.finish().unwrap().into_inner()
    }

    fn read(bytes: &[u8]) -> Result<Converted, String> {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.note");
        std::fs::write(&p, bytes).unwrap();
        convert(&p, "A")
    }

    #[test]
    fn strokes_land_on_their_page_with_their_colour_and_width() {
        let c = read(&note()).unwrap();
        let p = &c.notebook.pages;
        assert_eq!(p.len(), 2);
        assert_eq!(
            (p[0].strokes.len(), p[1].strokes.len(), p[0].shapes.len()),
            (1, 1, 1)
        );
        assert_eq!(p[0].strokes[0].tool, PenTool::FountainPen);
        assert_eq!(p[1].strokes[0].tool, PenTool::Highlighter);
        assert_eq!(p[0].strokes[0].color, RgbaColor::rgb(255, 0, 0));
        // (100, 835) is 124.26, 101.21 points into the second page.
        let s = &p[1].strokes[0].samples[0];
        let pt = |mm: f32| mm * 72.0 / 25.4;
        assert!(
            (pt(s.x) - 124.26).abs() < 0.1 && (pt(s.y) - 101.21).abs() < 0.1,
            "{s:?}"
        );
        assert_eq!(p[0].text_boxes[0].text, "Grüezi 👋");
    }

    #[test]
    fn damaged_notes_do_no_harm() {
        let good = note();
        assert!(read(b"nonsense").is_err());
        for i in (0..good.len()).step_by(7) {
            let mut b = good.clone();
            b[i] ^= 0x5a;
            let _ = read(&b);
            let _ = read(&good[..i]);
        }
    }

    #[test]
    fn what_was_read_in_the_handwriting_can_be_found() {
        assert_eq!(half([0x16, 0x4e]), 24.34375);
        assert_eq!(half([0x6d, 0xc4]), -4.42578125);
        assert!(half([0, 0x7c]).is_nan());
        assert_eq!(typed_line("$H _{2} O \\left( 1 \\right)$"), "H2O(1)");
        assert_eq!(typed_line("Radius $1 4 0$ pm"), "Radius 140 pm");
        let letter = [0x16, 0x4e, 0x6d, 0xc4, 0xc8, 0x5b, 0x05, 0x50];
        let gap = [0, 0x7c, 0, 0x7c, 0, 0, 0, 0];
        let page = dict(vec![
            ("text", "ab\nc".into()),
            (
                "pageContentOrigin",
                Value::Array(vec![100.0.into(), 50.0.into()]),
            ),
            (
                "characterRects",
                Value::Data([letter, letter, gap, letter].concat()),
            ),
        ]);
        let all = dict(vec![("pages", dict(vec![("3", page), ("0", "x".into())]))]);
        let lines = written(&packed(&all));
        let words: Vec<_> = lines.iter().map(|l| (l.0, l.1.as_str())).collect();
        assert_eq!(words, [(2, "ab"), (2, "c")]);
        assert_eq!(lines[0].2[0], 124.34375);
    }

    /// `NOTESYS_NOTE` is a real note; the pages come out as a PDF beside it.
    #[test]
    #[ignore = "needs a real note"]
    fn a_real_note() {
        let Some(p) = std::env::var_os("NOTESYS_NOTE") else {
            return;
        };
        let p = Path::new(&p);
        let c = convert(p, "A").unwrap();
        for p in &c.notebook.pages {
            println!(
                "{} strokes, {} shapes, {} pictures, {} texts, {} sticky, {:?}",
                p.strokes.len(),
                p.shapes.len(),
                p.images.len(),
                p.text_boxes.len(),
                p.sticky_notes.len(),
                p.ocr_spans
                    .iter()
                    .map(|o| (&o.text, o.bounds.min_x as i32, o.bounds.min_y as i32))
                    .collect::<Vec<_>>()
            );
        }
        println!("{:?}", c.warnings);
        let all: Vec<usize> = (0..c.notebook.pages.len()).collect();
        crate::engine::pdf_io::export_notebook_to_pdf(
            &p.with_extension("pdf"),
            &c.notebook,
            &c.assets,
            &all,
        )
        .unwrap();
    }
}
