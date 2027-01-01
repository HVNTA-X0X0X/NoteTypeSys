//! Pen pipeline core: everything about a stylus that does not depend on the operating system.
//!
//! The Windows layer (`pen_win`) turns `WM_POINTER` messages into [`PenPacket`]s. This module
//! turns packets into what the app needs:
//!
//! * [`parse_pointer_flags`]: the `POINTER_FLAG_*` / `PEN_FLAG_*` bits as named states;
//! * [`PressureResponse`]: raw digitizer pressure (up to 4096 levels on AES 2.0) through the
//!   user's response curve, including a custom cubic Bezier;
//! * [`predict`]: where the nib is about to be, so ink can lead the pen by a few milliseconds;
//! * [`BarrelTracker`]: both side buttons with hold, click and double-click bindings;
//! * [`is_palm_contact`]: touch contact size against a palm threshold;
//! * [`PenSession`]: the running state (range, contact, hover, buttons) plus the live telemetry
//!   the calibration panel shows.
//!
//! Keeping this free of Win32 means every rule here is unit-tested on any platform.

use std::collections::VecDeque;

use egui::Pos2;
use serde::{Deserialize, Serialize};

use super::input::PressureCurve;

pub use super::pen_types::*;

// ---- Pressure response -------------------------------------------------------------------------

/// The user's pressure curve. `Custom` uses the cubic Bezier through (0,0), `bezier` and (1,1),
/// with `bezier = [x1, y1, x2, y2]` exactly as in CSS `cubic-bezier()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressureResponse {
    pub curve: PressureCurve,
    pub bezier: [f32; 4],
    pub enabled: bool,
}

impl Default for PressureResponse {
    fn default() -> Self {
        Self {
            curve: PressureCurve::Linear,
            bezier: DEFAULT_BEZIER,
            enabled: true,
        }
    }
}

/// A gentle ease: close to linear with a slightly soft start.
pub const DEFAULT_BEZIER: [f32; 4] = [0.30, 0.20, 0.70, 0.80];

/// Evaluate the Bezier easing at `x` (0..=1) using bracketed Newton-Raphson (5 iterations).
pub fn bezier_ease(b: [f32; 4], x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.0 || x >= 1.0 {
        return x;
    }
    let (x1, y1, x2, y2) = (
        b[0].clamp(0.0, 1.0),
        b[1].clamp(0.0, 1.0),
        b[2].clamp(0.0, 1.0),
        b[3].clamp(0.0, 1.0),
    );
    let ax = 3.0 * x1 - 3.0 * x2 + 1.0;
    let bx = 3.0 * x2 - 6.0 * x1;
    let cx_c = 3.0 * x1;
    let mut t = x;
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..6 {
        let xt = ((ax * t + bx) * t + cx_c) * t;
        let err = xt - x;
        if err.abs() < 1e-5 {
            break;
        }
        if err < 0.0 {
            lo = t;
        } else {
            hi = t;
        }
        let dx = (3.0 * ax * t + 2.0 * bx) * t + cx_c;
        if dx.abs() > 1e-5 {
            let next = t - err / dx;
            t = if next > lo && next < hi {
                next
            } else {
                0.5 * (lo + hi)
            };
        } else {
            t = 0.5 * (lo + hi);
        }
    }
    let omt = 1.0 - t;
    (3.0 * omt * omt * t * y1 + 3.0 * omt * t * t * y2 + t * t * t).clamp(0.0, 1.0)
}

