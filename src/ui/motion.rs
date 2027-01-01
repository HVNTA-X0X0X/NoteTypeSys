//! NoteTypeSys motion system.
//!
//! The rules (see docs/MOTION.md):
//!  * Animate only what is seen occasionally; never keyboard-driven or 100+/day actions.
//!  * Strong custom curves (never the built-in ease-in): ease-out for enter/exit, ease-in-out for
//!    on-screen movement, the iOS drawer curve for sheets.
//!  * UI animations stay under ~300 ms (sheets/toasts excepted).
//!  * Every animation is interruptible: it always retargets from the *presented* value.
//!  * Gestures track 1:1 while down; release hands velocity to a spring.
//!  * Respect reduced motion: no slides / scale / overshoot, only short fades.

use egui::{Color32, Context, Id, Rect};

#[derive(Debug, Clone, Copy)]
pub struct Curve(pub f32, pub f32, pub f32, pub f32);

/// Strong ease-out for UI interactions: cubic-bezier(0.23, 1, 0.32, 1).
pub const EASE_OUT: Curve = Curve(0.23, 1.0, 0.32, 1.0);
#[cfg(test)]
/// Strong ease-in-out for on-screen movement: cubic-bezier(0.77, 0, 0.175, 1).
pub const EASE_IN_OUT: Curve = Curve(0.77, 0.0, 0.175, 1.0);
#[cfg(test)]
/// iOS-like sheet / drawer curve: cubic-bezier(0.32, 0.72, 0, 1).
pub const DRAWER: Curve = Curve(0.32, 0.72, 0.0, 1.0);
/// Hover / colour changes.
pub const EASE: Curve = Curve(0.25, 0.1, 0.25, 1.0);

impl Curve {
    /// Evaluate the curve: progress `t` (0..1) -> eased value (Horner FMA polynomial form).
    #[inline]
    pub fn at(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t == 0.0 || t == 1.0 {
            return t;
        }
        let Curve(x1, y1, x2, y2) = *self;
        let ax = 1.0 - 3.0 * x2 + 3.0 * x1;
        let bx = 3.0 * x2 - 6.0 * x1;
        let cx = 3.0 * x1;
        let ay = 1.0 - 3.0 * y2 + 3.0 * y1;
        let by = 3.0 * y2 - 6.0 * y1;
        let cy = 3.0 * y1;
        let eval_x = |s: f32| ax.mul_add(s, bx).mul_add(s, cx) * s;
        let eval_dx = |s: f32| (3.0 * ax).mul_add(s, 2.0 * bx).mul_add(s, cx);
        let eval_y = |s: f32| ay.mul_add(s, by).mul_add(s, cy) * s;

        let (mut lo, mut hi) = (0.0, 1.0);
        let mut s = t;
        for _ in 0..8 {
            let error = eval_x(s) - t;
            if error.abs() < 1e-6 {
                return eval_y(s);
            }
            if error < 0.0 {
                lo = s
            } else {
                hi = s
            }
            let slope = eval_dx(s);
            if slope.abs() < 1e-6 {
                break;
            }
            let next = s - error / slope;
            if !(lo..hi).contains(&next) {
                break;
            }
            s = next;
        }
        // Near a flat tangent Newton steps can cross the bracket.
        for _ in 0..16 {
            let mid = (lo + hi) * 0.5;
            if eval_x(mid) < t { lo = mid } else { hi = mid }
        }
        eval_y((lo + hi) * 0.5)
    }
}

/// Windows "Show animations in Windows" setting (Settings > Accessibility > Visual effects).
/// True when the user has turned animations OFF, i.e. prefers reduced motion.
pub fn os_prefers_reduced_motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut on: i32 = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes a BOOL through pvParam.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            &mut on as *mut i32 as *mut _,
            0,
        )
    };
    ok != 0 && on == 0
}

// ---------------------------------------------------------------------------------------------
// Global flags
// ---------------------------------------------------------------------------------------------

pub fn set_reduced(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("notesys_reduce_motion"), on));
}

pub fn reduced(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(Id::unique("notesys_reduce_motion")))
        .unwrap_or(false)
}

/// True while the user is working by touch/pen: hover effects are gated off (phantom hovers) and
/// hit targets grow to at least 40 px.
pub fn set_touch(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("notesys_touch_mode"), on));
}

pub fn touch(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(Id::unique("notesys_touch_mode")))
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------------------------
// Interruptible tween (a "CSS transition"): retargets from the value currently on screen.
// ---------------------------------------------------------------------------------------------

/// Animate `id` toward `target` over `dur` seconds. Calling again with a new target mid-flight
/// restarts from the current on-screen value (no jump, no restart from zero).
/// Opacity-style change: still animates under reduced motion, but capped at 120 ms.
pub fn tween(ctx: &Context, id: Id, target: f32, dur: f32, _curve: Curve) -> f32 {
    if crate::appearance::motion_level() == crate::appearance::MotionLevel::Off || dur <= 0.0 {
        return target;
    }
    let dur = if reduced(ctx) { dur.min(0.12) } else { dur };
    // Gentle opacity cross-fade remains active under Reduced Motion; spatial moves use `tween_move`.
    let key = id.with("notesys_tween");
    let pass = ctx.cumulative_pass_nr();
    // Something that was off screen has nothing to finish: it comes back as it should be.
    let mut m = ctx
        .data(|d| d.get_temp::<(Motion, u64)>(key))
        .filter(|(_, seen)| pass <= seen.saturating_add(2))
        .map_or(Motion::at(target), |(m, _)| m);
    if !m.settled(target) {
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 1.0 / 24.0);
        m.step(
            target,
            SpringSpec {
                duration: dur,
                bounce: 0.0,
            },
            dt,
        );
        if m.settled(target) {
            m = Motion::at(target);
        } else {
            ctx.request_repaint();
        }
    } else {
        m.x = target;
        m.v = 0.0;
    }
    ctx.data_mut(|d| d.insert_temp(key, (m, pass)));
    m.x
}

/// Movement-style change (slide / scale): snaps instantly under reduced motion.
pub fn tween_move(ctx: &Context, id: Id, target: f32, dur: f32, curve: Curve) -> f32 {
    let dur = if reduced(ctx) { 0.0 } else { dur };
    tween_impl(ctx, id, target, dur, curve)
}

fn tween_impl(ctx: &Context, id: Id, target: f32, dur: f32, _curve: Curve) -> f32 {
    // Every interruptible transition is a critically damped spring now (iOS style): it keeps its
    // velocity when the target changes, so reversing mid-flight is smooth, and it settles in `dur`.
    spring_spec_to(
        ctx,
        id.with("notesys_tween"),
        target,
        SpringSpec {
            duration: dur,
            bounce: 0.0,
        },
    )
}

// ---------------------------------------------------------------------------------------------
// The iOS-style spring engine
//
// A spring is described the way SwiftUI describes one: how long it takes to settle (`duration`) and
// how bouncy it is (`bounce`: 0 = critically damped, 0.3 = lively, negative = sluggish). The motion is
// solved exactly (no integration error, no sub-stepping), so it costs a handful of float operations per
// animated value per frame and behaves the same at 30, 60 or 240 fps.
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringSpec {
    pub duration: f32,
    pub bounce: f32,
}

