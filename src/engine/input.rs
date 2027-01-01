//! Raw pointer / touch / stylus input tracking.
//!
//! egui's built-in `Response::dragged()` waits for a drag threshold, collapses every pointer
//! move in a frame into one position, and cannot tell a finger from a pen. For an ink app that
//! means a late stroke start, missing samples, no pressure and fingers drawing while pinching.
//!
//! `InputTracker` instead consumes the raw `egui::Event` stream once per frame and produces:
//!   * a `GestureFrame` for the (single) contact that should draw / erase / select, containing
//!     *every* sample received this frame (high-rate stylus data) with pressure,
//!   * a `pan` delta for one-finger scrolling (with momentum after release),
//!   * cancellation when a second finger lands (pinch / zoom) or a palm touches while the
//!     stylus is down — so zooming with fingers can never leave stray ink.

use rustc_hash::FxHashMap as HashMap;

use egui::{Event, Pos2, TouchPhase, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    Mouse,
    Finger,
    Pen,
}

#[derive(Debug, Clone, Copy)]
pub struct InputPoint {
    pub pos: Pos2,
    pub tilt: [f32; 2],
    /// Barrel rotation in degrees; 0 = unknown or none.
    pub twist: f32,
    /// Normalised stylus pressure 0..1 when the device reports it.
    pub pressure: Option<f32>,
    /// Seconds (egui time), spread across the frame for per-sample timing.
    pub t: f64,
}

#[derive(Debug, Clone)]
pub struct GestureFrame {
    pub kind: PointerKind,
    /// True on the first frame this gesture produces output.
    pub started: bool,
    pub start_pos: Pos2,
    pub points: Vec<InputPoint>,
    pub ended: bool,
    /// Gesture was aborted (second finger, palm, OS cancel): discard, do not commit.
    pub cancelled: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Pinch {
    pub center: Pos2,
    pub zoom: f32,
    pub translation: Vec2,
}

#[derive(Debug, Default, Clone)]
pub struct FrameOutput {
    pub gesture: Option<GestureFrame>,
    /// One-finger pan delta (screen px) incl. momentum.
    pub pan: Vec2,
    /// Two-or-more-finger pinch / pan from the *accepted* fingers only (palms and fingers that
    /// land while the pen is down are excluded, unlike egui's own multi-touch).
    pub pinch: Option<Pinch>,
    /// Number of fingers in a quick tap (2 = undo, 3 = redo), 0 if none this frame.
    pub tap_fingers: u8,
    /// A pan is being driven by a finger or momentum (keep repainting).
    pub animating: bool,
    pub finger_gesture_started: bool,
    pub palm_rollback_viewport: bool,
}

pub const PALM_FIRST_ROLLBACK_S: f64 = 0.25;
const PALM_FIRST_MAX_TRAVEL_PX: f32 = 85.0;

#[derive(Debug, Clone, Copy)]
pub struct InputConfig {
    pub finger_draws: bool,
    pub palm_window_s: f64,
    pub finger_pans: bool,
    pub pan_hysteresis_px: f32,
    pub palm: super::pen::PalmMode,
    pub pen_in_range: bool,
    pub pen_in_contact: bool,
    pub contact_mm: fn(u64) -> Option<(f32, f32)>,
    pub contact_info: fn(u64) -> Option<super::pen_types::TouchContactInfo>,
    pub pen_pos: Option<Pos2>,
    pub pen_tilt_deg: [f32; 2],
    pub writing_hand: super::pen_types::WritingHand,
    pub palm_sensitivity: u8,
    pub palm_radius_mm: f32,
}

impl InputConfig {
    #[cfg(test)]
    pub fn basic(
        finger_draws: bool,
        palm_window_s: f64,
        finger_pans: bool,
        pan_hysteresis_px: f32,
    ) -> Self {
        Self {
            finger_draws,
            palm_window_s,
            finger_pans,
            pan_hysteresis_px,
            palm: super::pen::PalmMode::Contact,
            pen_in_range: false,
            pen_in_contact: false,
            contact_mm: |_| None,
            contact_info: |_| None,
            pen_pos: None,
            pen_tilt_deg: [0.0; 2],
            writing_hand: super::pen_types::WritingHand::Right,
            palm_sensitivity: 1,
            palm_radius_mm: 20.0,
        }
    }
}

/// Extra information carried by a synthetic event: the pen's tilt, rotation and hardware time.
#[derive(Debug, Clone, Copy, Default)]
pub struct EventMeta {
    pub tilt: Option<[f32; 2]>,
    pub twist: Option<f32>,
    /// Seconds on the egui clock.
    pub t: Option<f64>,
}

/// Stylus pressure response curves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum PressureCurve {
    #[default]
    Linear,
    Soft,
    Firm,
    Exponential,
    /// User-drawn cubic Bezier (see `engine::pen::bezier_ease`).
    Custom,
}

