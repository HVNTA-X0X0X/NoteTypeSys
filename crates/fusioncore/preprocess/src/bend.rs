//! Flattens pages whose text lines are curved, such as photos of open books.
use fusion_ocr_core::{ImageBuffer, Point2D, Result};

/// Distance between the columns for which the bend is stored.
const STEP: f32 = 8.0;

/// Vertical displacement that straightens the lines of a page.
///
/// The slope of the text at every column is a linear function of the height on the page, fitted to
/// all lines there. Following the slopes from a starting column gives the course of any line.
#[derive(Debug, Clone)]
pub struct Bend {
    /// Slope at the middle of the page and its change per pixel downwards, one pair per column.
    slopes: Vec<(f32, f32)>,
    middle: f32,
    start: usize,
}

impl Bend {
    /// Fit a bend to the centre lines of text lines. `None` if the page is flat enough to read or
    /// too few lines agree. `line_height` is that of the text.
    pub fn fit(lines: &[Vec<Point2D>], width: u32, height: u32, line_height: f32) -> Option<Self> {
        let window = (2.5 * line_height).max(3.0 * STEP);
        let middle = height as f32 / 2.0;
        let columns = (width as f32 / STEP).ceil() as usize + 1;
        // Slopes `(y, dy/dx)` of the lines crossing each column.
        let mut samples: Vec<Vec<(f32, f32)>> = vec![Vec::new(); columns];
        let mut used = 0;
        for line in lines {
            let (Some(a), Some(b)) = (line.first(), line.last()) else {
                continue;
            };
            if b.x - a.x < 8.0 * line_height {
                continue;
            }
            used += 1;
            for (i, s) in samples.iter_mut().enumerate() {
                let x = i as f32 * STEP;
                if x < a.x || x > b.x {
                    continue;
                }
                let near: Vec<(f32, f32)> = line
                    .iter()
                    .filter(|p| (p.x - x).abs() <= window)
                    .map(|p| (p.x, p.y))
                    .collect();
                if near.len() >= 4 {
                    let (slope, y) = regress(&near, x);
                    s.push((y, slope));
                }
            }
        }
        if used < 3 {
            return None;
        }
        let mut slopes: Vec<Option<(f32, f32)>> = samples
            .iter_mut()
            .map(|s| {
                if s.len() < 2 {
                    return None;
                }
                s.sort_by(|a, b| a.1.total_cmp(&b.1));
                let median = s[s.len() / 2].1;
                s.retain(|v| (v.1 - median).abs() < 0.15);
                let spread = s
                    .iter()
                    .fold((f32::MAX, 0.0f32), |(l, h), v| (l.min(v.0), h.max(v.0)));
                // Too few lines, or too close together, say nothing about the change downwards.
                if s.len() < 4 || spread.1 - spread.0 < 0.3 * height as f32 {
                    return Some((
                        s.iter().map(|v| v.1).sum::<f32>() / s.len().max(1) as f32,
                        0.0,
                    ));
                }
                let (change, at_middle) = regress(s, middle);
                Some((at_middle, change))
            })
            .collect();
        // Beyond the text the page continues as at its edge.
        let first = slopes.iter().position(Option::is_some)?;
        let last = slopes.iter().rposition(Option::is_some)?;
        for i in 0..slopes.len() {
            if slopes[i].is_none() {
                slopes[i] = if i < first {
                    slopes[first]
                } else if i > last {
                    slopes[last]
                } else {
                    slopes[i - 1]
                };
            }
        }
        let slopes: Vec<(f32, f32)> = slopes.into_iter().flatten().collect();
        let start = (first + last) / 2;
        let bend = Self {
            slopes,
            middle,
            start,
        };
        // How far a line in the middle of the page departs from a straight one.
        let path: Vec<(f32, f32)> = (first..=last)
            .map(|i| (i as f32 * STEP, bend.follow(i as f32 * STEP, middle)))
            .collect();
        let (slope, y0) = regress(&path, 0.0);
        let sag = path
            .iter()
            .map(|p| (p.1 - y0 - slope * p.0).abs())
            .fold(0.0, f32::max);
        (sag > 0.35 * line_height).then_some(bend)
    }

    /// Height at column `x` of the line that passes the starting column at height `y`.
    fn follow(&self, x: f32, y: f32) -> f32 {
        let slope = |i: usize, y: f32| {
            let (s, change) = self.slopes[i.min(self.slopes.len() - 1)];
            s + change * (y - self.middle)
        };
        let from = self.start as f32 * STEP;
        let steps = ((x - from).abs() / STEP).floor() as usize;
        let sign = if x < from { -1.0 } else { 1.0 };
        let mut y = y;
        let mut i = self.start;
        for _ in 0..steps {
            y += sign * STEP * slope(i, y);
            i = if sign < 0.0 {
                i.saturating_sub(1)
            } else {
                i + 1
            };
        }
        y + sign * ((x - from).abs() - steps as f32 * STEP) * slope(i, y)
    }

