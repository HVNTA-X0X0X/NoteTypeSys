//! Turns one icon into another.
//!
//! Every line of an icon becomes 64 points, evenly spaced, with its corners kept. For each pair of
//! lines the turn, growth and shift that best lay one on the other are solved directly, and only what
//! is left of the difference is blended, so an arrow that points elsewhere turns instead of
//! collapsing. After morphicons by Guillermo (MIT, github.com/guillermolg00/morphicons).

use std::f32::consts::PI;

pub type Point = [f32; 2];

/// Points of every line.
pub const POINTS: usize = 64;

type Points = [Point; POINTS];

/// One step of a drawn path.
#[derive(Clone, Copy, Debug)]
pub enum Step {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}

/// A line of an icon, or the outline of a filled part.
#[derive(Clone, Debug)]
pub struct Line {
    pub points: Points,
    pub closed: bool,
    pub width: f32,
    pub filled: bool,
}

fn mix(a: Point, b: Point, t: f32) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn distance(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The lines that `steps` draw.
pub fn lines(steps: impl IntoIterator<Item = Step>, width: f32, filled: bool) -> Vec<Line> {
    let mut out = Vec::new();
    let mut open = Outline::default();
    for step in steps {
        match step {
            Step::Move(p) => {
                out.extend(open.finish(false, width, filled));
                open.path.push(p);
            }
            Step::Line(p) => open.line(p),
            Step::Curve(a, b, p) => open.curve(a, b, p),
            Step::Close => out.extend(open.finish(true, width, filled)),
        }
    }
    out.extend(open.finish(false, width, filled));
    out
}

/// A path as many short straight pieces, and which of its points join two steps.
#[derive(Default)]
struct Outline {
    path: Vec<Point>,
    joints: Vec<usize>,
}

impl Outline {
    fn line(&mut self, to: Point) {
        if self.path.last().is_some_and(|p| distance(*p, to) > 1e-4) {
            self.joints.push(self.path.len() - 1);
            self.path.push(to);
        }
    }

    fn curve(&mut self, a: Point, b: Point, to: Point) {
        const PIECES: usize = 16;
        let Some(&from) = self.path.last() else {
            return;
        };
        self.joints.push(self.path.len() - 1);
        for i in 1..=PIECES {
            let t = i as f32 / PIECES as f32;
            let (p, q, r) = (mix(from, a, t), mix(a, b, t), mix(b, to, t));
            self.path.push(mix(mix(p, q, t), mix(q, r, t), t));
        }
    }

    fn finish(&mut self, mut closed: bool, width: f32, filled: bool) -> Option<Line> {
        let mut path = std::mem::take(&mut self.path);
        let mut joints = std::mem::take(&mut self.joints);
        path.dedup_by(|a, b| {
            // Joints count points, so a doubled point is moved a hair instead of removed.
            if a == b {
                a[0] += 1e-5;
            }
            false
        });
        let (first, last) = (*path.first()?, *path.last()?);
        closed |= filled || (path.len() > 2 && distance(first, last) < 1e-3);
        if closed && path.len() > 2 {
            if distance(first, last) < 1e-3 {
                path.pop();
            } else {
                joints.push(path.len() - 1);
            }
        }
        if path.len() < 2 {
            return None;
        }
        let n = path.len();
        let corner = |&i: &usize| {
            if !closed && i == 0 {
                return false;
            }
            let (a, b, c) = (path[(i + n - 1) % n], path[i % n], path[(i + 1) % n]);
            let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
            let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
            turn.abs() > PI / 8.0
        };
        joints.retain(corner);
        joints.dedup();
        if closed {
            // Begins at a corner, so the same shape is the same points wherever it was begun.
            let start = joints.first().copied().unwrap_or(0);
            path.rotate_left(start);
            path.push(path[0]);
            joints.iter_mut().for_each(|j| *j -= start);
            joints.retain(|j| *j > 0);
        }
        Some(Line {
            points: spread(&path, &joints, closed),
            closed,
            width,
            filled,
        })
    }
}

/// `POINTS` points along `path`, evenly spaced between its corners. A closed path ends where it
/// begins, and its last point is left out.
fn spread(path: &[Point], corners: &[usize], closed: bool) -> Points {
    let end = path.len() - 1;
    let gaps = if closed { POINTS } else { POINTS - 1 };
    let mut stops = vec![0];
    if corners.len() < gaps {
        stops.extend(corners);
    }
    stops.push(end);
    let mut along = Vec::with_capacity(path.len());
    let mut length = 0.0;
    along.push(0.0);
    for pair in path.windows(2) {
        length += distance(pair[0], pair[1]);
        along.push(length);
    }
    // Every stretch gets a share of the gaps by its length, and at least one.
    let runs: Vec<(usize, usize)> = stops.windows(2).map(|s| (s[0], s[1])).collect();
    let ideal = |r: &(usize, usize)| gaps as f32 * (along[r.1] - along[r.0]) / length.max(1e-6);
    let mut shares: Vec<usize> = runs.iter().map(|r| (ideal(r) as usize).max(1)).collect();
    loop {
        let missing = gaps as isize - shares.iter().sum::<usize>() as isize;
        // How much too few it has. Rounded, so that a turned shape is shared out like the original.
        let need = |i: &usize| ((ideal(&runs[*i]) - shares[*i] as f32) * 1e3).round() as i32;
        let next = match missing {
            0 => break,
            1.. => (0..runs.len()).rev().max_by_key(need),
            _ => (0..runs.len()).filter(|i| shares[*i] > 1).min_by_key(need),
        };
        let Some(next) = next else { break };
        shares[next] = shares[next].saturating_add_signed(missing.signum());
    }
    let mut out = [path[end]; POINTS];
    let mut slots = out.iter_mut();
    for (&(a, b), &share) in runs.iter().zip(&shares) {
        let mut at = a;
        for i in 0..share {
            let goal = along[a] + (along[b] - along[a]) * i as f32 / share as f32;
            while at + 1 < b && along[at + 1] < goal {
                at += 1;
            }
            let t = (goal - along[at]) / (along[at + 1] - along[at]).max(1e-6);
            if let Some(slot) = slots.next() {
                *slot = mix(path[at], path[at + 1], t.clamp(0.0, 1.0));
            }
        }
    }
    out
}

fn centre(points: &[Point]) -> Point {
    let sum = points
        .iter()
        .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
    let n = points.len().max(1) as f32;
    [sum[0] / n, sum[1] / n]
}

fn about(points: &Points, c: Point) -> Points {
    points.map(|p| [p[0] - c[0], p[1] - c[1]])
}

/// The turn and growth that bring one shape closest to another, and how much still differs: 0 when
/// they are the same shape.
#[derive(Clone, Copy)]
struct Fit {
    turn: f32,
    scale: f32,
    rest: f32,
}

impl Fit {
    /// Of pairs of points, each around the middle of its own shape.
    fn of(pairs: impl Iterator<Item = (Point, Point)>) -> Self {
        let (mut along, mut across, mut own, mut other) = (0.0, 0.0, 0.0, 0.0);
        for (a, b) in pairs {
            along += a[0] * b[0] + a[1] * b[1];
            across += a[0] * b[1] - a[1] * b[0];
            own += a[0] * a[0] + a[1] * a[1];
            other += b[0] * b[0] + b[1] * b[1];
        }
        let shared = along.hypot(across);
        let scale = if own > 1e-9 { shared / own } else { 1.0 };
        let rest = scale * scale * own - 2.0 * scale * shared + other;
        Self {
            turn: across.atan2(along),
            scale: scale.max(1e-4),
            rest: if other > 1e-9 {
                (rest.max(0.0) / other).sqrt()
            } else {
                0.0
            },
        }
    }

    /// `p` of the other shape as it lies in this one's frame.
    fn back(self, p: Point) -> Point {
        let (sin, cos) = (-self.turn).sin_cos();
        let s = 1.0 / self.scale;
        [(p[0] * cos - p[1] * sin) * s, (p[0] * sin + p[1] * cos) * s]
    }
}

/// How one line becomes another.
struct Item {
    /// Around `start`.
    from: Points,
    /// Laid on `from`, so that only their difference is blended.
    to: Points,
    goal: Points,
    start: Point,
    travel: Point,
    /// From the middle that the whole icon turns around, when it turns as one.
    arm: Point,
    turn: f32,
    /// The logarithm of the scale.
    grow: f32,
    closed: bool,
    width: [f32; 2],
    filled: [bool; 2],
}

impl Item {
    fn new(a: &Line, b: &Line) -> Self {
        let (from, to) = (centre(&a.points), centre(&b.points));
        let (pa, pb) = (about(&a.points, from), about(&b.points, to));
        // A loop can begin anywhere and run either way. The loop is what gives, `b` when both are.
        let vary_a = a.closed && !b.closed;
        let begins = if a.closed || b.closed { POINTS } else { 1 };
        let place = |i: usize, begin: usize, back: bool| {
            let i = if back { POINTS - 1 - i } else { i };
            (i + begin) % POINTS
        };
        let mut best: Option<(f32, Fit, usize, bool)> = None;
        for back in [false, true] {
            for begin in 0..begins {
                let fit = Fit::of((0..POINTS).map(|i| {
                    let j = place(i, begin, back);
                    if vary_a {
                        (pa[j], pb[i])
                    } else {
                        (pa[i], pb[j])
                    }
                }));
                // Of equal fits, the one that turns least.
                let score = fit.rest + 0.05 * fit.turn.abs() / PI;
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, fit, begin, back));
                }
            }
        }
        let (fit, begin, back) = best.map_or(
            (
                Fit {
                    turn: 0.0,
                    scale: 1.0,
                    rest: 1.0,
                },
                0,
                false,
            ),
            |b| (b.1, b.2, b.3),
        );
        let pick = |p: &Points| std::array::from_fn(|i| p[place(i, begin, back)]);
        let (pa, pb) = if vary_a {
            (pick(&pa), pb)
        } else {
            (pa, pick(&pb))
        };
        Self {
            from: pa,
            to: pb.map(|p| fit.back(p)),
            goal: pb.map(|p| [p[0] + to[0], p[1] + to[1]]),
            start: from,
            travel: [to[0] - from[0], to[1] - from[1]],
            arm: [0.0, 0.0],
            turn: fit.turn,
            grow: fit.scale.ln(),
            closed: a.closed && b.closed,
            width: [a.width, b.width],
            filled: [a.filled, b.filled],
        }
    }

    fn at(&self, t: f32) -> Points {
        let scale = (self.grow * t).exp();
        let (sin, cos) = (self.turn * t).sin_cos();
        let (sin, cos) = (sin * scale, cos * scale);
        let turned = |p: Point| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos];
        let swung = turned(self.arm);
        let c = [
            self.start[0] + self.travel[0] * t + swung[0] - self.arm[0],
            self.start[1] + self.travel[1] * t + swung[1] - self.arm[1],
        ];
        std::array::from_fn(|i| {
            let p = turned(mix(self.from[i], self.to[i], t));
            [c[0] + p[0], c[1] + p[1]]
        })
    }
}

