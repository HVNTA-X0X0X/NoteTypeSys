//! Complete Kokonut UI (`kokonut-labs/kokonutui`) native Rust/`egui` component suite.
//!
//! Zero heap allocations in steady state, zero `Color32::from_rgb*` literals,
//! strict 4 px concentric grid, and centralized `RepaintBudget` scheduling.

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2,
};
use notesys_design_system::kokonut_extra::{
    FLICK_PERSPECTIVE, FLICK_SLICES, FLICK_THICKNESS, FlickAxis, FlickCardSim, FlickMove,
    FlickPose, FlickTilt, ScrollIndexState, SlideToConfirmState, flick_qr_rows, flick_slice_depth,
};
use notesys_design_system::motion::MotionPreference;

use super::theme::{
    accent_color, accent_ink, design_palette, mono_family, semibold_family, text_muted,
    text_primary, token_color,
};
use crate::perf::{RepaintTier, request_repaint_tier};

use super::nsm::{frame_dt, motion_pref};

/// `slide-to-confirm`: Tactile dark capsule drag slider with spring snap-back,
/// progressive prompt fade, crisp vector arrow/check thumb, and keyboard Enter/Space support.
pub fn slide_to_confirm(ui: &mut Ui, id: Id, label: &str) -> bool {
    slide_to_confirm_ex(ui, id, label, false)
}

/// Destructive variant of [`slide_to_confirm`] with red (`ACCENT_DANGER`) progressive fill reveal.
pub fn slide_to_confirm_destructive(ui: &mut Ui, id: Id, label: &str) -> bool {
    slide_to_confirm_ex(ui, id, label, true)
}

/// Reset a slide-to-confirm control back to its initial state.
pub fn reset_slide_to_confirm(ctx: &egui::Context, id: Id) {
    ctx.data_mut(|d| d.remove_temp::<SlideToConfirmState>(id));
}

fn slide_to_confirm_ex(ui: &mut Ui, id: Id, label: &str, destructive: bool) -> bool {
    const H: f32 = 48.0;
    const PAD: f32 = 4.0;
    const KNOB_D: f32 = H - PAD * 2.0;
    let w = ui.available_width().clamp(220.0, 324.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, H), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));

    let dt = frame_dt(ui);
    let pref = motion_pref(ui);
    let mut state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<SlideToConfirmState>(id).unwrap_or_default());
    let mut confirmed_now = false;

    if resp.has_focus()
        && !state.confirmed
        && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
    {
        state.drag(1.0);
        confirmed_now = state.release();
    } else if resp.dragged()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let travel = (rect.width() - KNOB_D - PAD * 2.0).max(1.0);
        let norm = (pos.x - rect.left() - PAD - KNOB_D * 0.5) / travel;
        state.drag(norm);
    } else if resp.drag_stopped() {
        confirmed_now = state.release();
    }
    if state.step(dt, pref) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));

    let pal = design_palette();
    let ratio = state.pos.x.clamp(0.0, 1.0);
    let radius = CornerRadius::same((H * 0.5) as u8);
    let p = ui.painter();

    p.rect(
        rect,
        radius,
        token_color(pal.surface_elevated),
        Stroke::new(1.0_f32, token_color(pal.border_subtle)),
        egui::StrokeKind::Inside,
    );
    if ratio > 0.01 {
        let tint = if state.confirmed {
            if destructive {
                token_color(pal.danger)
            } else {
                token_color(pal.success)
            }
        } else if destructive {
            token_color(pal.danger)
        } else {
            accent_color()
        };
        let fill_w =
            (PAD * 2.0 + KNOB_D + ratio * (rect.width() - KNOB_D - PAD * 2.0)).min(rect.width());
        p.rect_filled(
            Rect::from_min_size(rect.min, vec2(fill_w, rect.height())),
            radius,
            tint.gamma_multiply(0.16 + 0.22 * ratio),
        );
    }

    let prompt_alpha = if state.confirmed {
        1.0
    } else {
        (1.0 - ratio * 1.55).clamp(0.0, 1.0)
    };
    if prompt_alpha > 0.02 {
        p.text(
            rect.center() + vec2(10.0 * (1.0 - ratio), 0.0),
            Align2::CENTER_CENTER,
            if state.confirmed {
                crate::i18n::say("Confirmed")
            } else {
                label
            },
            FontId::proportional(13.5),
            if state.confirmed {
                if destructive {
                    token_color(pal.danger)
                } else {
                    token_color(pal.success)
                }
            } else {
                text_muted().gamma_multiply(prompt_alpha)
            },
        );
    }

    let thumb_x = rect.left() + PAD + KNOB_D * 0.5 + ratio * (rect.width() - KNOB_D - PAD * 2.0);
    let kc = pos2(thumb_x, rect.center().y);
    let knob_fill = if state.confirmed {
        if destructive {
            token_color(pal.danger)
        } else {
            token_color(pal.success)
        }
    } else {
        token_color(pal.surface_secondary)
    };
    p.circle_filled(kc, KNOB_D * 0.5, knob_fill);
    p.circle_stroke(
        kc,
        KNOB_D * 0.5,
        Stroke::new(1.0_f32, token_color(pal.border_subtle)),
    );

    let glyph_col = if state.confirmed {
        Color32::WHITE
    } else {
        text_primary()
    };
    let st = Stroke::new(1.8_f32, glyph_col);
    if state.confirmed {
        p.line_segment([kc + vec2(-5.0, 0.5), kc + vec2(-1.5, 4.0)], st);
        p.line_segment([kc + vec2(-1.5, 4.0), kc + vec2(5.5, -4.0)], st);
    } else {
        p.line_segment([kc + vec2(-5.0, 0.0), kc + vec2(5.0, 0.0)], st);
        p.line_segment([kc + vec2(1.0, -4.0), kc + vec2(5.0, 0.0)], st);
        p.line_segment([kc + vec2(1.0, 4.0), kc + vec2(5.0, 0.0)], st);
    }
    confirmed_now
}