/// Map raw 0..1 stylus force through the chosen curve. Disabled -> neutral constant width.
pub fn map_pressure(raw: f32, curve: PressureCurve, enabled: bool) -> f32 {
    map_pressure_with(raw, curve, enabled, super::pen::DEFAULT_BEZIER)
}

/// As [`map_pressure`], with the control points used by [`PressureCurve::Custom`].
pub fn map_pressure_with(raw: f32, curve: PressureCurve, enabled: bool, bezier: [f32; 4]) -> f32 {
    if !enabled {
        return 0.5;
    }
    // A 2% floor keeps the faintest touch visible.
    let p = raw.clamp(0.02, 1.0);
    super::pen::PressureResponse {
        curve,
        bezier,
        enabled: true,
    }
    .apply(p)
}

/// Fingers must be down this long before an ink stroke begins (so a pinch never inks).
const FINGER_COMMIT_DELAY_S: f64 = 0.07;

#[derive(Debug, Clone)]
struct Active {
    kind: PointerKind,
    id: Option<u64>,
    start_pos: Pos2,
    start_t: f64,
    /// Finger stroke waiting out the commit delay.
    pending: bool,
    /// Finger contact that only pans.
    pan_only: bool,
    emitted_start: bool,
    last_pos: Pos2,
    buffered: Vec<InputPoint>,
    travel: f32,
    pan_started: bool,
    pending_pan: Vec2,
}

#[derive(Debug, Clone)]
struct TapTrack {
    start_t: f64,
    max_fingers: u8,
    down: u8,
    origin: HashMap<u64, Pos2>,
    moved: bool,
}

#[derive(Debug, Default)]
pub struct InputTracker {
    touches: HashMap<u64, PointerKind>,
    ignored: Vec<u64>,
    active: Option<Active>,
    mouse_down: bool,
    multi: bool,
    pub pen_seen: bool,
    mouse_seen: bool,
    finger_pos: HashMap<u64, Pos2>,
    pinch_prev: Option<(Pos2, f32, usize)>,
    fling: Vec2,
    pan_velocity_sample: Vec2,
    /// Recent (time, delta) pan samples for a release velocity that reflects the last ~100 ms.
    pan_hist: Vec<(f64, Vec2)>,
    last_start: Pos2,
    last_pen_t: f64,
    tap: Option<TapTrack>,
    last_kind: Option<PointerKind>,
    /// When each finger landed, for recognising a two-finger gesture next to a hovering pen.
    finger_start: HashMap<u64, f64>,
    provisional: Vec<u64>,
    recent_finger_nav: Option<(f64, f32)>,
    pending_palm_rollback: bool,
}

/// A frame carries one stroke. If a slow frame holds the end of one and the start of the next, this
/// is where the rest begins, which has to wait for the next frame.
pub fn second_stroke(events: &[Event]) -> Option<usize> {
    let lifts = |e: &Event| {
        matches!(
            e,
            Event::Touch {
                phase: TouchPhase::End | TouchPhase::Cancel,
                ..
            } | Event::PointerButton {
                button: egui::PointerButton::Primary,
                pressed: false,
                ..
            }
        )
    };
    let lands = |e: &Event| {
        matches!(
            e,
            Event::Touch {
                phase: TouchPhase::Start,
                ..
            } | Event::PointerButton {
                button: egui::PointerButton::Primary,
                pressed: true,
                ..
            }
        )
    };
    let lift = events.iter().position(lifts)?;
    Some(lift + 1 + events[lift + 1..].iter().position(lands)?)
}

