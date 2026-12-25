//! Where the notes of the graph go: linked notes pull together, all notes push apart.

use eframe::egui::{Vec2, vec2};

/// Above this many notes the push between far apart notes is no longer worked out in one go.
const SETTLE_WORK: usize = 6_000_000;

#[derive(Clone, Copy)]
pub struct Forces {
    pub repel: f32,
    /// How long a link wants to be.
    pub link: f32,
}

/// Moves every note a little and returns the speed of the fastest one.
pub fn step(
    pos: &mut [Vec2],
    vel: &mut [Vec2],
    links: &[(usize, usize)],
    forces: Forces,
    held: Option<usize>,
    dt: f32,
) -> f32 {
    let mut push = vec![Vec2::ZERO; pos.len()];
    for i in 0..pos.len() {
        push[i] -= pos[i] * 0.42;
        for j in (i + 1)..pos.len() {
            let gap = pos[i] - pos[j];
            let square = gap.length_sq().max(260.0);
            if square < 360_000.0 {
                let f = gap * (forces.repel * 110.0 / (square * square.sqrt()));
                push[i] += f;
                push[j] -= f;
            }
        }
    }
    for &(a, b) in links {
        let gap = pos[b] - pos[a];
        let length = gap.length().max(1.0);
        let f = (gap / length) * ((length - forces.link) * 2.4);
        push[a] += f;
        push[b] -= f;
    }
    let mut fastest = 0.0_f32;
    for i in 0..pos.len() {
        if held == Some(i) {
            vel[i] = Vec2::ZERO;
            continue;
        }
        let mut v = (vel[i] + push[i] * dt) * 0.84;
        let speed = v.length();
        if speed > 420.0 {
            v *= 420.0 / speed;
        }
        fastest = fastest.max(v.length());
        vel[i] = v;
        pos[i] += v * dt * 16.0;
    }
    fastest
}

/// Runs the layout to rest without showing the way there.
pub fn settle(pos: &mut [Vec2], vel: &mut [Vec2], links: &[(usize, usize)], forces: Forces) {
    let pairs = (pos.len() * pos.len() / 2).max(1);
    for _ in 0..(SETTLE_WORK / pairs).clamp(24, 600) {
        if step(pos, vel, links, forces, None, 0.016) < 0.4 {
            break;
        }
    }
}

/// The shift and zoom that show every note with room for its name.
pub fn fit(notes: impl Iterator<Item = Vec2>, size: Vec2) -> (Vec2, f32) {
    let (mut low, mut high) = (Vec2::INFINITY, -Vec2::INFINITY);
    for p in notes {
        low = low.min(p);
        high = high.max(p);
    }
    if !(low.is_finite() && high.is_finite()) {
        return (Vec2::ZERO, 1.0);
    }
    let room = (size - vec2(180.0, 120.0)).max(vec2(60.0, 60.0));
    let need = (high - low).max(vec2(1.0, 1.0));
    let zoom = (room.x / need.x).min(room.y / need.y).clamp(0.35, 1.5);
    (-(low + high) * 0.5 * zoom, zoom)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: Forces = Forces {
        repel: 9500.0,
        link: 118.0,
    };

    #[test]
    fn notes_come_to_rest_apart_from_each_other() {
        let mut pos: Vec<Vec2> = (0..14)
            .map(|i| vec2((i as f32 * 2.4).cos(), (i as f32 * 2.4).sin()) * (10.0 + i as f32))
            .collect();
        let mut vel = vec![Vec2::ZERO; pos.len()];
        let links: Vec<_> = (1..14).map(|i| (i % 3, i)).filter(|l| l.0 != l.1).collect();
        settle(&mut pos, &mut vel, &links, NORMAL);
        for i in 0..pos.len() {
            for j in (i + 1)..pos.len() {
                assert!((pos[i] - pos[j]).length() > 40.0, "{i} and {j} overlap");
            }
        }
    }

    #[test]
    fn everything_is_inside_after_fitting() {
        let notes = [vec2(-900.0, 40.0), vec2(300.0, -200.0), vec2(20.0, 380.0)];
        let size = vec2(1000.0, 700.0);
        let (pan, zoom) = fit(notes.into_iter(), size);
        for n in notes {
            let at = size * 0.5 + pan + n * zoom;
            assert!(at.x > 0.0 && at.x < size.x && at.y > 0.0 && at.y < size.y);
        }
        assert_eq!(fit(std::iter::empty(), size), (Vec2::ZERO, 1.0));
    }
}
