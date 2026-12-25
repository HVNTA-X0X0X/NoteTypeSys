//! Deleting something turns it to dust.
//!
//! What flies away is the thing itself. The shapes that drew it are repainted on top for the frame or
//! two it takes to read the window's pixels back, then those pixels are cut into grains. Every grain
//! is a textured square with a path worked out up front, so a frame costs one mesh and no simulation,
//! and undo is the same film played backwards.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use egui::epaint::{ClippedShape, Vertex};
use egui::{
    Color32, ColorImage, Context, Id, LayerId, Mesh, Order, Pos2, Rect, Shape, TextureHandle,
    TextureOptions, Vec2, pos2, vec2,
};

use super::motion;

/// Seconds the edge takes to cross from right to left.
const SWEEP: f32 = 0.55;
/// The longest any grain lives after the edge reaches it.
const LIFE: f32 = 0.95;
const TOTAL: f32 = SWEEP + 0.1 + LIFE;
/// Undo is asked for, so it is quicker than the delete.
const GATHER_SPEED: f32 = 1.5;
/// Pixels stay in memory this long for an undo.
const KEEP: f64 = 12.0;
const MAX_GRAINS: f32 = 20_000.0;
/// Frames to wait for the window's pixels before giving up on the effect.
const PATIENCE: u8 = 16;

struct Grain {
    at: Pos2,
    /// Offsets into the picture, 0 to 1.
    uv: Pos2,
    delay: f32,
    life: f32,
    /// Where the grain ends up relative to where it started, and how far it curves on the way.
    drift: Vec2,
    curl: Vec2,
}

enum Stage {
    /// Collect the shapes at the end of this frame.
    Grab,
    /// Repaint them while the window's pixels are on their way.
    Shoot {
        shapes: Vec<ClippedShape>,
        shot: Arc<Mutex<Option<Arc<ColorImage>>>>,
        frames: u8,
    },
    Fly {
        texture: TextureHandle,
        grains: Vec<Grain>,
        /// Grain size on screen, and the same in texture units.
        size: f32,
        uv: Vec2,
        t: f32,
        gather: bool,
        since: f64,
    },
}

struct Effect {
    key: Id,
    rect: Rect,
    /// When not empty, only what lies in these areas turns to dust.
    only: Vec<Rect>,
    stage: Stage,
}

thread_local! {
    static EFFECTS: RefCell<Vec<Effect>> = const { RefCell::new(Vec::new()) };
}

/// Turn what is drawn in `rect` to dust. `key` names it for [`gather`].
pub fn scatter(ctx: &Context, key: Id, rect: Rect) {
    scatter_only(ctx, key, rect, Vec::new());
}

/// Turn the parts of `rect` that lie in `only` to dust.
pub fn scatter_only(ctx: &Context, key: Id, rect: Rect, only: Vec<Rect>) {
    let rect = rect.intersect(ctx.content_rect());
    if motion::reduced(ctx) || rect.width() < 4.0 || rect.height() < 4.0 {
        return;
    }
    EFFECTS.with_borrow_mut(|all| {
        all.retain(|e| e.key != key);
        if all.len() >= 4 {
            all.remove(0);
        }
        all.push(Effect {
            key,
            rect,
            only,
            stage: Stage::Grab,
        });
    });
    ctx.request_repaint();
}

/// Play the dust for `key` backwards. Nothing happens if its pixels are gone.
pub fn gather(ctx: &Context, key: Id) {
    EFFECTS.with_borrow_mut(|all| {
        if let Some(Stage::Fly { gather, t, .. }) =
            all.iter_mut().find(|e| e.key == key).map(|e| &mut e.stage)
        {
            *gather = true;
            *t = t.min(TOTAL);
        }
    });
    ctx.request_repaint();
}

/// True while `key` is being put back together, when the real thing should stay hidden.
pub fn is_gathering(key: Id) -> bool {
    EFFECTS.with_borrow(|all| {
        all.iter()
            .any(|e| e.key == key && matches!(e.stage, Stage::Fly { gather: true, .. }))
    })
}