/// When event `index` of `count` happened, if a frame of `dt` seconds ends at `time`.
pub fn event_time(time: f64, dt: f32, index: usize, count: usize) -> f64 {
    let dt = f64::from(dt.clamp(0.001, 0.1));
    time - dt * (1.0 - (index as f64 + 1.0) / count.max(1) as f64)
}

impl InputTracker {
    pub fn is_multi_touch(&self) -> bool {
        self.multi
    }

    pub fn finger_down(&self) -> bool {
        self.touches.values().any(|k| *k == PointerKind::Finger)
    }

    pub fn note_pen_presence(&mut self, t: f64) {
        self.pen_seen = true;
        self.last_pen_t = t;
        if let Some((start_t, travel)) = self.recent_finger_nav
            && t - start_t <= PALM_FIRST_ROLLBACK_S
            && travel <= PALM_FIRST_MAX_TRAVEL_PX
        {
            self.pending_palm_rollback = true;
            self.recent_finger_nav = None;
            self.fling = Vec2::ZERO;
            self.pan_hist.clear();
            self.tap = None;
            if let Some(a) = &self.active
                && a.kind == PointerKind::Finger
                && a.pan_only
            {
                if let Some(fid) = a.id
                    && !self.ignored.contains(&fid)
                {
                    self.ignored.push(fid);
                }
                self.active = None;
            }
        }
    }

    #[cfg(test)]
    pub fn process(
        &mut self,
        events: &[Event],
        time: f64,
        dt: f32,
        cfg: InputConfig,
        hit_ok: &dyn Fn(Pos2) -> bool,
    ) -> FrameOutput {
        self.process_with_meta(events, &[], time, dt, cfg, hit_ok)
    }