impl PressureResponse {
    /// Map normalised pressure (0..=1) through the curve. Disabled pressure is a constant 0.5 so
    /// strokes have a single width.
    pub fn apply(&self, raw: f32) -> f32 {
        if !self.enabled {
            return 0.5;
        }
        if !raw.is_finite() {
            return 0.0;
        }
        let p = raw.clamp(0.0, 1.0);
        let mapped = match self.curve {
            PressureCurve::Linear => p,
            PressureCurve::Soft => p.sqrt(),
            PressureCurve::Firm => p * p,
            PressureCurve::Exponential => p.powf(2.5),
            PressureCurve::Custom => bezier_ease(self.bezier, p),
        };
        if mapped.is_finite() {
            mapped.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The curve sampled at `n + 1` points for drawing a graph.
    pub fn sample(&self, n: usize) -> Vec<f32> {
        if n == 0 {
            return vec![self.apply(0.0)];
        }
        (0..=n).map(|i| self.apply(i as f32 / n as f32)).collect()
    }
}

// ---- Prediction --------------------------------------------------------------------------------

/// A timestamped position, used for prediction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    pub pos: [f32; 2],
    pub t_ms: f64,
}

/// Predict where the nib will be `ahead_ms` after the last sample.
///
/// Velocity comes from the last two segments (least squares over three points), acceleration is
/// damped, and the displacement is capped so a sudden stop or reversal never shoots ink far past
/// the pen. Fewer than two samples, or a stale track (> 50 ms gap), predicts nothing.
pub fn predict(history: &[Track], ahead_ms: f32) -> Option<[f32; 2]> {
    if ahead_ms <= 0.0 || history.len() < 2 {
        return None;
    }
    let n = history.len();
    let last = history[n - 1];
    let prev = history[n - 2];
    let dt = (last.t_ms - prev.t_ms) as f32;
    if dt <= 0.0 || dt > 50.0 {
        return None;
    }
    let v_last = if n >= 4 {
        let p_old = history[n - 4];
        let dt_win = (last.t_ms - p_old.t_ms) as f32;
        if dt_win > 0.0 && dt_win <= 100.0 {
            [
                (last.pos[0] - p_old.pos[0]) / dt_win,
                (last.pos[1] - p_old.pos[1]) / dt_win,
            ]
        } else {
            [
                (last.pos[0] - prev.pos[0]) / dt,
                (last.pos[1] - prev.pos[1]) / dt,
            ]
        }
    } else {
        [
            (last.pos[0] - prev.pos[0]) / dt,
            (last.pos[1] - prev.pos[1]) / dt,
        ]
    };
    let v = if n >= 3 {
        let p0 = history[n - 3];
        let dt0 = (prev.t_ms - p0.t_ms) as f32;
        if dt0 > 0.0 && dt0 <= 50.0 {
            let v_prev = [
                (prev.pos[0] - p0.pos[0]) / dt0,
                (prev.pos[1] - p0.pos[1]) / dt0,
            ];
            // Smooth the velocity, then add a damped share of the acceleration.
            let acc = [
                (v_last[0] - v_prev[0]) / ((dt + dt0) * 0.5),
                (v_last[1] - v_prev[1]) / ((dt + dt0) * 0.5),
            ];
            [
                v_last[0] + acc[0] * dt * 0.35,
                v_last[1] + acc[1] * dt * 0.35,
            ]
        } else {
            v_last
        }
    } else {
        v_last
    };
    let mut d = [v[0] * ahead_ms, v[1] * ahead_ms];
    // Never lead by more than 1.5 recorded segments of travel (direct sqrtss avoids hypot slow path).
    let (sdx, sdy) = (last.pos[0] - prev.pos[0], last.pos[1] - prev.pos[1]);
    let seg = (sdx * sdx + sdy * sdy).sqrt();
    let cap = (seg * 1.5).max(0.0);
    let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
    if len > cap && len > 0.0 {
        let k = cap / len;
        d = [d[0] * k, d[1] * k];
    }
    // A reversal (new velocity against the previous one) predicts nothing.
    if n >= 3 {
        let p0 = history[n - 3];
        let before = [prev.pos[0] - p0.pos[0], prev.pos[1] - p0.pos[1]];
        let now = [last.pos[0] - prev.pos[0], last.pos[1] - prev.pos[1]];
        if before[0] * now[0] + before[1] * now[1] < 0.0 {
            return None;
        }
    }
    Some([last.pos[0] + d[0], last.pos[1] + d[1]])
}

// ---- Barrel buttons ----------------------------------------------------------------------------

/// Which physical signal a logical side button reads. Pens differ: the lower button is almost
/// always `Barrel`, the upper is `EraserFlag` on many AES pens and a right/middle click on others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ButtonSource {
    Barrel,
    EraserFlag,
    SecondButton,
    ThirdButton,
}

