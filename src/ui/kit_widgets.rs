#![forbid(unsafe_code)]

use core::fmt::Write;
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, LayerId, Order, Painter, Pos2, Rect, Response,
    Sense, Stroke, StrokeKind, Ui, Vec2,
    epaint::{Mesh, Vertex, WHITE_UV},
};

// ============================================================================
// Core Primitives: Stack Formatting & Auto-Sleeping Spring Physics
// ============================================================================

/// Fixed-capacity UTF-8 stack buffer to avoid `format!()` heap allocations in UI hot loops.
pub struct StackStr<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> Default for StackStr<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> StackStr<N> {
    #[inline]
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> Write for StackStr<N> {
    #[inline]
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let avail = N.saturating_sub(self.len);
        let n = bytes.len().min(avail);
        self.buf[self.len..self.len + n].copy_from_slice(&bytes[..n]);
        self.len += n;
        Ok(())
    }
}

/// Semi-implicit Euler 1D spring. Returns `true` while active so callers only repaint when moving.
#[derive(Clone, Copy, Debug)]
pub struct Spring1D {
    pub value: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring1D {
    #[inline]
    pub const fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            stiffness,
            damping,
        }
    }

    #[inline]
    pub fn step(&mut self, target: f32, dt: f32) -> bool {
        notesys_design_system::motion::step_stiffness_damping(
            &mut self.value,
            &mut self.velocity,
            target,
            self.stiffness,
            self.damping,
            dt,
            0.001,
            0.001,
        )
    }
}

#[inline]
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        lerp_f32(a.r() as f32, b.r() as f32, t) as u8,
        lerp_f32(a.g() as f32, b.g() as f32, t) as u8,
        lerp_f32(a.b() as f32, b.b() as f32, t) as u8,
        lerp_f32(a.a() as f32, b.a() as f32, t) as u8,
    )
}

/// Pushes a 2-triangle vertex-colored quad directly into an `egui::Mesh` (batched by `egui-wgpu`).
#[inline]
pub fn push_gradient_quad(
    mesh: &mut Mesh,
    rect: Rect,
    tl: Color32,
    tr: Color32,
    br: Color32,
    bl: Color32,
) {
    let base = mesh.vertices.len() as u32;
    mesh.vertices.extend_from_slice(&[
        Vertex {
            pos: rect.left_top(),
            uv: WHITE_UV,
            color: tl,
        },
        Vertex {
            pos: rect.right_top(),
            uv: WHITE_UV,
            color: tr,
        },
        Vertex {
            pos: rect.right_bottom(),
            uv: WHITE_UV,
            color: br,
        },
        Vertex {
            pos: rect.left_bottom(),
            uv: WHITE_UV,
            color: bl,
        },
    ]);
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

// ============================================================================
// 1. Color Picker (GPU Vertex-Colored SV + Hue + Alpha + Swatches)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsva {
    pub h: f32, // 0.0..=1.0
    pub s: f32, // 0.0..=1.0
    pub v: f32, // 0.0..=1.0
    pub a: f32, // 0.0..=1.0
}

impl Hsva {
    #[inline]
    pub const fn new(h: f32, s: f32, v: f32, a: f32) -> Self {
        Self { h, s, v, a }
    }

    pub fn from_rgb(r: u8, g: u8, b: u8, a: u8) -> Self {
        let rf = r as f32 / 255.0;
        let gf = g as f32 / 255.0;
        let bf = b as f32 / 255.0;
        let max = rf.max(gf).max(bf);
        let min = rf.min(gf).min(bf);
        let d = max - min;
        let h = if d < 1e-5 {
            0.0
        } else if (max - rf).abs() < 1e-5 {
            ((gf - bf) / d).rem_euclid(6.0) / 6.0
        } else if (max - gf).abs() < 1e-5 {
            ((bf - rf) / d + 2.0) / 6.0
        } else {
            ((rf - gf) / d + 4.0) / 6.0
        };
        let s = if max < 1e-5 { 0.0 } else { d / max };
        Self {
            h: h.clamp(0.0, 1.0),
            s: s.clamp(0.0, 1.0),
            v: max.clamp(0.0, 1.0),
            a: a as f32 / 255.0,
        }
    }

