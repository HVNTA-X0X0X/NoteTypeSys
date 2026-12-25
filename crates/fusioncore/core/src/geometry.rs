use serde::{Deserialize, Serialize};

/// 2D point in image pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2D {
    pub x: f32,
    pub y: f32,
}

impl Point2D {
    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn scale(self, sx: f32, sy: f32) -> Self {
        Self {
            x: self.x * sx,
            y: self.y * sy,
        }
    }
}

/// 2D affine map `(x, y) -> (a*x + b*y + c, d*x + e*y + f)`, used to carry coordinates from the
/// rotated / scaled working image back to the caller's image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Affine {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 0.0,
        e: 1.0,
        f: 0.0,
    };

    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self {
            a: sx,
            b: 0.0,
            c: 0.0,
            d: 0.0,
            e: sy,
            f: 0.0,
        }
    }

    #[inline]
    pub fn apply(&self, p: Point2D) -> Point2D {
        Point2D::new(
            self.a * p.x + self.b * p.y + self.c,
            self.d * p.x + self.e * p.y + self.f,
        )
    }

    /// The map that applies `self` first and `next` second.
    pub fn then(&self, next: &Self) -> Self {
        Self {
            a: next.a * self.a + next.b * self.d,
            b: next.a * self.b + next.b * self.e,
            c: next.a * self.c + next.b * self.f + next.c,
            d: next.d * self.a + next.e * self.d,
            e: next.d * self.b + next.e * self.e,
            f: next.d * self.c + next.e * self.f + next.f,
        }
    }
}

/// Axis-aligned rectangle matching `Windows.Media.Ocr.OcrWord.BoundingRect`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    #[inline]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[inline]
    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    #[inline]
    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    #[inline]
    pub fn area(&self) -> f32 {
        self.width.max(0.0) * self.height.max(0.0)
    }

    #[inline]
    pub fn center(&self) -> Point2D {
        Point2D::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    /// The smallest rectangle around both.
    pub fn union(&self, other: &Rect) -> Rect {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Rect::new(
            x,
            y,
            self.right().max(other.right()) - x,
            self.bottom().max(other.bottom()) - y,
        )
    }

    pub fn iou(&self, other: &Rect) -> f32 {
        let ix0 = self.x.max(other.x);
        let iy0 = self.y.max(other.y);
        let ix1 = self.right().min(other.right());
        let iy1 = self.bottom().min(other.bottom());
        let inter = (ix1 - ix0).max(0.0) * (iy1 - iy0).max(0.0);
        if inter <= 0.0 {
            return 0.0;
        }
        let union = self.area() + other.area() - inter;
        if union <= 0.0 {
            0.0
        } else {
            inter / union
        }
    }
}

/// Four-point oriented bounding box matching
/// `Microsoft.Windows.AI.Imaging.RecognizedTextBoundingBox`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Quad {
    pub top_left: Point2D,
    pub top_right: Point2D,
    pub bottom_right: Point2D,
    pub bottom_left: Point2D,
}