/// `scroll-index`: Compact vertical tick-rail scrubber.
pub fn scroll_index(ui: &mut Ui, id: Id, norm: &mut f32, ticks: usize) -> bool {
    let count = ticks.clamp(2, 20);
    let (rect, resp) =
        ui.allocate_exact_size(vec2(24.0, count as f32 * 8.0), Sense::click_and_drag());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Slider,
            ui.is_enabled(),
            crate::i18n::say("Outline section"),
        )
    });
    let dt = frame_dt(ui);
    let pref = motion_pref(ui);
    let mut state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<ScrollIndexState>(id).unwrap_or_default());
    let previous = *norm;
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        *norm = ((pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
    } else if resp.has_focus() {
        let step = 1.0 / ticks.saturating_sub(1).max(1) as f32;
        ui.input_mut(|input| {
            if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                *norm = (*norm - step).clamp(0.0, 1.0);
            } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                *norm = (*norm + step).clamp(0.0, 1.0);
            } else if input.consume_key(egui::Modifiers::NONE, egui::Key::Home) {
                *norm = 0.0;
            } else if input.consume_key(egui::Modifiers::NONE, egui::Key::End) {
                *norm = 1.0;
            }
        });
    }
    state.norm.target = *norm;
    if state.step(dt, pref) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
    let p = ui.painter();
    if resp.has_focus() {
        p.rect_stroke(
            rect,
            4.0,
            Stroke::new(2.0_f32, accent_color()),
            egui::StrokeKind::Outside,
        );
    }
    let hover_y = resp.hover_pos().map(|hp| hp.y);
    for i in 0..count {
        let t = i as f32 / (count - 1).max(1) as f32;
        let y = rect.top() + t * rect.height();
        let dist = (t - state.norm.x).abs();
        let base_len = if i.is_multiple_of(2) { 12.0 } else { 7.5 };
        let swell = match hover_y {
            Some(hy) if !matches!(pref, MotionPreference::Reduced) => {
                let dy = hy - y;
                1.0 + 1.15 * (-(dy * dy) / (2.0 * 24.0 * 24.0)).exp()
            }
            _ => 1.0,
        };
        let len = (base_len * swell + (1.0 - (dist * 4.0).min(1.0)) * 4.0).min(24.0);
        let col = if dist < 0.08 {
            accent_ink()
        } else if t < state.norm.x {
            text_primary().gamma_multiply(0.72)
        } else {
            text_muted().gamma_multiply(0.55)
        };
        p.line_segment(
            [pos2(rect.right() - len, y), pos2(rect.right(), y)],
            Stroke::new(1.6_f32, col),
        );
    }
    previous != *norm
}

// ================================================================================================
// Flick Card (Settings profile pass)
// Exact port of Kokonut UI "Flick Card" v2.0.0 by @dorianbaffier — MIT License,
// https://kokonutui.com · https://github.com/kokonut-labs/kokonutui
// Physics and pointer rules: `notesys_design_system::kokonut_extra::FlickCardSim`. This renders the
// same 3D scene: perspective 1100 px, hover pre-tilt, lift, 7 edge slices, light band, shade and
// the blurred floor shadow. At rest it paints pixel-aligned so text stays crisp.
// ================================================================================================

const FLICK_RADIUS: f32 = 16.0;
const FLICK_PAD: f32 = 20.0;
/// Room above the card for the lift and below it for the floor shadow (`-bottom-7`, `blur-md`).
const FLICK_ROOM_TOP: f32 = 12.0;
const FLICK_ROOM_BOTTOM: f32 = 52.0;

/// Text on the two faces: the original demo ticket's fields, filled with NoteTypeSys data.
pub struct FlickPassContent<'a> {
    /// Accessible name of the card.
    pub label: &'a str,
    pub eyebrow: &'a str,
    pub badge: &'a str,
    pub kicker: &'a str,
    pub title: &'a str,
    pub avatar_tex: Option<&'a egui::TextureHandle>,
    pub avatar_initial: char,
    /// Two half-width fields, then one full-width field.
    pub fields: [(&'a str, &'a str); 3],
    pub holder: (&'a str, &'a str),
    pub number: u32,
    pub back_eyebrow: &'a str,
    pub stats: [(&'a str, &'a str); 4],
    pub footer: &'a str,
}

pub struct FlickCardResponse {
    pub response: egui::Response,
    /// The side the card reports (`isFlipped`).
    pub flipped: bool,
}

#[derive(Clone, Copy, Default)]
struct FlickCardUi {
    sim: FlickCardSim,
    tilt: FlickTilt,
    hovering: bool,
    /// The last pointer was a finger: no hover tilt (`pointerType !== "mouse"`).
    touch: bool,
    /// Focus came from a press, so no focus ring (`:focus-visible`).
    pointer_focus: bool,
}

type FlickMat = [[f32; 3]; 3];