    /// As [`process`](Self::process), with per-event metadata (indexed like `events`).
    pub fn process_with_meta(
        &mut self,
        events: &[Event],
        meta: &[EventMeta],
        time: f64,
        dt: f32,
        cfg: InputConfig,
        hit_ok: &dyn Fn(Pos2) -> bool,
    ) -> FrameOutput {
        let mut out = FrameOutput::default();
        let mut pts: Vec<InputPoint> = Vec::new();
        let mut started = false;
        let mut ended = false;
        let mut cancelled = false;
        let mut start_kind = PointerKind::Mouse;
        let mut start_pos = Pos2::ZERO;
        let mut pan = Vec2::ZERO;
        if self.pending_palm_rollback {
            out.palm_rollback_viewport = true;
            self.pending_palm_rollback = false;
        }

        let frame_has_touch = events.iter().any(|e| matches!(e, Event::Touch { .. }));
        // Spread timestamps over the frame so velocity-based width stays meaningful.
        let ts = |idx: usize| event_time(time, dt, idx, events.len());
        let dt = dt.clamp(0.001, 0.1) as f64;

        for (idx, ev) in events.iter().enumerate() {
            let m = meta.get(idx).copied().unwrap_or_default();
            let t = m.t.unwrap_or_else(|| ts(idx));
            match ev {
                Event::Touch {
                    id,
                    phase,
                    pos,
                    force,
                    ..
                } => {
                    let id = id.0;
                    match phase {
                        TouchPhase::Start => {
                            let kind = if is_stylus(id, *force) {
                                self.pen_seen = true;
                                PointerKind::Pen
                            } else {
                                PointerKind::Finger
                            };
                            self.touches.insert(id, kind);
                            if kind == PointerKind::Finger {
                                self.finger_pos.insert(id, *pos);
                                let info = (cfg.contact_info)(id);
                                let c_mm = info
                                    .map(|c| (c.width_mm, c.height_mm))
                                    .or_else(|| (cfg.contact_mm)(id));
                                let pen_near = cfg.pen_in_range
                                    || cfg.pen_in_contact
                                    || (cfg.palm_window_s > 0.0
                                        && self.pen_seen
                                        && t - self.last_pen_t < cfg.palm_window_s);

                                if cfg.palm != super::pen::PalmMode::Off
                                    && info.is_some_and(|ci| {
                                        super::pen::is_palm_telemetry(ci, pen_near)
                                    })
                                {
                                    self.ignored.push(id);
                                    continue;
                                }
                                if cfg.palm != super::pen::PalmMode::Off
                                    && (cfg.pen_in_range || cfg.pen_in_contact)
                                    && let Some(pp) = cfg.pen_pos
                                    && super::pen::in_palm_cone(
                                        *pos,
                                        pp,
                                        cfg.pen_tilt_deg,
                                        cfg.writing_hand,
                                        cfg.palm_sensitivity,
                                        cfg.palm_radius_mm,
                                    )
                                {
                                    self.ignored.push(id);
                                    continue;
                                }

                                let recent: smallvec::SmallVec<[u64; 8]> = self
                                    .finger_start
                                    .iter()
                                    .filter(|(k, t0)| {
                                        **k != id
                                            && self.touches.get(*k) == Some(&PointerKind::Finger)
                                            && t - **t0 <= super::pen::PINCH_WINDOW_S
                                    })
                                    .map(|(k, _)| *k)
                                    .collect();
                                self.finger_start.insert(id, t);

                                let valid_pinch_partner = recent.iter().copied().find(|&other| {
                                    self.finger_pos.get(&other).is_some_and(|&op| {
                                        super::pen::is_valid_pinch_pair(
                                            *pos,
                                            op,
                                            info,
                                            (cfg.contact_info)(other),
                                            cfg.pen_pos,
                                            cfg.pen_tilt_deg,
                                            cfg.writing_hand,
                                            cfg.palm_sensitivity,
                                            cfg.palm_radius_mm,
                                        )
                                    })
                                });
                                let valid_recent_count = usize::from(valid_pinch_partner.is_some());

                                if super::pen::reject_new_finger(
                                    cfg.palm,
                                    cfg.pen_in_range,
                                    cfg.pen_in_contact,
                                    c_mm,
                                    valid_recent_count,
                                ) {
                                    if cfg.pen_in_range && !cfg.pen_in_contact {
                                        self.provisional.push(id);
                                    }
                                    self.ignored.push(id);
                                    continue;
                                }
                                if let Some(other) = valid_pinch_partner
                                    && self.provisional.contains(&other)
                                {
                                    self.provisional.retain(|p| *p != other);
                                    self.ignored.retain(|p| *p != other);
                                }
                            }
                            if kind == PointerKind::Pen {
                                self.last_pen_t = t;
                            } else if cfg.palm_window_s > 0.0
                                && (self.pen_seen || self.mouse_seen)
                                && t - self.last_pen_t < cfg.palm_window_s
                            {
                                // Hand landing right after the stylus lifted (or while a pen that
                                // reports as a mouse is hovering): palm, not a finger.
                                self.ignored.push(id);
                                continue;
                            } else if self.active.as_ref().is_some_and(|a| {
                                matches!(a.kind, PointerKind::Pen | PointerKind::Mouse)
                            }) {
                                // Anything touching while the stylus is writing is a resting hand.
                                self.ignored.push(id);
                                continue;
                            }
                            if kind == PointerKind::Finger {
                                let tr = self.tap.get_or_insert_with(|| TapTrack {
                                    start_t: t,
                                    max_fingers: 0,
                                    down: 0,
                                    origin: HashMap::default(),
                                    moved: false,
                                });
                                tr.down += 1;
                                tr.max_fingers = tr.max_fingers.max(tr.down);
                                tr.origin.insert(id, *pos);
                            }

                            let pen_down = self.touches.values().any(|k| *k == PointerKind::Pen);
                            if kind == PointerKind::Finger && pen_down {
                                // Palm resting while writing.
                                self.ignored.push(id);
                                continue;
                            }
                            if kind == PointerKind::Pen {
                                if let Some((start_t, travel)) = self.recent_finger_nav
                                    && t - start_t <= PALM_FIRST_ROLLBACK_S
                                    && travel <= PALM_FIRST_MAX_TRAVEL_PX
                                {
                                    out.palm_rollback_viewport = true;
                                    self.recent_finger_nav = None;
                                }
                                self.fling = Vec2::ZERO;
                                self.pan_hist.clear();
                                self.tap = None;
                                self.ignored.extend(
                                    self.touches
                                        .iter()
                                        .filter(|(k, v)| **k != id && **v == PointerKind::Finger)
                                        .map(|(&k, _)| k),
                                );
                                if let Some(a) = &self.active
                                    && a.kind == PointerKind::Finger
                                {
                                    if a.emitted_start {
                                        cancelled = true;
                                        ended = true;
                                    }
                                    self.active = None;
                                }
                            }

                            let live_fingers = self
                                .touches
                                .iter()
                                .filter(|(k, v)| {
                                    **v == PointerKind::Finger && !self.ignored.contains(k)
                                })
                                .count();
                            if kind == PointerKind::Finger && live_fingers >= 4 {
                                // A whole hand on the glass: ignore every contact.
                                for &k in self.touches.keys() {
                                    if !self.ignored.contains(&k) {
                                        self.ignored.push(k);
                                    }
                                }
                                if let Some(a) = self.active.take()
                                    && a.emitted_start
                                {
                                    cancelled = true;
                                    ended = true;
                                }
                                self.multi = true;
                                continue;
                            }
                            if kind == PointerKind::Finger && live_fingers >= 2 {
                                self.multi = true;
                                if self.recent_finger_nav.is_none() {
                                    self.recent_finger_nav = Some((t, 0.0));
                                    out.finger_gesture_started = true;
                                }
                                if let Some(a) = self.active.take()
                                    && a.emitted_start
                                {
                                    cancelled = true;
                                    ended = true;
                                }
                                continue;
                            }
                            if self.multi || self.active.is_some() || !hit_ok(*pos) {
                                continue;
                            }
                            self.fling = Vec2::ZERO;
                            let pan_only = kind == PointerKind::Finger && !cfg.finger_draws;
                            if pan_only && cfg.finger_pans {
                                self.recent_finger_nav = Some((t, 0.0));
                                out.finger_gesture_started = true;
                            }
                            self.active = Some(Active {
                                kind,
                                id: Some(id),
                                start_pos: *pos,
                                start_t: t,
                                pending: kind == PointerKind::Finger && !pan_only,
                                pan_only,
                                emitted_start: false,
                                last_pos: *pos,
                                buffered: Vec::new(),
                                travel: 0.0,
                                pan_started: false,
                                pending_pan: Vec2::ZERO,
                            });
                            let pt = InputPoint {
                                pos: *pos,
                                pressure: force.map(norm_force),
                                tilt: m.tilt.unwrap_or_else(|| pen_tilt(id)),
                                twist: m.twist.unwrap_or_else(|| pen_twist(id)),
                                t,
                            };
                            if kind == PointerKind::Pen {
                                started = true;
                                start_kind = kind;
                                start_pos = *pos;
                                pts.push(pt);
                                if let Some(a) = self.active.as_mut() {
                                    a.emitted_start = true;
                                }
                            } else if let Some(a) = self.active.as_mut() {
                                a.buffered.push(pt);
                            }
                        }
                        TouchPhase::Move => {
                            if self.touches.get(&id) == Some(&PointerKind::Finger)
                                && !self.ignored.contains(&id)
                            {
                                let pen_near = cfg.pen_in_range
                                    || cfg.pen_in_contact
                                    || (cfg.palm_window_s > 0.0
                                        && self.pen_seen
                                        && t - self.last_pen_t < cfg.palm_window_s);
                                let info = (cfg.contact_info)(id);
                                let degraded_palm = cfg.palm != super::pen::PalmMode::Off
                                    && (info.is_some_and(|ci| {
                                        super::pen::is_palm_telemetry(ci, pen_near)
                                    }) || info.is_none()
                                        && (cfg.contact_mm)(id).is_some_and(|(w, h)| {
                                            let th = if pen_near {
                                                super::pen::PALM_SWELL_NEAR_PEN_MM
                                            } else {
                                                super::pen::PALM_MIN_DIAMETER_MM
                                            };
                                            w.max(h) >= th
                                        })
                                        || ((cfg.pen_in_range || cfg.pen_in_contact)
                                            && cfg.pen_pos.is_some_and(|pp| {
                                                super::pen::in_palm_cone(
                                                    *pos,
                                                    pp,
                                                    cfg.pen_tilt_deg,
                                                    cfg.writing_hand,
                                                    cfg.palm_sensitivity,
                                                    cfg.palm_radius_mm,
                                                )
                                            })));
                                if degraded_palm {
                                    self.ignored.push(id);
                                    self.finger_pos.remove(&id);
                                    self.tap = None;
                                    self.fling = Vec2::ZERO;
                                    self.pan_hist.clear();
                                    if let Some((st, trv)) = self.recent_finger_nav
                                        && t - st <= PALM_FIRST_ROLLBACK_S
                                        && trv <= PALM_FIRST_MAX_TRAVEL_PX
                                    {
                                        out.palm_rollback_viewport = true;
                                        self.recent_finger_nav = None;
                                    }
                                    if let Some(a) = self.active.as_ref()
                                        && a.id == Some(id)
                                    {
                                        let taken = self.active.take().unwrap();
                                        if taken.emitted_start {
                                            cancelled = true;
                                            ended = true;
                                        }
                                    }
                                    continue;
                                }
                                self.finger_pos.insert(id, *pos);
                            }
                            if self.touches.get(&id) == Some(&PointerKind::Pen) {
                                self.last_pen_t = t;
                            }
                            if let Some(tr) = self.tap.as_mut()
                                && let Some(o) = tr.origin.get(&id)
                                && o.distance(*pos) > 14.0
                            {
                                tr.moved = true;
                            }
                            if self.multi || self.ignored.contains(&id) {
                                continue;
                            }
                            if let Some(a) = self.active.as_mut()
                                && a.id == Some(id)
                            {
                                let pt = InputPoint {
                                    pos: *pos,
                                    pressure: force.map(norm_force),
                                    tilt: m.tilt.unwrap_or_else(|| pen_tilt(id)),
                                    twist: m.twist.unwrap_or_else(|| pen_twist(id)),
                                    t,
                                };
                                if a.pan_only {
                                    let d = *pos - a.last_pos;
                                    if cfg.finger_pans {
                                        a.travel += d.length();
                                        a.pending_pan += d;
                                        if !a.pan_started && a.travel >= cfg.pan_hysteresis_px {
                                            a.pan_started = true;
                                        }
                                        if a.pan_started {
                                            let step = a.pending_pan;
                                            a.pending_pan = Vec2::ZERO;
                                            pan += step;
                                            if let Some((_, trv)) = self.recent_finger_nav.as_mut()
                                            {
                                                *trv += step.length();
                                            }
                                            self.pan_velocity_sample = step / dt as f32;
                                            self.pan_hist.push((t, step));
                                            self.pan_hist.retain(|(ht, _)| t - ht <= 0.10);
                                        }
                                    }
                                } else if a.pending {
                                    a.buffered.push(pt);
                                } else {
                                    pts.push(pt);
                                }
                                a.last_pos = *pos;
                            }
                        }
                        TouchPhase::End | TouchPhase::Cancel => {
                            if self.touches.get(&id) == Some(&PointerKind::Pen) {
                                self.last_pen_t = t;
                            }
                            if self.touches.get(&id) == Some(&PointerKind::Finger)
                                && let Some(tr) = self.tap.as_mut()
                            {
                                tr.down = tr.down.saturating_sub(1);
                                if tr.down == 0 {
                                    let tr = self.tap.take().unwrap();
                                    if !tr.moved
                                        && tr.max_fingers >= 2
                                        && t - tr.start_t < 0.3
                                        && !matches!(phase, TouchPhase::Cancel)
                                    {
                                        out.tap_fingers = tr.max_fingers.min(3);
                                    }
                                }
                            }
                            self.touches.remove(&id);
                            self.finger_pos.remove(&id);
                            self.finger_start.remove(&id);
                            self.provisional.retain(|p| *p != id);
                            self.ignored.retain(|i| *i != id);
                            if let Some(a) = self.active.as_ref()
                                && a.id == Some(id)
                            {
                                let a = self.active.take().unwrap();
                                let is_cancel = matches!(phase, TouchPhase::Cancel);
                                if a.pan_only && !a.pan_started {
                                    self.pan_hist.clear();
                                } else if a.pan_only {
                                    // Velocity handoff: average over the last ~100 ms, not the last frame.
                                    let span = self
                                        .pan_hist
                                        .first()
                                        .map(|(ht, _)| (t - ht).max(0.016))
                                        .unwrap_or(0.016);
                                    let total: Vec2 = self
                                        .pan_hist
                                        .iter()
                                        .map(|(_, d)| *d)
                                        .fold(Vec2::ZERO, |a, b| a + b);
                                    self.fling = if self.pan_hist.is_empty() {
                                        self.pan_velocity_sample
                                    } else {
                                        total / span as f32
                                    };
                                    self.pan_hist.clear();
                                } else if a.pending && !self.multi && !is_cancel {
                                    // Quick finger tap / flick under the delay: commit as a whole.
                                    started = true;
                                    start_kind = a.kind;
                                    start_pos = a.start_pos;
                                    pts.extend(a.buffered.iter().copied());
                                    ended = true;
                                } else if a.emitted_start {
                                    ended = true;
                                    cancelled = is_cancel;
                                    if !is_cancel {
                                        pts.push(InputPoint {
                                            pos: *pos,
                                            pressure: force.map(norm_force),
                                            tilt: m.tilt.unwrap_or_else(|| pen_tilt(id)),
                                            twist: m.twist.unwrap_or_else(|| pen_twist(id)),
                                            t,
                                        });
                                    }
                                }
                            }
                            if self.touches.is_empty() {
                                self.multi = false;
                                self.tap = None;
                                self.ignored.clear();
                            }
                        }
                    }
                }
                Event::PointerMoved(pos) if !frame_has_touch && self.touches.is_empty() => {
                    self.mouse_seen = true;
                    self.last_pen_t = t;
                    if self.mouse_down
                        && let Some(a) = self.active.as_mut()
                        && a.kind == PointerKind::Mouse
                    {
                        pts.push(InputPoint {
                            pos: *pos,
                            pressure: None,
                            tilt: [0.; 2],
                            twist: 0.,
                            t,
                        });
                        a.last_pos = *pos;
                    }
                }
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } if *button == egui::PointerButton::Primary
                    && !frame_has_touch
                    && self.touches.is_empty() =>
                {
                    self.mouse_seen = true;
                    self.last_pen_t = t;
                    if *pressed {
                        if hit_ok(*pos) && self.active.is_none() {
                            self.mouse_down = true;
                            self.active = Some(Active {
                                kind: PointerKind::Mouse,
                                id: None,
                                start_pos: *pos,
                                start_t: t,
                                pending: false,
                                pan_only: false,
                                emitted_start: true,
                                last_pos: *pos,
                                buffered: Vec::new(),
                                travel: 0.0,
                                pan_started: false,
                                pending_pan: Vec2::ZERO,
                            });
                            started = true;
                            start_kind = PointerKind::Mouse;
                            start_pos = *pos;
                            pts.push(InputPoint {
                                pos: *pos,
                                pressure: None,
                                tilt: [0.; 2],
                                twist: 0.,
                                t,
                            });
                        }
                    } else if self.mouse_down {
                        self.mouse_down = false;
                        if let Some(a) = self.active.take()
                            && a.kind == PointerKind::Mouse
                        {
                            pts.push(InputPoint {
                                pos: *pos,
                                pressure: None,
                                tilt: [0.; 2],
                                twist: 0.,
                                t,
                            });
                            ended = true;
                        }
                    }
                }
                Event::PointerGone if !frame_has_touch && self.mouse_down => {
                    self.mouse_down = false;
                    if self.active.take().is_some() {
                        ended = true;
                    }
                }
                _ => {}
            }
        }

