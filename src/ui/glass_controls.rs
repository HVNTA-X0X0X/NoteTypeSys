//! Switches and sliders that move like Apple's: the thumb gives under the finger, stretches with its
//! speed, and is a lens over its track while it is held. After liquid-glass by Bilal Gürşen (MIT).

use egui::{Color32, Painter, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::motion;
use super::theme::{accent_color, is_dark};

pub const PULL_LIMIT: f32 = 12.0;
pub const RUBBER_RESISTANCE: f32 = 0.55;
pub const TRACK_SQUEEZE: f32 = 4.0 / 6.0;
pub const TAP_SLOP: f32 = 6.0;

#[inline]
const fn spring_cfg(response: f32, damping_ratio: f32) -> (f32, f32) {
    (response, damping_ratio)
}

const THUMB_TRAVEL: (f32, f32) = spring_cfg(0.30, 1.0);
const WELL_ON: (f32, f32) = spring_cfg(0.68, 1.0);
const WELL_OFF: (f32, f32) = spring_cfg(0.40, 1.0);
const SLIDER_FOLLOW: (f32, f32) = spring_cfg(0.40, 1.0);
const LENS_LIFT: (f32, f32) = spring_cfg(0.22, 0.85);

/// Exact `liquid-glass-main/src/core/rubber-band.ts`:
/// `sign(d) * (1 - 1 / (|d| * resistance / limit + 1)) * limit`.
#[inline]
pub fn rubber_band(distance: f32, limit: f32) -> f32 {
    rubber_band_with_resistance(distance, limit, RUBBER_RESISTANCE)
}

#[inline]
pub fn rubber_band_with_resistance(distance: f32, limit: f32, resistance: f32) -> f32 {
    if limit.is_nan() || limit <= 0.0 || distance == 0.0 {
        return 0.0;
    }
    let mag = distance.abs();
    distance.signum() * (1.0 - 1.0 / ((mag * resistance) / limit + 1.0)) * limit
}

/// Exact `liquid-glass-main/src/motion/deform.ts` soft clamp with `tanh` tail.
#[inline]
pub fn soft_limit(x: f32, low: f32, high: f32) -> f32 {
    let edge = x.clamp(low, high);
    let tail = (high - low) / 3.0;
    if tail > 0.0 {
        edge + tail * ((0.55 * (x - edge)) / tail).tanh()
    } else {
        edge
    }
}

#[derive(Clone, Copy, Debug)]
struct SpringChan {
    val: f32,
    vel: f32,
    target: f32,
    active: bool,
}

impl SpringChan {
    #[inline]
    const fn new(val: f32) -> Self {
        Self {
            val,
            vel: 0.0,
            target: val,
            active: false,
        }
    }

    #[inline]
    fn set(&mut self, val: f32) {
        self.val = val;
        self.vel = 0.0;
        self.target = val;
        self.active = false;
    }

    #[inline]
    fn step(&mut self, target: f32, dt: f32, (response, damping): (f32, f32)) -> bool {
        self.target = target;
        let omega = std::f32::consts::TAU / response.max(0.05);
        let c = 2.0 * damping * omega;
        let k = omega * omega;
        let substeps = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 12);
        let h = dt / substeps as f32;
        for _ in 0..substeps {
            let f = -k * (self.val - target) - c * self.vel;
            self.vel += f * h;
            self.val += self.vel * h;
        }
        let settled = (self.val - target).abs() < 0.0008 && self.vel.abs() < 0.002;
        if settled {
            self.val = target;
            self.vel = 0.0;
        }
        self.active = !settled;
        self.active
    }
}

/// Pure-Rust rewrite of `liquid-glass-main`'s FlexInteraction `createDeform()`.
#[derive(Clone, Copy, Debug)]
pub struct DeformState {
    width: SpringChan,
    height: SpringChan,
    drift: SpringChan,
    last_pos: Option<f32>,
    velocity: f32,
    acceleration: f32,
    sampled: bool,
    elapsed: f32,
}

impl Default for DeformState {
    fn default() -> Self {
        Self {
            width: SpringChan::new(1.0),
            height: SpringChan::new(1.0),
            drift: SpringChan::new(0.0),
            last_pos: None,
            velocity: 0.0,
            acceleration: 0.0,
            sampled: false,
            elapsed: 0.0,
        }
    }
}