    #[inline]
    pub fn to_color32(self) -> Color32 {
        let h6 = (self.h.rem_euclid(1.0)) * 6.0;
        let c = self.v * self.s;
        let x = c * (1.0 - (h6 % 2.0 - 1.0).abs());
        let m = self.v - c;

        let (r, g, b) = match h6 as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };

        Color32::from_rgba_unmultiplied(
            ((r + m) * 255.0).round() as u8,
            ((g + m) * 255.0).round() as u8,
            ((b + m) * 255.0).round() as u8,
            (self.a.clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    }

    #[inline]
    fn pure_hue(h: f32) -> Color32 {
        Self::new(h, 1.0, 1.0, 1.0).to_color32()
    }
}

const PRESET_SWATCHES: [Hsva; 6] = [
    Hsva::new(0.41, 0.90, 0.95, 1.0), // Emerald
    Hsva::new(0.55, 0.92, 0.98, 1.0), // Cyan
    Hsva::new(0.62, 0.85, 0.98, 1.0), // Cobalt
    Hsva::new(0.76, 0.78, 0.96, 1.0), // Violet
    Hsva::new(0.95, 0.82, 0.96, 1.0), // Rose
    Hsva::new(0.10, 0.92, 0.98, 1.0), // Amber
];

pub fn color_picker(ui: &mut Ui, hsva: &mut Hsva) -> bool {
    let mut changed = false;
    let width = 228.0_f32.min(ui.available_width().max(160.0));

    // 1) 2D Saturation/Value GPU Mesh
    let (sv_rect, sv_resp) =
        ui.allocate_exact_size(Vec2::new(width, 136.0), Sense::click_and_drag());
    if let Some(pos) = sv_resp.interact_pointer_pos() {
        hsva.s = ((pos.x - sv_rect.left()) / sv_rect.width()).clamp(0.0, 1.0);
        hsva.v = (1.0 - (pos.y - sv_rect.top()) / sv_rect.height()).clamp(0.0, 1.0);
        changed = true;
    }

    let mut sv_mesh = Mesh::default();
    let hue_rgb = Hsva::pure_hue(hsva.h);
    push_gradient_quad(
        &mut sv_mesh,
        sv_rect,
        Color32::WHITE,
        hue_rgb,
        hue_rgb,
        Color32::WHITE,
    );
    push_gradient_quad(
        &mut sv_mesh,
        sv_rect,
        Color32::TRANSPARENT,
        Color32::TRANSPARENT,
        Color32::BLACK,
        Color32::BLACK,
    );
    {
        let painter = ui.painter();
        painter.add(egui::Shape::mesh(sv_mesh));
        painter.rect_stroke(
            sv_rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, super::theme::border_subtle()),
            StrokeKind::Inside,
        );

        let handle = Pos2::new(
            sv_rect.left() + hsva.s * sv_rect.width(),
            sv_rect.top() + (1.0 - hsva.v) * sv_rect.height(),
        );
        painter.circle_stroke(handle, 6.5, Stroke::new(2.0_f32, Color32::WHITE));
        painter.circle_stroke(handle, 7.5, Stroke::new(1.0_f32, Color32::BLACK));
    }

    ui.add_space(8.0);

    // 2) 6-Stop Hue Bar GPU Mesh
    let (hue_rect, hue_resp) =
        ui.allocate_exact_size(Vec2::new(width, 14.0), Sense::click_and_drag());
    if let Some(pos) = hue_resp.interact_pointer_pos() {
        hsva.h = ((pos.x - hue_rect.left()) / hue_rect.width()).clamp(0.0, 1.0);
        changed = true;
    }