        // Finger stroke that waited out the commit delay (no second finger arrived): start inking.
        if let Some(a) = self.active.as_mut()
            && a.pending
            && !self.multi
            && time - a.start_t >= FINGER_COMMIT_DELAY_S
        {
            a.pending = false;
            a.emitted_start = true;
            started = true;
            start_kind = a.kind;
            start_pos = a.start_pos;
            let mut buf = std::mem::take(&mut a.buffered);
            buf.append(&mut pts);
            pts = buf;
        }
        if self.active.as_ref().is_some_and(|a| a.pending) {
            out.animating = true;
        }

        // Momentum after a one-finger pan.
        // Apple's scroll deceleration: velocity *= 0.998 per millisecond (rate ~2.0 / s), so a
        // flick travels v * 0.5 s - the projected resting point.
        if self.touches.is_empty() && self.fling.length() > 20.0 {
            pan += self.fling * dt as f32;
            self.fling *= (-2.0 * dt as f32).exp();
            out.animating = true;
        } else if self.touches.is_empty() {
            self.fling = Vec2::ZERO;
        }
        if self.active.as_ref().is_some_and(|a| a.pan_only) {
            out.animating = true;
        }

        // Pinch / two-finger pan from accepted fingers only
        let pen_active = self
            .active
            .as_ref()
            .is_some_and(|a| matches!(a.kind, PointerKind::Pen | PointerKind::Mouse))
            || self.touches.values().any(|k| *k == PointerKind::Pen);
        let fingers: Vec<Pos2> = self
            .finger_pos
            .iter()
            .filter(|(k, _)| !self.ignored.contains(k))
            .map(|(_, p)| *p)
            .collect();
        if fingers.len() >= 2 && !pen_active {
            let n = fingers.len() as f32;
            let c = Pos2::new(
                fingers.iter().map(|p| p.x).sum::<f32>() / n,
                fingers.iter().map(|p| p.y).sum::<f32>() / n,
            );
            let spread = fingers.iter().map(|p| p.distance(c)).sum::<f32>() / n;
            if let Some((pc, ps, pn)) = self.pinch_prev
                && pn == fingers.len()
                && ps > 4.0
            {
                out.pinch = Some(Pinch {
                    center: c,
                    zoom: spread / ps,
                    translation: c - pc,
                });
            }
            self.pinch_prev = Some((c, spread, fingers.len()));
        } else {
            self.pinch_prev = None;
        }