impl DeformState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Advances the velocity/acceleration deformation channels and returns `true` if still animating.
    pub fn advance(&mut self, dt: f32, x: f32, w: f32, h: f32) -> bool {
        if w <= 0.0 || h <= 0.0 {
            self.reset();
            return false;
        }
        self.elapsed += dt;
        let drawn = x + self.drift.val * self.width.val;
        match self.last_pos {
            None => {
                self.sampled = false;
                self.last_pos = Some(drawn);
                self.velocity = 0.0;
                self.acceleration = 0.0;
                self.elapsed = 0.0;
            }
            Some(_) if self.elapsed > 0.05 + 1e-6 => {
                self.sampled = false;
                self.last_pos = Some(drawn);
                self.velocity = 0.0;
                self.acceleration = 0.0;
                self.elapsed = 0.0;
            }
            Some(prev) if self.elapsed >= (0.4 / 120.0) => {
                let next = prev + 0.3 * (drawn - prev);
                let weight = if self.sampled { 0.3 } else { 1.0 };
                let speed = self.velocity + weight * ((next - prev) / self.elapsed - self.velocity);
                let change = (speed.abs() - self.velocity.abs()) / self.elapsed;
                self.acceleration += weight * (change - self.acceleration);
                self.velocity = speed;
                self.last_pos = Some(next);
                self.sampled = true;
                self.elapsed = 0.0;
            }
            _ => {}
        }

        let t = ((w.min(h) - 37.0) / 33.0).clamp(0.0, 1.0);
        let movement = 10.0 + 90.0 * t;
        let low = 0.9 - 0.15 * t;
        let high = 1.1 + 0.05 * t;
        let a = if self.acceleration.abs() < 0.001 {
            0.0
        } else {
            self.acceleration / (2000.0 + 500.0 * t)
        };
        let max_x = high.min(1.0 + movement / w);
        let min_y = low.max(1.0 - movement / h);
        let sx_t = soft_limit(1.0 + a * (max_x - 1.0), low.max(1.0 - movement / w), max_x);
        let sy_t = soft_limit(1.0 + a * (min_y - 1.0), min_y, high.min(1.0 + movement / h));
        let dir = if self.velocity < -0.001 { -1.0 } else { 1.0 };
        let dx_t = ((1.0 - sx_t) * w * 0.5) * dir;
        let cfg = spring_cfg(0.444 + 0.056 * t, 0.56 + 0.34 * t);

        let mut moving = false;
        moving |= self.width.step(sx_t, dt, cfg);
        moving |= self.height.step(sy_t, dt, cfg);
        moving |= self.drift.step(dx_t, dt, cfg);
        moving
    }

    #[inline]
    pub fn sx(&self) -> f32 {
        self.width.val
    }

    #[inline]
    pub fn sy(&self) -> f32 {
        self.height.val
    }

    #[inline]
    pub fn offset(&self) -> f32 {
        self.drift.val * self.width.val
    }
}

#[derive(Clone, Copy, Debug)]
struct ControlState {
    pos: SpringChan,
    well: SpringChan,
    lift: SpringChan,
    deform: DeformState,
    last_time: f64,
    drag_active: bool,
    drag_moved: bool,
    drag_start_x: f32,
    drag_start_pos: f32,
    overshoot_px: f32,
}

impl Default for ControlState {
    fn default() -> Self {
        Self {
            pos: SpringChan::new(0.0),
            well: SpringChan::new(0.0),
            lift: SpringChan::new(0.0),
            deform: DeformState::default(),
            last_time: -1.0,
            drag_active: false,
            drag_moved: false,
            drag_start_x: 0.0,
            drag_start_pos: 0.0,
            overshoot_px: 0.0,
        }
    }
}

/// The thumb of a switch or slider: solid at rest, and while it is held a lens over its track.
fn paint_thumb(painter: &Painter, rect: Rect, lift: f32) {
    let glassy = super::surfaces::is_glassy();
    let lift = if glassy { lift.clamp(0.0, 1.0) } else { 0.0 };
    if lift > 0.01 {
        // It is whole early, so that the track never shines through half a thumb.
        let kind = super::surfaces::Kind::Knob;
        painter.add(super::surfaces::lens(
            painter,
            rect,
            kind,
            (lift * 3.0).min(1.0),
        ));
    }
    let solid = 1.0 - lift;
    let shadow = egui::Shadow {
        offset: [0, 1],
        blur: 4,
        spread: 0,
        color: super::surfaces::SHADOW.gamma_multiply(solid),
    };
    let radius = rect.height() * 0.5;
    painter.add(shadow.as_shape(rect, radius as u8));
    let edge = Stroke::new(1.0_f32, Color32::from_black_alpha(20).gamma_multiply(solid));
    painter.rect_filled(rect, radius, Color32::WHITE.gamma_multiply(solid));
    painter.rect_stroke(rect, radius, edge, StrokeKind::Outside);
}

