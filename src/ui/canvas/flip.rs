//! Turning a page as paper turns: the leaf rolls over a fold that runs from its lower corner to the
//! spine, with the next page on its back.
//!
//! Nothing is photographed for it. The page is drawn as always, its triangles are cut along the
//! fold and bent, so that letters and ink stay sharp at every zoom.

use egui::{Color32, Mesh, Pos2, Rect, Shape, TextureId, Vec2, epaint::Vertex, vec2};

use crate::ui::motion::Spring;

/// A page on its way.
#[derive(Clone, Copy, Debug)]
pub struct Flip {
    /// A page of the spread that was open, and one of the spread that will be.
    pub from: usize,
    pub to: usize,
    pub forward: bool,
    /// How far it has turned, from 0 to 1.
    pub at: Spring,
    /// Where it goes on its own; none while a finger holds it.
    pub goal: Option<f32>,
}

impl Flip {
    pub fn new(from: usize, to: usize) -> Self {
        Self {
            from,
            to,
            forward: to > from,
            at: Spring::new(0.0),
            goal: Some(1.0),
        }
    }

    /// Follow a finger that has pulled the page this far.
    pub fn hold(&mut self, at: f32, dt: f32) {
        let speed = (at - self.at.value) / dt.max(0.001);
        self.at.velocity += (speed - self.at.velocity) * 0.5;
        self.at.value = at;
        self.goal = None;
    }

    /// The finger lets go: true if the page goes over.
    pub fn release(&mut self) -> bool {
        let over = self.at.value + self.at.velocity * 0.15 > 0.2;
        self.goal = Some(if over { 1.0 } else { 0.0 });
        over
    }

    /// One frame further; false when it has arrived.
    pub fn step(&mut self, dt: f32) -> bool {
        let Some(goal) = self.goal else { return true };
        // Small steps, so that a slow frame does not slow the page down.
        for _ in 0..4 {
            self.at.step(goal, 0.62, 1.0, dt.min(0.12) / 4.0);
        }
        (self.at.value - goal).abs() > 0.003 || self.at.velocity.abs() > 0.05
    }

    /// How far the leaf has come from the right side to the left one.
    pub fn leaf(&self) -> f32 {
        let at = self.at.value.clamp(0.0, 1.0);
        if self.forward { at } else { 1.0 - at }
    }
}

/// A leaf in the middle of its turn. Points on it are measured from the spine and its top.
#[derive(Clone, Copy, Debug)]
pub struct Leaf {
    /// Top end of the spine.
    pub spine: Pos2,
    pub size: Vec2,
    /// Where the fold meets the lower edge.
    fold: f32,
    radius: f32,
    /// Direction from the fold to the free edge.
    way: Vec2,
    turned: f32,
}

const ARCS: usize = 20;

impl Leaf {
    pub fn new(spine: Pos2, size: Vec2, turned: f32) -> Self {
        let q = turned.clamp(0.0, 1.0);
        let left = 1.0 - q;
        let tilt = (0.46 * left).atan();
        Self {
            spine,
            size,
            fold: size.x * left,
            radius: (size.x * 0.11 * (left * 3.0).min(1.0) * (0.25 + q * 4.0).min(1.0)).max(0.01),
            way: vec2(tilt.cos(), tilt.sin()),
            turned: q,
        }
    }

    /// How far a point is beyond the fold.
    fn beyond(&self, p: Vec2) -> f32 {
        (p - vec2(self.fold, self.size.y)).dot(self.way)
    }

    fn half_turn(&self) -> f32 {
        std::f32::consts::PI * self.radius
    }

    /// Where a point of the leaf is seen.
    fn bent(&self, p: Vec2) -> Pos2 {
        let s = self.beyond(p);
        let along = if s <= 0.0 {
            s
        } else if s < self.half_turn() {
            self.radius * (s / self.radius).sin()
        } else {
            self.half_turn() - s
        };
        self.spine + p + self.way * (along - s)
    }

    /// Light on a point: less where the paper stands up.
    fn light(&self, s: f32, back: bool) -> f32 {
        let turn = (s / self.radius).clamp(0.0, std::f32::consts::PI);
        if back {
            1.0 - 0.26 * turn.sin().powi(2)
        } else {
            1.0 - 0.2 * turn.sin()
        }
    }

    /// The bounds of the strips, from the spine to the free edge.
    fn strips(&self) -> [f32; ARCS + 3] {
        std::array::from_fn(|i| match i {
            0 => f32::NEG_INFINITY,
            i if i == ARCS + 2 => f32::INFINITY,
            i => self.half_turn() * (i - 1) as f32 / ARCS as f32,
        })
    }