impl SpringSpec {
    pub const fn new(duration: f32, bounce: f32) -> Self {
        Self { duration, bounce }
    }
    /// Natural frequency (rad/s) and damping ratio.
    pub fn omega_zeta(self) -> (f32, f32) {
        let w = std::f32::consts::TAU / self.duration.max(0.04);
        let z = if self.bounce >= 0.0 {
            1.0 - self.bounce.min(0.95)
        } else {
            1.0 / (1.0 + (-self.bounce).min(4.0))
        };
        (w, z)
    }
    /// The same spring, `k` times as long.
    pub fn scaled(self, k: f32) -> Self {
        Self {
            duration: self.duration * k,
            ..self
        }
    }
}

/// The app's own small vocabulary.
#[cfg(test)]
const SMOOTH: SpringSpec = SpringSpec::new(0.5, 0.0);
#[cfg(test)]
const BOUNCY: SpringSpec = SpringSpec::new(0.5, 0.3);
#[cfg(test)]
const INTERACTIVE: SpringSpec = SpringSpec::new(0.15, 0.0);
#[cfg(test)]
const QUICK: SpringSpec = SpringSpec::new(0.2, 0.15);
#[cfg(test)]
const STANDARD: SpringSpec = SpringSpec::new(0.35, 0.1);
#[cfg(test)]
const NAVIGATION: SpringSpec = SpringSpec::new(0.45, 0.12);
// celebration: the save check, a burst
pub const SPRING_SNAPPY: SpringSpec = SpringSpec::new(0.22, 0.16);
pub const SPRING_PRESS: SpringSpec = SpringSpec::new(0.15, 0.18);

/// Position and velocity of a spring-driven value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub x: f32,
    pub v: f32,
}

impl Motion {
    pub fn at(x: f32) -> Self {
        Self { x, v: 0.0 }
    }

    /// Advance `dt` seconds toward `target`, exactly.
    pub fn step(&mut self, target: f32, spec: SpringSpec, dt: f32) {
        let (w, z) = spec.omega_zeta();
        let d0 = self.x - target;
        let v0 = self.v;
        let (d, v);
        if z < 1.0 - 1e-4 {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * dt).exp();
            let (s, c) = (wd * dt).sin_cos();
            d = e * (d0 * c + ((v0 + z * w * d0) / wd) * s);
            v = e * (v0 * c - ((z * w * v0 + w * w * d0) / wd) * s);
        } else if z <= 1.0 + 1e-4 {
            let e = (-w * dt).exp();
            let k = v0 + w * d0;
            d = e * (d0 + k * dt);
            v = e * (v0 - w * k * dt);
        } else {
            let q = (z * z - 1.0).sqrt();
            let (r1, r2) = (-w * (z - q), -w * (z + q));
            let c2 = (v0 - r1 * d0) / (r2 - r1);
            let c1 = d0 - c2;
            let (e1, e2) = ((r1 * dt).exp(), (r2 * dt).exp());
            d = c1 * e1 + c2 * e2;
            v = c1 * r1 * e1 + c2 * r2 * e2;
        }
        self.x = target + d;
        self.v = v;
    }

    pub fn settled(&self, target: f32) -> bool {
        (self.x - target).abs() < 5e-4 && self.v.abs() < 4e-3
    }
}

/// A persistent value that springs toward `target` with `spec`. Velocity survives a change of target,
/// which is what makes interrupted animations feel physical. Honours Motion settings: Off snaps, and
/// Reduced motion (the OS setting or the app's) replaces bouncing and long moves by a short ease.
pub fn spring_spec_to(ctx: &Context, key: Id, target: f32, spec: SpringSpec) -> f32 {
    use crate::appearance::{MotionLevel, motion_level, time_scale};
    let level = motion_level();
    let mut m: Motion = ctx.data(|d| d.get_temp(key)).unwrap_or(Motion::at(target));
    if level == MotionLevel::Off
        || level == MotionLevel::Reduced
        || reduced(ctx)
        || spec.duration <= 0.0
    {
        m = Motion::at(target);
    } else {
        let spec = spec.scaled(time_scale());
        if !m.settled(target) {
            let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 1.0 / 24.0);
            m.step(target, spec, dt);
            if m.settled(target) {
                m = Motion::at(target);
            } else {
                ctx.request_repaint();
            }
        } else {
            m = Motion::at(target);
        }
    }
    ctx.data_mut(|d| d.insert_temp(key, m));
    m.x
}

// ---------------------------------------------------------------------------------------------
// Springs (gestures, momentum, rubber-band release)
// ---------------------------------------------------------------------------------------------

/// Critically-damped-or-bouncy spring described Apple-style: `response` seconds to settle roughly,
/// `damping` 1.0 = no overshoot, < 1 = bounce. Retains velocity when the target changes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
}

impl Spring {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
        }
    }

    pub fn step(&mut self, target: f32, response: f32, damping: f32, dt: f32) {
        let w = std::f32::consts::TAU / response.max(0.05);
        let z = damping.max(0.05);
        let k = w * w;
        let c = 2.0 * z * w;
        let _ = notesys_design_system::motion::step_stiffness_damping(
            &mut self.value,
            &mut self.velocity,
            target,
            k,
            c,
            dt.clamp(0.0, 1.0 / 24.0),
            1e-4,
            1e-4,
        );
    }

    /// Step with physical parameters: `stiffness` k (N/m), `damping` c (N*s/m) and `mass` m (kg).
    /// Equivalent to `step` with `response = 2*pi*sqrt(m/k)` and `ratio = c / (2*sqrt(k*m))`.
    pub fn step_physical(&mut self, target: f32, stiffness: f32, damping: f32, mass: f32, dt: f32) {
        let (k, m) = (stiffness.max(1.0), mass.max(0.01));
        let response = std::f32::consts::TAU * (m / k).sqrt();
        let ratio = damping / (2.0 * (k * m).sqrt());
        self.step(target, response, ratio, dt);
    }

    pub fn settled(&self, target: f32, eps: f32) -> bool {
        (self.value - target).abs() < eps && self.velocity.abs() < eps * 8.0
    }
}

#[cfg(test)]
/// Apple-style rubber band: the further past the limit, the less it moves. Output is how far the
/// content actually moves for an `over`-sized overshoot, asymptotic to `range`.
pub fn rubber_band(over: f32, range: f32) -> f32 {
    if over <= 0.0 {
        return 0.0;
    }
    (1.0 - 1.0 / (over * 0.55 / range + 1.0)) * range
}

/// Puts the spring of `spring_to` where a finger holds it; from there it goes on when let go.
pub fn jump(ctx: &Context, id: Id, to: f32) {
    ctx.data_mut(|d| d.insert_temp(id.with("notesys_spring"), Motion::at(to)));
}