pub fn liquid_switch(ui: &mut Ui, on: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(52.0, 26.0), Sense::click_and_drag());
    let ctx = ui.ctx();
    let key = resp.id.with("lg_toggle_v65");
    let now = ctx.input(|i| i.time);
    let mut st: ControlState = ctx.data(|d| d.get_temp(key)).unwrap_or(ControlState {
        pos: SpringChan::new(if *on { 1.0 } else { 0.0 }),
        well: SpringChan::new(if *on { 1.0 } else { 0.0 }),
        last_time: now,
        ..Default::default()
    });
    if st.last_time < 0.0 {
        st.pos.set(if *on { 1.0 } else { 0.0 });
        st.well.set(if *on { 1.0 } else { 0.0 });
        st.last_time = now;
    }
    let dt = (now - st.last_time).clamp(0.0, 0.05) as f32;
    st.last_time = now;

    let thumb_w = 30.0_f32;
    let thumb_h = 22.0_f32;
    let pad = 2.0_f32;
    let travel = (rect.width() - thumb_w - pad * 2.0).max(1.0);

    if resp.drag_started()
        && let Some(p) = resp.interact_pointer_pos()
    {
        st.drag_active = true;
        st.drag_moved = false;
        st.drag_start_x = p.x;
        st.drag_start_pos = st.pos.val;
    }
    if st.drag_active
        && resp.dragged()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let dx = p.x - st.drag_start_x;
        if dx.abs() > TAP_SLOP * 0.5 {
            st.drag_moved = true;
        }
        let raw = st.drag_start_pos + dx / travel;
        let clamped = raw.clamp(0.0, 1.0);
        let over = (raw - clamped) * travel;
        st.overshoot_px = rubber_band(over, PULL_LIMIT * 0.55);
        st.pos.set(clamped);
    }
    if resp.drag_stopped() {
        if st.drag_moved {
            let next_on = st.pos.val >= 0.5;
            if *on != next_on {
                *on = next_on;
                resp.mark_changed();
            }
        }
        st.drag_active = false;
        st.overshoot_px = 0.0;
    }
    if resp.clicked() && !st.drag_moved {
        *on = !*on;
        resp.mark_changed();
    }
    if !resp.dragged() {
        st.drag_moved = false;
    }

    let held = resp.is_pointer_button_down_on() || st.drag_active;
    let preview_on = if st.drag_active && st.drag_moved {
        st.pos.val >= 0.5
    } else {
        *on
    };
    let target_pos = if *on { 1.0 } else { 0.0 };
    let target_well = if preview_on { 1.0 } else { 0.0 };
    let target_lift = if held { 1.0 } else { 0.0 };

    let mut animate = false;
    if motion::reduced(ctx) {
        st.pos.set(target_pos);
        st.well.set(target_well);
        st.lift.set(target_lift * 0.5);
        st.deform.reset();
    } else {
        if !st.drag_active {
            animate |= st.pos.step(target_pos, dt, THUMB_TRAVEL);
        }
        animate |= st
            .well
            .step(target_well, dt, if preview_on { WELL_ON } else { WELL_OFF });
        animate |= st.lift.step(target_lift, dt, LENS_LIFT);
        let cx_for_deform =
            rect.left() + pad + thumb_w * 0.5 + st.pos.val * travel + st.overshoot_px;
        animate |= st.deform.advance(dt, cx_for_deform, thumb_w, thumb_h);
    }

    if ui.is_rect_visible(rect) {
        let dark = is_dark();
        let off_bg = if dark {
            Color32::from_rgb(56, 56, 60)
        } else {
            Color32::from_rgb(212, 214, 220)
        };
        let on_bg = accent_color();
        let track_col = off_bg.lerp_to_gamma(on_bg, st.well.val.clamp(0.0, 1.0));
        let p = ui.painter();
        p.rect_filled(rect, rect.height() * 0.5, track_col);
        p.rect_stroke(
            rect,
            rect.height() * 0.5,
            Stroke::new(
                0.75_f32,
                if dark {
                    Color32::from_white_alpha(20)
                } else {
                    Color32::from_black_alpha(12)
                },
            ),
            StrokeKind::Inside,
        );

        let lift_scale = 1.0 + st.lift.val * 0.14;
        let tw = thumb_w * st.deform.sx() * lift_scale;
        let th = thumb_h * st.deform.sy() * lift_scale;
        let cx = rect.left()
            + pad
            + thumb_w * 0.5
            + st.pos.val.clamp(0.0, 1.0) * travel
            + st.overshoot_px
            + st.deform.offset() * 0.35;
        let thumb_rect = Rect::from_center_size(pos2(cx, rect.center().y), vec2(tw, th));
        paint_thumb(p, thumb_rect, st.lift.val);
    }

    if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ctx.data_mut(|d| d.insert_temp(key, st));
    if animate {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }
    resp
}