    /// The bent leaf with its shadows, from the lowest part to the highest. `front` and `back` are
    /// the pages as they lie flat on the right and on the left of the spine.
    pub fn shapes(&self, front: &[Mesh], back: &[Mesh], back_spine: f32) -> Vec<Shape> {
        let mut out = Vec::new();
        out.push(self.shadow_ahead());
        let bounds = self.strips();
        let mut parts: Vec<Vec<Mesh>> = vec![Vec::new(); ARCS + 2];
        // The first half of the roll shows its front, the rest its back.
        let half = 1 + ARCS / 2;
        let of_front = |p: Pos2| p - self.spine;
        let of_back = |p: Pos2| vec2(back_spine - p.x, p.y - self.spine.y);
        self.cut(front, of_front, &bounds, 0..half, false, &mut parts);
        self.cut(back, of_back, &bounds, half..ARCS + 2, true, &mut parts);
        for (i, part) in parts.into_iter().enumerate() {
            out.extend(part.into_iter().map(Shape::mesh));
            if i + 1 == half {
                out.push(self.shadow_below());
            }
        }
        out
    }

    fn cut(
        &self,
        meshes: &[Mesh],
        on_leaf: impl Fn(Pos2) -> Vec2,
        bounds: &[f32],
        strips: std::ops::Range<usize>,
        back: bool,
        parts: &mut [Vec<Mesh>],
    ) {
        for mesh in meshes {
            for corner in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [corner[0], corner[1], corner[2]].map(|i| {
                    let v = mesh.vertices[i as usize];
                    let at = on_leaf(v.pos);
                    Point {
                        at,
                        s: self.beyond(at),
                        uv: v.uv,
                        color: v.color,
                    }
                });
                let lo = self.strip(a.s.min(b.s).min(c.s)).max(strips.start);
                let hi = self.strip(a.s.max(b.s).max(c.s)).min(strips.end - 1);
                if lo > hi {
                    continue;
                }
                let tri = self.trimmed(Poly::new(a, b, c));
                for k in lo..=hi {
                    let (from, to) = (bounds[k], bounds[k + 1]);
                    let mut piece = tri;
                    if tri.points().iter().any(|p| p.s < from) {
                        piece = piece.clip(|p| p.s - from);
                    }
                    if tri.points().iter().any(|p| p.s > to) {
                        piece = piece.clip(|p| to - p.s);
                    }
                    self.put(piece.points(), mesh.texture_id, back, &mut parts[k]);
                }
            }
        }
    }

    /// The strip that a distance from the fold is in.
    fn strip(&self, s: f32) -> usize {
        if s < 0.0 {
            0
        } else {
            1 + ((s / self.half_turn() * ARCS as f32) as usize).min(ARCS)
        }
    }

    /// What hangs over the edge of the page is not on the paper.
    fn trimmed(&self, mut t: Poly) -> Poly {
        let size = self.size;
        let sides: [&dyn Fn(&Point) -> f32; 4] =
            [&|p| p.at.x, &|p| size.x - p.at.x, &|p| p.at.y, &|p| {
                size.y - p.at.y
            }];
        for side in sides {
            if t.points().iter().any(|p| side(p) < 0.0) {
                t = t.clip(side);
            }
        }
        t
    }

    fn put(&self, piece: &[Point], texture: TextureId, back: bool, part: &mut Vec<Mesh>) {
        if piece.len() < 3 {
            return;
        }
        if part.last().is_none_or(|m| m.texture_id != texture) {
            part.push(Mesh::with_texture(texture));
        }
        let Some(mesh) = part.last_mut() else { return };
        let first = mesh.vertices.len() as u32;
        mesh.vertices.extend(piece.iter().map(|p| Vertex {
            pos: self.bent(p.at),
            uv: p.uv,
            color: shaded(p.color, self.light(p.s, back)),
        }));
        for i in 1..piece.len() as u32 - 1 {
            mesh.add_triangle(first, first + i, first + i + 1);
        }
    }

    fn weight(&self) -> f32 {
        (self.turned * 6.0)
            .min((1.0 - self.turned) * 5.0)
            .clamp(0.0, 1.0)
    }

    /// The shadow of the roll on the page that comes into view.
    fn shadow_ahead(&self) -> Shape {
        let dark = Color32::from_black_alpha((62.0 * self.weight()) as u8);
        let wide = self.size.x * 0.14;
        let line = |s: f32| {
            [0.0, self.size.y].map(|y| {
                let x = self.fold + (s + (self.size.y - y) * self.way.y) / self.way.x;
                self.spine + vec2(x.clamp(0.0, self.size.x), y)
            })
        };
        let mut mesh = Mesh::default();
        for (s, color) in [
            (0.0, dark),
            (self.radius, dark),
            (self.radius + wide * 0.35, dark.gamma_multiply(0.36)),
            (self.radius + wide, Color32::TRANSPARENT),
        ] {
            row(&mut mesh, line(s), color);
        }
        Shape::mesh(mesh)
    }

    /// The shadow that the part which is over throws from its free edges.
    fn shadow_below(&self) -> Shape {
        const STEPS: usize = 14;
        let wide = self.size.x * 0.07;
        let mirror = |v: Vec2| v - self.way * (2.0 * v.dot(self.way));
        let mut mesh = Mesh::default();
        let mut edge = |from: Vec2, to: Vec2, out: Vec2, first: bool| {
            for i in 0..=STEPS {
                let p = from + (to - from) * (i as f32 / STEPS as f32);
                let over = (self.beyond(p) / self.half_turn() - 0.5).clamp(0.0, 1.0);
                let dark = Color32::from_black_alpha((46.0 * self.weight() * over) as u8);
                let at = self.bent(p);
                let n = mesh.vertices.len() as u32;
                mesh.colored_vertex(at, dark);
                mesh.colored_vertex(at + mirror(out) * wide, Color32::TRANSPARENT);
                if i > 0 || !first {
                    // The two edges share the shadow round their corner.
                    mesh.add_triangle(n - 2, n - 1, n);
                    mesh.add_triangle(n - 1, n, n + 1);
                }
            }
        };
        // Only as far as the paper is off the page.
        let corner = self.size;
        let off = self.half_turn() * 0.5;
        let x = (self.fold + off / self.way.x).clamp(0.0, corner.x);
        let along = (off - self.beyond(corner)) / self.way.y.max(0.001);
        let y = (corner.y + along).clamp(0.0, corner.y);
        edge(vec2(x, corner.y), corner, vec2(0.0, 1.0), true);
        edge(corner, vec2(corner.x, y), vec2(1.0, 0.0), false);
        Shape::mesh(mesh)
    }
}

