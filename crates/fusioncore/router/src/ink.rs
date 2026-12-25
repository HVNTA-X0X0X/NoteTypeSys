//! Reads pen strokes directly instead of a picture of the page.
//!
//! Ink that was scribbled out is dropped first. The rest is drawn without paper, ruling or colour,
//! at the size and pen width the recognizers read best, and every result names its strokes.
use fusion_ocr_core::{
    Affine, CancellationToken, ImageBuffer, LineStyle, OcrError, PixelFormat, Point2D, Quad,
    RecognizedLine, Rect, Result, SingleFlightGuard, Telemetry,
};
use fusion_ocr_document::{strokes_bounding_rect, Stroke};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::engine::FusionOcrEngine;
use crate::pipeline::map_line;
use fusion_ocr_preprocess::{to_dark_on_light, PageMap};

/// What the strokes are known to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InkKind {
    /// A page or part of one, with text and formulas.
    #[default]
    Page,
    /// Exactly one formula, for example from a formula input field.
    Formula,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InkLine {
    /// Text and position, in the coordinates of the strokes.
    pub line: RecognizedLine,
    pub stroke_ids: Vec<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecognizedInk {
    pub lines: Vec<InkLine>,
    /// Strokes that were scribbled out, and the scribbles themselves.
    pub scribbled_out: Vec<u64>,
    pub telemetry: Telemetry,
}

impl RecognizedInk {
    pub fn full_text(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl FusionOcrEngine {
    /// Read pen strokes, given in the order they were drawn with y pointing down.
    pub fn recognize_strokes(
        &mut self,
        strokes: &[Stroke],
        kind: InkKind,
        cancel: &CancellationToken,
    ) -> Result<RecognizedInk> {
        if strokes
            .iter()
            .flat_map(|s| &s.points)
            .any(|p| !p.x.is_finite() || !p.y.is_finite())
        {
            return Err(OcrError::InvalidOperation(
                "strokes hold coordinates that are not numbers".into(),
            ));
        }
        let gone = scribbled_out(strokes);
        let ink: Vec<Stroke> = strokes
            .iter()
            .zip(&gone)
            .filter(|(s, &g)| !g && !s.points.is_empty())
            .map(|(s, _)| s.clone())
            .collect();
        let scribbled = strokes
            .iter()
            .zip(&gone)
            .filter(|(_, &g)| g)
            .map(|(s, _)| s.id)
            .collect();
        let mut result = RecognizedInk {
            scribbled_out: scribbled,
            ..Default::default()
        };
        let Some(bounds) = strokes_bounding_rect(&ink) else {
            return Ok(result);
        };

        let busy = Arc::clone(&self.busy);
        let _guard = SingleFlightGuard::acquire(&busy)?;
        let mut lines: Vec<RecognizedLine> = match kind {
            InkKind::Page => {
                let (scale, pen) = page_scale(&ink, &bounds, self.config().max_image_dimension);
                let (img, back) = draw(&ink, &bounds, scale, pen)?;
                let read = self.analyse(&img, cancel)?.into_text();
                result.telemetry = read.telemetry;
                read.lines
                    .into_iter()
                    .map(|mut l| {
                        map_line(&mut l, &PageMap::from(back));
                        l
                    })
                    .collect()
            }
            InkKind::Formula => {
                let scale = FORMULA_SIDE / bounds.width.max(bounds.height);
                let (img, _) = draw(&ink, &bounds, scale, FORMULA_PEN)?;
                self.read_whole_formula(&img, bounds, &mut result.telemetry)?
                    .into_iter()
                    .collect()
            }
        };
        let mut ids = vec![Vec::new(); lines.len()];
        for s in &ink {
            let Some(b) = strokes_bounding_rect(std::slice::from_ref(s)) else {
                continue;
            };
            let gap = |l: &RecognizedLine| {
                let c = b.center();
                let dx = (l.rect.x - c.x).max(c.x - l.rect.right()).max(0.0);
                let dy = (l.rect.y - c.y).max(c.y - l.rect.bottom()).max(0.0);
                // Lines may overlap a little; the nearer middle decides then.
                dx + dy + 0.01 * (l.rect.center().y - c.y).abs()
            };
            let near = (0..lines.len()).min_by(|&i, &j| gap(&lines[i]).total_cmp(&gap(&lines[j])));
            if let Some(i) = near.filter(|&i| gap(&lines[i]) < lines[i].rect.height) {
                ids[i].push(s.id);
            }
        }
        result.lines = lines
            .drain(..)
            .zip(ids)
            .map(|(line, stroke_ids)| InkLine { line, stroke_ids })
            .collect();
        Ok(result)
    }

    /// Read a picture that holds exactly one formula, for example one the user has selected.
    /// `None` when nothing was read.
    pub fn recognize_formula(&mut self, image: &ImageBuffer) -> Result<Option<RecognizedLine>> {
        let busy = Arc::clone(&self.busy);
        let _guard = SingleFlightGuard::acquire(&busy)?;
        let bounds = Rect::new(0.0, 0.0, image.width as f32, image.height as f32);
        self.read_whole_formula(&to_dark_on_light(image)?, bounds, &mut Telemetry::default())
    }

    fn read_whole_formula(
        &mut self,
        img: &ImageBuffer,
        bounds: Rect,
        tm: &mut Telemetry,
    ) -> Result<Option<RecognizedLine>> {
        let (out, source) = self.read_formula(img, true, &mut usize::MAX.clone(), tm)?;
        if out.text.trim().is_empty() {
            return Ok(None);
        }
        let quad = Quad::from_rect(bounds);
        let mut line = RecognizedLine::new(
            out.text,
            quad,
            Vec::new(),
            LineStyle::MathDisplay,
            out.confidence,
            source,
        );
        line.latex = out.latex.or_else(|| Some(line.text.clone()));
        Ok(Some(line))
    }
}

/// Longer side of a drawn formula and its pen width. The formula model sees 448 pixels and learned
/// from strokes about four of those wide.
const FORMULA_SIDE: f32 = 896.0;
const FORMULA_PEN: f32 = 9.0;
/// Usual height of a stroke in the drawing of a page, and its pen width.
const LETTER_HEIGHT: f32 = 40.0;
const PAGE_PEN: f32 = 3.0;

/// Pixels per ink unit for a page, and the pen width in pixels.
fn page_scale(ink: &[Stroke], bounds: &Rect, max_side: u32) -> (f32, f32) {
    let mut heights: Vec<f32> = ink
        .iter()
        .filter_map(|s| strokes_bounding_rect(std::slice::from_ref(s)))
        .map(|b| b.height)
        .collect();
    heights.sort_by(f32::total_cmp);
    // Dots and dashes say nothing about the size of the letters.
    let tallest = heights[heights.len() * 9 / 10];
    heights.retain(|&h| h >= 0.25 * tallest);
    let usual = heights[heights.len() / 2].max(1e-3);
    let most = (max_side as f32 - 2.0 * MARGIN) / bounds.width.max(bounds.height);
    let scale = (LETTER_HEIGHT / usual).min(most);
    let shrink = scale * usual / LETTER_HEIGHT;
    (scale, (PAGE_PEN * shrink).max(1.0))
}

const MARGIN: f32 = 24.0;

/// Draw strokes black on white. Also returns the map from the drawing to the ink.
fn draw(ink: &[Stroke], bounds: &Rect, scale: f32, pen: f32) -> Result<(ImageBuffer, Affine)> {
    let margin = MARGIN + pen;
    let size = |n: f32| ((n * scale + 2.0 * margin).ceil() as usize).max(32);
    let (w, h) = (size(bounds.width), size(bounds.height));
    let mut px = vec![255u8; w * h];
    let place = |x: f32, y: f32| {
        Point2D::new(
            (x - bounds.x) * scale + margin,
            (y - bounds.y) * scale + margin,
        )
    };
    let r = pen / 2.0;
    for s in ink {
        let first = &s.points[..1];
        let from = first.iter().chain(&s.points);
        for (a, b) in from.zip(&s.points) {
            let (a, b) = (place(a.x, a.y), place(b.x, b.y));
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let len = (dx * dx + dy * dy).max(1e-6);
            let span = |u: f32, v: f32, n: usize| {
                (
                    (u.min(v) - r - 1.0).max(0.0) as usize,
                    ((u.max(v) + r + 2.0) as usize).min(n),
                )
            };
            let ((x0, x1), (y0, y1)) = (span(a.x, b.x, w), span(a.y, b.y, h));
            for y in y0..y1 {
                for x in x0..x1 {
                    let (qx, qy) = (x as f32 - a.x, y as f32 - a.y);
                    let t = ((qx * dx + qy * dy) / len).clamp(0.0, 1.0);
                    let far = (qx - t * dx).hypot(qy - t * dy);
                    let ink = (r + 0.5 - far).clamp(0.0, 1.0);
                    let v = &mut px[y * w + x];
                    *v = (*v).min((255.0 * (1.0 - ink)) as u8);
                }
            }
        }
    }
    let img = ImageBuffer::new(w as u32, h as u32, PixelFormat::Gray8, px)?;
    let mut back = Affine::scale(1.0 / scale, 1.0 / scale);
    let o = back.apply(Point2D::new(margin, margin));
    back.c += bounds.x - o.x;
    back.f += bounds.y - o.y;
    Ok((img, back))
}

/// For every stroke, whether it was scribbled out by a later one or is such a scribble.
///
/// A scribble runs back and forth over ink that was there before. Letters like `m` or `w` run back
/// and forth as well but not across other letters.
pub fn scribbled_out(strokes: &[Stroke]) -> Vec<bool> {
    let mut gone = vec![false; strokes.len()];
    let boxes: Vec<Option<Rect>> = strokes
        .iter()
        .map(|s| strokes_bounding_rect(std::slice::from_ref(s)))
        .collect();
    for i in 1..strokes.len() {
        let Some(area) = boxes[i] else { continue };
        if turns(&strokes[i]) < MIN_TURNS {
            continue;
        }
        let hull = convex_hull(&strokes[i]);
        let mut hit = Vec::new();
        let (mut crossed, mut covered) = (0, None::<Rect>);
        for j in (0..i).filter(|&j| !gone[j]) {
            let Some(b) = boxes[j] else { continue };
            let near = 0.35 * area.height;
            if b.x > area.right()
                || b.right() < area.x
                || b.y > area.bottom()
                || b.bottom() < area.y - near
            {
                continue;
            }
            let share = inside(&hull, &strokes[j]);
            // A stem or tail may stick out, and the dot of an i may lie outside altogether.
            let middle = b.center().x > area.x && b.center().x < area.right();
            if share >= 0.25 || middle && b.height < 0.3 * area.height {
                hit.push(j);
            }
            if share >= 0.6 {
                crossed += crossings(&strokes[i], &strokes[j]);
                covered = Some(covered.map_or(b, |c| c.union(&b)));
            }
        }
        let fills = covered.is_some_and(|c| {
            c.width.max(0.3 * c.height) >= 0.4 * area.width
                && c.height.max(0.3 * c.width) >= 0.25 * area.height
        });
        if fills && crossed >= MIN_CROSSINGS {
            gone[i] = true;
            hit.into_iter().for_each(|j| gone[j] = true);
        }
    }
    gone
}

const MIN_TURNS: usize = 4;
const MIN_CROSSINGS: usize = 5;

/// How often a stroke reverses, along whichever direction it does so most.
fn turns(s: &Stroke) -> usize {
    let along = |f: &dyn Fn(f32, f32) -> f32| {
        let v: Vec<f32> = s.points.iter().map(|p| f(p.x, p.y)).collect();
        let (lo, hi) = v
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), &x| (l.min(x), h.max(x)));
        // Sweeps vary in length, so a third of the whole width counts as one.
        let need = 0.35 * (hi - lo);
        let (mut n, mut dir, mut far) = (0, 0.0f32, v.first().copied().unwrap_or(0.0));
        for &x in &v {
            if dir == 0.0 {
                if (x - far).abs() > need {
                    dir = (x - far).signum();
                    far = x;
                }
            } else if (x - far) * dir > 0.0 {
                far = x;
            } else if (far - x) * dir > need {
                n += 1;
                dir = -dir;
                far = x;
            }
        }
        n
    };
    let d = std::f32::consts::FRAC_1_SQRT_2;
    let (a, b) = (along(&|x, _| x), along(&|_, y| y));
    a.max(b)
        .max(along(&|x, y| (x + y) * d))
        .max(along(&|x, y| (x - y) * d))
}

fn side(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

/// Corners of the hull, all turning the same way.
fn convex_hull(s: &Stroke) -> Vec<(f32, f32)> {
    let mut p: Vec<(f32, f32)> = s.points.iter().map(|p| (p.x, p.y)).collect();
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let chain = |points: &mut dyn Iterator<Item = (f32, f32)>| {
        let mut c: Vec<(f32, f32)> = Vec::new();
        for q in points {
            while c.len() >= 2 && side(c[c.len() - 2], c[c.len() - 1], q) <= 0.0 {
                c.pop();
            }
            c.push(q);
        }
        c.pop();
        c
    };
    let mut hull = chain(&mut p.iter().copied());
    hull.extend(chain(&mut p.iter().rev().copied()));
    hull
}

fn in_hull(hull: &[(f32, f32)], x: f32, y: f32) -> bool {
    hull.len() >= 3
        && (0..hull.len()).all(|i| side(hull[i], hull[(i + 1) % hull.len()], (x, y)) >= 0.0)
}

/// Share of the length of a stroke that lies inside the hull.
fn inside(hull: &[(f32, f32)], s: &Stroke) -> f32 {
    const PARTS: usize = 8;
    let (mut hit, mut all) = (0.0, 0.0);
    for w in s.points.windows(2) {
        let (dx, dy) = (w[1].x - w[0].x, w[1].y - w[0].y);
        let len = dx.hypot(dy) + 1e-6;
        let at = |i: usize| (i as f32 + 0.5) / PARTS as f32;
        let n = (0..PARTS)
            .filter(|&i| in_hull(hull, w[0].x + dx * at(i), w[0].y + dy * at(i)))
            .count();
        hit += len * n as f32 / PARTS as f32;
        all += len;
    }
    match s.points.first() {
        Some(p) if all == 0.0 => f32::from(u8::from(in_hull(hull, p.x, p.y))),
        _ => hit / all,
    }
}

fn crossings(a: &Stroke, b: &Stroke) -> usize {
    let mut n = 0;
    for u in a.points.windows(2) {
        let (p, q) = ((u[0].x, u[0].y), (u[1].x, u[1].y));
        for v in b.points.windows(2) {
            let (r, s) = ((v[0].x, v[0].y), (v[1].x, v[1].y));
            n += usize::from(
                (side(p, q, r) > 0.0) != (side(p, q, s) > 0.0)
                    && (side(r, s, p) > 0.0) != (side(r, s, q) > 0.0),
            );
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_document::StrokePoint;

    fn stroke(id: u64, p: &[(f32, f32)]) -> Stroke {
        let points = p
            .iter()
            .map(|&(x, y)| StrokePoint {
                x,
                y,
                timestamp_ms: 0,
                pressure: 0.5,
            })
            .collect();
        Stroke { id, points }
    }

    /// The word "ill" next to an "x".
    fn word() -> Vec<Stroke> {
        let mut s: Vec<Stroke> = (0..3)
            .map(|i| stroke(i, &[(10.0 * i as f32, 0.0), (10.0 * i as f32 + 1.0, 20.0)]))
            .collect();
        s.push(stroke(3, &[(60.0, 0.0), (75.0, 20.0)]));
        s.push(stroke(4, &[(75.0, 0.0), (60.0, 20.0)]));
        s
    }

    #[test]
    fn scribble_removes_what_it_covers_and_nothing_else() {
        let mut s = word();
        let zigzag: Vec<_> = (0..8)
            .map(|i| (if i % 2 == 0 { -4.0 } else { 26.0 }, 1.0 + 2.6 * i as f32))
            .collect();
        s.push(stroke(9, &zigzag));
        assert_eq!(scribbled_out(&s), [true, true, true, false, false, true]);
        // Written again in the same place afterwards.
        s.push(stroke(10, &[(5.0, 0.0), (6.0, 20.0)]));
        assert!(!scribbled_out(&s)[6]);
    }

    #[test]
    fn letters_that_zigzag_or_cross_are_kept() {
        let mut s = word();
        s.push(stroke(
            5,
            &[
                (80.0, 0.0),
                (84.0, 20.0),
                (88.0, 4.0),
                (92.0, 20.0),
                (96.0, 0.0),
                (99.0, 20.0),
            ],
        ));
        // A line through the word crosses it only once per letter.
        s.push(stroke(6, &[(-3.0, 10.0), (25.0, 10.0)]));
        assert!(scribbled_out(&s).iter().all(|g| !g));
    }

    #[test]
    fn drawing_maps_back_to_the_ink() {
        let ink = [stroke(0, &[(100.0, 50.0), (200.0, 90.0)])];
        let b = strokes_bounding_rect(&ink).unwrap();
        let (img, back) = draw(&ink, &b, 2.0, 4.0).unwrap();
        let m = (MARGIN + 4.0) as usize;
        assert!(img.row(m as u32)[m] < 10 && img.row(m as u32 + 30)[m] == 255);
        let p = back.apply(Point2D::new(m as f32, m as f32));
        assert!((p.x - 100.0).abs() < 0.01 && (p.y - 50.0).abs() < 0.01);
    }

    #[test]
    fn empty_or_broken_strokes_do_no_harm() {
        let mut e = FusionOcrEngine::new(Default::default());
        let c = CancellationToken::new();
        assert!(e
            .recognize_strokes(&[], InkKind::Page, &c)
            .unwrap()
            .lines
            .is_empty());
        assert!(e
            .recognize_strokes(&[stroke(1, &[])], InkKind::Page, &c)
            .unwrap()
            .lines
            .is_empty());
        assert!(e
            .recognize_strokes(&[stroke(1, &[(5.0, 5.0)])], InkKind::Page, &c)
            .is_ok());
        assert!(e
            .recognize_strokes(&[stroke(1, &[(f32::NAN, 5.0)])], InkKind::Page, &c)
            .is_err());
    }
}