/// How one icon becomes another.
pub struct Plan {
    items: Vec<Item>,
}

/// A line on its way.
pub struct Moving {
    pub points: Points,
    pub closed: bool,
    pub width: f32,
    /// How much of the inside is painted, up to 1.
    pub fill: f32,
}

impl Plan {
    pub fn new(from: &[Line], to: &[Line]) -> Self {
        let mut items: Vec<Item> = (pairs(from, to).into_iter())
            .map(|(a, b)| Item::new(&from[a], &to[b]))
            .collect();
        turn_as_one(&mut items);
        Self { items }
    }

    /// The lines at `t`, from 0 to 1. A spring may go a little beyond.
    pub fn at(&self, t: f32) -> impl Iterator<Item = Moving> {
        let part = t.clamp(0.0, 1.0);
        self.items.iter().map(move |item| Moving {
            points: item.at(t),
            closed: item.closed,
            width: item.width[0] + (item.width[1] - item.width[0]) * part,
            fill: match item.filled {
                [false, false] => 0.0,
                [false, true] => part,
                [true, false] => 1.0 - part,
                [true, true] => 1.0,
            },
        })
    }

    /// What is seen at `t`, to go on from there to another icon.
    pub fn shape(&self, t: f32) -> Vec<Line> {
        let line = |m: Moving| Line {
            points: m.points,
            closed: m.closed,
            width: m.width,
            filled: m.fill > 0.5,
        };
        self.at(t).map(line).collect()
    }
}