    const HUE_STOPS: [Color32; 7] = [
        Color32::RED,
        Color32::YELLOW,
        Color32::GREEN,
        Color32::CYAN,
        Color32::BLUE,
        Color32::MAGENTA,
        Color32::RED,
    ];
    let mut hue_mesh = Mesh::default();
    let seg_w = hue_rect.width() / 6.0;
    for i in 0..6 {
        let x0 = hue_rect.left() + i as f32 * seg_w;
        let seg = Rect::from_min_max(
            Pos2::new(x0, hue_rect.top()),
            Pos2::new(x0 + seg_w, hue_rect.bottom()),
        );
        push_gradient_quad(
            &mut hue_mesh,
            seg,
            HUE_STOPS[i],
            HUE_STOPS[i + 1],
            HUE_STOPS[i + 1],
            HUE_STOPS[i],
        );
    }
    {
        let painter = ui.painter();
        painter.add(egui::Shape::mesh(hue_mesh));
        let hx = hue_rect.left() + hsva.h * hue_rect.width();
        painter.circle_filled(Pos2::new(hx, hue_rect.center().y), 7.0, hue_rgb);
        painter.circle_stroke(
            Pos2::new(hx, hue_rect.center().y),
            7.0,
            Stroke::new(2.0_f32, Color32::WHITE),
        );
    }

    ui.add_space(8.0);

    // 3) Alpha Bar GPU Mesh
    let (alpha_rect, alpha_resp) =
        ui.allocate_exact_size(Vec2::new(width, 14.0), Sense::click_and_drag());
    if let Some(pos) = alpha_resp.interact_pointer_pos() {
        hsva.a = ((pos.x - alpha_rect.left()) / alpha_rect.width()).clamp(0.0, 1.0);
        changed = true;
    }
    let solid = Hsva::new(hsva.h, hsva.s, hsva.v, 1.0).to_color32();
    let mut alpha_mesh = Mesh::default();
    push_gradient_quad(
        &mut alpha_mesh,
        alpha_rect,
        Color32::TRANSPARENT,
        solid,
        solid,
        Color32::TRANSPARENT,
    );
    {
        let painter = ui.painter();
        painter.rect_filled(alpha_rect, CornerRadius::same(4), Color32::from_gray(42));
        painter.add(egui::Shape::mesh(alpha_mesh));
        let ax = alpha_rect.left() + hsva.a * alpha_rect.width();
        painter.circle_filled(Pos2::new(ax, alpha_rect.center().y), 7.0, hsva.to_color32());
        painter.circle_stroke(
            Pos2::new(ax, alpha_rect.center().y),
            7.0,
            Stroke::new(2.0_f32, Color32::WHITE),
        );
    }

    ui.add_space(8.0);

    // 4) Zero-allocation HEX readout + Swatches
    let rgba = hsva.to_color32();
    let mut hex = StackStr::<16>::new();
    let _ = write!(
        hex,
        "#{:02X}{:02X}{:02X}{:02X}",
        rgba.r(),
        rgba.g(),
        rgba.b(),
        rgba.a()
    );

    ui.horizontal(|ui| {
        let (swatch, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
        ui.painter()
            .rect_filled(swatch, CornerRadius::same(4), rgba);
        ui.monospace(hex.as_str());
    });

    ui.horizontal(|ui| {
        for preset in PRESET_SWATCHES {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
            ui.painter()
                .rect_filled(r, CornerRadius::same(4), preset.to_color32());
            if resp.clicked() {
                *hsva = preset;
                changed = true;
            }
        }
    });

    changed
}

// ============================================================================
// 2. Hold to Delete (State-Safe Enum + Progress Fill + Shake on Cancel)
// ============================================================================

#[derive(Clone, Copy, Debug)]
pub enum HoldState {
    Idle { shake_timer: f32 },
    Holding { progress: f32 },
    Triggered { flash: f32 },
}

impl Default for HoldState {
    fn default() -> Self {
        Self::Idle { shake_timer: 0.0 }
    }
}

/// Returns `true` on the exact frame the hold completes.
pub fn hold_to_delete(
    ui: &mut Ui,
    state: &mut HoldState,
    label: &str,
    hold_duration_secs: f32,
) -> bool {
    let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.0, 0.05);
    let (base_rect, resp) = ui.allocate_exact_size(Vec2::new(180.0, 36.0), Sense::click_and_drag());
    let held = resp.is_pointer_button_down_on();
    let mut fired = false;
    let mut needs_repaint = false;