impl Quad {
    pub const fn new(
        top_left: Point2D,
        top_right: Point2D,
        bottom_right: Point2D,
        bottom_left: Point2D,
    ) -> Self {
        Self {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }

    pub fn from_rect(rect: Rect) -> Self {
        Self {
            top_left: Point2D::new(rect.x, rect.y),
            top_right: Point2D::new(rect.right(), rect.y),
            bottom_right: Point2D::new(rect.right(), rect.bottom()),
            bottom_left: Point2D::new(rect.x, rect.bottom()),
        }
    }

    /// Axis-aligned enclosing rectangle (compatibility with `Windows.Media.Ocr`).
    pub fn bounding_rect(&self) -> Rect {
        let min_x = self
            .top_left
            .x
            .min(self.top_right.x)
            .min(self.bottom_right.x)
            .min(self.bottom_left.x);
        let max_x = self
            .top_left
            .x
            .max(self.top_right.x)
            .max(self.bottom_right.x)
            .max(self.bottom_left.x);
        let min_y = self
            .top_left
            .y
            .min(self.top_right.y)
            .min(self.bottom_right.y)
            .min(self.bottom_left.y);
        let max_y = self
            .top_left
            .y
            .max(self.top_right.y)
            .max(self.bottom_right.y)
            .max(self.bottom_left.y);
        Rect::new(
            min_x,
            min_y,
            (max_x - min_x).max(0.0),
            (max_y - min_y).max(0.0),
        )
    }

    /// Shoelace polygon area.
    pub fn area(&self) -> f32 {
        let pts = [
            self.top_left,
            self.top_right,
            self.bottom_right,
            self.bottom_left,
        ];
        let mut sum = 0.0f32;
        for i in 0..4 {
            let a = pts[i];
            let b = pts[(i + 1) % 4];
            sum += a.x * b.y - b.x * a.y;
        }
        (sum * 0.5).abs()
    }

    /// Top-edge skew angle in degrees.
    pub fn angle_degrees(&self) -> f32 {
        let dx = self.top_right.x - self.top_left.x;
        let dy = self.top_right.y - self.top_left.y;
        dy.atan2(dx).to_degrees()
    }

    /// IoU approximated on enclosing axis-aligned rectangles for fast NMS.
    pub fn iou(&self, other: &Quad) -> f32 {
        self.bounding_rect().iou(&other.bounding_rect())
    }

    /// Apply `f` to every corner.
    pub fn map(&self, f: impl Fn(Point2D) -> Point2D) -> Self {
        Self {
            top_left: f(self.top_left),
            top_right: f(self.top_right),
            bottom_right: f(self.bottom_right),
            bottom_left: f(self.bottom_left),
        }
    }

    /// Slice covering the fraction `[u0, u1]` of the text direction (`0` = left edge, `1` = right).
    pub fn sub_span(&self, u0: f32, u1: f32) -> Self {
        let lerp = |a: Point2D, b: Point2D, t: f32| {
            Point2D::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
        };
        let (u0, u1) = (u0.clamp(0.0, 1.0), u1.clamp(0.0, 1.0));
        Self {
            top_left: lerp(self.top_left, self.top_right, u0),
            top_right: lerp(self.top_left, self.top_right, u1),
            bottom_right: lerp(self.bottom_left, self.bottom_right, u1),
            bottom_left: lerp(self.bottom_left, self.bottom_right, u0),
        }
    }

    /// Length of the top and left edges (text length and text height for an upright line).
    pub fn side_lengths(&self) -> (f32, f32) {
        let d = |a: Point2D, b: Point2D| ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
        (
            d(self.top_left, self.top_right),
            d(self.top_left, self.bottom_left),
        )
    }

    pub fn scale(&self, sx: f32, sy: f32) -> Self {
        Self {
            top_left: self.top_left.scale(sx, sy),
            top_right: self.top_right.scale(sx, sy),
            bottom_right: self.bottom_right.scale(sx, sy),
            bottom_left: self.bottom_left.scale(sx, sy),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_rect_area_and_iou() {
        let q = Quad::from_rect(Rect::new(10.0, 20.0, 100.0, 40.0));
        assert_eq!(q.bounding_rect(), Rect::new(10.0, 20.0, 100.0, 40.0));
        assert!((q.area() - 4000.0).abs() < 1e-3);
        assert!((q.angle_degrees()).abs() < 1e-3);

        let q2 = Quad::from_rect(Rect::new(60.0, 20.0, 100.0, 40.0));
        let expected_iou = 2000.0 / 6000.0;
        assert!((q.iou(&q2) - expected_iou).abs() < 1e-3);
    }

    #[test]
    fn quad_angle_and_scale() {
        let q = Quad::new(
            Point2D::new(0.0, 0.0),
            Point2D::new(10.0, 10.0),
            Point2D::new(10.0, 20.0),
            Point2D::new(0.0, 10.0),
        );
        assert!((q.angle_degrees() - 45.0).abs() < 1e-2);
        let scaled = q.scale(2.0, 0.5);
        assert_eq!(scaled.top_right, Point2D::new(20.0, 5.0));
    }
}