/// Advance and paint. Call once, after everything else in the frame has been drawn.
pub fn end_frame(ctx: &Context) {
    let mut all = EFFECTS.take();
    if all.is_empty() {
        return;
    }
    let (now, dt) = ctx.input(|i| (i.time, i.stable_dt.min(1.0 / 30.0)));
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("notesys_dust")));
    let mut moving = false;

    all.retain_mut(|effect| {
        if matches!(effect.stage, Stage::Grab) {
            // This frame still shows the thing itself; the picture is of the next one.
            effect.stage = shoot(ctx, effect.rect);
            moving = true;
            return true;
        }
        let ready = match &mut effect.stage {
            Stage::Shoot {
                shapes,
                shot,
                frames,
            } => {
                for s in shapes.iter() {
                    painter.with_clip_rect(s.clip_rect).add(s.shape.clone());
                }
                moving = true;
                *frames += 1;
                let image = shot.lock().ok().and_then(|mut s| s.take());
                if image.is_none() && *frames > PATIENCE {
                    return false;
                }
                image
            }
            _ => None,
        };
        if let Some(image) = ready {
            effect.stage = cut(ctx, effect, &image, now);
        }
        let Stage::Fly {
            texture,
            grains,
            size,
            uv,
            t,
            gather,
            since,
        } = &mut effect.stage
        else {
            return true;
        };
        if *gather {
            *t = (*t - dt * GATHER_SPEED).max(0.0);
        } else if *t >= TOTAL {
            return now - *since < KEEP;
        } else {
            *t += dt;
        }
        moving = true;
        painter.add(Shape::mesh(mesh(texture, grains, *size, *uv, *t)));
        // Whole again: the thing itself takes over in the next frame.
        !(*gather && *t <= 0.0)
    });

    if moving {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    } else if !all.is_empty() {
        // Wake once to let go of the pixels.
        crate::perf::request_repaint_after(std::time::Duration::from_secs_f64(KEEP));
    }
    EFFECTS.set(all);
}

/// Copy the shapes that lie within `rect` and ask for the window's pixels.
fn shoot(ctx: &Context, rect: Rect) -> Stage {
    // Room for the shadow under a card.
    let near = rect.expand(24.0);
    let shapes = ctx.graphics(|g| {
        g.get(LayerId::background()).map_or_else(Vec::new, |list| {
            list.all_entries()
                .filter(|s| {
                    let b = s.shape.visual_bounding_rect().intersect(s.clip_rect);
                    b.is_positive() && near.contains_rect(b)
                })
                .cloned()
                .collect()
        })
    });
    let shot = Arc::new(Mutex::new(None));
    let (slot, wake) = (Arc::clone(&shot), ctx.clone());
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
        egui::ScreenshotCallback::new(move |image| {
            if let Ok(mut slot) = slot.lock() {
                *slot = Some(image);
            }
            wake.request_repaint();
        }),
    ));
    Stage::Shoot {
        shapes,
        shot,
        frames: 0,
    }
}

/// A well-mixed value in 0..1 for grain `n`.
fn noise(n: u32, salt: u32) -> f32 {
    let mut h = n.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / 16_777_216.0
}

fn cut(ctx: &Context, effect: &Effect, image: &ColorImage, now: f64) -> Stage {
    let ppp = ctx.pixels_per_point();
    let [iw, ih] = image.resolution();
    let px = |v: f32, max: usize| ((v * ppp).round().max(0.0) as usize).min(max);
    let (x0, y0) = (px(effect.rect.left(), iw), px(effect.rect.top(), ih));
    let (x1, y1) = (px(effect.rect.right(), iw), px(effect.rect.bottom(), ih));
    let (w, h) = (x1.saturating_sub(x0).max(1), y1.saturating_sub(y0).max(1));
    let picture = if x0 + w <= iw && y0 + h <= ih {
        image.region_by_pixels([x0, y0], [w, h])
    } else {
        ColorImage::filled([w, h], Color32::TRANSPARENT)
    };
    let grains = grains(&picture, effect, pos2(x0 as f32, y0 as f32) / ppp, ppp);
    let step = grain_px(w, h, ppp) as f32;
    let texture = ctx.load_texture("notesys_dust", picture, TextureOptions::LINEAR);
    Stage::Fly {
        texture,
        grains,
        size: step / ppp,
        uv: vec2(step / w as f32, step / h as f32),
        t: 0.0,
        gather: false,
        since: now,
    }
}

/// Grain size in pixels: about 1.25 points, larger when the area is.
fn grain_px(w: usize, h: usize, ppp: f32) -> usize {
    let fits = ((w * h) as f32 / MAX_GRAINS).sqrt();
    (1.25 * ppp).max(fits).ceil().max(1.0) as usize
}