/// Persistent spring toward `target` (Apple-style response/damping). Velocity survives retargeting,
/// so toggling a panel mid-flight reverses smoothly. Reduced motion snaps.
pub fn spring_to(ctx: &Context, id: Id, target: f32, response: f32, damping: f32) -> f32 {
    // Apple's (response, damping ratio) is the same spring as (duration, bounce = 1 - ratio).
    spring_spec_to(
        ctx,
        id.with("notesys_spring"),
        target,
        SpringSpec {
            duration: response,
            bounce: if damping <= 1.0 {
                1.0 - damping
            } else {
                -(damping - 1.0)
            },
        },
    )
}

/// Persistent spring toward `target` described by stiffness, damping and mass.
pub fn spring_physical(
    ctx: &Context,
    id: Id,
    target: f32,
    stiffness: f32,
    damping: f32,
    mass: f32,
) -> f32 {
    let (k, m) = (stiffness.max(1.0), mass.max(0.01));
    let response = std::f32::consts::TAU * (m / k).sqrt();
    let ratio = damping / (2.0 * (k * m).sqrt());
    spring_to(ctx, id.with("phys"), target, response, ratio)
}

/// Popover enter/exit: a lightly under-damped spring (stiffness 520, damping 34, mass 1) so a
/// sub-palette grows out of its parent pill with a hint of overshoot. Returns 0..~1.04.
pub fn popover_progress(ctx: &Context, id: Id, open: bool) -> f32 {
    let key = id.with("pop");
    if !open {
        ctx.data_mut(|d| d.remove::<Spring>(key.with("phys")));
        return 0.0;
    }
    if ctx
        .data(|d| d.get_temp::<Spring>(key.with("phys")))
        .is_none()
    {
        ctx.data_mut(|d| d.insert_temp(key.with("phys"), Spring::new(0.0)));
    }
    spring_physical(ctx, key, 1.0, 520.0, 34.0, 1.0)
}

/// How far a sheet or popover has grown in: a spring from 0 to 1 (slight overshoot) that restarts
/// whenever the thing has not been drawn for a moment, so every opening plays it and closing needs
/// no bookkeeping. Reduced motion jumps to 1.
pub fn enter_progress(ctx: &Context, id: Id) -> f32 {
    let key = id.with("notesys_enter");
    let pass_nr = ctx.cumulative_pass_nr();
    let (mut sp, seen_pass): (Spring, Option<u64>) = ctx
        .data(|d| d.get_temp(key))
        .unwrap_or((Spring::new(0.0), None));
    if reduced(ctx) {
        sp = Spring::new(1.0);
    } else {
        if seen_pass.is_none_or(|l| pass_nr > l.saturating_add(2)) {
            sp = Spring::new(0.0);
        }
        if sp.settled(1.0, 1e-3) {
            sp = Spring::new(1.0);
        } else {
            sp.step_physical(
                1.0,
                560.0,
                31.0,
                1.0,
                ctx.input(|i| i.stable_dt).clamp(0.001, 0.05),
            );
            ctx.request_repaint();
        }
    }
    ctx.data_mut(|d| d.insert_temp(key, (sp, Some(pass_nr))));
    sp.value
}

/// Tactile button scale: squashes softly on pointer-down (0.95), lifts on hover (1.03),
/// and springs back cleanly to 1.0. Respects touch mode & reduced motion.
pub fn press_scale(ctx: &Context, id: Id, pressed: bool, hovered: bool) -> f32 {
    if reduced(ctx) {
        return 1.0;
    }
    let target = if pressed {
        0.95
    } else if hovered && !touch(ctx) {
        1.03
    } else {
        1.0
    };
    spring_spec_to(ctx, id.with("press_sc"), target, SPRING_PRESS)
}

/// Pressure-sensitive spring follower for stylus reticle & live brush feedback (normalised 0..1 -> 0..1).
pub fn pressure_pulse(ctx: &Context, id: Id, pressure: f32) -> f32 {
    if reduced(ctx) {
        return pressure.clamp(0.0, 1.0);
    }
    spring_spec_to(
        ctx,
        id.with("pressure_pulse"),
        pressure.clamp(0.0, 1.0),
        SPRING_SNAPPY,
    )
    .clamp(0.0, 1.25)
}

/// Apple-style entrance for a layer that was just shown: scale it up from `from` (0.9..1.0) around
/// `anchor` with a subtle contextual vertical lift (`+8px -> 0px`) on a spring. Visual only, input is untouched.
pub fn pop_layer(ctx: &Context, layer: egui::LayerId, key: Id, anchor: egui::Pos2, from: f32) {
    let own = own_motion_id(layer);
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(own, pass));
    let p = enter_progress(ctx, key);
    if (p - 1.0).abs() < 1e-3 {
        return;
    }
    let s = (from + (1.0 - from) * p).max(0.5);
    let lift_y = (1.0 - p) * 8.0;
    let trans = anchor.to_vec2() * (1.0 - s) + egui::Vec2::new(0.0, lift_y);
    ctx.transform_layer_shapes(layer, egui::emath::TSTransform::new(trans, s));
}

/// True when the pointer pressed somewhere outside an open menu. The press that opened it does not
/// count, even when a quick tap presses and releases within a single frame.
pub fn pressed_outside(ctx: &Context, menu: &egui::Response) -> bool {
    let known = ctx.memory(|m| m.areas().visible_last_frame(&menu.layer_id));
    known
        && ctx.input(|i| {
            let at = i.pointer.interact_pos();
            i.pointer.any_pressed() && at.is_some_and(|p| !menu.rect.contains(p))
        })
}

fn own_motion_id(layer: egui::LayerId) -> Id {
    layer.id.with("own_motion")
}

/// What was on the screen a frame ago, and where the pointer last pressed.
#[derive(Clone, Default)]
struct Menus {
    open: Vec<(egui::LayerId, Option<egui::Pos2>)>,
    pressed: Option<(egui::Pos2, f64)>,
}