        out.pan = pan;
        if started || !pts.is_empty() || ended || cancelled {
            if started {
                self.last_start = start_pos;
                self.last_kind = Some(start_kind);
            }
            let kind = if started {
                start_kind
            } else {
                self.active
                    .as_ref()
                    .map(|a| a.kind)
                    .or(self.last_kind)
                    .unwrap_or(start_kind)
            };
            let sp = if started {
                start_pos
            } else {
                self.active
                    .as_ref()
                    .map(|a| a.start_pos)
                    .unwrap_or(self.last_start)
            };
            out.gesture = Some(GestureFrame {
                kind,
                started,
                start_pos: sp,
                points: pts,
                ended,
                cancelled,
            });
        }
        out
    }
}

/// Stylus pressure curve: slightly soft at low force so light strokes stay thin and smooth.
#[cfg(not(test))]
fn is_stylus(id: u64, _: Option<f32>) -> bool {
    use windows_sys::Win32::UI::{Input::Pointer::GetPointerType, WindowsAndMessaging::PT_PEN};
    let mut kind = 0;
    // Touch screens can report force too. Unknown Windows contacts take the finger path.
    unsafe { GetPointerType(id as u32, &mut kind) != 0 && kind == PT_PEN }
}

#[cfg(test)]
fn is_stylus(_: u64, force: Option<f32>) -> bool {
    force.is_some()
}