fn grains(picture: &ColorImage, effect: &Effect, origin: Pos2, ppp: f32) -> Vec<Grain> {
    let [w, h] = picture.resolution();
    let step = grain_px(w, h, ppp);
    // What shows in the corner is the page behind; that part has nothing to lose.
    let behind = picture.pixels().first().copied().unwrap_or_default();
    let mut out = Vec::with_capacity((w / step + 1) * (h / step + 1));
    let mut n = 0;
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            n += 1;
            let at = origin + vec2(x as f32, y as f32) / ppp;
            if !effect.only.is_empty() && !effect.only.iter().any(|r| r.contains(at)) {
                continue;
            }
            let empty = (y..(y + step).min(h))
                .all(|j| (x..(x + step).min(w)).all(|i| picture.pixels()[j * w + i] == behind));
            if empty {
                continue;
            }
            let side = 1.0 - x as f32 / w as f32;
            let (a, b, c) = (noise(n, 1), noise(n, 2), noise(n, 3));
            let turn = Vec2::angled(b * std::f32::consts::TAU);
            // Neighbours share a breeze, so the cloud billows instead of spraying evenly.
            let breeze = (at.y * 0.035 + at.x * 0.012).sin();
            out.push(Grain {
                at,
                uv: pos2(x as f32 / w as f32, y as f32 / h as f32),
                delay: side * SWEEP + a * 0.1,
                life: LIFE * (0.55 + 0.45 * c),
                drift: vec2(-34.0 - 44.0 * a, -10.0 + 14.0 * breeze) + turn * (10.0 + 34.0 * c * c),
                curl: vec2(-turn.y, turn.x) * 12.0 + vec2(16.0 * breeze, -12.0),
            });
        }
    }
    out
}

fn mesh(texture: &TextureHandle, grains: &[Grain], size: f32, uv: Vec2, t: f32) -> Mesh {
    let mut m = Mesh::with_texture(texture.id());
    m.vertices.reserve(grains.len() * 4);
    m.indices.reserve(grains.len() * 6);
    for g in grains {
        let p = (t - g.delay) / g.life;
        if p >= 1.0 {
            continue;
        }
        let p = p.max(0.0);
        // Leaves gently, then the air takes it; fades over the last two thirds.
        let go = p * p * (3.0 - 2.0 * p);
        let fade = (1.0 - (p - 0.3) / 0.7).clamp(0.0, 1.0);
        let at = g.at + g.drift * go + g.curl * (4.0 * p * (1.0 - p));
        let s = size * (1.0 - 0.45 * p);
        let color = Color32::from_white_alpha((fade * 255.0) as u8);
        let base = m.vertices.len() as u32;
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            m.vertices.push(Vertex {
                pos: at + vec2(dx, dy) * s,
                uv: g.uv + vec2(dx * uv.x, dy * uv.y),
                color,
            });
        }
        m.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(only: Vec<Rect>) -> Effect {
        Effect {
            key: Id::unique("k"),
            rect: Rect::from_min_size(Pos2::ZERO, vec2(64.0, 32.0)),
            only,
            stage: Stage::Grab,
        }
    }

    fn picture() -> ColorImage {
        let mut pixels = vec![Color32::RED; 64 * 32];
        pixels[0] = Color32::BLUE;
        ColorImage::new([64, 32], pixels)
    }

    #[test]
    fn grains_tile_the_card_at_rest_and_leave_from_the_right() {
        let g = grains(&picture(), &effect(vec![]), Pos2::ZERO, 1.0);
        assert_eq!(g.len(), 32 * 16);
        let first = |x: f32| {
            g.iter()
                .filter(|g| g.at.x == x)
                .map(|g| g.delay)
                .fold(f32::MAX, f32::min)
        };
        assert!(first(62.0) < first(0.0));
        assert!(g.iter().all(|g| g.delay + g.life <= TOTAL + 1e-4));
    }

    #[test]
    fn only_the_chosen_areas_and_never_the_page_behind() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(8.0, 8.0));
        assert_eq!(
            grains(&picture(), &effect(vec![area]), Pos2::ZERO, 1.0).len(),
            25
        );
        let blank = ColorImage::filled([64, 32], Color32::WHITE);
        assert!(grains(&blank, &effect(vec![]), Pos2::ZERO, 1.0).is_empty());
    }

    #[test]
    fn a_full_page_stays_within_the_grain_budget() {
        for (w, h, ppp) in [(2880, 1800, 2.0), (3840, 2160, 1.0), (200, 40, 1.0)] {
            let s = grain_px(w, h, ppp);
            assert!(w.div_ceil(s) * h.div_ceil(s) <= 21_000, "{w}x{h}");
        }
    }
}