impl ButtonSource {
    pub const ALL: [ButtonSource; 4] = [
        ButtonSource::Barrel,
        ButtonSource::EraserFlag,
        ButtonSource::SecondButton,
        ButtonSource::ThirdButton,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Barrel => "Barrel switch",
            Self::EraserFlag => "Eraser switch",
            Self::SecondButton => "Right-click",
            Self::ThirdButton => "Middle-click",
        }
    }

    pub fn pressed(self, p: &PenPhysical) -> bool {
        match self {
            Self::Barrel => p.barrel,
            Self::EraserFlag => p.eraser_flag,
            Self::SecondButton => p.second_button,
            Self::ThirdButton => p.third_button,
        }
    }
}

/// What a button (or the eraser end) can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PenAction {
    MomentaryStrokeEraser,
    MomentaryPointEraser,
    SmartLasso,
    PanHand,
    ToggleLastTool,
    CycleFavoriteColors,
    QuickToolRadial,
    LaserPointer,
    Undo,
    Disabled,
}

impl PenAction {
    pub const ALL: [PenAction; 10] = [
        PenAction::MomentaryStrokeEraser,
        PenAction::MomentaryPointEraser,
        PenAction::SmartLasso,
        PenAction::PanHand,
        PenAction::ToggleLastTool,
        PenAction::CycleFavoriteColors,
        PenAction::QuickToolRadial,
        PenAction::LaserPointer,
        PenAction::Undo,
        PenAction::Disabled,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::MomentaryStrokeEraser => "Momentary Stroke Eraser",
            Self::MomentaryPointEraser => "Momentary Point Eraser",
            Self::SmartLasso => "Smart Lasso",
            Self::PanHand => "Pan / Hand Tool",
            Self::ToggleLastTool => "Toggle Last Tool",
            Self::CycleFavoriteColors => "Cycle Favorite Colors",
            Self::QuickToolRadial => "Quick-Tool Radial Menu",
            Self::LaserPointer => "Laser Pointer",
            Self::Undo => "Undo",
            Self::Disabled => "Disabled",
        }
    }

    /// Momentary actions switch tool while held and restore the previous tool on release.
    pub fn is_momentary(self) -> bool {
        matches!(
            self,
            Self::MomentaryStrokeEraser
                | Self::MomentaryPointEraser
                | Self::SmartLasso
                | Self::PanHand
                | Self::LaserPointer
        )
    }
}

/// What one side button does for each gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonBinding {
    /// Press and hold (tip touching or hovering). Momentary actions run while the button is down.
    pub hold: PenAction,
    /// Short press and release.
    pub click: PenAction,
    /// Two short presses in quick succession.
    pub double: PenAction,
}

impl ButtonBinding {
    /// With only a hold action the button reacts the instant it is pressed.
    pub fn hold_only(&self) -> bool {
        self.click == PenAction::Disabled && self.double == PenAction::Disabled
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarrelConfig {
    pub sources: [ButtonSource; 2],
    pub buttons: [ButtonBinding; 2],
    /// What the eraser end of the pen does (`Disabled` leaves it to Windows).
    pub eraser_end: PenAction,
    /// Press must be released within this to count as a click.
    pub click_ms: f64,
    /// With both hold and click bound, hold starts after this long.
    pub hold_delay_ms: f64,
    /// Second press within this of the first is a double-click.
    pub double_ms: f64,
    /// Clicks only count while hovering, so a button pressed mid-stroke never fires one.
    pub click_requires_hover: bool,
}

impl Default for BarrelConfig {
    fn default() -> Self {
        Self {
            sources: [ButtonSource::Barrel, ButtonSource::EraserFlag],
            buttons: [
                // Lower barrel: momentary eraser.
                ButtonBinding {
                    hold: PenAction::MomentaryPointEraser,
                    click: PenAction::Disabled,
                    double: PenAction::Disabled,
                },
                // Upper barrel: also an eraser (whole stroke). Nothing is bound to a click, so a
                // press starts erasing at once and a stray tap can never switch tools.
                ButtonBinding {
                    hold: PenAction::MomentaryStrokeEraser,
                    click: PenAction::Disabled,
                    double: PenAction::Disabled,
                },
            ],
            eraser_end: PenAction::MomentaryStrokeEraser,
            click_ms: 250.0,
            hold_delay_ms: 220.0,
            double_ms: 320.0,
            click_requires_hover: true,
        }
    }
}

/// Something the app should do because of a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarrelEvent {
    /// A momentary action starts (button went down or the hold delay elapsed).
    Begin(PenAction),
    /// A momentary action ends (button released).
    End(PenAction),
    /// A one-shot action fires (click, double-click).
    Fire(PenAction),
}

#[derive(Debug, Clone, Copy, Default)]
struct BtnState {
    down: bool,
    down_at: f64,
    hover_at_press: bool,
    hold_active: bool,
    pending_click_at: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct BarrelTracker {
    pub cfg: BarrelConfig,
    st: [BtnState; 2],
    eraser_end_down: bool,
}

impl BarrelTracker {
    pub fn new(cfg: BarrelConfig) -> Self {
        Self {
            cfg,
            st: [BtnState::default(); 2],
            eraser_end_down: false,
        }
    }