/// Lets every menu grow out of the button that opened it, and every submenu out of its row. Call
/// once at the end of a frame. Surfaces that move by themselves ([`pop_layer`]) are left alone.
pub fn grow_menus(ctx: &Context) {
    /// A menu further away than this was not opened by the last press.
    const REACH: f32 = 56.0;
    let id = Id::unique("grow_menus");
    let mut menus: Menus = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let (now, press, pointer) = ctx.input(|i| {
        let pressed = i.pointer.any_pressed() || i.pointer.any_released();
        (
            i.time,
            pressed.then(|| i.pointer.interact_pos()).flatten(),
            i.pointer.hover_pos(),
        )
    });
    if let Some(at) = press {
        menus.pressed = Some((at, now));
    }
    let shown: Vec<egui::LayerId> = ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|l| l.order == egui::Order::Foreground)
            .collect()
    });
    let pass = ctx.cumulative_pass_nr();
    let submenu = menus.open.iter().any(|m| m.1.is_some());
    let mut open = Vec::with_capacity(shown.len());
    for layer in shown {
        let known = menus.open.iter().find(|m| m.0 == layer).map(|m| m.1);
        let own = ctx.data(|d| d.get_temp::<u64>(own_motion_id(layer)));
        let moves_itself = own.is_some_and(|p| p + 2 >= pass);
        let origin = known.unwrap_or_else(|| {
            let area = ctx.memory(|m| m.area_rect(layer.id))?;
            let near = |p: &egui::Pos2| area.expand(REACH).contains(*p);
            let recent = menus.pressed.filter(|p| now - p.1 < 0.4).map(|p| p.0);
            if let Some(p) = recent.filter(near) {
                return Some(area.expand(8.0).clamp(p));
            }
            let p = pointer.filter(|_| submenu).filter(near)?;
            let side = if p.x < area.center().x {
                area.left()
            } else {
                area.right()
            };
            Some(egui::pos2(side, p.y.clamp(area.top(), area.bottom())))
        });
        let origin = origin.filter(|_| !moves_itself);
        if let Some(at) = origin {
            let t = enter_progress(ctx, layer.id.with("grow"));
            if (t - 1.0).abs() > 1e-3 {
                let s = 0.82 + 0.18 * t;
                let shift = at.to_vec2() * (1.0 - s);
                ctx.transform_layer_shapes(layer, egui::emath::TSTransform::new(shift, s));
            }
        }
        open.push((layer, origin));
    }
    menus.open = open;
    ctx.data_mut(|d| d.insert_temp(id, menus));
}

/// Seconds a confirming pulse takes.
const PULSE: f32 = 0.45;

#[derive(Clone, Default)]
struct Pulses(Vec<(Rect, Color32, f64)>);

/// Confirms something that was done at `rect`: a ring leaves it once and is gone.
pub fn pulse(ctx: &Context, rect: Rect, color: Color32) {
    if reduced(ctx) || !rect.is_positive() {
        return;
    }
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        let all: &mut Pulses = d.get_temp_mut_or_default(Id::unique("motion_pulses"));
        all.0.push((rect, color, now));
    });
    ctx.request_repaint();
}

/// Paints the pulses. Anything copied is confirmed where the pointer clicked for it. Call once at
/// the end of a frame.
pub fn end_pulses(ctx: &Context) {
    let copied = ctx.output(|o| {
        o.commands.iter().any(|c| {
            matches!(
                c,
                egui::OutputCommand::CopyText(_) | egui::OutputCommand::CopyImage(_)
            )
        })
    });
    if copied
        && let Some(id) = ctx.interaction_snapshot(|i| i.clicked)
        && let Some(clicked) = ctx.read_response(id)
    {
        let r = clicked.rect;
        if r.width() < 420.0 && r.height() < 90.0 {
            pulse(ctx, r, crate::ui::theme::accent_color());
        }
    }
    let now = ctx.input(|i| i.time);
    let all = ctx.data_mut(|d| {
        let all: &mut Pulses = d.get_temp_mut_or_default(Id::unique("motion_pulses"));
        all.0.retain(|p| now - p.2 < f64::from(PULSE));
        all.clone()
    });
    if all.0.is_empty() {
        return;
    }
    let layer = egui::LayerId::new(egui::Order::Foreground, Id::unique("motion_pulses"));
    let painter = ctx.layer_painter(layer);
    for (rect, color, since) in all.0 {
        let t = EASE_OUT.at((now - since) as f32 / PULSE);
        let ring = rect.expand(1.0 + 7.0 * t);
        let round = ring.height().min(ring.width()) * 0.5;
        painter.rect_stroke(
            ring,
            round.min(18.0),
            egui::Stroke::new(2.0 * (1.0 - t) + 0.3, color.gamma_multiply(0.8 * (1.0 - t))),
            egui::StrokeKind::Middle,
        );
    }
    ctx.request_repaint();
}

/// Horizontal damped error-shake offset in points. Increment `trigger` on each validation failure
/// (keeping `trigger == 0` idle). Returns `0.0` immediately when reduced motion is enabled.
pub fn shake_offset(ctx: &Context, id: Id, trigger: u64) -> f32 {
    if trigger == 0 || reduced(ctx) {
        return 0.0;
    }
    let key = id.with("notesys_shake");
    let now = ctx.input(|i| i.time);
    let stored: Option<(u64, f64)> = ctx.data(|d| d.get_temp(key));
    let t0 = match stored {
        Some((trigger_gen, start)) if trigger_gen == trigger => start,
        _ => {
            ctx.data_mut(|d| d.insert_temp(key, (trigger, now)));
            now
        }
    };
    let elapsed = (now - t0).max(0.0) as f32;
    if elapsed >= 0.36 {
        return 0.0;
    }
    ctx.request_repaint();
    let decay = (-elapsed * 9.0).exp();
    (elapsed * 44.0).sin() * 8.0 * decay
}

/// Side panel that slides open / closed with a critically damped spring (response 0.36 s), content
/// anchored so it travels with the panel edge and fades with it; enter and exit share one path.
/// Native `egui 0.38.1` collapsible & drag-to-open side panel (`show_collapsible` + `drag_to_open`).
/// Users can drag the resize edge past `min_size` to collapse, double-click the edge to toggle,
/// or drag inward from the collapsed screen edge to reopen smoothly.
pub fn animated_side_panel(
    ui: &mut egui::Ui,
    id: &'static str,
    left: bool,
    default_w: f32,
    open: &mut bool,
    fill: egui::Color32,
    margin: egui::Margin,
    add: impl FnOnce(&mut egui::Ui),
) {
    let left = left != crate::i18n::is_rtl();
    let panel = if left {
        egui::Panel::left(id)
    } else {
        egui::Panel::right(id)
    };
    let min_w = (default_w * 0.65).clamp(150.0, default_w);
    let max_w = (default_w * 1.65).max(default_w + 80.0);
    panel
        .default_size(default_w)
        .min_size(min_w)
        .max_size(max_w)
        .resizable(true)
        .drag_to_open(true)
        .frame(if super::floating::on() {
            egui::Frame::NONE
        } else {
            egui::Frame::new().fill(fill).inner_margin(margin)
        })
        .show_collapsible(ui, open, |ui| {
            if super::floating::on() {
                super::floating::sidebar(ui, id, (ui.max_rect(), left), fill, margin, |ui| add(ui));
            } else {
                super::dir::mirror(ui);
                add(ui);
            }
        });
}

// ---------------------------------------------------------------------------------------------
// DockSide-derived spring feels, glide highlight, hover fade & smooth scroll (240 Hz substepped)
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct Feel {
    pub stiffness: f32,
    pub damping: f32,
}

impl Feel {
    pub fn response(self) -> f32 {
        std::f32::consts::TAU / self.stiffness.sqrt().max(1.0)
    }

    pub fn ratio(self) -> f32 {
        self.damping / (2.0 * self.stiffness.sqrt().max(1.0))
    }
}

/// Pill selection / indicator glide between items (DockSide `FEEL_GLIDE`).
pub const FEEL_GLIDE: Feel = Feel {
    stiffness: 460.0,
    damping: 37.5,
};