    *state = match *state {
        HoldState::Idle { shake_timer } => {
            if held {
                needs_repaint = true;
                HoldState::Holding {
                    progress: (dt / hold_duration_secs.max(0.2)).min(1.0),
                }
            } else if shake_timer > 0.0 {
                needs_repaint = true;
                HoldState::Idle {
                    shake_timer: (shake_timer - dt * 4.0).max(0.0),
                }
            } else {
                HoldState::Idle { shake_timer: 0.0 }
            }
        }
        HoldState::Holding { progress } => {
            if held {
                needs_repaint = true;
                let next = progress + dt / hold_duration_secs.max(0.2);
                if next >= 1.0 {
                    fired = true;
                    HoldState::Triggered { flash: 1.0 }
                } else {
                    HoldState::Holding { progress: next }
                }
            } else {
                needs_repaint = true;
                HoldState::Idle { shake_timer: 1.0 }
            }
        }
        HoldState::Triggered { flash } => {
            let next = (flash - dt * 2.5).max(0.0);
            if next > 0.0 {
                needs_repaint = true;
                HoldState::Triggered { flash: next }
            } else {
                HoldState::Idle { shake_timer: 0.0 }
            }
        }
    };

    if needs_repaint {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }

    let danger = super::theme::ACCENT_DANGER;
    let success = super::theme::ACCENT_SUCCESS;
    let idle_bg = super::theme::fill_control();
    let (offset_x, progress, bg, fill) = match *state {
        HoldState::Idle { shake_timer } => {
            let shake = (shake_timer * 32.0).sin() * shake_timer * 5.0;
            (shake, 0.0, idle_bg, danger)
        }
        HoldState::Holding { progress } => (0.0, progress, idle_bg, danger),
        HoldState::Triggered { flash } => (
            0.0,
            1.0,
            super::theme::fill_soft(),
            lerp_color(danger, success, 1.0 - flash),
        ),
    };

    let rect = base_rect.translate(Vec2::new(offset_x, 0.0));
    let painter = ui.painter();
    let rounding = CornerRadius::same(8);
    painter.rect_filled(rect, rounding, bg);

    if progress > 0.0 {
        let fill_rect = Rect::from_min_max(
            rect.min,
            Pos2::new(rect.left() + rect.width() * progress, rect.bottom()),
        );
        painter
            .with_clip_rect(rect)
            .rect_filled(fill_rect, rounding, fill);
    }

    painter.rect_stroke(
        rect,
        rounding,
        Stroke::new(1.0_f32, danger.gamma_multiply(0.55)),
        StrokeKind::Inside,
    );
    let text = if matches!(*state, HoldState::Triggered { .. }) {
        "Deleted"
    } else {
        label
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        Color32::WHITE,
    );

    fired
}

// ============================================================================
// 3. Switch Button (Spring-Animated Thumb + Velocity Squash)
// ============================================================================

#[derive(Clone, Copy, Debug)]
pub struct SwitchState {
    pub on: bool,
    spring: Spring1D,
}

impl SwitchState {
    pub const fn new(on: bool) -> Self {
        Self {
            on,
            spring: Spring1D::new(if on { 1.0 } else { 0.0 }, 380.0, 26.0),
        }
    }
}

#[allow(dead_code)]
pub fn switch_button(ui: &mut Ui, state: &mut SwitchState) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(50.0, 28.0), Sense::click());
    if resp.clicked() {
        state.on = !state.on;
    }

    let dt = ui.ctx().input(|i| i.stable_dt);
    let target = if state.on { 1.0 } else { 0.0 };
    if state.spring.step(target, dt) {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }

    let t = state.spring.value.clamp(0.0, 1.0);
    let stretch = (state.spring.velocity.abs() * 0.35).min(5.0);
    let painter = ui.painter();

    let track_color = lerp_color(
        super::theme::fill_control(),
        super::theme::ACCENT_SUCCESS,
        t,
    );
    painter.rect_filled(rect, CornerRadius::same(16), track_color);

    let pad = 3.0;
    let thumb_h = rect.height() - pad * 2.0;
    let thumb_w = thumb_h + stretch;
    let travel = rect.width() - pad * 2.0 - thumb_w;
    let thumb_rect = Rect::from_min_size(
        Pos2::new(rect.left() + pad + travel * t, rect.top() + pad),
        Vec2::new(thumb_w, thumb_h),
    );
    painter.rect_filled(
        thumb_rect,
        CornerRadius::same((thumb_h * 0.5).round() as u8),
        Color32::WHITE,
    );

    resp
}