/// Windows knows no pen in a test.
#[cfg(test)]
fn pen_tilt(_: u64) -> [f32; 2] {
    [0.; 2]
}

#[cfg(not(test))]
fn pen_tilt(id: u64) -> [f32; 2] {
    use windows_sys::Win32::UI::Input::Pointer::{GetPointerPenInfo, POINTER_PEN_INFO};
    let mut info = std::mem::MaybeUninit::<POINTER_PEN_INFO>::uninit();
    unsafe {
        if GetPointerPenInfo(id as u32, info.as_mut_ptr()) != 0 {
            let info = info.assume_init();
            return [info.tiltX as f32, info.tiltY as f32];
        }
    }
    [0.; 2]
}

/// Windows knows no pen in a test.
#[cfg(test)]
fn pen_twist(_: u64) -> f32 {
    0.
}

#[cfg(not(test))]
fn pen_twist(id: u64) -> f32 {
    use windows_sys::Win32::UI::Input::Pointer::{GetPointerPenInfo, POINTER_PEN_INFO};
    let mut info = std::mem::MaybeUninit::<POINTER_PEN_INFO>::uninit();
    unsafe {
        if GetPointerPenInfo(id as u32, info.as_mut_ptr()) != 0 {
            return info.assume_init().rotation as f32;
        }
    }
    0.
}

pub fn norm_force(f: f32) -> f32 {
    f.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests;