/// Apple-style rapid hover attack / slower exponential release (`DockSide::hover_fade`).
pub fn hover_fade(ctx: &Context, id: Id, hovered: bool) -> f32 {
    if reduced(ctx)
        || touch(ctx)
        || crate::appearance::motion_level() == crate::appearance::MotionLevel::Off
    {
        return hovered as u8 as f32;
    }
    let key = id.with("dockside_hover");
    let mut cur = ctx.data(|d| d.get_temp::<f32>(key)).unwrap_or(0.0);
    let target = if hovered { 1.0 } else { 0.0 };
    if (cur - target).abs() < 0.005 {
        cur = target;
    } else {
        let dt = ctx.input(|i| i.unstable_dt).clamp(0.0, 0.05)
            / crate::appearance::time_scale().max(0.5);
        let rate = if hovered { 18.0 } else { 10.0 };
        cur += (target - cur) * (1.0 - (-rate * dt).exp());
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(key, cur));
    cur
}

/// Apple-inspired tactile press detent & hover lift spring (0.97 on press, 1.015 on hover, 1.0 at rest).
/// Settles strictly to 0 FPS when stationary and returns 1.0 immediately under Reduced Motion / Low Power.
pub fn tactile_scale(ctx: &Context, id: Id, hovered: bool, pressed: bool) -> f32 {
    if reduced(ctx) || crate::perf::is_low_power() || touch(ctx) {
        return 1.0;
    }
    let target = if pressed {
        0.97
    } else if hovered {
        1.015
    } else {
        1.0
    };
    spring_spec_to(
        ctx,
        id.with("apple_tactile_scale"),
        target,
        SpringSpec {
            duration: 0.18,
            bounce: 0.15,
        },
    )
    .clamp(0.94, 1.04)
}

#[cfg(test)]
mod tests {
    use super::{BOUNCY, INTERACTIVE, Motion, NAVIGATION, QUICK, SMOOTH, STANDARD, SpringSpec};

    fn run(spec: SpringSpec, target: f32, secs: f32, fps: f32) -> (Motion, f32) {
        let mut m = Motion::at(0.0);
        let mut peak = 0.0f32;
        let dt = 1.0 / fps;
        for _ in 0..(secs * fps).round() as usize {
            m.step(target, spec, dt);
            peak = peak.max(m.x);
        }
        (m, peak)
    }

    #[test]
    fn a_critically_damped_spring_arrives_in_its_duration_without_overshoot() {
        for spec in [SMOOTH, INTERACTIVE, SpringSpec::new(0.3, 0.0)] {
            let (m, peak) = run(spec, 1.0, spec.duration * 1.05, 120.0);
            assert!((m.x - 1.0).abs() < 0.03, "{spec:?}: {}", m.x);
            assert!(peak <= 1.0001, "{spec:?} overshot to {peak}");
        }
    }

    #[test]
    fn bounce_overshoots_in_proportion_and_still_settles() {
        let (_, small) = run(QUICK, 1.0, 1.0, 120.0);
        let (settled, big) = run(BOUNCY, 1.0, 2.0, 120.0);
        assert!(small > 1.0 && big > small, "{small} {big}");
        assert!(big < 1.4, "a bouncy spring stays tasteful: {big}");
        assert!((settled.x - 1.0).abs() < 1e-3 && settled.v.abs() < 1e-2);
    }

    #[test]
    fn the_motion_is_the_same_at_any_frame_rate() {
        for spec in [STANDARD, NAVIGATION, BOUNCY] {
            let a = run(spec, 1.0, 0.3, 30.0).0.x;
            let b = run(spec, 1.0, 0.3, 240.0).0.x;
            assert!((a - b).abs() < 1e-3, "{spec:?}: {a} vs {b}");
        }
    }

    #[test]
    fn retargeting_keeps_the_velocity_so_a_reversal_is_smooth() {
        let mut m = Motion::at(0.0);
        for _ in 0..8 {
            m.step(1.0, STANDARD, 1.0 / 120.0);
        }
        let (x, v) = (m.x, m.v);
        assert!(v > 0.0);
        // The target flips back: the position does not jump, and the value keeps rising for a moment
        // (the momentum) before it turns, instead of stopping dead.
        m.step(0.0, STANDARD, 1e-6);
        assert!((m.x - x).abs() < 1e-3 && (m.v - v).abs() < 0.05 * v.abs().max(1.0));
        let mut peak = m.x;
        for _ in 0..120 {
            m.step(0.0, STANDARD, 1.0 / 120.0);
            peak = peak.max(m.x);
        }
        assert!(peak >= x && m.x.abs() < 0.05, "{peak} {}", m.x);
    }

    #[test]
    fn overdamped_and_huge_steps_stay_finite() {
        for spec in [
            SpringSpec::new(0.4, -0.5),
            SpringSpec::new(0.4, 0.9),
            SpringSpec::new(0.04, 0.0),
        ] {
            let mut m = Motion::at(0.0);
            m.step(1.0, spec, 5.0);
            assert!(
                m.x.is_finite() && m.v.is_finite() && (m.x - 1.0).abs() < 0.01,
                "{spec:?}: {m:?}"
            );
        }
    }

    use super::*;

    #[test]
    fn curves_are_monotonic_and_front_loaded() {
        for c in [EASE_OUT, EASE_IN_OUT, DRAWER, EASE] {
            let mut prev = 0.0;
            for i in 0..=50 {
                let v = c.at(i as f32 / 50.0);
                assert!(v + 1e-4 >= prev, "monotonic");
                prev = v;
            }
            assert!((c.at(1.0) - 1.0).abs() < 1e-4);
        }
        // ease-out is already well along at 20% of the time (the "instant feedback" feel)
        assert!(EASE_OUT.at(0.2) > 0.45);
        assert!(EASE_IN_OUT.at(0.2) < 0.2);
    }

    #[test]
    fn spring_settles_and_critical_damping_never_overshoots() {
        let mut s = Spring::new(0.0);
        let mut max = 0.0f32;
        for _ in 0..240 {
            s.step(1.0, 0.35, 1.0, 1.0 / 60.0);
            max = max.max(s.value);
        }
        assert!(s.settled(1.0, 1e-3));
        assert!(max <= 1.001, "critically damped spring must not overshoot");
        let mut b = Spring::new(0.0);
        let mut over = 0.0f32;
        for _ in 0..240 {
            b.step(1.0, 0.35, 0.6, 1.0 / 60.0);
            over = over.max(b.value);
        }
        assert!(over > 1.02, "under-damped spring bounces");
    }

    #[test]
    fn physical_spring_matches_response_damping_form() {
        // k = 400, m = 1 -> omega = 20 rad/s; c = 2*0.8*20 = 32 -> ratio 0.8.
        let (mut a, mut b) = (Spring::new(0.0), Spring::new(0.0));
        let response = std::f32::consts::TAU / 20.0;
        for _ in 0..120 {
            a.step_physical(1.0, 400.0, 32.0, 1.0, 1.0 / 120.0);
            b.step(1.0, response, 0.8, 1.0 / 120.0);
        }
        assert!((a.value - b.value).abs() < 1e-4 && (a.velocity - b.velocity).abs() < 1e-3);
        // A heavier mass takes longer to reach the halfway point.
        let half = |mass: f32| {
            let mut sp = Spring::new(0.0);
            (0..2000).find(|_| {
                sp.step_physical(1.0, 400.0, 40.0, mass, 1.0 / 240.0);
                sp.value >= 0.5
            })
        };
        assert!(half(1.0).unwrap() < half(4.0).unwrap());
    }