fn row(mesh: &mut Mesh, ends: [Pos2; 2], color: Color32) {
    let n = mesh.vertices.len() as u32;
    for p in ends {
        mesh.colored_vertex(p, color);
    }
    if n >= 2 {
        mesh.add_triangle(n - 2, n - 1, n);
        mesh.add_triangle(n - 1, n, n + 1);
    }
}

fn shaded(c: Color32, light: f32) -> Color32 {
    let on = |v: u8| (f32::from(v) * light) as u8;
    Color32::from_rgba_premultiplied(on(c.r()), on(c.g()), on(c.b()), c.a())
}

#[derive(Clone, Copy, Debug)]
struct Point {
    at: Vec2,
    s: f32,
    uv: Pos2,
    color: Color32,
}

/// A triangle, or what is left of one that was cut up to six times.
#[derive(Clone, Copy)]
struct Poly {
    points: [Point; 9],
    len: usize,
}

impl Poly {
    fn new(a: Point, b: Point, c: Point) -> Self {
        let mut points = [a; 9];
        (points[1], points[2]) = (b, c);
        Self { points, len: 3 }
    }

    fn points(&self) -> &[Point] {
        &self.points[..self.len]
    }

    /// The part where `side` is not negative.
    fn clip(&self, side: impl Fn(&Point) -> f32) -> Self {
        let mut out = Self { len: 0, ..*self };
        let mut add = |p: Point| {
            if let Some(at) = out.points.get_mut(out.len) {
                *at = p;
                out.len += 1;
            }
        };
        for (i, p) in self.points().iter().enumerate() {
            let q = &self.points[(i + 1) % self.len];
            let (a, b) = (side(p), side(q));
            if a >= 0.0 {
                add(*p);
            }
            if (a >= 0.0) != (b >= 0.0) {
                let t = a / (a - b);
                add(Point {
                    at: p.at + (q.at - p.at) * t,
                    s: p.s + (q.s - p.s) * t,
                    uv: p.uv + (q.uv - p.uv) * t,
                    color: p.color.lerp_to_gamma(q.color, t),
                });
            }
        }
        out
    }
}