    /// Feed the current physical state. `now_ms` must be non-decreasing.
    pub fn update(&mut self, now_ms: f64, p: &PenPhysical) -> Vec<BarrelEvent> {
        let mut out = Vec::new();
        for i in 0..2 {
            let binding = self.cfg.buttons[i];
            let pressed = p.in_range && self.cfg.sources[i].pressed(p);
            let s = &mut self.st[i];
            if pressed && !s.down {
                s.down = true;
                s.down_at = now_ms;
                s.hover_at_press = !p.in_contact;
                s.hold_active = false;
                if binding.hold != PenAction::Disabled && binding.hold_only() {
                    s.hold_active = true;
                    out.push(BarrelEvent::Begin(binding.hold));
                }
            } else if !pressed && s.down {
                s.down = false;
                if s.hold_active {
                    s.hold_active = false;
                    out.push(BarrelEvent::End(binding.hold));
                } else if now_ms - s.down_at <= self.cfg.click_ms
                    && (s.hover_at_press || !self.cfg.click_requires_hover)
                {
                    if binding.double != PenAction::Disabled {
                        match s.pending_click_at.take() {
                            Some(t) if now_ms - t <= self.cfg.double_ms => {
                                out.push(BarrelEvent::Fire(binding.double))
                            }
                            _ => s.pending_click_at = Some(now_ms),
                        }
                    } else if binding.click != PenAction::Disabled {
                        out.push(BarrelEvent::Fire(binding.click));
                    }
                }
            }
        }
        // Eraser end (inverted pen).
        let inv = p.in_range && p.inverted;
        if self.cfg.eraser_end != PenAction::Disabled {
            if inv && !self.eraser_end_down {
                out.push(BarrelEvent::Begin(self.cfg.eraser_end));
            } else if !inv && self.eraser_end_down {
                out.push(BarrelEvent::End(self.cfg.eraser_end));
            }
        }
        self.eraser_end_down = inv;
        out.extend(self.tick(now_ms));
        out
    }

    /// Resolve timers: a hold that has outlasted its delay, a single click whose double-click
    /// window has closed. Call this every frame even without pen packets.
    pub fn tick(&mut self, now_ms: f64) -> Vec<BarrelEvent> {
        let mut out = Vec::new();
        for i in 0..2 {
            let binding = self.cfg.buttons[i];
            let s = &mut self.st[i];
            if s.down
                && !s.hold_active
                && binding.hold != PenAction::Disabled
                && now_ms - s.down_at >= self.cfg.hold_delay_ms
            {
                s.hold_active = true;
                out.push(BarrelEvent::Begin(binding.hold));
            }
            if let Some(t) = s.pending_click_at
                && now_ms - t > self.cfg.double_ms
            {
                s.pending_click_at = None;
                if binding.click != PenAction::Disabled {
                    out.push(BarrelEvent::Fire(binding.click));
                }
            }
        }
        out
    }

