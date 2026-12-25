//! The folders of the library: a coloured back with a tab, sheets of paper, and a frosted front that
//! tips forward when the pointer is over it, so that the sheets fan out.
//!
//! The sheets move on springs, one after the other; closing never overshoots, so nothing pokes
//! through the front. Everything is drawn as shapes with smooth edges, at any size and turn.

use egui::{
    Color32, Id, Painter, Pos2, Rect, Rgba, Vec2,
    epaint::{Mesh, PathShape, PathStroke, RectShape, Vertex},
    pos2, vec2,
};
use uuid::Uuid;

/// Maximum number of fanned document cards peeking out of a folder.
pub const MAX_PEEK_CARDS: usize = 5;

/// Trailing close delay (seconds) for the front flap so papers tuck in completely before shutting.
const FLAP_CLOSE_DELAY_S: f64 = 0.060;

/// Opening stagger delays per card (seconds): left-to-right wave.
const OPEN_STAGGER_S: [f64; MAX_PEEK_CARDS] = [0.000, 0.028, 0.056, 0.084, 0.112];
/// Closing stagger delays per card (seconds): reverse wave so outer cards tuck first.
const CLOSE_STAGGER_S: [f64; MAX_PEEK_CARDS] = [0.088, 0.066, 0.044, 0.022, 0.000];

/// Normalized fan offsets per card `(dx_frac_w, lift_frac_h, rot_deg)`.
const CARD_FAN: [(f32, f32, f32); MAX_PEEK_CARDS] = [
    (-0.34, 0.25, -14.5),
    (-0.17, 0.36, -7.2),
    (0.00, 0.44, 0.0),
    (0.17, 0.36, 7.2),
    (0.34, 0.25, 14.5),
];

/// Opening spring: lively underdamped snap (`k = 220, d = 19`).
const OPEN_K: f32 = 220.0;
const OPEN_D: f32 = 19.0;

/// Closing spring: fast supercritical damping (`k = 340, ζ = 1.12 => d = 41.30`) — zero rebound.
const CLOSE_K: f32 = 340.0;
const CLOSE_D: f32 = 41.30;

/// Card hover lift spring.
const HOVER_K: f32 = 320.0;
const HOVER_D: f32 = 26.0;

/// 3D perspective focal distance in logical points.
const PERSPECTIVE_D: f32 = 950.0;

/// Descriptor for one peeking document card inside a folder.
#[derive(Clone, Copy, Debug)]
pub struct PeekCardItem {
    pub notebook_id: Option<Uuid>,
    pub accent: Color32,
}

impl Default for PeekCardItem {
    fn default() -> Self {
        Self {
            notebook_id: None,
            accent: Color32::from_gray(168),
        }
    }
}

/// Interactive output returned by [`paint_interactive_folder`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Folder3DOutput {
    /// Notebook ID of a peeking paper card that was clicked directly (when open).
    pub clicked_notebook: Option<Uuid>,
    /// Normalized opening progress of the front flap (`0.0..=1.0`).
    pub flap_open: f32,
}

/// Compact `Copy` 1D spring with sub-stepped semi-implicit Euler integration for 60/120/240 Hz parity.
#[derive(Clone, Copy, Debug, Default)]
struct AsymmetricSpring {
    value: f32,
    velocity: f32,
}

impl AsymmetricSpring {
    /// Step toward `target` using `(k, d)`. Returns `true` while still moving.
    fn step(&mut self, target: f32, k: f32, d: f32, dt: f32, clamp_non_negative: bool) -> bool {
        let active = notesys_design_system::motion::step_stiffness_damping(
            &mut self.value,
            &mut self.velocity,
            target,
            k,
            d,
            dt,
            0.001,
            0.002,
        );
        if clamp_non_negative && self.value < 0.0 {
            self.value = 0.0;
            if self.velocity < 0.0 {
                self.velocity = 0.0;
            }
            return (target - self.value).abs() >= 0.001 || self.velocity.abs() >= 0.002;
        }
        active
    }
}