/// Takes what was drawn on a layer between two marks off it, as triangles.
pub fn taken(
    ctx: &egui::Context,
    layer: egui::LayerId,
    from: egui::layers::ShapeIdx,
    to: egui::layers::ShapeIdx,
) -> Vec<Mesh> {
    let shapes: Vec<_> = ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        (from.0..to.0)
            .map(|i| {
                let mut shape = egui::epaint::ClippedShape::new(Rect::NOTHING, Shape::Noop);
                list.mutate_shape(egui::layers::ShapeIdx(i), |s| std::mem::swap(s, &mut shape));
                shape
            })
            .collect()
    });
    ctx.tessellate(shapes, ctx.pixels_per_point())
        .into_iter()
        .filter_map(|p| match p.primitive {
            egui::epaint::Primitive::Mesh(m) => Some(m),
            _ => None,
        })
        .collect()
}

/// A sheet without anything on it.
pub fn blank(rect: Rect, color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.add_colored_rect(rect, color);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn leaf(turned: f32) -> Leaf {
        Leaf::new(pos2(500.0, 100.0), vec2(300.0, 400.0), turned)
    }

    fn area(shapes: &[Shape], texture: TextureId) -> f32 {
        let one = |m: &Mesh| {
            let at = |i: u32| m.vertices[i as usize].pos;
            let tris = m.indices.as_chunks::<3>().0.iter();
            tris.map(|t| {
                let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
                ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() * 0.5
            })
            .sum::<f32>()
        };
        shapes
            .iter()
            .map(|s| match s {
                Shape::Mesh(m) if m.texture_id == texture => one(m),
                _ => 0.0,
            })
            .sum()
    }

    #[test]
    fn a_leaf_starts_flat_on_the_right_and_ends_flat_on_the_left() {
        let (a, b) = (leaf(0.0), leaf(1.0));
        for p in [vec2(0.0, 0.0), vec2(120.0, 80.0), vec2(299.0, 390.0)] {
            assert!((a.bent(p) - (a.spine + p)).length() < 1.0, "{p:?}");
            let over = b.spine + vec2(-p.x, p.y);
            assert!((b.bent(p) - over).length() < 1.0, "{p:?}: {:?}", b.bent(p));
        }
    }

    #[test]
    fn the_paper_stays_at_the_spine_and_does_not_tear() {
        for i in 0..=100 {
            let l = leaf(i as f32 / 100.0);
            for y in 0..=40 {
                let y = y as f32 * 10.0;
                let at_spine = l.bent(vec2(0.0, y));
                assert!((at_spine - (l.spine + vec2(0.0, y))).length() < 0.05);
                let mut last = at_spine;
                for x in 1..=300 {
                    let p = l.bent(vec2(x as f32, y));
                    assert!((p - last).length() < 1.05, "{i} {x} {y}");
                    last = p;
                }
            }
        }
    }

    #[test]
    fn front_and_back_change_over_during_the_turn() {
        let (front, back) = (TextureId::User(1), TextureId::User(2));
        let sheet = |rect: Rect, t| {
            let mut m = Mesh::with_texture(t);
            let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            m.add_rect_with_uv(rect, uv, Color32::WHITE);
            vec![m]
        };
        let size = vec2(300.0, 400.0);
        let a = sheet(Rect::from_min_size(pos2(500.0, 100.0), size), front);
        let b = sheet(Rect::from_min_size(pos2(198.0, 100.0), size), back);
        let seen = |q: f32| {
            let s = leaf(q).shapes(&a, &b, 498.0);
            (area(&s, front), area(&s, back))
        };
        let whole = 300.0 * 400.0;
        let start = seen(0.0);
        assert!(
            start.0 > whole * 0.99 && start.1 < whole * 0.01,
            "{start:?}"
        );
        let middle = seen(0.5);
        assert!(
            middle.0 > whole * 0.3 && middle.1 > whole * 0.05,
            "{middle:?}"
        );
        let end = seen(1.0);
        assert!(end.0 < whole * 0.01 && end.1 > whole * 0.99, "{end:?}");
    }

    #[test]
    fn a_pulled_page_goes_over_or_falls_back() {
        let mut f = Flip::new(2, 4);
        f.hold(0.05, 0.016);
        f.at.velocity = 0.0;
        assert!(!f.release());
        while f.step(0.016) {}
        assert!(f.at.value < 0.01);
        let mut f = Flip::new(4, 2);
        assert!(!f.forward && f.leaf() > 0.99);
        f.hold(0.3, 0.016);
        assert!(f.release());
        let mut frames = 0;
        while f.step(0.016) {
            frames += 1;
        }
        assert!((20..70).contains(&frames), "{frames}");
        assert!(f.leaf() < 0.01);
    }
}
