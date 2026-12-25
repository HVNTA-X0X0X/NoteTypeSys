//! Undoes arbitrary page shapes, such as creased, curled or tilted sheets, given a grid of points
//! that covers the page, and maps results back to the picture the page was found in.
use fusion_ocr_core::{Affine, ImageBuffer, Point2D, Result};

use crate::bend::Bend;

/// A page as a grid of points in the source picture, top row first.
#[derive(Debug, Clone)]
pub struct Mesh {
    points: Vec<Point2D>,
    columns: usize,
    rows: usize,
    /// Size of the flattened page.
    pub width: u32,
    pub height: u32,
}

impl Mesh {
    /// `None` unless `points` holds at least two full rows of at least two points. The flattened
    /// page keeps the resolution of the source, up to `max_side` pixels.
    pub fn new(points: Vec<Point2D>, columns: usize, max_side: u32) -> Option<Self> {
        let rows = points.len() / columns.max(1);
        if columns < 2 || rows < 2 || rows * columns != points.len() {
            return None;
        }
        let gap = |a: usize, b: usize| (points[a].x - points[b].x).hypot(points[a].y - points[b].y);
        let across: f32 = (0..points.len())
            .filter(|i| i % columns != 0)
            .map(|i| gap(i, i - 1))
            .sum();
        let down: f32 = (columns..points.len()).map(|i| gap(i, i - columns)).sum();
        let (w, h) = (across / rows as f32, down / columns as f32);
        if !(w.is_finite() && h.is_finite()) || w < 32.0 || h < 32.0 {
            return None;
        }
        let shrink = (max_side as f32 / w.max(h)).min(1.0);
        let (width, height) = ((w * shrink) as u32, (h * shrink) as u32);
        (width >= 32 && height >= 32).then_some(Self {
            points,
            columns,
            rows,
            width,
            height,
        })
    }

    /// Map a point of the flattened page to the source picture.
    pub fn apply(&self, p: Point2D) -> Point2D {
        let place = |v: f32, size: u32, n: usize| {
            let at = v * (n - 1) as f32 / (size.max(2) - 1) as f32;
            let cell = (at.max(0.0) as usize).min(n - 2);
            (cell, at - cell as f32)
        };
        let (c, fx) = place(p.x, self.width, self.columns);
        let (r, fy) = place(p.y, self.height, self.rows);
        let mix = |a: Point2D, b: Point2D, t: f32| {
            Point2D::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
        };
        let row = |r: usize| {
            mix(
                self.points[r * self.columns + c],
                self.points[r * self.columns + c + 1],
                fx,
            )
        };
        mix(row(r), row(r + 1), fy)
    }

    /// This mesh, found on `outer` as sampled at `width` x `height`, on the picture `outer` is on.
    pub fn within(&self, outer: &Mesh, width: u32, height: u32, max_side: u32) -> Option<Self> {
        let ratio = |a: u32, b: u32| (a - 1) as f32 / (b.max(2) - 1) as f32;
        let (kx, ky) = (ratio(outer.width, width), ratio(outer.height, height));
        let points = self
            .points
            .iter()
            .map(|p| outer.apply(Point2D::new(p.x * kx, p.y * ky)))
            .collect();
        Mesh::new(points, self.columns, max_side)
    }

    /// Resample the page from the picture at the given size.
    pub fn sample(&self, img: &ImageBuffer, width: u32, height: u32) -> Result<ImageBuffer> {
        let bpp = img.format.bytes_per_pixel();
        let mut out = Vec::with_capacity(width as usize * height as usize * bpp);
        let (kx, ky) = (
            (self.width - 1) as f32 / (width.max(2) - 1) as f32,
            (self.height - 1) as f32 / (height.max(2) - 1) as f32,
        );
        let (right, bottom) = (img.width - 1, img.height - 1);
        for y in 0..height {
            for x in 0..width {
                let p = self.apply(Point2D::new(x as f32 * kx, y as f32 * ky));
                let (px, py) = (p.x.clamp(0.0, right as f32), p.y.clamp(0.0, bottom as f32));
                let (x0, y0) = (px as u32, py as u32);
                let (fx, fy) = (px.fract(), py.fract());
                let (a, b) = (img.row(y0), img.row((y0 + 1).min(bottom)));
                let (i, j) = (x0 as usize * bpp, (x0 + 1).min(right) as usize * bpp);
                for c in 0..bpp {
                    let top = a[i + c] as f32 + (a[j + c] as f32 - a[i + c] as f32) * fx;
                    let low = b[i + c] as f32 + (b[j + c] as f32 - b[i + c] as f32) * fx;
                    out.push((top + (low - top) * fy).round() as u8);
                }
            }
        }
        ImageBuffer::new(width, height, img.format, out)
    }

    pub fn flatten(&self, img: &ImageBuffer) -> Result<ImageBuffer> {
        self.sample(img, self.width, self.height)
    }
}