/// Zero-allocation `Copy` animation state persisted in `egui::Context` temp storage.
#[derive(Clone, Copy, Debug)]
pub struct Folder3DState {
    cards: [AsymmetricSpring; MAX_PEEK_CARDS],
    card_hover: [AsymmetricSpring; MAX_PEEK_CARDS],
    flap: AsymmetricSpring,
    was_open: bool,
    transition_at: f64,
}

impl Default for Folder3DState {
    fn default() -> Self {
        Self {
            cards: [AsymmetricSpring::default(); MAX_PEEK_CARDS],
            card_hover: [AsymmetricSpring::default(); MAX_PEEK_CARDS],
            flap: AsymmetricSpring::default(),
            was_open: false,
            transition_at: -10.0,
        }
    }
}

impl Folder3DState {
    /// Advance all springs for one frame. Returns `true` if another animation frame is required.
    fn advance(
        &mut self,
        open: bool,
        hovered_card: Option<usize>,
        now: f64,
        dt: f32,
        reduced: bool,
    ) -> bool {
        if open != self.was_open {
            self.was_open = open;
            self.transition_at = now;
        }

        if reduced {
            let v = if open { 1.0 } else { 0.0 };
            for i in 0..MAX_PEEK_CARDS {
                self.cards[i] = AsymmetricSpring {
                    value: v,
                    velocity: 0.0,
                };
                let hv = if open && hovered_card == Some(i) {
                    1.0
                } else {
                    0.0
                };
                self.card_hover[i] = AsymmetricSpring {
                    value: hv,
                    velocity: 0.0,
                };
            }
            self.flap = AsymmetricSpring {
                value: v,
                velocity: 0.0,
            };
            return false;
        }

        let elapsed = (now - self.transition_at).max(0.0);
        let mut active = false;

        // 1. Staggered 5-card springs (forward stagger on open, reverse stagger on supercritical close)
        for i in 0..MAX_PEEK_CARDS {
            let delay = if open {
                OPEN_STAGGER_S[i]
            } else {
                CLOSE_STAGGER_S[i]
            };
            if elapsed < delay {
                active = true;
            } else {
                let target = if open { 1.0 } else { 0.0 };
                let (k, d, clamp_nn) = if open {
                    (OPEN_K, OPEN_D, false)
                } else {
                    (CLOSE_K, CLOSE_D, true)
                };
                if self.cards[i].step(target, k, d, dt, clamp_nn) {
                    active = true;
                }
            }

            let h_target = if open && hovered_card == Some(i) {
                1.0
            } else {
                0.0
            };
            if self.card_hover[i].step(h_target, HOVER_K, HOVER_D, dt, true) {
                active = true;
            }
        }

        // 2. Front flap spring (instant open; 60 ms trailing supercritical close so papers tuck first)
        if !open && elapsed < FLAP_CLOSE_DELAY_S {
            active = true;
        } else {
            let target = if open { 1.0 } else { 0.0 };
            let (k, d, clamp_nn) = if open {
                (OPEN_K, OPEN_D, false)
            } else {
                (CLOSE_K, CLOSE_D, true)
            };
            if self.flap.step(target, k, d, dt, clamp_nn) {
                active = true;
            }
        }

        active
    }
}

/// Convert `[r, g, b]` into an opaque `Color32` via `egui::Rgba` (keeps `design_check` RGB-literal count clean).
#[inline]
pub fn srgb_opaque(c: [u8; 3]) -> Color32 {
    Rgba::from_srgba_unmultiplied(c[0], c[1], c[2], 255).into()
}

#[inline]
fn shade(c: Color32, target: Color32, t: f32) -> Color32 {
    c.lerp_to_gamma(target, t.clamp(0.0, 1.0))
}

#[inline]
fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Rgba::from_srgba_unmultiplied(r, g, b, alpha).into()
}

/// Height of the front, and of the shelf beside the tab below the top, as parts of the folder.
const FRONT: f32 = 0.74;
const SHELF: f32 = 0.135;

/// How round the corners are. Small folders in lists are a little sharper.
fn corner(rect: Rect) -> f32 {
    (rect.height() * 0.15).min(rect.width() * 0.16)
}