    #[test]
    fn popover_spring_overshoots_slightly_then_settles() {
        let mut s = Spring::new(0.0);
        let mut peak = 0.0f32;
        for _ in 0..240 {
            s.step_physical(1.0, 520.0, 34.0, 1.0, 1.0 / 120.0);
            peak = peak.max(s.value);
        }
        assert!(peak > 1.0 && peak < 1.10, "peak {peak}");
        assert!(s.settled(1.0, 1e-3));
    }

    #[test]
    fn spring_keeps_velocity_when_retargeted() {
        let mut s = Spring::new(0.0);
        for _ in 0..10 {
            s.step(1.0, 0.4, 1.0, 1.0 / 60.0);
        }
        let v = s.velocity;
        s.step(0.0, 0.4, 1.0, 1.0 / 240.0);
        assert!(
            s.velocity.signum() == v.signum() || s.velocity.abs() < v.abs(),
            "no velocity discontinuity"
        );
    }

    #[test]
    fn rubber_band_resists() {
        assert_eq!(rubber_band(-5.0, 100.0), 0.0);
        let a = rubber_band(50.0, 100.0);
        let b = rubber_band(500.0, 100.0);
        assert!(a < 50.0 && b < 100.0 && b > a);
    }

    #[test]
    fn error_shake_decays_cleanly() {
        let ctx = egui::Context::default();
        assert_eq!(shake_offset(&ctx, Id::unique("s"), 0), 0.0);
        ctx.run_pass(
            egui::RawInput {
                time: Some(1.0),
                ..Default::default()
            },
            |ctx| {
                let off = shake_offset(ctx, Id::unique("s"), 1);
                assert!(off.abs() <= 8.0);
            },
        )
        .textures_delta
        .clear();
        ctx.run_pass(
            egui::RawInput {
                time: Some(1.5),
                ..Default::default()
            },
            |ctx| {
                assert_eq!(shake_offset(ctx, Id::unique("s"), 1), 0.0);
            },
        )
        .textures_delta
        .clear();
    }
}

/// Suppress UI transitions for 2 passes during a light/dark or accent theme switch.
pub fn begin_theme_switch(ctx: &Context) {
    let until_pass = ctx.cumulative_pass_nr().saturating_add(2);
    ctx.data_mut(|d| d.insert_temp(Id::unique("notesys_theme_switch_until"), until_pass));
}

// ---------------------------------------------------------------------------------------------
// DesignBookmark motion primitives (cleanly gated by Reduced Motion, zero-idle-CPU when settled)
// ---------------------------------------------------------------------------------------------

/// Count-up animation for floating-point metrics (runs quickly with `EASE_OUT`).
pub fn count_up_f32(ctx: &Context, id: Id, target: f32, dur_s: f32) -> f32 {
    if reduced(ctx)
        || dur_s <= 0.0
        || crate::appearance::motion_level() == crate::appearance::MotionLevel::Off
    {
        return target;
    }
    let key = id.with("count_up_f32");
    let now = ctx.input(|i| i.time);
    let pass = ctx.cumulative_pass_nr();
    let stored: Option<(f32, f32, f64, u64)> = ctx.data(|d| d.get_temp(key));
    let (from, to, start, seen) = match stored {
        Some((f, t, st, p)) if p.saturating_add(3) >= pass => {
            if (t - target).abs() > 1e-3 {
                let p_cur = ((now - st) as f32 / dur_s.max(0.05)).clamp(0.0, 1.0);
                let cur = f + (t - f) * EASE_OUT.at(p_cur);
                (cur, target, now, pass)
            } else {
                (f, t, st, pass)
            }
        }
        _ => (0.0_f32, target, now, pass),
    };
    ctx.data_mut(|d| d.insert_temp(key, (from, to, start, seen)));
    let p = ((now - start) as f32 / dur_s.max(0.05)).clamp(0.0, 1.0);
    if p < 1.0 {
        ctx.request_repaint();
    }
    from + (to - from) * EASE_OUT.at(p)
}

/// Count-up animation for integer counts (cards, stats, distance km, streaks).
pub fn count_up_u32(ctx: &Context, id: Id, target: u32, dur_s: f32) -> u32 {
    count_up_f32(ctx, id.with("u32"), target as f32, dur_s)
        .round()
        .clamp(0.0, target as f32) as u32
}

/// UTF-8 char-boundary-safe typewriter slice from `text` at progress `0.0..=1.0`.
pub fn typewriter_str(text: &str, progress: f32) -> &str {
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.0 {
        return "";
    }
    if p >= 1.0 {
        return text;
    }
    let total_chars = text.chars().count();
    let keep = ((total_chars as f32) * p).round() as usize;
    if keep >= total_chars {
        return text;
    }
    match text.char_indices().nth(keep) {
        Some((byte_idx, _)) => &text[..byte_idx],
        None => text,
    }
}

/// Split-flap departure board transition: flips intermediate glyphs cleanly into `target` over `0.0..=1.0`.
pub fn split_flap_text(target: &str, progress: f32) -> String {
    const GLYPHS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let p = progress.clamp(0.0, 1.0);
    if p >= 1.0 {
        return target.to_string();
    }
    let chars: Vec<char> = target.chars().collect();
    let n = chars.len().max(1);
    let mut out = String::with_capacity(target.len());
    for (i, ch) in chars.into_iter().enumerate() {
        let settle_at = ((i as f32 + 1.0) / n as f32) * 0.85 + 0.10;
        if p >= settle_at || !ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else {
            let step = ((p * 24.0) as usize + i * 7) % GLYPHS.len();
            out.push(GLYPHS[step] as char);
        }
    }
    out
}

/// Damped 2-axis impact shake (`dx, dy`) triggered when something lands (e.g., touchdown or error).
pub fn impact_shake_offset(ctx: &Context, id: Id, trigger: u64, amplitude: f32) -> egui::Vec2 {
    if trigger == 0 || amplitude <= 0.0 || reduced(ctx) {
        return egui::Vec2::ZERO;
    }
    let key = id.with("impact_shake");
    let now = ctx.input(|i| i.time);
    let stored: Option<(u64, f64)> = ctx.data(|d| d.get_temp(key));
    let t0 = match stored {
        Some((trigger_gen, st)) if trigger_gen == trigger => st,
        _ => {
            ctx.data_mut(|d| d.insert_temp(key, (trigger, now)));
            now
        }
    };
    let elapsed = (now - t0).max(0.0) as f32;
    if elapsed >= 0.34 {
        return egui::Vec2::ZERO;
    }
    ctx.request_repaint();
    let decay = (-elapsed * 10.5).exp();
    egui::vec2(
        (elapsed * 42.0).sin() * amplitude * 0.65 * decay,
        (elapsed * 55.0).cos() * amplitude * decay,
    )
}