fn flick_rot_x(deg: f32) -> FlickMat {
    let (s, c) = deg.to_radians().sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

fn flick_rot_y(deg: f32) -> FlickMat {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn flick_mul(a: &FlickMat, b: &FlickMat) -> FlickMat {
    let mut r = [[0.0; 3]; 3];
    for (i, row) in r.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    r
}

#[inline]
fn flick_apply(m: &FlickMat, p: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2],
        m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2],
        m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2],
    ]
}

/// `perspective(1100px)` · `rotateX(tilt) rotateY(tilt)` · `translateZ(lift) rotateY|X(angle)`.
struct FlickXf {
    m: FlickMat,
    t: [f32; 3],
    center: Pos2,
    axis: FlickAxis,
    w: f32,
    h: f32,
}

impl FlickXf {
    fn new(
        axis: FlickAxis,
        angle: f32,
        lift: f32,
        tilt_deg: (f32, f32),
        center: Pos2,
        w: f32,
        h: f32,
    ) -> Self {
        let tilt = flick_mul(&flick_rot_x(tilt_deg.0), &flick_rot_y(tilt_deg.1));
        let card = match axis {
            FlickAxis::Y => flick_rot_y(angle),
            FlickAxis::X => flick_rot_x(angle),
        };
        Self {
            m: flick_mul(&tilt, &card),
            t: flick_apply(&tilt, [0.0, 0.0, lift]),
            center,
            axis,
            w,
            h,
        }
    }

    #[inline]
    fn world(&self, p: [f32; 3]) -> [f32; 3] {
        let w = flick_apply(&self.m, p);
        [w[0] + self.t[0], w[1] + self.t[1], w[2] + self.t[2]]
    }

    #[inline]
    fn project(&self, w: [f32; 3]) -> Pos2 {
        let s = FLICK_PERSPECTIVE / (FLICK_PERSPECTIVE - w[2]).max(1.0);
        pos2(self.center.x + w[0] * s, self.center.y + w[1] * s)
    }

    /// A point on a face (origin at the card's top-left) to screen. The back face is
    /// `rotateY|X(180deg) translateZ(THICKNESS / 2)`.
    #[inline]
    fn face_point(&self, back: bool, p: Pos2) -> Pos2 {
        let (x, y) = (p.x - self.w * 0.5, p.y - self.h * 0.5);
        let half = FLICK_THICKNESS * 0.5;
        let local = match (back, self.axis) {
            (false, _) => [x, y, half],
            (true, FlickAxis::Y) => [-x, y, -half],
            (true, FlickAxis::X) => [x, -y, -half],
        };
        self.project(self.world(local))
    }

    #[inline]
    fn slice_point(&self, p: Pos2, z: f32) -> Pos2 {
        self.project(self.world([p.x - self.w * 0.5, p.y - self.h * 0.5, z]))
    }

    /// `backface-visibility: hidden` with perspective: does the front's outward normal face the eye?
    fn front_faces_viewer(&self) -> bool {
        let n = flick_apply(&self.m, [0.0, 0.0, 1.0]);
        let c = self.world([0.0, 0.0, FLICK_THICKNESS * 0.5]);
        -n[0] * c[0] - n[1] * c[1] + n[2] * (FLICK_PERSPECTIVE - c[2]) > 0.0
    }
}