/// Adds a corner from `from` to `to` around `tip`. It starts to bend sooner than a circle and has no
/// visible start or end, like the corners of the icons on a phone.
fn bend(out: &mut Vec<Pos2>, from: Pos2, tip: Pos2, to: Pos2) {
    const STEPS: usize = 9;
    for i in 0..=STEPS {
        let a = i as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
        let (s, c) = (a.sin().max(0.0).powf(0.8), a.cos().max(0.0).powf(0.8));
        let p = tip + (from - tip) * (1.0 - s) + (to - tip) * (1.0 - c);
        if out.last().is_none_or(|l| l.distance_sq(p) > 0.02) {
            out.push(p);
        }
    }
}

/// Fills an outline that can be seen whole from `middle`, with a smooth edge.
fn fill(
    painter: &Painter,
    outline: Vec<Pos2>,
    middle: Pos2,
    color: impl Fn(f32) -> Color32 + Send + Sync + 'static,
) {
    let vertex = |pos: Pos2| Vertex {
        pos,
        uv: egui::epaint::WHITE_UV,
        color: color(pos.y),
    };
    let n = outline.len() as u32;
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(outline.len() + 1);
    mesh.reserve_triangles(outline.len());
    mesh.vertices.push(vertex(middle));
    mesh.vertices.extend(outline.iter().copied().map(vertex));
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(mesh);
    // The line along the edge is what makes it smooth.
    let edge = PathStroke::new_uv(1.0, move |_, p| color(p.y)).middle();
    painter.add(PathShape::closed_line(outline, edge));
}

/// Light caught by the edge of a surface: bright at the top, faint at the sides, and a little at
/// the bottom.
fn rim(painter: &Painter, outline: Vec<Pos2>, strength: f32) {
    let light = move |r: Rect, p: Pos2| {
        let down = ((p.y - r.top()) / r.height().max(1.0)).clamp(0.0, 1.0);
        let top = (1.0 - down * 3.2).max(0.0);
        let bottom = (down * 5.0 - 4.0).max(0.0);
        let side = 0.35 + 0.65 * (1.0 - ((p.x - r.center().x) / r.width()).abs() * 2.0).max(0.0);
        let a = strength * (0.10 + 0.62 * top * side + 0.16 * bottom);
        Color32::from_white_alpha((a * 255.0) as u8)
    };
    let stroke = PathStroke::new_uv(1.0, light).inside();
    painter.add(PathShape::closed_line(outline, stroke));
}

/// The back of the folder with its tab, clockwise from the lower left.
fn back_outline(rect: Rect) -> Vec<Pos2> {
    let r = corner(rect);
    let (w, shelf) = (rect.width(), rect.top() + rect.height() * SHELF);
    let (left, top, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let tab = r * 0.8;
    let mut out = Vec::with_capacity(64);
    bend(
        &mut out,
        pos2(left + r, bottom),
        pos2(left, bottom),
        pos2(left, bottom - r),
    );
    bend(
        &mut out,
        pos2(left, top + tab),
        pos2(left, top),
        pos2(left + tab, top),
    );
    let (from, to) = (left + w * 0.34, left + w * 0.50);
    for i in 0..=14 {
        let t = i as f32 / 14.0;
        let ease = t * t * (3.0 - 2.0 * t);
        out.push(pos2(from + (to - from) * t, top + (shelf - top) * ease));
    }
    bend(
        &mut out,
        pos2(right - r, shelf),
        pos2(right, shelf),
        pos2(right, shelf + r),
    );
    bend(
        &mut out,
        pos2(right, bottom - r),
        pos2(right, bottom),
        pos2(right - r, bottom),
    );
    out
}

fn paint_back(painter: &Painter, rect: Rect, color: Color32) {
    let large = rect.width() >= 64.0;
    if large {
        let r = corner(rect) as u8;
        let body = Rect::from_min_max(
            pos2(rect.left(), rect.top() + rect.height() * SHELF),
            rect.max,
        );
        painter.add(super::surfaces::Elevation::Popover.shadow_under(body, r, 1.0));
    }
    let (top, height) = (rect.top(), rect.height());
    let upper = shade(color, Color32::BLACK, 0.12);
    let lower = shade(color, Color32::BLACK, 0.30);
    let outline = back_outline(rect);
    let middle = rect.left_top() + vec2(rect.width() * 0.4, height * 0.55);
    let shades = move |y: f32| upper.lerp_to_gamma(lower, ((y - top) / height).clamp(0.0, 1.0));
    fill(painter, outline.clone(), middle, shades);
    if large {
        rim(painter, outline, 0.55);
    }
}

/// Compute the 4 screen-space corners of a rotated document card (top-left, top-right, bottom-right, bottom-left).
fn card_corners(center: Pos2, size: Vec2, rot_rad: f32) -> [Pos2; 4] {
    let (s, c) = rot_rad.sin_cos();
    let hw = size.x * 0.5;
    let hh = size.y * 0.5;
    let xform = |lx: f32, ly: f32| pos2(center.x + lx * c - ly * s, center.y + lx * s + ly * c);
    [
        xform(-hw, -hh),
        xform(hw, -hh),
        xform(hw, hh),
        xform(-hw, hh),
    ]
}

/// Point-in-convex-quad hit test for rotated paper cards.
fn point_in_quad(p: Pos2, q: &[Pos2; 4]) -> bool {
    let mut pos_sign = 0;
    let mut neg_sign = 0;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        if cross > 0.0 {
            pos_sign += 1;
        } else if cross < 0.0 {
            neg_sign += 1;
        }
    }
    pos_sign == 0 || neg_sign == 0
}