/// Which line becomes which. Where one side has more, some of the other's lines divide.
fn pairs(from: &[Line], to: &[Line]) -> Vec<(usize, usize)> {
    let swap = from.len() < to.len();
    let (many, few) = if swap { (to, from) } else { (from, to) };
    if few.is_empty() {
        return Vec::new();
    }
    let look = |l: &Line| {
        let length: f32 = l.points.windows(2).map(|p| distance(p[0], p[1])).sum();
        (centre(&l.points), length)
    };
    let goals: Vec<_> = few.iter().map(look).collect();
    let cost: Vec<Vec<f32>> = (many.iter().map(look))
        .map(|(c, l)| {
            let to = |g: &(Point, f32)| distance(c, g.0) + 0.35 * (l - g.1).abs();
            goals.iter().map(to).collect()
        })
        .collect();
    let mut search = Search {
        cost: &cost,
        now: vec![0; many.len()],
        used: vec![0; few.len()],
        best: (0..many.len()).map(|i| i % few.len()).collect(),
        least: f32::INFINITY,
        left: 50_000,
    };
    search.go(0, 0.0, few.len());
    let pair = |(m, f)| if swap { (f, m) } else { (m, f) };
    search.best.into_iter().enumerate().map(pair).collect()
}

/// Tries the ways to give every line of the larger side one of the smaller, leaving none out.
struct Search<'a> {
    cost: &'a [Vec<f32>],
    now: Vec<usize>,
    used: Vec<u16>,
    best: Vec<usize>,
    least: f32,
    /// Tries left. Icons of many lines take the best that was found.
    left: u32,
}