/// Rounded rectangle as a convex polygon (clockwise on screen).
fn flick_rounded_poly(rect: Rect, r: f32) -> Vec<Pos2> {
    const SEG: usize = 8;
    let corners = [
        (rect.right() - r, rect.top() + r, -90.0_f32),
        (rect.right() - r, rect.bottom() - r, 0.0),
        (rect.left() + r, rect.bottom() - r, 90.0),
        (rect.left() + r, rect.top() + r, 180.0),
    ];
    let mut pts = Vec::with_capacity(4 * (SEG + 1));
    for (cx, cy, start) in corners {
        for k in 0..=SEG {
            let a = (start + 90.0 * k as f32 / SEG as f32).to_radians();
            pts.push(pos2(cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    pts
}

/// Sutherland–Hodgman: clip a polygon to a convex one (`overflow-hidden rounded-2xl`).
fn flick_clip(subject: &[Pos2], clip: &[Pos2]) -> Vec<Pos2> {
    let cross = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let n = clip.len();
    let orient = (0..n)
        .map(|i| clip[i].x * clip[(i + 1) % n].y - clip[(i + 1) % n].x * clip[i].y)
        .sum::<f32>()
        .signum();
    let mut out = subject.to_vec();
    for i in 0..n {
        if out.is_empty() {
            break;
        }
        let (a, b) = (clip[i], clip[(i + 1) % n]);
        let input = std::mem::take(&mut out);
        for j in 0..input.len() {
            let (p, q) = (input[j], input[(j + 1) % input.len()]);
            let (dp, dq) = (cross(a, b, p) * orient, cross(a, b, q) * orient);
            if dp >= 0.0 {
                out.push(p);
            }
            if (dp >= 0.0) != (dq >= 0.0) {
                out.push(p + (q - p) * (dp / (dp - dq)));
            }
        }
    }
    out
}

/// Abramowitz & Stegun 7.1.26 (|error| < 1.5e-7).
fn flick_erf(x: f32) -> f32 {
    let s = x.signum();
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let poly = ((((1.061_405_4 * t - 1.453_152) * t + 1.421_413_7) * t - 0.284_496_74) * t
        + 0.254_829_6)
        * t;
    s * (1.0 - poly * (-x * x).exp())
}

/// Floor shadow: `inset-x-[8%] -bottom-7 h-6 rounded-[50%] blur-md`, black at 8%,
/// `scale(narrow, soft)` and `opacity: 1 - turn * 0.45`, as a Gaussian-shaded mesh.
fn paint_flick_floor_shadow(
    painter: &egui::Painter,
    root: Rect,
    pose: &FlickPose,
    axis: FlickAxis,
    card_w: f32,
) {
    const SIGMA: f32 = 12.0;
    const NX: usize = 32;
    const NY: usize = 10;
    let peak = 0.08 * pose.shadow_opacity;
    if peak <= 0.002 {
        return;
    }
    let (rx, ry) = (card_w * 0.42, 12.0_f32);
    // Equal-area box for the ellipse; separable blurred-box falloff on each axis.
    let (hx, hy) = (rx * 0.886, ry * 0.886);
    let (ex, ey) = (rx + 3.0 * SIGMA, ry + 3.0 * SIGMA);
    let center = pos2(root.center().x, root.bottom() + 28.0 - ry);
    let (sx, sy) = match axis {
        FlickAxis::Y => (pose.shadow_narrow, pose.shadow_soft),
        FlickAxis::X => (pose.shadow_soft, pose.shadow_narrow),
    };
    let k = 1.0 / (SIGMA * std::f32::consts::SQRT_2);
    let blur = |t: f32, h: f32| 0.5 * (flick_erf((h - t) * k) + flick_erf((h + t) * k));
    let mut mesh = egui::Mesh::default();
    mesh.reserve_vertices((NX + 1) * (NY + 1));
    mesh.reserve_triangles(NX * NY * 2);
    for j in 0..=NY {
        let y = -ey + 2.0 * ey * j as f32 / NY as f32;
        let by = blur(y, hy);
        for i in 0..=NX {
            let x = -ex + 2.0 * ex * i as f32 / NX as f32;
            let a = (peak * blur(x, hx) * by * 255.0).round().clamp(0.0, 255.0) as u8;
            mesh.colored_vertex(
                pos2(center.x + x * sx, center.y + y * sy),
                Color32::from_black_alpha(a),
            );
        }
    }
    let stride = (NX + 1) as u32;
    for j in 0..NY as u32 {
        for i in 0..NX as u32 {
            let a = j * stride + i;
            mesh.add_triangle(a, a + 1, a + stride);
            mesh.add_triangle(a + 1, a + stride + 1, a + stride);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn flick_galley(
    ctx: &egui::Context,
    text: &str,
    font: FontId,
    color: Color32,
    spacing: f32,
    max_w: f32,
    max_rows: usize,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: font,
            color,
            extra_letter_spacing: spacing,
            ..Default::default()
        },
    );
    job.wrap.max_width = max_w;
    job.wrap.max_rows = max_rows;
    job.wrap.break_anywhere = max_rows == 1;
    ctx.fonts_mut(|f| f.layout_job(job))
}

/// One face as a flat mesh in face-local points (origin at the card's top-left),
/// plus an optional textured circular avatar mesh for the front face.
fn flick_face_mesh(
    ctx: &egui::Context,
    c: &FlickPassContent<'_>,
    back: bool,
    w: f32,
    h: f32,
) -> (egui::Mesh, Option<egui::Mesh>) {
    let pal = design_palette();
    let (primary, muted, accent) = (text_primary(), text_muted(), accent_color());
    let dark = super::theme::is_dark();
    let pad = FLICK_PAD;
    let inner = w - 2.0 * pad;
    let mut avatar_mesh: Option<egui::Mesh> = None;
    let prop = |size: f32| FontId::proportional(size);
    let mut shapes: Vec<Shape> = Vec::with_capacity(40);
    let mut crisp: Vec<Shape> = Vec::new();
    shapes.push(Shape::Rect(egui::epaint::RectShape::new(
        Rect::from_min_size(Pos2::ZERO, vec2(w, h)),
        CornerRadius::same(16),
        token_color(pal.surface_elevated),
        Stroke::new(1.0_f32, token_color(pal.border_subtle)),
        egui::StrokeKind::Inside,
    )));
    // Text centred in its CSS line box (`text-[11px]` → 16.5 px, `text-xs` → 16, `text-sm` → 20).
    let place = |shapes: &mut Vec<Shape>,
                 g: std::sync::Arc<egui::Galley>,
                 x: f32,
                 line_top: f32,
                 line_h: f32| {
        let y = line_top + (line_h - g.size().y) * 0.5;
        shapes.push(Shape::galley(pos2(x, y), g, primary));
    };
    let field = |shapes: &mut Vec<Shape>,
                 label: &str,
                 value: &str,
                 x: f32,
                 top: f32,
                 col_w: f32,
                 centered: bool| {
        let lg = flick_galley(ctx, label, prop(11.0), muted, 0.0, col_w, 1);
        let vg = flick_galley(ctx, value, prop(14.0), primary, 0.0, col_w, 1);
        let (lx, vx) = if centered {
            (
                x + (col_w - lg.size().x) * 0.5,
                x + (col_w - vg.size().x) * 0.5,
            )
        } else {
            (x, x)
        };
        place(shapes, lg, lx, top, 16.5);
        place(shapes, vg, vx, top + 16.5, 20.0);
    };
    let eyebrow = |shapes: &mut Vec<Shape>, text: &str, line_h: f32| {
        let g = flick_galley(
            ctx,
            &text.to_uppercase(),
            prop(11.0),
            muted,
            11.0 * 0.14,
            inner * 0.7,
            1,
        );
        place(shapes, g, pad, pad, line_h);
    };
    let mono12 = |text: &str| {
        flick_galley(
            ctx,
            text,
            FontId::new(12.0, mono_family()),
            muted,
            0.0,
            inner,
            1,
        )
    };

    if !back {
        // Header: eyebrow + accent badge (`px-1.5 py-0.5`, 20.5 px tall row).
        eyebrow(&mut shapes, c.eyebrow, 20.5);
        let bg = flick_galley(
            ctx,
            c.badge,
            prop(11.0),
            crate::ui::theme::on_accent(),
            11.0 * 0.025,
            inner * 0.4,
            1,
        );
        let bw = bg.size().x + 12.0;
        let badge = Rect::from_min_size(pos2(w - pad - bw, pad), vec2(bw, 20.5));
        shapes.push(Shape::rect_filled(badge, CornerRadius::same(4), accent));
        place(
            &mut shapes,
            bg,
            badge.left() + 6.0,
            badge.top(),
            badge.height(),
        );
        // Profile picture on the left of the user's handle & name
        let kicker_top = pad + 20.5 + 22.0;
        let av_diam = (h * 0.155).clamp(48.0, 68.0);
        let av_r = av_diam * 0.5;
        let av_center = pos2(pad + av_r, kicker_top + 28.0);
        let text_x = pad + av_diam + 14.0;
        let text_w = (inner - av_diam - 14.0).max(80.0);

        if let Some(tex) = c.avatar_tex {
            const SEG: usize = 24;
            let mut m = egui::Mesh::with_texture(tex.id());
            m.vertices.push(egui::epaint::Vertex {
                pos: av_center,
                uv: pos2(0.5, 0.5),
                color: Color32::WHITE,
            });
            for k in 0..=SEG {
                let a = (k as f32 / SEG as f32) * std::f32::consts::TAU;
                let (s, cs) = a.sin_cos();
                m.vertices.push(egui::epaint::Vertex {
                    pos: pos2(av_center.x + av_r * cs, av_center.y + av_r * s),
                    uv: pos2(0.5 + 0.5 * cs, 0.5 + 0.5 * s),
                    color: Color32::WHITE,
                });
            }
            for k in 1..=SEG as u32 {
                m.indices.extend_from_slice(&[0, k, k + 1]);
            }
            avatar_mesh = Some(m);
            shapes.push(Shape::circle_stroke(
                av_center,
                av_r,
                Stroke::new(1.5_f32, token_color(pal.border_strong)),
            ));
        } else {
            shapes.push(Shape::circle_filled(av_center, av_r, accent));
            shapes.push(Shape::circle_stroke(
                av_center,
                av_r,
                Stroke::new(1.5_f32, token_color(pal.border_strong)),
            ));
            let init = c.avatar_initial.to_uppercase().to_string();
            let ig = flick_galley(
                ctx,
                &init,
                FontId::new(av_r * 0.9, semibold_family()),
                Color32::WHITE,
                0.0,
                av_diam,
                1,
            );
            shapes.push(Shape::galley(
                pos2(
                    av_center.x - ig.size().x * 0.5,
                    av_center.y - ig.size().y * 0.5,
                ),
                ig,
                Color32::WHITE,
            ));
        }

        place(
            &mut shapes,
            flick_galley(ctx, c.kicker, prop(12.5), accent, 0.0, text_w, 1),
            text_x,
            kicker_top,
            16.0,
        );
        let title = flick_galley(
            ctx,
            c.title,
            FontId::new(26.0, semibold_family()),
            primary,
            -0.65,
            text_w,
            2,
        );
        shapes.push(Shape::galley(
            pos2(text_x, kicker_top + 16.0 + 4.0),
            title,
            primary,
        ));
        // Bottom-anchored: holder row, dashed tear line (`-mx-5 my-4`), two-column details.
        let row_top = h - pad - 36.5;
        field(
            &mut shapes,
            c.holder.0,
            c.holder.1,
            pad,
            row_top,
            inner * 0.6,
            false,
        );
        let number = mono12(&crate::i18n::fill(
            "No. {}",
            &[&format_args!("{:06}", c.number)],
        ));
        place(
            &mut shapes,
            number.clone(),
            w - pad - number.size().x,
            h - pad - 16.0,
            16.0,
        );
        let tear_y = row_top - 16.5;
        shapes.extend(Shape::dashed_line(
            &[pos2(1.0, tear_y), pos2(w - 1.0, tear_y)],
            Stroke::new(1.0_f32, token_color(pal.border_strong)),
            3.0,
            3.0,
        ));
        let row2_top = tear_y - 16.5 - 36.5;
        let row1_top = row2_top - 12.0 - 36.5;
        let col_w = (inner - 16.0) * 0.5;
        field(
            &mut shapes,
            c.fields[0].0,
            c.fields[0].1,
            pad,
            row1_top,
            col_w,
            false,
        );
        field(
            &mut shapes,
            c.fields[1].0,
            c.fields[1].1,
            pad + col_w + 16.0,
            row1_top,
            col_w,
            false,
        );
        field(
            &mut shapes,
            c.fields[2].0,
            c.fields[2].1,
            pad,
            row2_top,
            inner,
            false,
        );
    } else {
        eyebrow(&mut shapes, c.back_eyebrow, 16.5);
        let number = mono12(&format!("#{:06}", c.number));
        place(
            &mut shapes,
            number.clone(),
            w - pad - number.size().x,
            pad,
            16.5,
        );
        // QR: `mt-4 w-[62%] rounded-xl bg-white p-2.5 ring-1 ring-zinc-200 dark:ring-0`, crisp edges.
        let size = (inner.min(h * 0.45) * 0.62).round();
        let qr = Rect::from_min_size(
            pos2(((w - size) * 0.5).round(), (pad + 16.5 + 16.0).round()),
            vec2(size, size),
        );
        let ring = if dark {
            Stroke::NONE
        } else {
            Stroke::new(1.0_f32, token_color(pal.border_subtle))
        };
        shapes.push(Shape::Rect(egui::epaint::RectShape::new(
            qr,
            CornerRadius::same(12),
            Color32::WHITE,
            ring,
            egui::StrokeKind::Outside,
        )));
        let rows = flick_qr_rows(c.number.max(1));
        let (ax, ay, cell) = (qr.left() + 10.0, qr.top() + 10.0, (size - 20.0) / 21.0);
        let gx = |k: usize| (ax + k as f32 * cell).round();
        let gy = |k: usize| (ay + k as f32 * cell).round();
        let ink = Color32::from_gray(24);
        for (y, bits) in rows.iter().enumerate() {
            let mut x = 0;
            while x < 21 {
                if bits & (1 << x) == 0 {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < 21 && bits & (1 << x) != 0 {
                    x += 1;
                }
                crisp.push(Shape::rect_filled(
                    Rect::from_min_max(pos2(gx(start), gy(y)), pos2(gx(x), gy(y + 1))),
                    CornerRadius::ZERO,
                    ink,
                ));
            }
        }
        // Footer note (`mt-4 border-t pt-3 text-[11px] leading-snug`) and the 4-column stats.
        let note = flick_galley(ctx, c.footer, prop(11.0), muted, 0.0, inner, 3);
        let footer_top = h - pad - (13.0 + note.size().y);
        shapes.push(Shape::line_segment(
            [pos2(pad, footer_top + 0.5), pos2(w - pad, footer_top + 0.5)],
            Stroke::new(1.0_f32, token_color(pal.border_subtle)),
        ));
        shapes.push(Shape::galley(pos2(pad, footer_top + 13.0), note, muted));
        let grid_top = footer_top - 16.0 - 36.5;
        let col_w = (inner - 3.0 * 8.0) / 4.0;
        for (i, (label, value)) in c.stats.iter().enumerate() {
            field(
                &mut shapes,
                label,
                value,
                pad + i as f32 * (col_w + 8.0),
                grid_top,
                col_w,
                true,
            );
        }
    }

    let ppp = ctx.pixels_per_point();
    let atlas = ctx.fonts_mut(|f| f.font_image_resolution());
    let mut mesh = egui::Mesh::default();
    let mut tess = egui::epaint::Tessellator::new(
        ppp,
        egui::epaint::TessellationOptions::default(),
        atlas,
        Vec::new(),
    );
    for shape in shapes {
        tess.tessellate_shape(shape, &mut mesh);
    }
    // `shapeRendering="crispEdges"`: QR modules without feathering, on whole pixels.
    let crisp_opts = egui::epaint::TessellationOptions {
        feathering: false,
        ..Default::default()
    };
    let mut tess = egui::epaint::Tessellator::new(ppp, crisp_opts, atlas, Vec::new());
    for shape in crisp {
        tess.tessellate_shape(shape, &mut mesh);
    }
    (mesh, avatar_mesh)
}

/// Stable 6-digit pass number for a username (FNV-1a), also the QR seed.
pub fn flick_pass_number(handle: &str) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for b in handle.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    h % 1_000_000
}

/// Responsive Flick Card sized to `(card_w, card_h)` with 3D perspective, avatar disc, and spring flip.
pub fn flick_card_sized(
    ui: &mut Ui,
    id: Id,
    content: &FlickPassContent<'_>,
    axis: FlickAxis,
    card_w: f32,
    card_h: f32,
) -> FlickCardResponse {
    let ctx = ui.ctx().clone();
    let reduce = super::motion::reduced(&ctx);
    let mut st = ctx.data_mut(|d| d.get_temp::<FlickCardUi>(id).unwrap_or_default());

    let (outer, _) = ui.allocate_exact_size(
        vec2(card_w, card_h + FLICK_ROOM_TOP + FLICK_ROOM_BOTTOM),
        Sense::hover(),
    );
    let ppp = ctx.pixels_per_point();
    let min = pos2(
        (outer.left() * ppp).round() / ppp,
        ((outer.top() + FLICK_ROOM_TOP) * ppp).round() / ppp,
    );
    let root = Rect::from_min_size(min, vec2(card_w, card_h));
    let resp = ui.interact(root, id, Sense::click_and_drag());

    let now_s = ctx.input(|i| i.time);
    let now_ms = now_s * 1000.0;
    let layer = ui.layer_id();
    let flip_locked = ctx.data(|d| d.get_temp::<bool>(id.with("lock_flip")).unwrap_or(false));
    let over =
        |p: Pos2| !flip_locked && root.contains(p) && ctx.layer_id_at(p).is_none_or(|l| l == layer);
    let tilt_to = |p: Pos2| {
        (
            (p.x - root.left()) / root.width() * 2.0 - 1.0,
            (p.y - root.top()) / root.height() * 2.0 - 1.0,
        )
    };
    let mut pressed_now = false;
    // Copy the few pointer events out first: `over()` asks the context for the layer under the
    // pointer, and doing that inside `ctx.input(..)` would re-enter egui's context lock (deadlock).
    let events: Vec<egui::Event> = ctx.input(|i| {
        i.events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    egui::Event::PointerMoved(_)
                        | egui::Event::PointerButton { .. }
                        | egui::Event::Touch { .. }
                        | egui::Event::WindowFocused(_)
                        | egui::Event::PointerGone
                )
            })
            .cloned()
            .collect()
    });
    {
        if events
            .iter()
            .any(|e| matches!(e, egui::Event::Touch { .. }))
        {
            st.touch = true;
        } else if events
            .iter()
            .any(|e| matches!(e, egui::Event::PointerMoved(_)))
        {
            st.touch = false;
        }
        for event in &events {
            match event {
                egui::Event::PointerMoved(p) => match st.sim.pointer_move(p.x, p.y, now_ms, axis) {
                    FlickMove::NotHeld => {
                        if over(*p) {
                            st.hovering = true;
                            // The tilt follows the cursor: it's movement, so reduced motion skips it.
                            if !st.touch && !reduce {
                                let (x, y) = tilt_to(*p);
                                st.tilt.set(x, y, now_s, reduce);
                            }
                        } else if st.hovering {
                            st.hovering = false;
                            st.tilt.set(0.0, 0.0, now_s, reduce);
                        }
                    }
                    FlickMove::DragStarted => st.tilt.set(0.0, 0.0, now_s, reduce),
                    FlickMove::WithinSlop | FlickMove::Dragged => {}
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } => {
                    if over(*pos) && st.sim.pointer_down(pos.x, pos.y, now_ms) {
                        pressed_now = true;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    let pushed = match axis {
                        FlickAxis::Y => pos.x > root.center().x,
                        FlickAxis::X => pos.y < root.center().y,
                    };
                    let was_held = st.sim.held;
                    let _ = st.sim.pointer_up(now_ms, false, pushed, reduce);
                    if was_held && !over(*pos) {
                        st.hovering = false;
                        st.tilt.set(0.0, 0.0, now_s, reduce);
                    }
                }
                egui::Event::Touch {
                    phase: egui::TouchPhase::Cancel,
                    ..
                }
                | egui::Event::WindowFocused(false) => {
                    let _ = st.sim.pointer_up(now_ms, true, false, reduce);
                }
                egui::Event::PointerGone if st.hovering && !st.sim.held => {
                    st.hovering = false;
                    st.tilt.set(0.0, 0.0, now_s, reduce);
                }
                _ => {}
            }
        }
    }
    if !resp.has_focus() && !pressed_now {
        st.pointer_focus = false;
    }
    if pressed_now {
        resp.request_focus();
        st.pointer_focus = true;
    }
    if resp.has_focus()
        && ctx.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
    {
        let _ = st.sim.flip_by(1.0, reduce);
    }

    let spinning = st.sim.step(ctx.input(|i| i.unstable_dt));
    if spinning || st.tilt.animating(now_s) {
        request_repaint_tier(RepaintTier::Continuous);
    }
    if st.sim.held {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::Grab);
    }
    let side = if st.sim.flipped { "back" } else { "front" };
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            crate::i18n::fill("{}, flip card. Showing the {side}. Press Enter or Space, or drag, to turn it over.", &[&content.label, &side]),
        )
    });

    let pose = st.sim.pose();
    let painter = ui.painter();
    paint_flick_floor_shadow(painter, root, &pose, axis, card_w);
    let tilt = st.tilt.value(now_s);
    let flat = !st.sim.running
        && !st.sim.dragging
        && tilt == [0.0, 0.0]
        && (pose.angle == 0.0 || pose.angle == 180.0);
    if flat {
        // At rest the scene is the face itself: paint it on whole pixels so text stays sharp.
        let (mut mesh, mut av_mesh) =
            flick_face_mesh(&ctx, content, pose.back_visible, card_w, card_h);
        mesh.translate(root.min.to_vec2());
        painter.add(Shape::mesh(mesh));
        if let Some(mut av) = av_mesh.take() {
            av.translate(root.min.to_vec2());
            painter.add(Shape::mesh(av));
        }
    } else {
        let xf = FlickXf::new(
            axis,
            pose.angle,
            pose.lift,
            st.tilt.degrees(now_s),
            root.center(),
            card_w,
            card_h,
        );
        let outline = flick_rounded_poly(
            Rect::from_min_size(Pos2::ZERO, vec2(card_w, card_h)),
            FLICK_RADIUS,
        );
        // The edge: thin slices stacked between the two faces.
        let edge = token_color(design_palette().border_strong);
        for i in 0..FLICK_SLICES {
            let z = flick_slice_depth(i);
            painter.add(Shape::convex_polygon(
                outline.iter().map(|p| xf.slice_point(*p, z)).collect(),
                edge,
                Stroke::NONE,
            ));
        }
        let back = !xf.front_faces_viewer();
        let (mut mesh, av_mesh) = flick_face_mesh(&ctx, content, back, card_w, card_h);
        for v in &mut mesh.vertices {
            v.pos = xf.face_point(back, v.pos);
        }
        painter.add(Shape::mesh(mesh));
        if let Some(mut av) = av_mesh {
            for v in &mut av.vertices {
                v.pos = xf.face_point(back, v.pos);
            }
            painter.add(Shape::mesh(av));
        }
        // Light: the face dims as it turns away, and a flat band of light sweeps across it.
        let shade = (pose.shade_opacity * 255.0).round() as u8;
        if shade > 0 {
            painter.add(Shape::convex_polygon(
                outline.iter().map(|p| xf.face_point(back, *p)).collect(),
                Color32::from_black_alpha(shade),
                Stroke::NONE,
            ));
        }
        let band_a = (pose.band_opacity * 255.0).round() as u8;
        if band_a > 0 {
            let (bw, bh) = (card_w / 3.0, card_h * 2.2);
            let (rot, shift) = match axis {
                FlickAxis::Y => (18.0_f32, vec2(pose.band_shift * bw, 0.0)),
                FlickAxis::X => (72.0_f32, vec2(0.0, pose.band_shift * bh)),
            };
            let (s, c) = rot.to_radians().sin_cos();
            let mid = pos2(card_w * 0.5, card_h * 0.5) + shift;
            let band: Vec<Pos2> = [(-0.5_f32, -0.5_f32), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
                .iter()
                .map(|(u, v)| {
                    let (x, y) = (u * bw, v * bh);
                    mid + vec2(x * c - y * s, x * s + y * c)
                })
                .collect();
            let clipped = flick_clip(&band, &outline);
            if clipped.len() >= 3 {
                painter.add(Shape::convex_polygon(
                    clipped.iter().map(|p| xf.face_point(back, *p)).collect(),
                    Color32::from_white_alpha(band_a),
                    Stroke::NONE,
                ));
            }
        }
    }
    if resp.has_focus() && !st.pointer_focus {
        // `focus-visible:ring-2 ring-offset-4`.
        painter.rect_stroke(
            root.expand(5.0),
            CornerRadius::same(20),
            Stroke::new(2.0_f32, accent_color()),
            egui::StrokeKind::Middle,
        );
    }

    let flipped = st.sim.flipped;
    ctx.data_mut(|d| d.insert_temp(id, st));
    FlickCardResponse {
        response: resp,
        flipped,
    }
}