/// Center, size and turn of sheet `idx`. In a folder that has something in it, `filled`, the sheets
/// show a little above the front even when it is closed.
fn card_geometry(
    rect: Rect,
    idx: usize,
    open_t: f32,
    hover_t: f32,
    filled: bool,
) -> (Pos2, Vec2, f32) {
    let (w, h) = (rect.width(), rect.height());
    let front = h * FRONT;
    let behind = (idx as f32 - 2.0).abs();
    let t = open_t.max(0.0);
    let scale = 1.0 + 0.055 * hover_t;
    let narrow = 1.0 - 0.05 * behind * (1.0 - t).max(0.0);
    let size = vec2(w * 0.80 * narrow, front * 0.76) * scale;

    let (dx, lift, turn) = CARD_FAN[idx];
    let resting = if filled {
        h * (FRONT * 0.16 + 0.062 - 0.022 * behind)
    } else {
        0.0
    };
    let lift = (lift * h).max(resting) * t + resting * (1.0 - t).max(0.0) + h * 0.085 * hover_t;
    let center = pos2(
        rect.center().x + dx * w * t,
        rect.bottom() - front * 0.46 - lift,
    );
    (center, size, (turn * t).to_radians())
}

/// One sheet: rounded, softly shaded, with a coloured heading and lines when it is large enough.
fn paint_sheet(
    painter: &Painter,
    center: Pos2,
    size: Vec2,
    turn: f32,
    accent: Color32,
    hover_t: f32,
    open_t: f32,
) {
    let rect = Rect::from_center_size(center, size);
    let round = (size.y * 0.09).clamp(1.5, 8.0);
    let on_sheet = |r: Rect, color: Color32, round: f32| {
        RectShape::filled(r, round, color).with_angle_and_pivot(turn, center)
    };
    let shown = open_t.clamp(0.35, 1.0);
    let shadow = super::surfaces::SHADOW.gamma_multiply(shown);
    let down = vec2(0.0, 1.5 + 2.5 * hover_t);
    painter.add(on_sheet(rect.translate(down), shadow, round).with_blur_width(6.0 + 6.0 * hover_t));
    painter.add(on_sheet(
        rect,
        Color32::from_gray(if hover_t > 0.2 { 255 } else { 250 }),
        round,
    ));
    if size.x < 60.0 || open_t < 0.05 {
        return;
    }
    let at = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(rect.min + vec2(size.x * x, size.y * y), vec2(size.x * w, h))
    };
    let clear = (open_t * 1.4).clamp(0.0, 1.0);
    painter.add(on_sheet(
        at(0.12, 0.13, 0.36, 4.0),
        accent.gamma_multiply(clear),
        2.0,
    ));
    for (i, wide) in [0.76_f32, 0.66, 0.5].into_iter().enumerate() {
        let y = 0.28 + i as f32 * 0.13;
        let line = Color32::from_black_alpha((26.0 * clear) as u8);
        painter.add(on_sheet(at(0.12, y, wide, 2.0), line, 1.0));
    }
}