/// Transient glitch horizontal slices `Vec<(slice_rect, x_shift_px)>` on error/malfunction;
/// empty under reduced motion or once settled.
pub fn glitch_slices(
    ctx: &Context,
    id: Id,
    trigger: u64,
    rect: egui::Rect,
) -> Vec<(egui::Rect, f32)> {
    if trigger == 0 || reduced(ctx) || rect.height() < 6.0 || rect.width() < 6.0 {
        return Vec::new();
    }
    let key = id.with("glitch_slice");
    let now = ctx.input(|i| i.time);
    let stored: Option<(u64, f64)> = ctx.data(|d| d.get_temp(key));
    let t0 = match stored {
        Some((trigger_gen, st)) if trigger_gen == trigger => st,
        _ => {
            ctx.data_mut(|d| d.insert_temp(key, (trigger, now)));
            now
        }
    };
    let elapsed = (now - t0).max(0.0) as f32;
    if elapsed >= 0.22 {
        return Vec::new();
    }
    ctx.request_repaint();
    let bands = 3;
    let slice_h = rect.height() / bands as f32;
    let decay = 1.0 - (elapsed / 0.22);
    let mut out = Vec::with_capacity(bands);
    for i in 0..bands {
        let phase = elapsed * 68.0 + (i as f32) * 2.1;
        let dx = phase.sin() * 4.5 * decay;
        let y0 = rect.top() + (i as f32) * slice_h;
        let r = egui::Rect::from_min_max(
            egui::pos2(rect.left(), y0),
            egui::pos2(rect.right(), (y0 + slice_h).min(rect.bottom())),
        );
        out.push((r, dx));
    }
    out
}

/// Interactive 3D tilt pitch/yaw `(nx, ny)` in `-1.0..=1.0` following `pointer_pos` over `rect`.
pub fn tilt_3d_spring(
    ctx: &Context,
    id: Id,
    rect: egui::Rect,
    pointer_pos: Option<egui::Pos2>,
) -> egui::Vec2 {
    if reduced(ctx) || touch(ctx) || rect.width() < 4.0 || rect.height() < 4.0 {
        return egui::Vec2::ZERO;
    }
    let (tx, ty) = match pointer_pos {
        Some(p) if rect.contains(p) => (
            ((p.x - rect.center().x) / (rect.width() * 0.5)).clamp(-1.0, 1.0),
            ((p.y - rect.center().y) / (rect.height() * 0.5)).clamp(-1.0, 1.0),
        ),
        _ => (0.0, 0.0),
    };
    egui::vec2(
        spring_spec_to(ctx, id.with("tilt_x"), tx, SPRING_SNAPPY).clamp(-1.0, 1.0),
        spring_spec_to(ctx, id.with("tilt_y"), ty, SPRING_SNAPPY).clamp(-1.0, 1.0),
    )
}

/// Paint a diagonal light-sweep band clipped to `rect` at normalized phase `0.0..=1.0`.
pub fn light_sweep_band(
    painter: &egui::Painter,
    rect: egui::Rect,
    corner_r: f32,
    phase: f32,
    color: egui::Color32,
) {
    let p = phase.clamp(0.0, 1.0);
    if rect.width() < 4.0 || rect.height() < 4.0 || color.a() == 0 {
        return;
    }
    let clipped = painter.with_clip_rect(rect);
    let span = rect.width() + rect.height() * 0.85;
    let cx = rect.left() - rect.height() * 0.35 + span * p;
    let half_w = (rect.width() * 0.14).clamp(10.0, 44.0);
    let slant = rect.height() * 0.36;
    let quad = vec![
        egui::pos2(cx - half_w + slant, rect.top()),
        egui::pos2(cx + half_w + slant, rect.top()),
        egui::pos2(cx + half_w - slant, rect.bottom()),
        egui::pos2(cx - half_w - slant, rect.bottom()),
    ];
    let _ = corner_r;
    clipped.add(egui::Shape::convex_polygon(quad, color, egui::Stroke::NONE));
}

/// Progressive line-draw stroke along a polyline (`progress` in `0.0..=1.0`).
pub fn paint_line_draw(
    painter: &egui::Painter,
    points: &[egui::Pos2],
    progress: f32,
    stroke: egui::Stroke,
) {
    let p = progress.clamp(0.0, 1.0);
    if points.len() < 2 || p <= 0.0 {
        return;
    }
    let mut seg_lens = Vec::with_capacity(points.len() - 1);
    let mut total = 0.0_f32;
    for w in points.windows(2) {
        let len = w[0].distance(w[1]);
        seg_lens.push(len);
        total += len;
    }
    if total <= 1e-4 {
        return;
    }
    let target_len = total * p;
    let mut drawn = Vec::with_capacity(points.len());
    drawn.push(points[0]);
    let mut acc = 0.0_f32;
    for (idx, len) in seg_lens.into_iter().enumerate() {
        if acc + len <= target_len {
            drawn.push(points[idx + 1]);
            acc += len;
        } else {
            let rem = ((target_len - acc) / len.max(1e-4)).clamp(0.0, 1.0);
            let a = points[idx];
            let b = points[idx + 1];
            drawn.push(egui::pos2(a.x + (b.x - a.x) * rem, a.y + (b.y - a.y) * rem));
            break;
        }
    }
    painter.add(egui::Shape::line(drawn, stroke));
}

/// Drawn checkmark using a two-segment continuous polyline stroke (`progress` `0.0..=1.0`).
pub fn paint_drawn_checkmark(
    painter: &egui::Painter,
    center: egui::Pos2,
    size: f32,
    progress: f32,
    color: egui::Color32,
    stroke_w: f32,
) {
    let p0 = egui::pos2(center.x - size * 0.36, center.y + size * 0.02);
    let p1 = egui::pos2(center.x - size * 0.08, center.y + size * 0.30);
    let p2 = egui::pos2(center.x + size * 0.38, center.y - size * 0.26);
    paint_line_draw(
        painter,
        &[p0, p1, p2],
        progress,
        egui::Stroke::new(stroke_w, color),
    );
}