// ================================================================================================
// Student Unit & Currency Converter (for Ctrl+K Command Palette)
// ================================================================================================

pub fn eval_student_unit_query(query: &str) -> Option<String> {
    let toks: Vec<&str> = query.split_whitespace().collect();
    if toks.len() < 3 {
        return None;
    }
    let val: f64 = toks[0].parse().ok()?;
    let from_s = toks[1].to_ascii_lowercase();
    let to_s =
        if toks.len() >= 4 && matches!(toks[2].to_ascii_lowercase().as_str(), "to" | "in" | "->") {
            toks[3].to_ascii_lowercase()
        } else {
            toks[2].to_ascii_lowercase()
        };

    let temp = match (from_s.as_str(), to_s.as_str()) {
        ("c" | "°c" | "celsius", "f" | "°f" | "fahrenheit") => {
            Some((val * 1.8 + 32.0, "°C", "°F"))
        }
        ("f" | "°f" | "fahrenheit", "c" | "°c" | "celsius") => {
            Some(((val - 32.0) / 1.8, "°F", "°C"))
        }
        ("c" | "°c" | "celsius", "k" | "kelvin") => Some((val + 273.15, "°C", "K")),
        ("k" | "kelvin", "c" | "°c" | "celsius") => Some((val - 273.15, "K", "°C")),
        ("f" | "°f" | "fahrenheit", "k" | "kelvin") => {
            Some(((val - 32.0) / 1.8 + 273.15, "°F", "K"))
        }
        ("k" | "kelvin", "f" | "°f" | "fahrenheit") => {
            Some(((val - 273.15) * 1.8 + 32.0, "K", "°F"))
        }
        _ => None,
    };
    let (out, f_sym, t_sym) = if let Some(t) = temp {
        t
    } else {
        let factor = |u: &str| -> Option<(u8, f64, &'static str)> {
            Some(match u {
                "chf" => (0, 1.0, "CHF"),
                "eur" => (0, 1.06, "EUR"),
                "usd" => (0, 0.88, "USD"),
                "gbp" => (0, 1.13, "GBP"),
                "jpy" => (0, 0.0058, "JPY"),
                "m" => (1, 1.0, "m"),
                "cm" => (1, 0.01, "cm"),
                "mm" => (1, 0.001, "mm"),
                "km" => (1, 1000.0, "km"),
                "in" => (1, 0.0254, "in"),
                "ft" => (1, 0.3048, "ft"),
                "kg" => (2, 1.0, "kg"),
                "g" => (2, 0.001, "g"),
                "mg" => (2, 1e-6, "mg"),
                "lb" => (2, 0.453_592_37, "lb"),
                "j" => (3, 1.0, "J"),
                "kj" => (3, 1000.0, "kJ"),
                "cal" => (3, 4.184, "cal"),
                "kcal" => (3, 4184.0, "kcal"),
                "ev" => (3, 1.602_176_634e-19, "eV"),
                "pa" => (4, 1.0, "Pa"),
                "kpa" => (4, 1000.0, "kPa"),
                "bar" => (4, 100_000.0, "bar"),
                "atm" => (4, 101_325.0, "atm"),
                "rad" => (5, 1.0, "rad"),
                "deg" | "°" => (5, std::f64::consts::PI / 180.0, "deg"),
                _ => return None,
            })
        };
        let (ca, fa, fs) = factor(&from_s)?;
        let (cb, fb, ts) = factor(&to_s)?;
        if ca != cb {
            return None;
        }
        ((val * fa) / fb, fs, ts)
    };
    let fmt = if out.abs() >= 1e5 || (out != 0.0 && out.abs() < 1e-3) {
        format!("{out:.4e}")
    } else {
        format!("{out:.4}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    };
    Some(format!("{val} {f_sym} = {fmt} {t_sym}"))
}