// ============================================================================
// 4. Travelling Tooltip (Gliding Shared Overlay Pill)
// ============================================================================

pub struct TravellingTooltip {
    x: Spring1D,
    y: Spring1D,
    w: Spring1D,
    alpha: Spring1D,
    active_label: String,
    target: Option<(Rect, String)>,
}

impl Default for TravellingTooltip {
    fn default() -> Self {
        Self {
            x: Spring1D::new(0.0, 320.0, 28.0),
            y: Spring1D::new(0.0, 320.0, 28.0),
            w: Spring1D::new(80.0, 320.0, 28.0),
            alpha: Spring1D::new(0.0, 260.0, 24.0),
            active_label: String::with_capacity(64),
            target: None,
        }
    }
}

impl TravellingTooltip {
    /// Register a hoverable target during the frame.
    #[inline]
    pub fn track(&mut self, resp: &Response, label: &str) {
        if resp.hovered() && !label.is_empty() {
            self.target = Some((resp.rect, label.to_owned()));
        }
    }

    /// Call once at the end of the frame to paint the gliding tooltip overlay.
    pub fn finish(&mut self, ctx: &egui::Context) {
        let reduced = super::motion::reduced(ctx);
        let dt = ctx.input(|i| i.stable_dt);
        let mut animating = false;

        if let Some((rect, label)) = self.target.take() {
            let est_w = (label.len() as f32 * 6.8 + 20.0).clamp(56.0, 260.0);
            let screen = ctx.screen_rect();
            let tx = rect.center().x.clamp(
                screen.left() + est_w * 0.5 + 8.0,
                screen.right() - est_w * 0.5 - 8.0,
            );
            let ty = if rect.top() > screen.top() + 42.0 {
                rect.top() - 18.0
            } else {
                rect.bottom() + 18.0
            };

            if self.alpha.value < 0.02 || reduced {
                self.x.value = tx;
                self.y.value = if reduced { ty } else { ty + 6.0 };
                self.w.value = est_w;
            }
            self.active_label.clear();
            self.active_label.push_str(&label);
            if reduced {
                self.x.value = tx;
                self.y.value = ty;
                self.w.value = est_w;
                self.alpha.value = 1.0;
            } else {
                animating |= self.x.step(tx, dt);
                animating |= self.y.step(ty, dt);
                animating |= self.w.step(est_w, dt);
                animating |= self.alpha.step(1.0, dt);
            }
        } else if reduced {
            self.alpha.value = 0.0;
        } else {
            animating |= self.alpha.step(0.0, dt);
        }

        if animating {
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
        }
        if self.alpha.value < 0.01 || self.active_label.is_empty() {
            return;
        }

        let a = self.alpha.value.clamp(0.0, 1.0);
        let pill = Rect::from_center_size(
            Pos2::new(self.x.value, self.y.value),
            Vec2::new(self.w.value, 24.0),
        );
        let painter =
            ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("travelling_tooltip")));
        painter.rect_filled(
            pill,
            CornerRadius::same(8),
            super::theme::card_fill().gamma_multiply(a),
        );
        let border = super::theme::border_subtle();
        painter.rect_stroke(
            pill,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, border.gamma_multiply(a)),
            StrokeKind::Inside,
        );
        painter.text(
            pill.center(),
            Align2::CENTER_CENTER,
            &self.active_label,
            FontId::proportional(11.5),
            super::theme::text_primary().gamma_multiply(a),
        );
    }
}