#[derive(Debug, Clone)]
enum Step {
    Affine(Affine),
    Bend(Bend),
    Mesh(Mesh),
}

/// Maps the working image back to the caller's through everything that was done to the page.
#[derive(Debug, Clone, Default)]
pub struct PageMap {
    /// From the caller's image to the working image.
    steps: Vec<Step>,
}

impl From<Affine> for PageMap {
    fn from(m: Affine) -> Self {
        Self {
            steps: vec![Step::Affine(m)],
        }
    }
}

impl From<Mesh> for PageMap {
    fn from(m: Mesh) -> Self {
        Self {
            steps: vec![Step::Mesh(m)],
        }
    }
}

impl PageMap {
    pub fn apply(&self, p: Point2D) -> Point2D {
        self.steps.iter().rev().fold(p, |p, s| match s {
            Step::Affine(m) => m.apply(p),
            Step::Bend(b) => b.apply(p),
            Step::Mesh(m) => m.apply(p),
        })
    }

    /// The map that applies `m` before this one.
    pub fn after(mut self, m: &Affine) -> Self {
        match self.steps.last_mut() {
            Some(Step::Affine(last)) => *last = m.then(last),
            _ => self.steps.push(Step::Affine(*m)),
        }
        self
    }

    /// Turn the map of a bent page into that of its flattened version.
    pub fn flatten(&mut self, b: Bend) {
        self.steps.push(Step::Bend(b));
    }

    pub fn is_bent(&self) -> bool {
        self.steps.iter().any(|s| matches!(s, Step::Bend(_)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_core::PixelFormat;

    /// A sheet whose top edge starts at (40, 30), turned and curled.
    fn sheet(x: f32, y: f32) -> Point2D {
        Point2D::new(
            40.0 + 200.0 * x - 20.0 * y,
            30.0 + 260.0 * y + 40.0 * x + 25.0 * (x * 3.0).sin(),
        )
    }

    fn mesh() -> Mesh {
        let points =
            (0..21).flat_map(|r| (0..16).map(move |c| sheet(c as f32 / 15.0, r as f32 / 20.0)));
        Mesh::new(points.collect(), 16, 4000).unwrap()
    }

    #[test]
    fn curled_sheet_is_flattened_and_points_map_back() {
        let m = mesh();
        // One dark line that is level on the sheet.
        let mut d = vec![255u8; 300 * 400];
        for i in 0..4000 {
            let p = sheet(i as f32 / 4000.0, 0.5);
            for t in 0..4 {
                d[(p.y as usize + t) * 300 + p.x as usize] = 0;
            }
        }
        let img = ImageBuffer::new(300, 400, PixelFormat::Gray8, d).unwrap();
        let flat = m.flatten(&img).unwrap();
        assert_eq!((flat.width, flat.height), (m.width, m.height));
        let top = |x: u32| {
            (0..flat.height)
                .find(|&y| flat.row(y)[x as usize] < 128)
                .unwrap()
        };
        let (a, b) = (top(10), top(flat.width - 10));
        assert!(
            a.abs_diff(b) <= 3 && a.abs_diff(flat.height / 2) <= 4,
            "{a} {b}"
        );
        let p = m.apply(Point2D::new(0.0, 0.0));
        assert!((p.x - 40.0).abs() < 0.01 && (p.y - 30.0).abs() < 0.01);
    }

    #[test]
    fn meshes_and_affines_chain() {
        let outer = mesh();
        let (w, h) = (outer.width as f32 - 1.0, outer.height as f32 - 1.0);
        let corners = vec![
            Point2D::new(0.0, 0.0),
            Point2D::new(w, 0.0),
            Point2D::new(0.0, h),
            Point2D::new(w, h),
        ];
        let both = Mesh::new(corners, 2, 4000)
            .unwrap()
            .within(&outer, outer.width, outer.height, 4000)
            .unwrap();
        let (p, q) = (
            both.apply(Point2D::new(0.0, 0.0)),
            outer.apply(Point2D::new(0.0, 0.0)),
        );
        assert!((p.x - q.x).abs() < 0.01 && (p.y - q.y).abs() < 0.01);
        let back = PageMap::from(outer.clone())
            .after(&Affine::scale(2.0, 2.0))
            .after(&Affine::scale(0.5, 0.5));
        let (p, q) = (
            back.apply(Point2D::new(50.0, 60.0)),
            outer.apply(Point2D::new(50.0, 60.0)),
        );
        assert!((p.x - q.x).abs() < 0.01 && (p.y - q.y).abs() < 0.01);
        assert!(!back.is_bent());
    }

    #[test]
    fn broken_grids_are_refused() {
        assert!(Mesh::new(vec![Point2D::new(0.0, 0.0); 4], 2, 4000).is_none());
        assert!(Mesh::new(vec![Point2D::new(0.0, 0.0); 5], 2, 4000).is_none());
        assert!(Mesh::new(Vec::new(), 0, 4000).is_none());
    }
}