impl Search<'_> {
    fn go(&mut self, i: usize, sum: f32, missing: usize) {
        if sum >= self.least || missing > self.now.len() - i || self.left == 0 {
            return;
        }
        self.left -= 1;
        if i == self.now.len() {
            self.least = sum;
            self.best.clone_from(&self.now);
            return;
        }
        let mut order: Vec<usize> = (0..self.used.len()).collect();
        order.sort_by(|a, b| self.cost[i][*a].total_cmp(&self.cost[i][*b]));
        for j in order {
            self.now[i] = j;
            self.used[j] += 1;
            let covered = usize::from(self.used[j] == 1);
            self.go(i + 1, sum + self.cost[i][j], missing - covered);
            self.used[j] -= 1;
        }
    }
}

/// When the whole icon is the same shape turned, all its lines turn together around one middle.
fn turn_as_one(items: &mut [Item]) {
    if items.len() < 2 {
        return;
    }
    let from: Vec<Point> = (items.iter())
        .flat_map(|i| i.from.map(|p| [p[0] + i.start[0], p[1] + i.start[1]]))
        .collect();
    let to: Vec<Point> = items.iter().flat_map(|i| i.goal).collect();
    let (ca, cb) = (centre(&from), centre(&to));
    let around = |p: &Point, c: Point| [p[0] - c[0], p[1] - c[1]];
    let fit = Fit::of(
        from.iter()
            .zip(&to)
            .map(|(a, b)| (around(a, ca), around(b, cb))),
    );
    if fit.rest > 5e-3 {
        return;
    }
    for item in items {
        let end = [
            item.start[0] + item.travel[0],
            item.start[1] + item.travel[1],
        ];
        item.to = item.goal.map(|p| fit.back(around(&p, end)));
        item.turn = fit.turn;
        item.grow = fit.scale.ln();
        item.arm = around(&item.start, ca);
        // What the shared turn does not bring to its place.
        let (sin, cos) = fit.turn.sin_cos();
        let [x, y] = item.arm.map(|v| v * fit.scale);
        item.travel[0] -= x * cos - y * sin - item.arm[0];
        item.travel[1] -= x * sin + y * cos - item.arm[1];
    }
}

/// From 0 to 1 with a slight bounce.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spring {
    pub at: f32,
    speed: f32,
}

impl Spring {
    /// Starts over and keeps its speed.
    pub const fn restart(&mut self) {
        self.at = 0.0;
        self.speed = self.speed.clamp(-14.0, 14.0);
    }