    /// Pen left detection range: end anything held.
    pub fn release_all(&mut self) -> Vec<BarrelEvent> {
        let mut out = Vec::new();
        for i in 0..2 {
            let hold = self.cfg.buttons[i].hold;
            let s = &mut self.st[i];
            if s.hold_active {
                out.push(BarrelEvent::End(hold));
            }
            *s = BtnState::default();
        }
        if self.eraser_end_down && self.cfg.eraser_end != PenAction::Disabled {
            out.push(BarrelEvent::End(self.cfg.eraser_end));
        }
        self.eraser_end_down = false;
        out
    }

    /// Whether button `i` is currently down (for the calibration lamps).
    pub fn is_down(&self, i: usize) -> bool {
        self.st.get(i).is_some_and(|s| s.down)
    }
}

// ---- Palm rejection ----------------------------------------------------------------------------

/// A touch contact larger than this is a palm or a fist, never a fingertip (millimetres).
pub const PALM_MIN_DIAMETER_MM: f32 = 16.0;

pub fn is_palm_contact(width_mm: f32, height_mm: f32) -> bool {
    width_mm.max(height_mm) >= PALM_MIN_DIAMETER_MM
}

/// How strictly touch is suppressed around the pen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PalmMode {
    /// Touch works normally.
    Off,
    /// Touch is ignored while the pen touches the glass.
    Contact,
    /// Touch is ignored while the pen is hovering or touching, except a two-finger gesture.
    Strict,
}

/// Window within which two fingers landing count as one pinch/pan gesture.
pub const PINCH_WINDOW_S: f64 = 0.20;

const PT_PER_MM: f32 = 96.0 / 25.4;
pub const PINCH_FINGERTIP_MAX_MM: f32 = 14.0;
pub const PALM_SWELL_NEAR_PEN_MM: f32 = 12.0;

/// Directional tilt-aware palm exclusion cone behind the stylus barrel toward the resting wrist.
pub fn in_palm_cone(
    touch_pos: Pos2,
    pen_pos: Pos2,
    tilt_deg: [f32; 2],
    hand: super::pen_types::WritingHand,
    sensitivity: u8,
    near_radius_mm: f32,
) -> bool {
    let dx_mm = (touch_pos.x - pen_pos.x) / PT_PER_MM;
    let dy_mm = (touch_pos.y - pen_pos.y) / PT_PER_MM;
    let dist_mm = dx_mm.hypot(dy_mm);
    if dist_mm <= near_radius_mm.max(8.0) {
        return true;
    }
    let tilt_mag = tilt_deg[0].hypot(tilt_deg[1]);
    let (ux, uy) = if tilt_mag >= 6.0 {
        let tx = tilt_deg[0] / tilt_mag;
        let ty = tilt_deg[1] / tilt_mag;
        let def = hand.default_palm_dir();
        let bx = tx * 0.75 + def[0] * 0.25;
        let by = ty * 0.75 + def[1] * 0.25;
        let bl = bx.hypot(by).max(1e-4);
        (bx / bl, by / bl)
    } else {
        let def = hand.default_palm_dir();
        (def[0], def[1])
    };
    let along = dx_mm * ux + dy_mm * uy;
    let perp = -dx_mm * uy + dy_mm * ux;
    let scale = match sensitivity {
        0 => 0.78,
        2 => 1.25,
        _ => 1.0,
    };
    let cone_len_mm = 135.0 * scale;
    let half_w_mm = 52.0 * scale;
    let cx = cone_len_mm * 0.55;
    let rx = cone_len_mm * 0.58;
    if along < -12.0 || along > cone_len_mm + 16.0 {
        return false;
    }
    let nx = (along - cx) / rx;
    let ny = perp / half_w_mm;
    nx * nx + ny * ny <= 1.0
}

/// Validate whether two simultaneous contacts beside a hovering pen are a genuine two-finger pinch.
#[allow(clippy::too_many_arguments)]
pub fn is_valid_pinch_pair(
    pos_a: Pos2,
    pos_b: Pos2,
    info_a: Option<super::pen_types::TouchContactInfo>,
    info_b: Option<super::pen_types::TouchContactInfo>,
    pen_pos: Option<Pos2>,
    tilt_deg: [f32; 2],
    hand: super::pen_types::WritingHand,
    sensitivity: u8,
    near_radius_mm: f32,
) -> bool {
    for info in [info_a, info_b].into_iter().flatten() {
        if !info.confident
            || info.canceled
            || info.width_mm.max(info.height_mm) >= PINCH_FINGERTIP_MAX_MM
        {
            return false;
        }
    }
    let sep_mm = pos_a.distance(pos_b) / PT_PER_MM;
    if !(14.0..=230.0).contains(&sep_mm) {
        return false;
    }
    if let Some(pp) = pen_pos
        && (in_palm_cone(pos_a, pp, tilt_deg, hand, sensitivity, near_radius_mm)
            || in_palm_cone(pos_b, pp, tilt_deg, hand, sensitivity, near_radius_mm))
    {
        return false;
    }
    true
}

pub fn is_palm_telemetry(info: super::pen_types::TouchContactInfo, pen_near: bool) -> bool {
    if !info.confident || info.canceled {
        return true;
    }
    let max_d = info.width_mm.max(info.height_mm);
    let thresh = if pen_near {
        PALM_SWELL_NEAR_PEN_MM
    } else {
        PALM_MIN_DIAMETER_MM
    };
    max_d >= thresh
}

/// Decide whether a newly landed finger should be ignored.
///
/// `other_fingers_recent` is the number of other fingers that landed within
/// [`PINCH_WINDOW_S`] and are still down.
pub fn reject_new_finger(
    mode: PalmMode,
    pen_in_range: bool,
    pen_in_contact: bool,
    contact_mm: Option<(f32, f32)>,
    other_fingers_recent: usize,
) -> bool {
    if contact_mm.is_some_and(|(w, h)| is_palm_contact(w, h)) && mode != PalmMode::Off {
        return true;
    }
    match mode {
        PalmMode::Off => false,
        PalmMode::Contact => pen_in_contact,
        PalmMode::Strict => {
            if pen_in_contact {
                true
            } else if pen_in_range {
                // A pinch needs two fingertips together; one finger beside a hovering pen is a hand.
                other_fingers_recent == 0
            } else {
                false
            }
        }
    }
}

// ---- Bridge to the touch tracker ---------------------------------------------------------------

/// True for an egui event that duplicates what the native pen stream already delivers: touches
/// from a known pen pointer, and mouse events while the pen is near (the pen can double as one).
pub fn is_pen_duplicate(
    e: &egui::Event,
    pen_ids: &std::collections::HashSet<u64>,
    pen_active: bool,
) -> bool {
    match e {
        egui::Event::Touch { id, .. } => pen_ids.contains(&id.0),
        egui::Event::PointerMoved(_)
        | egui::Event::PointerButton { .. }
        | egui::Event::PointerGone => pen_active,
        _ => false,
    }
}

/// Turn native pen points into touch events for the tracker. Hover points make no event (they
/// are returned separately as `hover_t`). Each event carries tilt and the hardware time, and its
/// `force` is the raw 0..=1 pressure: the response curve is applied once, downstream.
pub fn points_to_events(
    points: &[PenPoint],
) -> (Vec<(egui::Event, super::input::EventMeta)>, Option<f64>) {
    let mut out = Vec::with_capacity(points.len());
    let mut hover_t = None;
    for p in points {
        let phase = match p.phase {
            PenPhase::Down => egui::TouchPhase::Start,
            PenPhase::Move => egui::TouchPhase::Move,
            PenPhase::Up => egui::TouchPhase::End,
            PenPhase::Hover => {
                hover_t = Some(p.t);
                continue;
            }
        };
        out.push((
            egui::Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(p.id as u64),
                phase,
                pos: p.pos,
                force: Some(p.pressure_raw),
            },
            super::input::EventMeta {
                tilt: Some(p.tilt_deg),
                twist: Some(p.rotation_deg),
                t: Some(p.t),
            },
        ));
    }
    (out, hover_t)
}