/// Interactive pure-Rust Liquid Glass slider track (with `trackSqueeze`), optional tick marks,
/// and refractive crystal capsule lens inside `rect`.
pub fn liquid_slider_core(
    ui: &Ui,
    rect: Rect,
    resp: &Response,
    target_norm: f32,
    show_ticks: bool,
    accent: Color32,
    dark: bool,
) {
    let ctx = ui.ctx();
    let key = resp.id.with("lg_slider_v65");
    let now = ctx.input(|i| i.time);
    let clamped_target = target_norm.clamp(0.0, 1.0);
    let mut st: ControlState = ctx.data(|d| d.get_temp(key)).unwrap_or(ControlState {
        pos: SpringChan::new(clamped_target),
        last_time: now,
        ..Default::default()
    });
    if st.last_time < 0.0 {
        st.pos.set(clamped_target);
        st.last_time = now;
    }
    let dt = (now - st.last_time).clamp(0.0, 0.05) as f32;
    st.last_time = now;

    let held = resp.is_pointer_button_down_on() || resp.dragged();
    let mut animate = false;
    let thumb_w = 24.0_f32;
    let thumb_h = 16.0_f32;
    let x0 = rect.left() + thumb_w * 0.5;
    let x1 = (rect.right() - thumb_w * 0.5).max(x0 + 1.0);
    let span = x1 - x0;

    if motion::reduced(ctx) {
        st.pos.set(clamped_target);
        st.lift.set(if held { 0.45 } else { 0.0 });
        st.deform.reset();
    } else {
        let p_cfg = if held { (0.14, 0.92) } else { SLIDER_FOLLOW };
        animate |= st.pos.step(clamped_target, dt, p_cfg);
        animate |= st.lift.step(if held { 1.0 } else { 0.0 }, dt, LENS_LIFT);
        let tx_now = x0 + st.pos.val.clamp(0.0, 1.0) * span;
        animate |= st.deform.advance(dt, tx_now, thumb_w, thumb_h);
    }

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let l = st.lift.val.clamp(0.0, 1.0);
        // Exact liquid-glass-main track squeeze while lens is lifted (6px -> 4px).
        let track_h = 6.0_f32 * (1.0 - l * (1.0 - TRACK_SQUEEZE));
        let cy = rect.center().y;
        let t = st.pos.val.clamp(0.0, 1.0);
        let tx = x0 + t * span;

        let rail_bg = if dark {
            Color32::from_white_alpha(28)
        } else {
            Color32::from_black_alpha(24)
        };
        let rail = Rect::from_min_max(pos2(x0, cy - track_h * 0.5), pos2(x1, cy + track_h * 0.5));
        p.rect_filled(rail, track_h * 0.5, rail_bg);

        let fill = Rect::from_min_max(
            pos2(x0, cy - track_h * 0.5),
            pos2(tx.max(x0 + track_h), cy + track_h * 0.5),
        );
        p.rect_filled(fill, track_h * 0.5, accent);

        if show_ticks {
            let tick_col = if dark {
                Color32::from_white_alpha(52)
            } else {
                Color32::from_black_alpha(38)
            };
            for i in 1..4 {
                let tick_x = x0 + span * (i as f32 / 4.0);
                p.circle_filled(pos2(tick_x, cy), 1.3, tick_col);
            }
        }

        let lift_scale = 1.0 + l * 0.22;
        let thumb_rect = Rect::from_center_size(
            pos2(tx + st.deform.offset() * 0.35, cy),
            vec2(
                thumb_w * st.deform.sx() * lift_scale,
                thumb_h * st.deform.sy() * lift_scale,
            ),
        );
        paint_thumb(p, thumb_rect, l);
    }

    ctx.data_mut(|d| d.insert_temp(key, st));
    if animate {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liquid_glass_physics_and_controls_work() {
        // Exact hyperbolic rubber_band saturation
        let rb = rubber_band(10.0, PULL_LIMIT);
        assert!(rb > 0.0 && rb < PULL_LIMIT);
        assert!((rubber_band(-10.0, PULL_LIMIT) + rb).abs() < 1e-5);
        assert_eq!(rubber_band(0.0, PULL_LIMIT), 0.0);

        // Exact soft_limit tanh tail
        assert!((soft_limit(1.0, 0.9, 1.1) - 1.0).abs() < 1e-6);
        assert!(soft_limit(1.5, 0.9, 1.1) > 1.1);
        assert!(soft_limit(0.4, 0.9, 1.1) < 0.9);

        // DeformState advances smoothly without NaN/Inf
        let mut d = DeformState::default();
        for i in 0..10 {
            let _ = d.advance(1.0 / 120.0, i as f32 * 8.0, 30.0, 22.0);
        }
        assert!(d.sx().is_finite() && d.sy().is_finite() && d.offset().is_finite());

        // Zero-alloc switch render smoke check
        let ctx = egui::Context::default();
        let mut on = true;
        let mut out = ctx.run_ui(Default::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                liquid_switch(ui, &mut on);
            });
        });
        out.textures_delta.clear();
        assert!(on);
    }
}