    /// Goes on for `dt` seconds. False once it rests.
    pub fn step(&mut self, dt: f32) -> bool {
        const STEP: f32 = 1.0 / 240.0;
        let dt = dt.clamp(0.0, 0.05);
        let steps = (dt / STEP).ceil().max(1.0);
        for _ in 0..steps as u32 {
            let pull = 420.0 * (1.0 - self.at) - 30.0 * self.speed;
            self.speed += pull * dt / steps;
            self.at += self.speed * dt / steps;
        }
        (1.0 - self.at).abs() > 2e-3 || self.speed.abs() > 0.05
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(paths: &[&[Point]], closed: bool) -> Vec<Line> {
        let steps = paths.iter().flat_map(|path| {
            let first = std::iter::once(Step::Move(path[0]));
            let rest = path[1..].iter().map(|p| Step::Line(*p));
            first.chain(rest).chain(closed.then_some(Step::Close))
        });
        lines(steps, 1.5, false)
    }

    fn close(a: Point, b: Point) -> bool {
        distance(a, b) < 0.02
    }

    #[test]
    fn corners_and_ends_are_kept() {
        let all = drawn(&[&[[4.0, 9.0], [12.0, 17.0], [20.0, 9.0]]], false);
        let points = all[0].points;
        for p in [[4.0, 9.0], [12.0, 17.0], [20.0, 9.0]] {
            assert!(points.iter().any(|q| close(*q, p)), "{p:?} is gone");
        }
        let gaps: Vec<f32> = points.windows(2).map(|p| distance(p[0], p[1])).collect();
        assert!(gaps.iter().all(|g| (0.3..0.42).contains(g)), "{gaps:?}");
    }

    #[test]
    fn an_arrow_that_points_elsewhere_turns() {
        // Two lines: a shaft and a head.
        let right: [&[Point]; 2] = [
            &[[4.0, 12.0], [20.0, 12.0]],
            &[[14.0, 6.0], [20.0, 12.0], [14.0, 18.0]],
        ];
        let down = right.map(|l| l.iter().map(|p| [24.0 - p[1], p[0]]).collect::<Vec<_>>());
        let plan = Plan::new(&drawn(&right, false), &drawn(&[&down[0], &down[1]], false));
        assert!(plan.items.iter().all(|i| (i.turn - PI / 2.0).abs() < 1e-2));
        // Halfway it is still the same arrow, turned by 45 degrees around the middle of the whole.
        let half = plan.shape(0.5);
        let length = |l: &Line| distance(l.points[0], l.points[POINTS - 1]);
        assert!((length(&half[0]) - 16.0).abs() < 0.05);
        let tip = half[1].points[31..33]
            .iter()
            .any(|p| half[0].points.iter().any(|q| distance(*p, *q) < 0.3));
        assert!(tip, "the head left the shaft");
    }

    #[test]
    fn both_ends_are_exact_and_the_way_has_no_gaps() {
        let square: &[Point] = &[[5.0, 5.0], [19.0, 5.0], [19.0, 19.0], [5.0, 19.0]];
        let play: &[Point] = &[[7.0, 5.0], [19.0, 12.0], [7.0, 19.0]];
        let bars: [&[Point]; 2] = [&[[8.0, 5.0], [8.0, 19.0]], &[[16.0, 5.0], [16.0, 19.0]]];
        let shapes = [
            drawn(&[square], true),
            drawn(&[play], true),
            drawn(&bars, false),
        ];
        for a in &shapes {
            for b in &shapes {
                let plan = Plan::new(a, b);
                assert_eq!(plan.items.len(), a.len().max(b.len()));
                for (t, side) in [(0.0, a), (1.0, b)] {
                    let all: Vec<Point> = plan.at(t).flat_map(|m| m.points).collect();
                    let there = |p: &Point| all.iter().any(|q| close(*p, *q));
                    assert!(side.iter().all(|l| l.points.iter().all(there)));
                }
                for step in 0..=11 {
                    let moving = plan.at(step as f32 / 10.0);
                    let inside = |p: &Point| p.iter().all(|v| (0.0..24.0).contains(v));
                    assert!(moving.flat_map(|m| m.points).all(|p| inside(&p)));
                }
            }
        }
    }

    #[test]
    fn it_can_change_its_mind_on_the_way() {
        let a = drawn(&[&[[4.0, 12.0], [20.0, 12.0]]], false);
        let b = drawn(&[&[[12.0, 4.0], [12.0, 20.0]]], false);
        let plan = Plan::new(&a, &b);
        let seen = plan.shape(0.4);
        let back = Plan::new(&seen, &a);
        let start = back.at(0.0).next().unwrap().points;
        let same = start
            .iter()
            .zip(&seen[0].points)
            .all(|(p, q)| close(*p, *q));
        let reversed = start
            .iter()
            .rev()
            .zip(&seen[0].points)
            .all(|(p, q)| close(*p, *q));
        assert!(same || reversed);
    }

    #[test]
    fn the_spring_comes_to_rest() {
        let mut spring = Spring::default();
        let mut frames = 0;
        while spring.step(1.0 / 60.0) {
            frames += 1;
            assert!(spring.at < 1.1 && frames < 60);
        }
        assert!(frames > 10);
    }
}