/// Convenience helper: register a widget with the global shared `TravellingTooltip`.
#[inline]
pub fn track_tooltip(resp: &Response, label: &str) {
    if !resp.hovered() || label.is_empty() {
        return;
    }
    let id = Id::new("notesys_global_travelling_tooltip");
    resp.ctx.data_mut(|d| {
        let tt = d
            .remove_temp::<std::sync::Arc<std::sync::Mutex<TravellingTooltip>>>(id)
            .unwrap_or_else(|| {
                std::sync::Arc::new(std::sync::Mutex::new(TravellingTooltip::default()))
            });
        if let Ok(mut g) = tt.lock() {
            g.track(resp, label);
        }
        d.insert_temp(id, tt);
    });
}

/// Paint and step the global shared `TravellingTooltip` once per frame.
pub fn finish_travelling_tooltip(ctx: &egui::Context) {
    let id = Id::new("notesys_global_travelling_tooltip");
    if let Some(tt) =
        ctx.data(|d| d.get_temp::<std::sync::Arc<std::sync::Mutex<TravellingTooltip>>>(id))
        && let Ok(mut g) = tt.lock()
    {
        g.finish(ctx);
    }
}

// ============================================================================
// 6. Skeleton Loader (Zero-Alloc GPU Mesh Shimmer Sweep)
// ============================================================================

pub fn paint_skeleton_shimmer(painter: &Painter, rect: Rect, rounding: f32, time_secs: f32) {
    let base = super::theme::fill_control();
    let highlight = super::theme::toolbar_hover();
    painter.rect_filled(rect, CornerRadius::same(rounding.round() as u8), base);

    let phase = (time_secs * 0.85).fract();
    let band_w = rect.width() * 0.55;
    let cx = rect.left() - band_w + phase * (rect.width() + band_w * 2.0);
    let left_half = Rect::from_min_max(
        Pos2::new(cx - band_w * 0.5, rect.top()),
        Pos2::new(cx, rect.bottom()),
    );
    let right_half = Rect::from_min_max(
        Pos2::new(cx, rect.top()),
        Pos2::new(cx + band_w * 0.5, rect.bottom()),
    );

    let mut mesh = Mesh::default();
    push_gradient_quad(
        &mut mesh,
        left_half,
        Color32::TRANSPARENT,
        highlight,
        highlight,
        Color32::TRANSPARENT,
    );
    push_gradient_quad(
        &mut mesh,
        right_half,
        highlight,
        Color32::TRANSPARENT,
        Color32::TRANSPARENT,
        highlight,
    );
    painter.with_clip_rect(rect).add(egui::Shape::mesh(mesh));
}

// ============================================================================
// 7. Skeleton Morph (Smooth Geometry + Crossfade from Loading -> Ready)
// ============================================================================

#[derive(Clone, Copy, Debug)]
pub struct SkeletonMorphState {
    pub loaded: bool,
    morph: Spring1D,
}

impl SkeletonMorphState {
    pub const fn new(loaded: bool) -> Self {
        Self {
            loaded,
            morph: Spring1D::new(if loaded { 1.0 } else { 0.0 }, 200.0, 22.0),
        }
    }
}

pub fn skeleton_morph(
    ui: &mut Ui,
    state: &mut SkeletonMorphState,
    size: Vec2,
    content: impl FnOnce(&mut Ui, f32),
) {
    let dt = ui.ctx().input(|i| i.stable_dt);
    let target = if state.loaded { 1.0 } else { 0.0 };
    let moving = if super::motion::reduced(ui.ctx()) {
        state.morph.value = target;
        false
    } else {
        state.morph.step(target, dt)
    };

    let m = state.morph.value.clamp(0.0, 1.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());

    if m < 0.99 || moving {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }

    if m < 0.99 {
        let t = ui.ctx().input(|i| i.time) as f32;
        let shrink = m * 3.0;
        paint_skeleton_shimmer(ui.painter(), rect.shrink(shrink), lerp_f32(10.0, 6.0, m), t);
    }

    if m > 0.01 {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        child.set_opacity(m);
        content(&mut child, m);
    }
}
