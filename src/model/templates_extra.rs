//! Papers for maths and for practising scripts.

use super::super::document::PaperTemplate as T;
use super::G;

fn margin(g: &G) -> f32 {
    (g.w * 0.06).clamp(4.0, 14.0)
}

fn circle(g: &mut G, c: (f32, f32), r: f32, heavy: bool) {
    let n = 72;
    let mut prev = (c.0 + r, c.1);
    for i in 1..=n {
        let a = std::f32::consts::TAU * i as f32 / n as f32;
        let p = (c.0 + r * a.cos(), c.1 + r * a.sin());
        g.line(prev, p, heavy);
        prev = p;
    }
}

/// `cols` x `rows` equal cells.
fn grid(g: &mut G, x0: f32, y0: f32, x1: f32, y1: f32, cols: usize, rows: usize) {
    g.rect((x0, y0), (x1, y1), true);
    for c in 1..cols {
        let x = x0 + (x1 - x0) * c as f32 / cols as f32;
        g.vline(x, y0, y1, false);
    }
    for r in 1..rows {
        let y = y0 + (y1 - y0) * r as f32 / rows as f32;
        g.hline(y, x0, x1, false);
    }
}

pub fn build(t: T, g: &mut G) {
    let (w, h) = (g.w, g.h);
    let m = margin(g);
    match t {
        T::CoordinatePlane => {
            let (cx, cy) = ((w * 0.5 / 5.0).floor() * 5.0, (h * 0.5 / 5.0).floor() * 5.0);
            let mut x = cx % 5.0;
            while x < w {
                g.vline(x, 0.0, h, false);
                x += 5.0;
            }
            let mut y = cy % 5.0;
            while y < h {
                g.hline(y, 0.0, w, false);
                y += 5.0;
            }
            g.hline(cy, 2.0, w - 2.0, true);
            g.vline(cx, 2.0, h - 2.0, true);
            // arrow heads
            g.line((w - 2.0, cy), (w - 5.0, cy - 1.6), true);
            g.line((w - 2.0, cy), (w - 5.0, cy + 1.6), true);
            g.line((cx, 2.0), (cx - 1.6, 5.0), true);
            g.line((cx, 2.0), (cx + 1.6, 5.0), true);
            g.text((w - 6.0, cy + 4.0), "x", 3.0);
            g.text((cx + 2.0, 6.0), "y", 3.0);
            g.text((cx - 4.0, cy + 3.5), "0", 2.4);
            // Tick labels, only where they fit inside the page.
            let mut i = 1;
            loop {
                let (xr, xl) = (cx + 5.0 * i as f32, cx - 5.0 * i as f32);
                if xr > w - 8.0 && xl < 6.0 {
                    break;
                }
                if xr <= w - 8.0 {
                    g.text((xr - 1.0, (cy + 3.5).min(h - 2.5)), &i.to_string(), 2.0);
                }
                if xl >= 6.0 {
                    g.text((xl - 1.5, (cy + 3.5).min(h - 2.5)), &format!("-{i}"), 2.0);
                }
                i += 1;
            }
            let mut j = 1;
            loop {
                let (yu, yd) = (cy - 5.0 * j as f32, cy + 5.0 * j as f32);
                if yu < 8.0 && yd > h - 8.0 {
                    break;
                }
                if yu >= 8.0 {
                    g.text((cx + 1.2, yu), &j.to_string(), 2.0);
                }
                if yd <= h - 8.0 {
                    g.text((cx + 1.2, yd), &format!("-{j}"), 2.0);
                }
                j += 1;
            }
        }
        T::PolarGraph => {
            let (cx, cy) = (w * 0.5, h * 0.5);
            let rmax = (w.min(h) * 0.5 - m).max(10.0);
            for k in 1..=6 {
                circle(g, (cx, cy), rmax * k as f32 / 6.0, k == 6);
            }
            for d in 0..12 {
                let a = (d as f32 * 30.0).to_radians();
                g.line(
                    (cx, cy),
                    (cx + rmax * a.cos(), cy - rmax * a.sin()),
                    d % 3 == 0,
                );
                g.text(
                    (
                        cx + (rmax + 2.5) * a.cos() - 2.0,
                        cy - (rmax + 2.5) * a.sin(),
                    ),
                    &format!("{}", d * 30),
                    1.8,
                );
            }
        }
        T::NumberLine => {
            let mut y = 24.0;
            while y < h - 12.0 {
                g.hline(y, m, w - m, true);
                let mut x = m + 5.0;
                let mut n = -((w - 2.0 * m) / 10.0).floor() as i32 / 2;
                while x < w - m - 3.0 {
                    g.vline(x, y - 2.0, y + 2.0, true);
                    g.text((x - 1.2, y + 5.5), &n.to_string(), 2.0);
                    x += 10.0;
                    n += 1;
                }
                y += 32.0;
            }
        }
        T::HandwritingPractice => {
            let mut y = 22.0;
            while y < h - 20.0 {
                g.hline(y, m, w - m, true);
                g.hline(y + 6.0, m, w - m, false);
                g.hline(y + 12.0, m, w - m, true);
                y += 26.0;
            }
        }
        T::HanziGrid => {
            let s = 14.0;
            let cols = ((w - 2.0 * m) / s).floor().max(1.0) as usize;
            let rows = ((h - 2.0 * m) / s).floor().max(1.0) as usize;
            let (ox, oy) = ((w - cols as f32 * s) * 0.5, (h - rows as f32 * s) * 0.5);
            for r in 0..rows {
                for c in 0..cols {
                    let (x, y) = (ox + c as f32 * s, oy + r as f32 * s);
                    g.rect((x, y), (x + s, y + s), true);
                    g.line((x, y + s * 0.5), (x + s, y + s * 0.5), false);
                    g.line((x + s * 0.5, y), (x + s * 0.5, y + s), false);
                    g.line((x, y), (x + s, y + s), false);
                    g.line((x + s, y), (x, y + s), false);
                }
            }
        }
        T::GenkouYoushi => {
            let s = 9.0;
            let cols = ((w - 2.0 * m) / s).floor().max(1.0) as usize;
            let rows = ((h - 2.0 * m) / s).floor().max(1.0) as usize;
            let (ox, oy) = ((w - cols as f32 * s) * 0.5, (h - rows as f32 * s) * 0.5);
            grid(
                g,
                ox,
                oy,
                ox + cols as f32 * s,
                oy + rows as f32 * s,
                cols,
                rows,
            );
        }
        T::CalligraphySlant => {
            let mut y = 24.0;
            while y < h - 16.0 {
                g.hline(y, m, w - m, true);
                g.hline(y + 8.0, m, w - m, false);
                g.hline(y + 16.0, m, w - m, true);
                y += 30.0;
            }
            let mut x = m;
            while x < w - m {
                if let Some((a, b)) = super::clip_segment((x, 20.0), (x - 12.0, h - 14.0), w, h) {
                    g.line(a, b, false);
                }
                x += 14.0;
            }
        }
        _ => {}
    }
}