    /// Map a point of the flattened page to the bent one.
    pub fn apply(&self, p: Point2D) -> Point2D {
        Point2D::new(p.x, self.follow(p.x, p.y))
    }

    /// Resample a page so that its lines become straight. The size stays the same.
    pub fn flatten(&self, img: &ImageBuffer) -> Result<ImageBuffer> {
        let (w, h) = (img.width as usize, img.height as usize);
        let bpp = img.format.bytes_per_pixel();
        let mut out = vec![0u8; w * h * bpp];
        // Rows between two traced heights are interpolated.
        const ROWS: usize = 16;
        for x in 0..w {
            let traced: Vec<f32> = (0..=h / ROWS + 1)
                .map(|r| self.follow(x as f32, (r * ROWS) as f32))
                .collect();
            for y in 0..h {
                let (r, part) = (y / ROWS, (y % ROWS) as f32 / ROWS as f32);
                let sy =
                    (traced[r] + (traced[r + 1] - traced[r]) * part).clamp(0.0, (h - 1) as f32);
                let (y0, part) = (sy as usize, sy.fract());
                let (a, b) = (img.row(y0 as u32), img.row((y0 + 1).min(h - 1) as u32));
                for c in 0..bpp {
                    let (v0, v1) = (a[x * bpp + c] as f32, b[x * bpp + c] as f32);
                    out[(y * w + x) * bpp + c] = (v0 + (v1 - v0) * part).round() as u8;
                }
            }
        }
        ImageBuffer::new(img.width, img.height, img.format, out)
    }
}

/// Least-squares line through points: its slope, and its value at `x`.
fn regress(p: &[(f32, f32)], x: f32) -> (f32, f32) {
    let n = p.len().max(1) as f32;
    let (mx, my) = (
        p.iter().map(|p| p.0).sum::<f32>() / n,
        p.iter().map(|p| p.1).sum::<f32>() / n,
    );
    let (sxy, sxx) = p.iter().fold((0.0, 0.0), |(a, b), p| {
        (a + (p.0 - mx) * (p.1 - my), b + (p.0 - mx) * (p.0 - mx))
    });
    let slope = if sxx > 0.0 { sxy / sxx } else { 0.0 };
    (slope, my + slope * (x - mx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_core::PixelFormat;

    fn lines(f: impl Fn(f32) -> f32) -> Vec<Vec<Point2D>> {
        (0..6)
            .map(|i| {
                (5..75)
                    .map(|k| (k * 8) as f32)
                    .map(|x| Point2D::new(x, 60.0 + 50.0 * i as f32 + f(x)))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn curved_lines_become_level_and_points_map_back() {
        let curve = |x: f32| 60.0 * (x / 640.0).powi(3);
        let b = Bend::fit(&lines(curve), 640, 400, 20.0).unwrap();
        // One level line of the flattened page runs along one curve of the bent page.
        let offset = b.apply(Point2D::new(320.0, 200.0)).y - curve(320.0);
        for x in [60.0, 200.0, 450.0, 580.0] {
            let y = b.apply(Point2D::new(x, 200.0)).y;
            assert!((y - curve(x) - offset).abs() < 2.5, "{x}: {y}");
        }
        // A dark curve is flat after resampling.
        let mut d = vec![255u8; 640 * 400];
        for x in 0..640 {
            for t in 0..4 {
                d[(150 + t + curve(x as f32) as usize) * 640 + x] = 0;
            }
        }
        let flat = b
            .flatten(&ImageBuffer::new(640, 400, PixelFormat::Gray8, d).unwrap())
            .unwrap();
        let row = |x: usize| (0..400u32).filter(|&y| flat.row(y)[x] < 128).sum::<u32>() / 4;
        assert!(row(60).abs_diff(row(580)) <= 3, "{} {}", row(60), row(580));
    }

    #[test]
    fn straight_and_tilted_pages_are_left_alone() {
        assert!(Bend::fit(&lines(|_| 0.0), 640, 400, 20.0).is_none());
        assert!(Bend::fit(&lines(|x| 0.1 * x), 640, 400, 20.0).is_none());
        assert!(Bend::fit(&lines(|x| 0.1 * x)[..2], 640, 400, 20.0).is_none());
    }
}