// ---- Session -----------------------------------------------------------------------------------

/// Phase of a pen point handed to the ink pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PenPhase {
    Hover,
    Down,
    Move,
    Up,
}

/// One pen point in egui logical coordinates, ready for the stroke pipeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenPoint {
    pub id: u32,
    pub pos: Pos2,
    /// Pressure after the user's response curve, 0..=1.
    pub pressure: f32,
    /// Raw normalised pressure before the curve.
    pub pressure_raw: f32,
    pub tilt_deg: [f32; 2],
    /// Barrel rotation in degrees, 0..360.
    pub rotation_deg: f32,
    /// Seconds, on the egui clock.
    pub t: f64,
    pub phase: PenPhase,
}

/// Live numbers for the calibration panel.
#[derive(Debug, Clone, Default)]
pub struct Telemetry {
    pub pressure_raw: u32,
    pub pressure_max: u32,
    /// Largest raw pressure seen this session; `pressure_levels(max_seen)` is how many distinct
    /// levels the pen has demonstrated.
    pub max_seen: u32,
    pub tilt_deg: [f32; 2],
    pub rotation_deg: f32,
    pub physical: PenPhysical,
    pub packets_total: u64,
    /// Packets that arrived in the latest frame (more than one means coalescing at work).
    pub last_batch: usize,
    recent_ms: VecDeque<f64>,
}