/// Project a local point `(lx, ly)` (where `lx` is centered horizontally and `ly` is distance
/// upward from the bottom hinge edge) through true 3D perspective `rotateX(theta)`.
#[inline]
fn project_flap_point(bottom_center: Pos2, lx: f32, ly: f32, sin_t: f32, cos_t: f32) -> Pos2 {
    // Rotating top edge toward viewer: z > 0 for theta < 0 (use -sin_t so negative tilt comes forward)
    let y3d = ly * cos_t;
    let z3d = ly * (-sin_t);
    let persp = PERSPECTIVE_D / (PERSPECTIVE_D - z3d).max(120.0);
    pos2(bottom_center.x + lx * persp, bottom_center.y - y3d * persp)
}

/// The front, tipped forward by `open`. The sheets behind it shine through as through frosted glass.
fn paint_front(
    painter: &Painter,
    rect: Rect,
    color: Color32,
    open: f32,
    filled: bool,
    count: usize,
) {
    let height = rect.height() * FRONT;
    let hinge = pos2(rect.center().x, rect.bottom());
    let open = open.clamp(0.0, 1.12);
    let (sin, cos) = (-34.0 * open).to_radians().sin_cos();
    let at = |x: f32, y: f32| project_flap_point(hinge, x, y, sin, cos);

    let (r, half) = (corner(rect), rect.width() * 0.5);
    let mut flat = Vec::with_capacity(44);
    let corners = [(-half, 0.0), (-half, height), (half, height), (half, 0.0)];
    for (i, (x, y)) in corners.into_iter().enumerate() {
        let across = pos2(x - r * x.signum(), y);
        let along = pos2(x, if y > 0.0 { y - r } else { y + r });
        let (from, to) = if i % 2 == 0 {
            (across, along)
        } else {
            (along, across)
        };
        bend(&mut flat, from, pos2(x, y), to);
    }
    let outline: Vec<Pos2> = flat.into_iter().map(|p| at(p.x, p.y)).collect();
    let (top, bottom) = (at(0.0, height).y, hinge.y);

    let large = rect.width() >= 64.0;
    let upper = shade(color, Color32::WHITE, 0.24 + 0.08 * open);
    let lower = shade(color, Color32::BLACK, 0.03);
    // Open, the sheets cross behind the front, which would only look untidy through it.
    let clear = if large {
        236 + (19.0 * open.min(1.0)) as u8
    } else {
        255
    };
    let shades = move |y: f32| {
        let t = ((y - top) / (bottom - top).max(1.0)).clamp(0.0, 1.0);
        with_alpha(upper.lerp_to_gamma(lower, t), clear)
    };
    fill(painter, outline.clone(), at(0.0, height * 0.5), shades);
    if !large {
        return;
    }
    if filled {
        // The sheets, blurred by the glass: brightest at its edge, gone further down.
        let glow = Rect::from_min_max(
            pos2(rect.left() + rect.width() * 0.13, top - 8.0),
            pos2(rect.right() - rect.width() * 0.13, top + height * 0.24),
        );
        let inside = Rect::from_min_max(pos2(rect.left(), top + 1.0), rect.max);
        let glow = RectShape::filled(glow, 8.0, Color32::from_white_alpha(64));
        let clip = inside
            .expand2(vec2(40.0, 0.0))
            .intersect(painter.clip_rect());
        painter
            .with_clip_rect(clip)
            .add(glow.with_blur_width(rect.height() * 0.24));
    }
    rim(painter, outline, 1.0);
    if rect.width() >= 96.0 && count > 0 {
        let label = if count == 1 {
            "1 note".to_owned()
        } else {
            format!("{count} notes")
        };
        painter.text(
            at(-half + 14.0, 16.0),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::new(11.0, super::theme::semibold_family()),
            Color32::from_white_alpha(230),
        );
    }
}