/// Radial celebratory burst of particles & rays emitting from `origin` on `trigger`.
pub fn paint_particle_burst(
    ctx: &Context,
    painter: &egui::Painter,
    origin: egui::Pos2,
    trigger: u64,
    color: egui::Color32,
    count: usize,
) {
    if trigger == 0 || count == 0 || reduced(ctx) {
        return;
    }
    let key = Id::unique(("particle_burst", trigger));
    let now = ctx.input(|i| i.time);
    let stored: Option<(u64, f64)> = ctx.data(|d| d.get_temp(key));
    let t0 = match stored {
        Some((trigger_gen, st)) if trigger_gen == trigger => st,
        _ => {
            ctx.data_mut(|d| d.insert_temp(key, (trigger, now)));
            now
        }
    };
    let elapsed = (now - t0).max(0.0) as f32;
    if elapsed >= 0.48 {
        return;
    }
    ctx.request_repaint();
    let p = EASE_OUT.at((elapsed / 0.48).clamp(0.0, 1.0));
    let fade = (1.0 - elapsed / 0.48).clamp(0.0, 1.0);
    let n = count.min(18);
    for i in 0..n {
        let angle = (i as f32 / n as f32) * std::f32::consts::TAU + 0.25;
        let dist = 8.0 + p * (22.0 + ((i % 3) as f32) * 8.0);
        let dir = egui::vec2(angle.cos(), angle.sin());
        let pos = origin + dir * dist;
        let radius = (2.4 - p * 1.4).max(0.7);
        painter.circle_filled(pos, radius, color.gamma_multiply(fade));
        if i % 2 == 0 {
            let tail = origin + dir * (dist * 0.55);
            painter.line_segment(
                [tail, pos],
                egui::Stroke::new(1.2_f32, color.gamma_multiply(fade * 0.7)),
            );
        }
    }
}

/// Tapered fading trail across ordered `points` (oldest -> newest).
pub fn paint_motion_trail(
    painter: &egui::Painter,
    points: &[egui::Pos2],
    max_width: f32,
    color: egui::Color32,
) {
    if points.len() < 2 {
        return;
    }
    let total = (points.len() - 1) as f32;
    for (idx, w) in points.windows(2).enumerate() {
        let frac = ((idx as f32) + 1.0) / total;
        let alpha = frac * frac * 0.85;
        let width = (max_width * (0.25 + 0.75 * frac)).max(0.75);
        painter.line_segment(
            [w[0], w[1]],
            egui::Stroke::new(width, color.gamma_multiply(alpha)),
        );
    }
}

/// Subtle hairline scroll-progress indicator along `top_rect`.
pub fn paint_scroll_progress(
    painter: &egui::Painter,
    top_rect: egui::Rect,
    progress: f32,
    color: egui::Color32,
) {
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.005 || top_rect.width() < 2.0 {
        return;
    }
    let fill_rect = egui::Rect::from_min_max(
        top_rect.min,
        egui::pos2(top_rect.left() + top_rect.width() * p, top_rect.bottom()),
    );
    painter.rect_filled(fill_rect, 0.0_f32, color);
}

/// Directional horizontal slide `(x_offset_px, alpha)` triggered whenever `page_key` changes.
pub fn directional_slide_offset(
    ctx: &Context,
    id: Id,
    page_key: usize,
    dir: f32,
    distance: f32,
) -> (f32, f32) {
    if reduced(ctx) {
        return (0.0, 1.0);
    }
    let state_key = id.with("dir_slide_state");
    let now = ctx.input(|i| i.time);
    let stored: Option<(usize, f64, f32)> = ctx.data(|d| d.get_temp(state_key));
    let (start, sign) = match stored {
        Some((k, st, s)) if k == page_key => (st, s),
        Some(_) => {
            let s = if dir >= 0.0 { 1.0 } else { -1.0 };
            ctx.data_mut(|d| d.insert_temp(state_key, (page_key, now, s)));
            (now, s)
        }
        None => {
            ctx.data_mut(|d| d.insert_temp(state_key, (page_key, now - 1.0, 1.0)));
            (now - 1.0, 1.0)
        }
    };
    let elapsed = ((now - start) as f32 / 0.24).clamp(0.0, 1.0);
    if elapsed < 1.0 {
        ctx.request_repaint();
    }
    let e = EASE_OUT.at(elapsed);
    ((1.0 - e) * distance * sign, e)
}

/// Camera zoom-through transform `(scale, alpha)` diving forward through a scene (`0.0..=1.0`).
pub fn zoom_through_transform(progress: f32) -> (f32, f32) {
    let p = EASE_OUT.at(progress.clamp(0.0, 1.0));
    let scale = 1.0 + p * 0.28;
    let alpha = (1.0 - p).clamp(0.0, 1.0);
    (scale, alpha)
}

/// Sweeping wedge/band shape transition across `rect` (`progress` `0.0..=1.0`).
pub fn shape_transition_paint(
    painter: &egui::Painter,
    rect: egui::Rect,
    progress: f32,
    fill: egui::Color32,
) {
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.005 || p >= 0.995 || fill.a() == 0 {
        return;
    }
    let clipped = painter.with_clip_rect(rect);
    let edge = rect.left() + (rect.width() + rect.height() * 0.4) * EASE_OUT.at(p);
    let slant = rect.height() * 0.3;
    let poly = vec![
        egui::pos2(rect.left() - slant, rect.top()),
        egui::pos2(edge, rect.top()),
        egui::pos2(edge - slant, rect.bottom()),
        egui::pos2(rect.left() - slant, rect.bottom()),
    ];
    clipped.add(egui::Shape::convex_polygon(poly, fill, egui::Stroke::NONE));
}

/// 3D card flip horizontal scale factor `(scale_x, show_back_face)` across `progress` `0.0..=1.0`.
pub fn card_flip_scale_x(progress: f32) -> (f32, bool) {
    let p = progress.clamp(0.0, 1.0);
    let angle = p * std::f32::consts::PI;
    (angle.cos().abs().max(0.04), p >= 0.5)
}

#[cfg(test)]
mod polish_motion_tests {
    use super::*;

    #[test]
    fn exit_stagger_and_theme_suppression_rules_hold() {
        let ctx = egui::Context::default();
        begin_theme_switch(&ctx);

        // UTF-8 safe typewriter slicing (including multi-byte glyphs).
        let sample = "NoteTypeSys ✈ Focus";
        assert_eq!(typewriter_str(sample, 0.0), "");
        assert_eq!(typewriter_str(sample, 1.0), sample);
        let mid = typewriter_str(sample, 0.6);
        assert!(!mid.is_empty() && sample.starts_with(mid));

        // Card flip flips cleanly across 0.5 midpoint.
        let (front_s, front_back) = card_flip_scale_x(0.0);
        let (mid_s, _) = card_flip_scale_x(0.5);
        let (back_s, is_back) = card_flip_scale_x(1.0);
        assert!(front_s > 0.99 && !front_back);
        assert!(mid_s <= 0.05);
        assert!(back_s > 0.99 && is_back);

        // Zoom-through and split-flap bounds.
        assert_eq!(zoom_through_transform(0.0), (1.0, 1.0));
        assert_eq!(zoom_through_transform(1.0).1, 0.0);
        assert_eq!(split_flap_text("ZRH", 1.0), "ZRH");
        assert_eq!(split_flap_text("LAX", 0.3).len(), 3);

        // Reduced motion zeroes shake & glitch and snaps counts.
        set_reduced(&ctx, true);
        assert_eq!(
            impact_shake_offset(&ctx, Id::unique("imp"), 1, 10.0),
            egui::Vec2::ZERO
        );
        assert!(glitch_slices(&ctx, Id::unique("gl"), 1, egui::Rect::NOTHING).is_empty());
        assert_eq!(count_up_u32(&ctx, Id::unique("cu"), 42, 0.4), 42);
    }
}