impl Telemetry {
    /// Reports per second, from the hardware timestamps of the last second of packets.
    pub fn report_rate_hz(&self) -> f32 {
        let (Some(first), Some(last)) = (self.recent_ms.front(), self.recent_ms.back()) else {
            return 0.0;
        };
        let span = last - first;
        if self.recent_ms.len() < 3 || span <= 0.0 {
            return 0.0;
        }
        ((self.recent_ms.len() - 1) as f64 / span * 1000.0) as f32
    }

    fn record(&mut self, p: &PenPacket) {
        self.pressure_raw = p.pressure_raw;
        self.pressure_max = p.pressure_max;
        self.max_seen = self.max_seen.max(p.pressure_raw);
        self.tilt_deg = p.tilt_deg;
        self.rotation_deg = p.rotation_deg;
        self.physical = p.physical;
        self.packets_total += 1;
        self.recent_ms.push_back(p.time_ms);
        while self
            .recent_ms
            .front()
            .is_some_and(|t| p.time_ms - t > 1000.0)
        {
            self.recent_ms.pop_front();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PenConfig {
    pub barrel: BarrelConfig,
    pub palm: PalmMode,
    /// Milliseconds the ink leads the pen by. 0 turns prediction off.
    pub predict_ms: f32,
}

impl Default for PenConfig {
    fn default() -> Self {
        Self {
            barrel: BarrelConfig::default(),
            palm: PalmMode::Strict,
            predict_ms: 8.0,
        }
    }
}

/// How long after the last packet the pen is still considered present.
const PRESENCE_TIMEOUT_S: f64 = 0.35;

/// Running pen state. Owned by the app; fed once per frame with the packets drained from the
/// native layer.
#[derive(Debug)]
pub struct PenSession {
    pub cfg: PenConfig,
    pub barrel: BarrelTracker,
    pub response: PressureResponse,
    pub telemetry: Telemetry,
    pub in_range: bool,
    pub in_contact: bool,
    /// Latest hover/contact position, logical points.
    pub pos: Option<Pos2>,
    last_packet_s: f64,
    /// hardware ms minus egui ms, from the newest packet: puts egui-clock timers on the hardware clock.
    hw_offset_ms: f64,
    track: VecDeque<Track>,
    /// Whether the native stream has delivered anything recently (so egui's own pen events are
    /// redundant and are dropped).
    pub native_seen: bool,
    /// Pointer ids that have come from the native pen (egui's copies of these are dropped).
    pub native_pen_ids: std::collections::HashSet<u64>,
}

impl PenSession {
    pub fn new(cfg: PenConfig, response: PressureResponse) -> Self {
        Self {
            barrel: BarrelTracker::new(cfg.barrel),
            cfg,
            response,
            telemetry: Telemetry::default(),
            in_range: false,
            in_contact: false,
            pos: None,
            last_packet_s: f64::NEG_INFINITY,
            hw_offset_ms: 0.0,
            track: VecDeque::new(),
            native_seen: false,
            native_pen_ids: Default::default(),
        }
    }

    pub fn set_config(&mut self, cfg: PenConfig) {
        self.cfg = cfg;
        self.barrel.cfg = cfg.barrel;
    }

    /// Process one frame of packets. `now_s` is the egui clock, `ppp` the points-to-pixels ratio.
    /// Returns ink points (coalesced, in order) and button events.
    pub fn ingest(
        &mut self,
        packets: &[PenPacket],
        now_s: f64,
        ppp: f32,
    ) -> (Vec<PenPoint>, Vec<BarrelEvent>) {
        let mut points = Vec::with_capacity(packets.len() + 1);
        let mut events = Vec::new();
        self.telemetry.last_batch = packets.len();
        let newest_ms = packets.last().map(|p| p.time_ms).unwrap_or(0.0);
        for p in packets {
            self.native_seen = true;
            self.last_packet_s = now_s;
            self.hw_offset_ms = newest_ms - now_s * 1000.0;
            self.telemetry.record(p);
            let was_contact = self.in_contact;
            self.in_range = p.physical.in_range;
            self.in_contact = p.physical.in_contact && p.physical.in_range;
            let pos = Pos2::new(p.pos_px[0] / ppp, p.pos_px[1] / ppp);
            self.pos = Some(pos);
            let raw = pressure_norm(p.pressure_raw, p.pressure_max);
            let phase = match (was_contact, self.in_contact) {
                (false, true) => PenPhase::Down,
                (true, true) => PenPhase::Move,
                (true, false) => PenPhase::Up,
                (false, false) => PenPhase::Hover,
            };
            // Hardware time to the egui clock: samples are placed relative to the newest one.
            let t = now_s - (newest_ms - p.time_ms).max(0.0) / 1000.0;
            points.push(PenPoint {
                id: p.pointer_id,
                pos,
                pressure: self.response.apply(raw),
                pressure_raw: raw,
                tilt_deg: p.tilt_deg,
                rotation_deg: p.rotation_deg,
                t,
                phase,
            });
            self.track.push_back(Track {
                pos: [pos.x, pos.y],
                t_ms: p.time_ms,
            });
            while self.track.len() > 4 {
                self.track.pop_front();
            }
            if !self.in_range {
                events.extend(self.barrel.release_all());
                self.track.clear();
            } else {
                events.extend(self.barrel.update(p.time_ms, &p.physical));
            }
        }
        // Timers need a clock even with no packets: use the egui clock.
        events.extend(self.barrel.tick(now_s * 1000.0 + self.hw_offset_ms));
        // The pen has gone quiet: treat it as out of range.
        if self.in_range && now_s - self.last_packet_s > PRESENCE_TIMEOUT_S {
            self.in_range = false;
            self.in_contact = false;
            events.extend(self.barrel.release_all());
            self.track.clear();
        }
        if now_s - self.last_packet_s > 2.0 {
            self.native_seen = false;
        }
        (points, events)
    }

    /// The predicted next position in logical points, if prediction is on and the track is live.
    pub fn predicted(&self) -> Option<Pos2> {
        let mut hist = [Track {
            pos: [0.0, 0.0],
            t_ms: 0.0,
        }; 4];
        let mut len = 0usize;
        for &sample in self.track.iter().take(4) {
            hist[len] = sample;
            len += 1;
        }
        predict(&hist[..len], self.cfg.predict_ms).map(|p| Pos2::new(p[0], p[1]))
    }

    #[cfg(test)]
    /// Should touch be ignored right now, given the current palm mode.
    pub fn suppress_touch(&self) -> bool {
        match self.cfg.palm {
            PalmMode::Off => false,
            PalmMode::Contact => self.in_contact,
            PalmMode::Strict => self.in_range || self.in_contact,
        }
    }
}

#[cfg(test)]
mod tests;