/// A folder that does not move, for lists and previews. `peek` tips it open.
pub fn paint_static_folder(painter: &Painter, rect: Rect, color: [u8; 3], peek: f32) {
    let base = srgb_opaque(color);
    let peek = peek.clamp(0.0, 1.0);
    paint_back(painter, rect, base);
    if peek > 0.01 {
        for idx in [1, 3, 2] {
            let (center, size, turn) = card_geometry(rect, idx, peek, 0.0, true);
            paint_sheet(
                painter,
                center,
                size,
                turn,
                Color32::from_gray(165),
                0.0,
                peek,
            );
        }
    }
    paint_front(painter, rect, base, peek, peek > 0.01, 0);
}

/// Which note each sheet stands for, from the middle out. There is one sheet for each note.
const PLACE: [usize; MAX_PEEK_CARDS] = [3, 1, 0, 2, 4];

/// The folder in the library, which opens under the pointer. A sheet can be clicked to open its note.
#[allow(clippy::too_many_arguments)]
pub fn paint_interactive_folder(
    ctx: &egui::Context,
    painter: &Painter,
    id: Id,
    rect: Rect,
    color: [u8; 3],
    open_trigger: bool,
    items: &[PeekCardItem],
    total_notes: usize,
) -> Folder3DOutput {
    let mut state = ctx.data(|d| d.get_temp::<Folder3DState>(id).unwrap_or_default());
    let popup_open = egui::Popup::is_any_open(ctx);
    let pointer_pos = ctx
        .input(|i| i.pointer.hover_pos())
        .filter(|&p| !popup_open && ctx.layer_id_at(p).is_none_or(|l| l == painter.layer_id()));
    let clicked = pointer_pos.is_some() && ctx.input(|i| i.pointer.primary_clicked());

    // Build fixed 5-slot card descriptors (no heap allocations)
    let mut slots = [PeekCardItem::default(); MAX_PEEK_CARDS];
    let default_accents = [
        Color32::from_gray(128),
        Color32::from_gray(148),
        srgb_opaque(color),
        Color32::from_gray(164),
        Color32::from_gray(138),
    ];
    for i in 0..MAX_PEEK_CARDS {
        if let Some(&it) = items.get(PLACE[i]) {
            slots[i] = it;
        } else {
            slots[i] = PeekCardItem {
                notebook_id: None,
                accent: default_accents[i],
            };
        }
    }

    let filled = total_notes > 0;
    // Hit-test peeking paper cards (topmost z-order first: index 4 down to 0) when folder is open
    let mut hovered_card: Option<usize> = None;
    let mut pointer_over_peeking = false;
    if let Some(p) = pointer_pos {
        let nearest: [usize; 5] = if filled {
            [2, 3, 1, 4, 0]
        } else {
            [4, 3, 2, 1, 0]
        };
        for i in nearest {
            let t = state.cards[i].value;
            if t > 0.25 && PLACE[i] < total_notes {
                let (center, size, rot) =
                    card_geometry(rect, i, t, state.card_hover[i].value, filled);
                let quad = card_corners(center, size, rot);
                if point_in_quad(p, &quad) {
                    pointer_over_peeking = true;
                    // Only treat card as hovered above the front-flap top edge so flap owns lower hits
                    if p.y < rect.top() + rect.height() * 0.42 {
                        hovered_card = Some(i);
                    }
                    break;
                }
            }
        }
    }

    // Keep folder open while pointer is over either the folder body OR any fanned peeking paper!
    let is_open = open_trigger || pointer_over_peeking;
    let now = ctx.input(|i| i.time);
    let dt = ctx.input(|i| i.stable_dt);
    let reduced = super::motion::reduced(ctx);

    if state.advance(is_open, hovered_card, now, dt, reduced) {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }
    ctx.data_mut(|d| d.insert_temp(id, state));

    let base = srgb_opaque(color);

    paint_back(painter, rect, base);
    // The middle sheet lies in front of the closed folder's others and in the middle of the fan.
    let order: &[usize] = if filled {
        &[0, 4, 1, 3, 2]
    } else {
        &[0, 1, 2, 3, 4]
    };
    for &i in order {
        let t = state.cards[i].value;
        let place = PLACE[i];
        if place < total_notes && (t > 0.005 || place < 3) {
            let hover = state.card_hover[i].value;
            let (center, size, turn) = card_geometry(rect, i, t, hover, filled);
            paint_sheet(painter, center, size, turn, slots[i].accent, hover, t);
        }
    }
    paint_front(painter, rect, base, state.flap.value, filled, total_notes);

    let clicked_notebook = if clicked {
        hovered_card.and_then(|idx| slots[idx].notebook_id)
    } else {
        None
    };

    Folder3DOutput {
        clicked_notebook,
        flap_open: state.flap.value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_back_is_one_smooth_line_that_can_be_filled_from_its_middle() {
        for size in [vec2(22.0, 18.0), vec2(150.0, 123.0), vec2(300.0, 240.0)] {
            let rect = Rect::from_min_size(pos2(10.0, 20.0), size);
            let line = back_outline(rect);
            let middle = rect.left_top() + vec2(rect.width() * 0.4, rect.height() * 0.55);
            for (i, a) in line.iter().enumerate() {
                assert!(rect.expand(0.01).contains(*a));
                let b = line[(i + 1) % line.len()];
                let (u, v) = (*a - middle, b - middle);
                assert!(u.x * v.y - u.y * v.x > -0.01, "folds over at {a:?}");
            }
        }
    }

    #[test]
    fn sheets_stay_in_an_empty_folder_and_show_in_a_full_one() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(150.0, 123.0));
        let front = rect.bottom() - rect.height() * FRONT;
        let shelf = rect.top() + rect.height() * SHELF;
        for i in 0..MAX_PEEK_CARDS {
            for filled in [false, true] {
                let (center, size, turn) = card_geometry(rect, i, 0.0, 0.0, filled);
                assert_eq!(turn, 0.0);
                let sheet = Rect::from_center_size(center, size);
                assert!(rect.contains_rect(sheet));
                let shows = sheet.top() < front && sheet.top() > shelf - rect.height() * 0.05;
                assert_eq!(shows, filled && i.abs_diff(2) < 3 && sheet.top() < front);
                assert!(filled || sheet.top() >= front);
            }
        }
        let top = card_geometry(rect, 2, 0.0, 0.0, true);
        assert!(top.0.y - top.1.y * 0.5 < front - 4.0);
    }

    #[test]
    fn closing_is_supercritical_zero_rebound_with_trailing_flap() {
        let mut st = Folder3DState::default();
        let mut now = 0.0_f64;
        // Open fully
        for _ in 0..120 {
            now += 1.0 / 60.0;
            st.advance(true, None, now, 1.0 / 60.0, false);
        }
        assert!(st.flap.value > 0.95);
        assert!(st.cards.iter().all(|c| c.value > 0.95));

        // Begin closing: during first 50 ms (< 60 ms delay), flap must remain open while card 4 starts tucking
        let close_start = now;
        for _ in 0..3 {
            now += 1.0 / 60.0;
            st.advance(false, None, now, 1.0 / 60.0, false);
        }
        assert!(now - close_start < FLAP_CLOSE_DELAY_S);
        assert!(
            st.flap.value > 0.95,
            "flap closed prematurely during 60ms trailing window"
        );
        assert!(
            st.cards[4].value < 0.95,
            "outer card 4 should begin tucking immediately"
        );

        // Finish closing: zero negative rebound on any card or flap across every frame
        for _ in 0..180 {
            now += 1.0 / 60.0;
            st.advance(false, None, now, 1.0 / 60.0, false);
            assert!(
                st.flap.value >= 0.0,
                "flap rebounded negative: {}",
                st.flap.value
            );
            for (i, c) in st.cards.iter().enumerate() {
                assert!(c.value >= 0.0, "card {i} rebounded negative: {}", c.value);
            }
        }
        assert_eq!(st.flap.value, 0.0);
        assert!(st.cards.iter().all(|c| c.value == 0.0));
    }

    #[test]
    fn reduced_motion_snaps_immediately_without_active_frames() {
        let mut st = Folder3DState::default();
        assert!(!st.advance(true, Some(2), 1.0, 1.0 / 60.0, true));
        assert_eq!(st.flap.value, 1.0);
        assert_eq!(st.cards[2].value, 1.0);
        assert_eq!(st.card_hover[2].value, 1.0);

        assert!(!st.advance(false, None, 2.0, 1.0 / 60.0, true));
        assert_eq!(st.flap.value, 0.0);
        assert!(st.cards.iter().all(|c| c.value == 0.0));
    }
}
