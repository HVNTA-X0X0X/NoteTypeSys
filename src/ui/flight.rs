//! Stylized Focus Flight (Pomo Flight) experience inspired by Apple Maps & tactile boarding passes:
//! - Interactive 2–2 cabin seat map synced with `SeatClass`
//! - Tactile vertical boarding pass with cutout notches, dashed perforation, barcode sheen, 3D pointer tilt & flip
//! - Full-bleed procedural vector Focus Theater in 4 switchable themes (`EmeraldAtlas` default),
//!   geodesic line-draw arc, contrail motion trail, airport IATA pill tags, optional `cpal` cabin hum,
//!   and iridescent frosted telemetry card
//! - Touchdown celebration with particle burst, drawn checkmark, count-up telemetry & Passport log
//! - Monotonic deadline + zero idle CPU when settled.

use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;
mod cabin;
mod logbook;
mod map;

pub use logbook::CompletedFlight;
pub(crate) use map::*;

use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, RichText, Sense, Shape,
    Stroke, Ui, Vec2, pos2, vec2,
};
use notesys_design_system::tokens::{BoardingPassPalette, FlightPalette, FlightTheme};

use super::grid;
use super::motion;
use super::theme::*;
use super::widgets;

mod airports;
pub use airports::{AIRPORTS, Airport};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SeatClass {
    #[default]
    Window,
    Aisle,
    Cockpit,
}

impl SeatClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::Window => crate::i18n::say("Window"),
            Self::Aisle => crate::i18n::say("Aisle"),
            Self::Cockpit => crate::i18n::say("Cockpit"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FocusIntent {
    #[default]
    Study,
    DeepWork,
    Create,
    ExamPrep,
}

impl FocusIntent {
    pub const ALL: [Self; 4] = [Self::Study, Self::DeepWork, Self::Create, Self::ExamPrep];
    pub fn label(self) -> &'static str {
        match self {
            Self::Study => crate::i18n::say("Study"),
            Self::DeepWork => crate::i18n::say("Deep Work"),
            Self::Create => crate::i18n::say("Create"),
            Self::ExamPrep => crate::i18n::say("Exam Prep"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Phase {
    Ready,
    Flying(Instant),
    Paused(Duration),
    /// A break on the way: when it ends, and what is left to fly.
    Layover {
        until: Instant,
        left: Duration,
    },
    Landed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum SetupStage {
    #[default]
    Destination,
    SeatPicker,
    BoardingPass,
    BuckleUp,
    Logbook,
}

const SEAT_COLS: [char; 4] = ['A', 'B', 'C', 'D'];
const SEAT_ROWS: u8 = 6;

#[derive(Clone, Debug)]
pub struct Flight {
    departure_idx: usize,
    destination_idx: usize,
    destination: String,
    minutes: u16,
    seat: SeatClass,
    intent: FocusIntent,
    phase: Phase,
    pub pure_focus_hud: bool,
    pub log: Vec<CompletedFlight>,
    log_loaded: bool,
    /// Breaks already taken on this flight.
    layovers_done: usize,
    /// The next open tasks, to pick one for the flight.
    pub open_tasks: Vec<(uuid::Uuid, String)>,
    task: Option<uuid::Uuid>,
    task_checked: bool,
    /// The task of this flight, for the app to take when it was checked off.
    pub task_done: Option<uuid::Uuid>,
    /// Time in other programs during this flight.
    away: Away,
    // Enhanced UI state
    setup_stage: SetupStage,
    selected_seat_row: u8,
    selected_seat_col: char,
    flight_theme: FlightTheme,
    map_expanded: bool,
    follow_plane: bool,
    card_flipped: bool,
    give_up_confirm: bool,
    ambient_sound: bool,
    ambient_volume: u8,
    ambient_requested: bool,
    anchor: Option<Rect>,
    duration_custom: bool,
    airport_queries: [String; 2],
    touchdown_gen: u64,
    boarding_launch_at: Option<f64>,
    theme_transition_at: Option<f64>,
}

/// Turbulence: how often and how long somebody left the app while flying.
#[derive(Clone, Debug, Default)]
struct Away {
    since: Option<Instant>,
    times: u32,
    time: Duration,
}

impl Away {
    /// A quick look elsewhere is no turbulence.
    const LONG: Duration = Duration::from_secs(20);

    /// Says how long somebody was away, when they come back.
    fn follow(&mut self, here: bool, now: Instant) -> Option<Duration> {
        if !here {
            self.since.get_or_insert(now);
            return None;
        }
        let gone = now.saturating_duration_since(self.since.take()?);
        if gone < Self::LONG {
            return None;
        }
        self.times += 1;
        self.time += gone;
        Some(gone)
    }

    fn words(&self) -> String {
        let minutes = (self.time.as_secs() + 30) / 60;
        match (self.times, minutes) {
            (0, _) => crate::i18n::say("A smooth flight, you never left").to_owned(),
            (1, 0 | 1) => crate::i18n::say("Turbulence once, for a minute").to_owned(),
            (1, m) => crate::i18n::fill("Turbulence once, for {m} minutes", &[&m]),
            (n, m) => crate::i18n::fill(
                "Turbulence {n} times, {} minutes in all",
                &[&n, &(m.max(1))],
            ),
        }
    }
}

/// What the app has to say after a tick.
pub enum FlightNews {
    Landed,
    Back(Duration),
}

impl Default for Flight {
    fn default() -> Self {
        Self {
            departure_idx: 0,    // ZRH
            destination_idx: 27, // KIX
            destination: String::new(),
            minutes: 90,
            seat: SeatClass::Window,
            intent: FocusIntent::Study,
            phase: Phase::Ready,
            pure_focus_hud: true,
            log: Vec::new(),
            log_loaded: false,
            layovers_done: 0,
            open_tasks: Vec::new(),
            task: None,
            task_checked: false,
            task_done: None,
            away: Away::default(),
            setup_stage: SetupStage::Destination,
            selected_seat_row: 3,
            selected_seat_col: 'A',
            flight_theme: FlightTheme::EmeraldAtlas,
            map_expanded: false,
            follow_plane: false,
            card_flipped: false,
            give_up_confirm: false,
            ambient_sound: false,
            ambient_volume: 45,
            ambient_requested: false,
            anchor: None,
            duration_custom: false,
            airport_queries: Default::default(),
            touchdown_gen: 0,
            boarding_launch_at: None,
            theme_transition_at: None,
        }
    }
}

/// Great-circle Haversine distance in kilometres between two airports.
pub fn great_circle_km(a: Airport, b: Airport) -> u32 {
    let r = 6371.0_f32;
    let dlat = (b.lat - a.lat).to_radians();
    let dlon = (b.lon - a.lon).to_radians();
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let h =
        (dlat * 0.5_f32).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon * 0.5_f32).sin().powi(2);
    let c = 2.0_f32 * h.sqrt().min(1.0_f32).asin();
    (r * c).round() as u32
}

/// Interpolate a smooth great-circle coordinate `(lat, lon)` along `t in 0.0..=1.0`.
fn slerp_lat_lon(a: Airport, b: Airport, t: f32) -> (f32, f32) {
    let t = t.clamp(0.0_f32, 1.0_f32);
    let to_xyz = |lat_d: f32, lon_d: f32| -> [f32; 3] {
        let la = lat_d.to_radians();
        let lo = lon_d.to_radians();
        [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()]
    };
    let va = to_xyz(a.lat, a.lon);
    let vb = to_xyz(b.lat, b.lon);
    let dot = (va[0] * vb[0] + va[1] * vb[1] + va[2] * vb[2]).clamp(-0.9999_f32, 0.9999_f32);
    let omega = dot.acos();
    let p = if omega.abs() < 1e-3 {
        [
            va[0] + (vb[0] - va[0]) * t,
            va[1] + (vb[1] - va[1]) * t,
            va[2] + (vb[2] - va[2]) * t,
        ]
    } else {
        let sin_o = omega.sin();
        let w0 = ((1.0_f32 - t) * omega).sin() / sin_o;
        let w1 = (t * omega).sin() / sin_o;
        [
            va[0] * w0 + vb[0] * w1,
            va[1] * w0 + vb[1] * w1,
            va[2] * w0 + vb[2] * w1,
        ]
    };
    let lat = p[2].atan2((p[0] * p[0] + p[1] * p[1]).sqrt()).to_degrees();
    let lon = p[1].atan2(p[0]).to_degrees();
    (lat, lon)
}

impl Flight {
    fn duration(&self) -> Duration {
        Duration::from_secs(u64::from(self.minutes.max(1)) * 60)
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self.phase,
            Phase::Flying(_) | Phase::Paused(_) | Phase::Layover { .. }
        )
    }

    pub fn is_panel_open(&self) -> bool {
        self.map_expanded
    }

    pub fn toggle_panel(&mut self) {
        self.map_expanded = !self.map_expanded;
        if self.map_expanded {
            self.pure_focus_hud = true;
        }
    }

    pub fn toolbar_anchor(&mut self, rect: Rect) {
        self.anchor = Some(rect);
    }

    pub fn countdown_seconds(&self) -> Option<u64> {
        let remaining = match self.phase {
            Phase::Flying(end) => end.saturating_duration_since(Instant::now()),
            Phase::Paused(remaining) => remaining,
            Phase::Layover { until, .. } => until.saturating_duration_since(Instant::now()),
            _ => return None,
        };
        Some(remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0))
    }

    pub(crate) fn select_airport(&mut self, index: usize, origin: bool) {
        if index
            == if origin {
                self.destination_idx
            } else {
                self.departure_idx
            }
        {
            std::mem::swap(&mut self.departure_idx, &mut self.destination_idx);
        } else if origin {
            self.departure_idx = index;
        } else {
            self.destination_idx = index;
        }
        if !self.duration_custom {
            self.minutes = self.suggested_minutes();
        }
    }

    fn suggested_minutes(&self) -> u16 {
        logbook::minutes_for(great_circle_km(self.from_airport(), self.to_airport()))
    }

    /// What is left to fly.
    fn remaining(&self, now: Instant) -> Duration {
        match self.phase {
            Phase::Ready => self.duration(),
            Phase::Flying(end) => end.saturating_duration_since(now),
            Phase::Paused(left) | Phase::Layover { left, .. } => left,
            Phase::Landed => Duration::ZERO,
        }
    }

    fn take_off(&mut self) {
        self.layovers_done = 0;
        self.away = Away::default();
        self.task_checked = false;
        self.phase = Phase::Flying(Instant::now() + self.duration());
    }

    /// A session of this length, to a place that is as far away.
    fn choose_minutes(&mut self, minutes: u16) {
        self.minutes = minutes;
        self.duration_custom = false;
        self.load_log();
        self.destination_idx = logbook::destination_for(self.departure_idx, minutes, &self.log);
    }

    fn load_log(&mut self) {
        if !std::mem::replace(&mut self.log_loaded, true) {
            let mut before = logbook::load();
            before.append(&mut self.log);
            self.log = before;
            if matches!(self.phase, Phase::Ready) {
                self.next_flight();
            }
        }
    }

    /// The next flight starts where the last one landed.
    fn next_flight(&mut self) {
        self.phase = Phase::Ready;
        self.setup_stage = SetupStage::Destination;
        self.card_flipped = false;
        let last = self.log.last().map(|f| f.to.as_str());
        if let Some(here) = AIRPORTS.iter().position(|a| Some(a.code) == last) {
            self.departure_idx = here;
        }
        self.choose_minutes(self.minutes);
    }

    /// Where the next or the present break is.
    fn layover_at(&self) -> Option<Airport> {
        let stops = logbook::layovers(self.minutes);
        let on_break = matches!(self.phase, Phase::Layover { .. });
        let stop = stops.get(self.layovers_done.saturating_sub(usize::from(on_break)))?;
        let (from, to) = (self.from_airport(), self.to_airport());
        let way = f32::from(*stop) / f32::from(self.minutes.max(1));
        let (lat, lon) = slerp_lat_lon(from, to, way);
        Some(logbook::nearest(lat, lon, [from.code, to.code]))
    }

    /// Starts and ends the breaks.
    fn change_planes(&mut self, now: Instant) {
        match self.phase {
            Phase::Flying(end) => {
                let left = end.saturating_duration_since(now);
                let stops = logbook::layovers(self.minutes);
                let Some(&stop) = stops.get(self.layovers_done) else {
                    return;
                };
                let after = Duration::from_secs(u64::from(self.minutes - stop) * 60);
                if left <= after {
                    self.layovers_done += 1;
                    let rest = Duration::from_secs(u64::from(logbook::BREAK_MINUTES) * 60);
                    // The computer may have slept through some of it.
                    self.phase = Phase::Layover {
                        until: end - after + rest,
                        left: after,
                    };
                }
            }
            Phase::Layover { until, left } if until <= now => {
                self.phase = Phase::Flying(now + left);
            }
            _ => {}
        }
    }

    pub fn quick_start(&mut self, minutes: u16) {
        self.minutes = minutes.clamp(5, 180);
        self.pure_focus_hud = true;
        self.map_expanded = false;
        self.give_up_confirm = false;
        self.take_off();
    }

    /// Select a cabin seat and keep its seat class synchronized.
    pub fn select_seat(&mut self, row: u8, col: char) {
        let r = row.clamp(1, SEAT_ROWS);
        let c = if SEAT_COLS.contains(&col) { col } else { 'A' };
        self.selected_seat_row = r;
        self.selected_seat_col = c;
        self.seat = if r <= 2 {
            SeatClass::Cockpit
        } else if matches!(c, 'A' | 'D') {
            SeatClass::Window
        } else {
            SeatClass::Aisle
        };
    }

    pub fn seat_code(&self) -> String {
        format!("{}{}", self.selected_seat_row, self.selected_seat_col)
    }

    pub fn open_theater(&mut self) {
        self.map_expanded = true;
    }

    /// Developer aid for screenshots: `NOTESYS_DEV=flight` with
    /// `NOTESYS_FLIGHT_STAGE=destination|seat|pass|live|layover|landed|hud`.
    pub fn dev_open(&mut self, stage: &str) {
        self.map_expanded = true;
        let flying = Phase::Flying(Instant::now() + self.duration());
        match stage {
            "seat" => self.setup_stage = SetupStage::SeatPicker,
            "pass" => {
                self.select_seat(4, 'A');
                self.setup_stage = SetupStage::BoardingPass;
            }
            "live" => {
                self.select_seat(4, 'A');
                self.phase = flying;
            }
            "layover" => {
                self.select_seat(4, 'A');
                self.minutes = 180;
                let now = Instant::now();
                self.phase = Phase::Flying(now + self.duration());
                let flown = u64::from(logbook::layovers(self.minutes)[0]) * 60 + 1;
                self.phase = Phase::Flying(now + self.duration() - Duration::from_secs(flown));
                self.change_planes(now);
            }
            "landed" => {
                let now = Instant::now();
                self.destination = crate::i18n::say("Finish chapter 3 summary").to_owned();
                self.phase = Phase::Flying(now);
                self.arrive(now);
            }
            "logbook" => {
                self.log_loaded = true;
                let today = chrono::Local::now().date_naive();
                for (i, a) in AIRPORTS.iter().enumerate().skip(1).step_by(9).take(13) {
                    let minutes = [25, 90, 45, 60, 120][i % 5];
                    logbook::add(
                        &mut self.log,
                        CompletedFlight {
                            goal: [
                                crate::i18n::say("Finish chapter 3"),
                                crate::i18n::say("Problem sheet 7"),
                                crate::i18n::say("Essay draft"),
                            ][i % 3]
                                .to_owned(),
                            from: "ZRH".to_owned(),
                            to: a.code.to_owned(),
                            minutes,
                            km: great_circle_km(AIRPORTS[0], *a),
                            day: today - chrono::Days::new((117 - i as u64) / 10),
                        },
                    );
                }
                self.setup_stage = SetupStage::Logbook;
            }
            "hud" => {
                self.map_expanded = false;
                self.pure_focus_hud = true;
                self.phase = flying;
            }
            _ => {}
        }
    }

    pub fn cycle_theme(&mut self) -> FlightTheme {
        let next = match self.flight_theme {
            FlightTheme::EmeraldAtlas => FlightTheme::MidnightRadar,
            FlightTheme::MidnightRadar => FlightTheme::SunsetHorizon,
            FlightTheme::SunsetHorizon => FlightTheme::ArcticMinimal,
            FlightTheme::ArcticMinimal => FlightTheme::EmeraldAtlas,
        };
        self.flight_theme = next;
        next
    }

    fn flight_number(&self) -> String {
        let sum = (self.departure_idx * 137 + self.destination_idx * 311 + 6242) % 9000 + 1000;
        format!("NS{sum}")
    }

    #[allow(clippy::wrong_self_convention)]
    fn from_airport(&self) -> Airport {
        AIRPORTS[self.departure_idx.min(AIRPORTS.len() - 1)]
    }

    fn to_airport(&self) -> Airport {
        AIRPORTS[self.destination_idx.min(AIRPORTS.len() - 1)]
    }

    fn route_label(&self) -> String {
        let a = self.from_airport();
        let b = self.to_airport();
        format!("{} {} → {} {}", a.code, a.city, b.code, b.city)
    }

    fn route_short(&self) -> String {
        format!("{} → {}", self.from_airport().code, self.to_airport().code)
    }

    fn arrive(&mut self, now: Instant) -> bool {
        if matches!(self.phase, Phase::Flying(end) if end <= now) {
            self.phase = Phase::Landed;
            self.give_up_confirm = false;
            self.touchdown_gen = self.touchdown_gen.wrapping_add(1).max(1);
            if self.ambient_sound {
                self.ambient_sound = false;
                cabin::stop();
            }
            let goal = if self.destination.trim().is_empty() {
                crate::i18n::say(self.intent.label()).to_owned()
            } else {
                self.destination.trim().to_owned()
            };
            let (from, to) = (self.from_airport(), self.to_airport());
            let flight = CompletedFlight {
                goal,
                from: from.code.to_owned(),
                to: to.code.to_owned(),
                minutes: u32::from(self.minutes),
                km: great_circle_km(from, to),
                day: chrono::Local::now().date_naive(),
            };
            logbook::add(&mut self.log, flight);
            return true;
        }
        false
    }

    /// Time until the shown clock changes. The clock rounds up, so it changes just after the
    /// remaining time passes a whole second.
    fn next_wake(remaining: Duration) -> Duration {
        Duration::from_nanos(u64::from(remaining.subsec_nanos())) + Duration::from_millis(4)
    }

    /// Called before every frame, also when nothing is drawn. It asks egui directly for the next
    /// frame: the shared repaint budget is reset after this runs and would drop the request.
    pub fn tick(&mut self, ctx: &egui::Context) -> Option<FlightNews> {
        let now = Instant::now();
        self.change_planes(now);
        if self.arrive(now) {
            self.load_log();
            if let Err(why) = logbook::save(&self.log) {
                eprintln!("The logbook was not saved: {why}");
            }
            return Some(FlightNews::Landed);
        }
        if let Phase::Layover { until, .. } = self.phase {
            ctx.request_repaint_after(Self::next_wake(until.saturating_duration_since(now)));
        }
        if let Phase::Flying(end) = self.phase {
            ctx.request_repaint_after(Self::next_wake(end.saturating_duration_since(now)));
        }
        if matches!(self.phase, Phase::Flying(_)) {
            let here = ctx.input(|i| i.focused);
            return self.away.follow(here, now).map(FlightNews::Back);
        }
        self.away.since = None;
        None
    }

    /// Compact Kokonut/Nexus floating island HUD *and* expandable Focus Theater overlay when opened.
    pub fn show_floating_hud(&mut self, ctx: &egui::Context) {
        if self.map_expanded {
            self.show_theater_overlay(ctx);
            return;
        }
        if self.anchor.is_some() || !self.pure_focus_hud || !self.is_active() {
            return;
        }
        let now = Instant::now();
        let remaining = match self.phase {
            Phase::Flying(end) => end.saturating_duration_since(now),
            Phase::Layover { until, .. } => until.saturating_duration_since(now),
            Phase::Paused(t) => t,
            _ => return,
        };
        let seconds = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
        let left = self.remaining(now).as_secs_f32();
        let progress = (1.0_f32 - left / self.duration().as_secs_f32()).clamp(0.0_f32, 1.0_f32);
        let km_total = great_circle_km(self.from_airport(), self.to_airport());
        let km_done = (km_total as f32 * progress).round() as u32;
        let pal = design_palette();
        let is_paused = matches!(self.phase, Phase::Paused(_));
        let status_col = if is_paused {
            token_color(pal.warning)
        } else {
            accent_color()
        };
        // A little shake after coming back.
        let id = egui::Id::unique("flight_turbulence");
        let bump = motion::impact_shake_offset(ctx, id, u64::from(self.away.times), 4.0);
        let mut time_buf = [0u8; 8];
        let time_str = format_mm_ss_stack(seconds, &mut time_buf);

        egui::Area::new(egui::Id::unique("notesys_focus_flight_hud"))
            .anchor(Align2::RIGHT_TOP, vec2(-16.0_f32, 52.0_f32) + bump)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let hud_stroke = if is_dark() {
                    Color32::from_white_alpha(18)
                } else {
                    Color32::from_black_alpha(18)
                };
                Frame::new()
                    .fill(token_color(pal.surface_elevated))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(Margin::symmetric(12, 8))
                    .stroke(Stroke::new(1.0_f32, hud_stroke))
                    .shadow(crate::ui::surfaces::Elevation::Popover.shadow())
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0_f32;
                        ui.horizontal(|ui| {
                            let (ring_r, _) =
                                ui.allocate_exact_size(Vec2::splat(16.0_f32), Sense::hover());
                            let c = ring_r.center();
                            ui.painter().circle_stroke(
                                c,
                                6.5_f32,
                                Stroke::new(1.5_f32, border_subtle()),
                            );
                            ui.painter().circle_filled(c, 2.5_f32, status_col);

                            ui.label(
                                RichText::new(self.route_short())
                                    .size(12.0_f32)
                                    .family(semibold_family())
                                    .color(text_primary()),
                            );
                            ui.label(
                                RichText::new(time_str)
                                    .size(13.0_f32)
                                    .family(mono_family())
                                    .color(status_col),
                            );
                            ui.label(
                                RichText::new(crate::i18n::fill(
                                    "{km_done}/{km_total} km",
                                    &[&km_done, &km_total],
                                ))
                                .size(11.0_f32)
                                .family(mono_family())
                                .color(text_muted()),
                            );

                            let ctrl_bg = token_color(pal.surface_secondary);
                            let ctrl_fg = text_primary();
                            match self.phase {
                                Phase::Flying(_) => {
                                    if hud_pill_button(
                                        ui,
                                        crate::i18n::say("Pause"),
                                        ctrl_bg,
                                        ctrl_fg,
                                    )
                                    .clicked()
                                    {
                                        self.phase = Phase::Paused(remaining);
                                    }
                                }
                                Phase::Paused(t)
                                    if hud_pill_button(
                                        ui,
                                        crate::i18n::say("Resume"),
                                        accent_color(),
                                        crate::ui::theme::on_accent(),
                                    )
                                    .clicked() =>
                                {
                                    self.phase = Phase::Flying(now + t);
                                }
                                _ => {}
                            }
                            if hud_pill_button(ui, crate::i18n::say("Map"), ctrl_bg, ctrl_fg)
                                .tip("Expand stylized Focus Flight map")
                                .clicked()
                            {
                                self.map_expanded = true;
                            }
                            if round_hud_circle_button(
                                ui,
                                super::icons::IconKind::Close,
                                ctrl_bg,
                                text_secondary(),
                            )
                            .tip("Hide floating pill (flight keeps running)")
                            .clicked()
                            {
                                self.pure_focus_hud = false;
                            }
                        });
                        ui.add_space(4.0_f32);
                        let (bar, _) = ui.allocate_exact_size(
                            vec2(ui.available_width().max(240.0_f32), 4.0_f32),
                            Sense::hover(),
                        );
                        ui.painter().rect_filled(bar, 2.0_f32, border_subtle());
                        let filled = Rect::from_min_size(
                            bar.min,
                            vec2(bar.width() * progress, bar.height()),
                        );
                        ui.painter().rect_filled(filled, 2.0_f32, status_col);
                    });
            });
    }

    /// Compact Freenotes-style floating card over the canvas (live map, seat picker, boarding pass, or landing).
    fn show_theater_overlay(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        let pal = FlightPalette::for_theme(self.flight_theme);
        let bp = BoardingPassPalette::DEFAULT;

        let work = notesys_design_system::flight_placement::Rect {
            left: screen.left(),
            top: screen.top() + 36.0,
            right: screen.right(),
            bottom: screen.bottom(),
        };
        let anchor_rect = self
            .anchor
            .map(|r| notesys_design_system::flight_placement::Rect {
                left: r.left(),
                top: r.top(),
                right: r.right(),
                bottom: r.bottom(),
            });
        let placed =
            notesys_design_system::flight_placement::place(work, anchor_rect, 384.0, 512.0);
        let theater_w = placed.width().max(1.0);
        let theater_h = placed.height().max(1.0);
        let modal_rect = Rect::from_min_max(
            pos2(placed.left, placed.top),
            pos2(placed.right, placed.bottom),
        );

        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| {
                    !modal_rect.contains(p) && !self.anchor.is_some_and(|anchor| anchor.contains(p))
                })
        });
        if !egui::Popup::is_any_open(ctx)
            && (outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)))
        {
            self.map_expanded = false;
            return;
        }

        let shake = if matches!(self.phase, Phase::Landed) {
            motion::impact_shake_offset(
                ctx,
                egui::Id::unique("flight_touchdown_shake"),
                self.touchdown_gen,
                5.0_f32,
            )
        } else {
            Vec2::ZERO
        };

        let render_rect = modal_rect.translate(shake);
        egui::Area::new(egui::Id::unique("focus_flight_theater_body"))
            .order(egui::Order::Foreground)
            .fixed_pos(render_rect.min)
            .show(ctx, |ui| {
                let shell_resp = Frame::new()
                    .fill(token_color(bp.shell_bg))
                    .corner_radius(CornerRadius::same(20))
                    .stroke(Stroke::NONE)
                    .shadow(crate::ui::surfaces::Elevation::Sheet.shadow())
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(theater_w, theater_h));
                        ui.set_max_size(vec2(theater_w, theater_h));
                        // The fade at the edge knows nothing of the card's round corners.
                        ui.spacing_mut().scroll.fade.strength = 0.0;
                        egui::ScrollArea::vertical()
                            .id_salt("focus_flight_theater_scroll")
                            .auto_shrink([false, false])
                            .max_height(theater_h)
                            .show(ui, |ui| {
                                ui.set_width(theater_w);
                                match self.phase {
                                    Phase::Ready => match self.setup_stage {
                                        SetupStage::Destination => {
                                            let (dx, alpha) = motion::directional_slide_offset(
                                                ctx,
                                                egui::Id::unique("ft_stage"),
                                                0,
                                                -1.0_f32,
                                                16.0_f32,
                                            );
                                            ui.set_opacity(alpha);
                                            let stage_top = ui.cursor().top();
                                            self.show_theater_header(ui, "FOCUS FLIGHT");
                                            ui.add_space(8.0_f32);
                                            // Explicit content rect: a nested horizontal/vertical pair would hand the card a
                                            // zero-height layout region, and floating widgets placed with `scope_builder`
                                            // move the cursor back up, which is what made this stage overlap itself.
                                            let left =
                                                ui.max_rect().left() + 16.0_f32 + dx.max(0.0_f32);
                                            let top = ui.cursor().top();
                                            let bottom = (stage_top + theater_h - 16.0_f32)
                                                .max(top + 1.0_f32);
                                            let content = Rect::from_min_max(
                                                pos2(left, top),
                                                pos2(
                                                    left + (theater_w - 32.0_f32).max(200.0_f32),
                                                    bottom,
                                                ),
                                            );
                                            ui.scope_builder(
                                                egui::UiBuilder::new().max_rect(content),
                                                |ui| {
                                                    self.show_destination_card(ui);
                                                },
                                            );
                                        }
                                        SetupStage::SeatPicker => {
                                            let (dx, alpha) = motion::directional_slide_offset(
                                                ctx,
                                                egui::Id::unique("ft_stage"),
                                                1,
                                                1.0_f32,
                                                18.0_f32,
                                            );
                                            ui.set_opacity(alpha);
                                            self.show_seat_picker_stage(ctx, ui, bp, dx);
                                        }
                                        SetupStage::BoardingPass => {
                                            let (dx, alpha) = motion::directional_slide_offset(
                                                ctx,
                                                egui::Id::unique("ft_stage"),
                                                2,
                                                1.0_f32,
                                                20.0_f32,
                                            );
                                            ui.set_opacity(alpha);
                                            self.show_boarding_pass_stage(ctx, ui, dx);
                                        }
                                        SetupStage::BuckleUp => {
                                            self.show_buckle_up_stage(ctx, ui, bp);
                                        }
                                        SetupStage::Logbook => {
                                            self.load_log();
                                            self.show_theater_header(ui, "LOGBOOK");
                                            ui.add_space(8.0);
                                            Frame::new()
                                                .inner_margin(Margin::same(16))
                                                .show(ui, |ui| logbook::show(ui, &self.log));
                                        }
                                    },
                                    Phase::Flying(_) | Phase::Paused(_) | Phase::Layover { .. } => {
                                        if self.setup_stage == SetupStage::BoardingPass
                                            && self.card_flipped
                                        {
                                            self.show_boarding_pass_stage(ctx, ui, 0.0_f32);
                                        } else {
                                            self.show_live_map_stage(ctx, ui, pal, bp);
                                        }
                                    }
                                    Phase::Landed => {
                                        self.show_touchdown_stage(ctx, ui, bp);
                                    }
                                }
                            });
                    });
                let rim = if is_dark() {
                    Color32::from_white_alpha(16)
                } else {
                    Color32::from_black_alpha(18)
                };
                ui.painter().rect_stroke(
                    shell_resp.response.rect,
                    CornerRadius::same(20),
                    Stroke::new(1.0_f32, rim),
                    egui::StrokeKind::Inside,
                );
            });
    }

    /// Minimal flight plan: route, airports, intent, duration, goal, two toggles, one primary action.
    fn show_destination_card(&mut self, ui: &mut Ui) {
        self.load_log();
        let bp = BoardingPassPalette::DEFAULT;
        let muted = token_color(bp.shell_muted);
        let fg = token_color(bp.shell_fg);
        let well_bg = token_color(bp.seat_aisle);
        let ctrl_bg = token_color(bp.seat_avail);
        ui.spacing_mut().item_spacing.y = 0.0_f32;

        let (from_code, to_code) = (self.from_airport().code, self.to_airport().code);
        self.paint_route_hero(ui, from_code, to_code, true);
        ui.add_space(16.0_f32);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0_f32;
            let picker_w = ((ui.available_width() - 32.0_f32 - 16.0_f32) * 0.5_f32).max(96.0_f32);
            if let Some(index) = airport_picker(
                ui,
                crate::i18n::say("From"),
                self.departure_idx,
                &mut self.airport_queries[0],
                picker_w,
            ) {
                self.select_airport(index, true);
            }
            if round_hud_circle_button(ui, super::icons::IconKind::Swap, ctrl_bg, fg)
                .tip("Swap airports")
                .clicked()
            {
                std::mem::swap(&mut self.departure_idx, &mut self.destination_idx);
            }
            if let Some(index) = airport_picker(
                ui,
                crate::i18n::say("To"),
                self.destination_idx,
                &mut self.airport_queries[1],
                picker_w,
            ) {
                self.select_airport(index, false);
            }
        });
        ui.add_space(12.0_f32);

        let mut intent_idx = FocusIntent::ALL
            .iter()
            .position(|&i| i == self.intent)
            .unwrap_or(0);
        let intent_labels = [
            crate::i18n::say("Study"),
            crate::i18n::say("Deep Work"),
            crate::i18n::say("Create"),
            crate::i18n::say("Exam"),
        ];
        if super::nsm::tabs(
            ui,
            egui::Id::unique("flight_intent_smooth_tab"),
            &mut intent_idx,
            &intent_labels,
        ) {
            self.intent = FocusIntent::ALL[intent_idx];
        }
        ui.add_space(12.0_f32);

        // Duration: one segmented row; the chip matching the route distance carries a small dot,
        // which replaces the separate "Auto" button.
        const PRESETS: [(u16, &str); 6] = [
            (15, "15m"),
            (25, "25m"),
            (45, "45m"),
            (60, "60m"),
            (90, "90m"),
            (120, "2h"),
        ];
        let suggested = self.suggested_minutes();
        let (seg_rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 32.0_f32), Sense::hover());
        ui.painter().rect(
            seg_rect,
            CornerRadius::same(12),
            well_bg,
            Stroke::new(1.0_f32, Color32::from_white_alpha(18)),
            egui::StrokeKind::Inside,
        );
        let cell_w = (seg_rect.width() - 8.0_f32) / PRESETS.len() as f32;
        for (i, &(mins, lbl)) in PRESETS.iter().enumerate() {
            let cell = Rect::from_min_size(
                pos2(
                    seg_rect.left() + 4.0_f32 + i as f32 * cell_w,
                    seg_rect.top() + 4.0_f32,
                ),
                vec2(cell_w, 24.0_f32),
            );
            let mut resp = ui.interact(cell, egui::Id::unique(("ff_dur", mins)), Sense::click());
            let selected = self.minutes == mins;
            if selected {
                ui.painter()
                    .rect_filled(cell, CornerRadius::same(8), accent_color());
            } else if resp.hovered() {
                ui.painter()
                    .rect_filled(cell, CornerRadius::same(8), ctrl_bg);
            }
            ui.painter().text(
                cell.center(),
                Align2::CENTER_CENTER,
                lbl,
                FontId::new(11.5_f32, mono_family()),
                if selected { on_accent() } else { fg },
            );
            if mins == suggested {
                let dot = if selected {
                    on_accent()
                } else {
                    accent_color()
                };
                ui.painter().circle_filled(
                    pos2(cell.right() - 7.0_f32, cell.top() + 6.0_f32),
                    2.0_f32,
                    dot,
                );
                resp = resp.tip("Suggested for this route");
            }
            if resp.clicked() {
                self.choose_minutes(mins);
            }
        }
        ui.add_space(12.0_f32);

        Frame::new()
            .fill(well_bg)
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(12, 8))
            .stroke(Stroke::new(1.0_f32, Color32::from_white_alpha(18)))
            .show(ui, |ui| {
                ui.add(
                    crate::ui::theme::line_edit(&mut self.destination)
                        .frame(egui::Frame::NONE)
                        .text_color(fg)
                        .desired_width(ui.available_width())
                        .hint_text(
                            RichText::new(crate::i18n::say("What will you finish on this flight?"))
                                .color(muted),
                        ),
                );
            });
        if self.destination.is_empty() {
            self.task = None;
        }
        if self.task.is_none() && self.destination.is_empty() {
            for (id, title) in &self.open_tasks {
                let size = vec2(ui.available_width(), 28.0);
                let (row, _) = ui.allocate_exact_size(size, Sense::hover());
                let hit = ui.interact(row, egui::Id::unique(("ff_task", id)), Sense::click());
                if hit.hovered() {
                    ui.painter().rect_filled(row, 8.0, well_bg);
                }
                let middle = row.left_center() + vec2(20.0, 0.0);
                let ring = Stroke::new(1.25, if hit.hovered() { accent_color() } else { muted });
                ui.painter().circle_stroke(middle, 5.5, ring);
                let clip = Rect::from_min_max(row.min, row.max - vec2(8.0, 0.0));
                ui.painter()
                    .with_clip_rect(clip.intersect(ui.clip_rect()))
                    .text(
                        middle + vec2(14.0, 0.0),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::proportional(13.0),
                        if hit.hovered() { fg } else { muted },
                    );
                if hit.clicked() {
                    self.task = Some(*id);
                    self.destination = title.clone();
                }
            }
        }
        ui.add_space(12.0_f32);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0_f32;
            if toggle_chip(
                ui,
                super::icons::IconKind::MusicNote,
                crate::i18n::say("Cabin audio"),
                self.ambient_requested,
                ctrl_bg,
                fg,
                muted,
            )
            .tip("Play a soft cabin hum while you focus")
            .clicked()
            {
                self.ambient_requested = !self.ambient_requested;
            }
            if toggle_chip(
                ui,
                super::icons::IconKind::Clock,
                crate::i18n::say("Mini HUD"),
                self.pure_focus_hud,
                ctrl_bg,
                fg,
                muted,
            )
            .tip("Show a small countdown while the theater is closed")
            .clicked()
            {
                self.pure_focus_hud = !self.pure_focus_hud;
            }
        });

        // Pin the one primary action to the bottom of the card instead of leaving a gap under it.
        let spare = ui.available_height() - BTN_HEIGHT;
        ui.add_space(spare.max(16.0_f32));
        if widgets::full_width_button(
            ui,
            Some(super::icons::IconKind::Ticket),
            crate::i18n::say("Choose seat"),
            true,
            false,
        )
        .clicked()
        {
            self.minutes = self.minutes.clamp(15, 180);
            self.setup_stage = SetupStage::SeatPicker;
        }
    }

    /// `ZRH ···✈··· KIX` header with city names and the great-circle distance.
    fn paint_route_hero(&self, ui: &mut Ui, from_code: &str, to_code: &str, show_km: bool) {
        let bp = BoardingPassPalette::DEFAULT;
        let fg = token_color(bp.shell_fg);
        let muted = token_color(bp.shell_muted);
        let from = self.from_airport();
        let to = self.to_airport();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0_f32), Sense::hover());
        let p = ui.painter();
        let code_font = FontId::new(28.0_f32, semibold_family());
        let left = p.layout_no_wrap(from_code.to_owned(), code_font.clone(), fg);
        let right = p.layout_no_wrap(to_code.to_owned(), code_font, fg);
        let (left_w, right_w, code_h) = (left.size().x, right.size().x, left.size().y);
        p.galley(r.left_top(), left, fg);
        p.galley(pos2(r.right() - right_w, r.top()), right, fg);
        let city_y = r.top() + code_h + 2.0_f32;
        p.text(
            pos2(r.left(), city_y),
            Align2::LEFT_TOP,
            from.city,
            FontId::proportional(11.5_f32),
            muted,
        );
        p.text(
            pos2(r.right(), city_y),
            Align2::RIGHT_TOP,
            to.city,
            FontId::proportional(11.5_f32),
            muted,
        );

        let y = r.top() + code_h * 0.5_f32;
        let x0 = r.left() + left_w + 16.0_f32;
        let x1 = r.right() - right_w - 16.0_f32;
        if x1 - x0 > 48.0_f32 {
            let mid = (x0 + x1) * 0.5_f32;
            let dot = muted.gamma_multiply(0.7_f32);
            let mut x = x0;
            while x <= x1 {
                if (x - mid).abs() > 16.0_f32 {
                    p.circle_filled(pos2(x, y), 1.0_f32, dot);
                }
                x += 6.0_f32;
            }
            super::icons::paint_icon(
                p,
                Rect::from_center_size(pos2(mid, y), Vec2::splat(18.0_f32)),
                super::icons::IconKind::Airplane,
                accent_ink(),
            );
            if show_km {
                p.text(
                    pos2(mid, y + 14.0_f32),
                    Align2::CENTER_TOP,
                    crate::i18n::fill("{} km", &[&(great_circle_km(from, to))]),
                    FontId::new(10.5_f32, mono_family()),
                    muted,
                );
            }
        }
    }

    fn show_seat_picker_stage(
        &mut self,
        _ctx: &egui::Context,
        ui: &mut Ui,
        bp: BoardingPassPalette,
        slide_dx: f32,
    ) {
        let ctrl_bg = token_color(bp.seat_avail);
        ui.add_space(12.0_f32);
        let (hdr_rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 32.0_f32), Sense::hover());
        let left_slot = Rect::from_min_size(
            pos2(
                hdr_rect.left() + 16.0_f32 + slide_dx.max(0.0_f32),
                hdr_rect.top(),
            ),
            Vec2::splat(32.0_f32),
        );
        let right_slot = Rect::from_min_size(
            pos2(hdr_rect.right() - 48.0_f32, hdr_rect.top()),
            Vec2::splat(32.0_f32),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(left_slot), |ui| {
            if round_hud_circle_button(
                ui,
                super::icons::IconKind::ChevronLeft,
                ctrl_bg,
                token_color(bp.shell_fg),
            )
            .clicked()
            {
                self.setup_stage = SetupStage::Destination;
            }
        });
        ui.painter().text(
            hdr_rect.center(),
            Align2::CENTER_CENTER,
            crate::i18n::say("SELECT A SEAT"),
            FontId::new(11.5_f32, semibold_family()),
            token_color(bp.shell_muted),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(right_slot), |ui| {
            if round_hud_circle_button(
                ui,
                super::icons::IconKind::Close,
                ctrl_bg,
                token_color(bp.shell_fg),
            )
            .clicked()
            {
                self.map_expanded = false;
            }
        });

        ui.add_space(8.0_f32);
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0_f32;
            ui.label(
                RichText::new(crate::i18n::fill(
                    "Seat {}  ·  {}",
                    &[&self.seat_code(), &crate::i18n::say(self.seat.label())],
                ))
                .size(14.0_f32)
                .family(semibold_family())
                .color(token_color(bp.shell_fg)),
            );
            ui.add_space(4.0_f32);
            ui.label(
                RichText::new(crate::i18n::say("Tap a seat to change it"))
                    .size(11.5_f32)
                    .color(token_color(bp.shell_muted)),
            );
            ui.add_space(8.0_f32);
            self.paint_fuselage_seat_map(ui, true);
        });
        // One primary action, pinned to the card's bottom edge like the flight-plan stage.
        let spare = ui.available_height() - BTN_HEIGHT - 16.0_f32;
        ui.add_space(spare.max(12.0_f32));
        let row = Rect::from_min_size(
            pos2(ui.max_rect().left() + 16.0_f32, ui.cursor().top()),
            vec2((ui.available_width() - 32.0_f32).max(120.0_f32), BTN_HEIGHT),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
            if widgets::full_width_button(
                ui,
                Some(super::icons::IconKind::Ticket),
                crate::i18n::say("Continue to boarding pass"),
                true,
                false,
            )
            .clicked()
            {
                self.setup_stage = SetupStage::BoardingPass;
                self.card_flipped = false;
            }
        });
    }

    fn show_buckle_up_stage(&mut self, ctx: &egui::Context, ui: &mut Ui, bp: BoardingPassPalette) {
        let now = ctx.input(|i| i.time);
        let t0 = *self.boarding_launch_at.get_or_insert(now);
        let elapsed = (now - t0).max(0.0) as f32;
        let reduced = motion::reduced(ctx);
        let p = if reduced {
            1.0_f32
        } else {
            (elapsed / 0.95_f32).clamp(0.0_f32, 1.0_f32)
        };

        let full = ui.max_rect();
        let paint = ui.painter_at(full);
        paint.rect_filled(full, 0.0_f32, token_color(bp.shell_bg));

        let mid_x = full.center().x;
        let rw_top = full.top() + 56.0_f32;
        let rw_bot = full.bottom() - 108.0_f32;
        let rw = Rect::from_min_max(
            pos2(mid_x - 48.0_f32, rw_top),
            pos2(mid_x + 48.0_f32, rw_bot),
        );
        paint.rect(
            rw,
            CornerRadius::same(16),
            token_color(bp.seat_aisle),
            Stroke::new(1.0_f32, Color32::from_white_alpha(20)),
            egui::StrokeKind::Inside,
        );
        let stripe_shift = (p * 210.0_f32) % 32.0_f32;
        let mut sy = rw.top() + stripe_shift;
        while sy < rw.bottom() - 16.0_f32 {
            paint.rect_filled(
                Rect::from_min_size(pos2(mid_x - 1.5_f32, sy), vec2(3.0_f32, 14.0_f32)),
                2.0_f32,
                Color32::from_white_alpha(120),
            );
            sy += 32.0_f32;
        }
        let ease = motion::EASE_OUT.at(p);
        let plane_y = rw.bottom() - 36.0_f32 - ease * (rw.height() * 0.72_f32);
        let plane_c = pos2(mid_x, plane_y);
        paint.line_segment(
            [pos2(mid_x, rw.bottom() - 16.0_f32), plane_c],
            Stroke::new(2.5_f32, accent_color().gamma_multiply(0.55_f32)),
        );
        paint.circle_filled(plane_c, 26.0_f32, accent_color().gamma_multiply(0.18_f32));
        paint.circle_stroke(
            plane_c,
            26.0_f32,
            Stroke::new(1.0_f32, accent_color().gamma_multiply(0.42_f32)),
        );
        let plane_r = Rect::from_center_size(plane_c, Vec2::splat(26.0_f32 + ease * 6.0_f32));
        super::icons::paint_icon(
            &paint,
            plane_r,
            super::icons::IconKind::Airplane,
            Color32::WHITE,
        );

        paint.text(
            pos2(mid_x, full.bottom() - 64.0_f32),
            Align2::CENTER_CENTER,
            crate::i18n::say("Cleared for takeoff"),
            FontId::new(16.0_f32, semibold_family()),
            token_color(bp.shell_fg),
        );
        paint.text(
            pos2(mid_x, full.bottom() - 40.0_f32),
            Align2::CENTER_CENTER,
            crate::i18n::fill(
                "{}  ·  Seat {}  ·  {} min",
                &[&self.route_short(), &self.seat_code(), &self.minutes],
            ),
            FontId::new(11.5_f32, mono_family()),
            token_color(bp.shell_muted),
        );

        if p >= 1.0_f32 {
            if self.ambient_requested {
                cabin::set_gain(self.ambient_volume);
                self.ambient_sound = cabin::start();
            }
            self.take_off();
            self.setup_stage = SetupStage::Destination;
            self.card_flipped = false;
            self.boarding_launch_at = Some(now);
        } else {
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
        }
    }

    fn show_theater_header(&mut self, ui: &mut Ui, title: &str) {
        let bp = BoardingPassPalette::DEFAULT;
        ui.add_space(12.0_f32);
        let (hdr_rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 32.0_f32), Sense::hover());
        ui.painter().text(
            hdr_rect.center(),
            Align2::CENTER_CENTER,
            title,
            FontId::new(11.5_f32, semibold_family()),
            token_color(bp.shell_muted),
        );
        let in_logbook = self.setup_stage == SetupStage::Logbook;
        if matches!(self.phase, Phase::Ready | Phase::Landed) {
            let slot = Rect::from_min_size(
                pos2(hdr_rect.left() + 16.0, hdr_rect.top()),
                Vec2::splat(32.0),
            );
            let (icon, hint) = if in_logbook {
                (
                    super::icons::IconKind::ChevronLeft,
                    crate::i18n::say("Back"),
                )
            } else {
                (
                    super::icons::IconKind::Bookmark,
                    crate::i18n::say("Logbook"),
                )
            };
            ui.scope_builder(egui::UiBuilder::new().max_rect(slot), |ui| {
                let (fill, ink) = (token_color(bp.seat_avail), token_color(bp.shell_fg));
                if round_hud_circle_button(ui, icon, fill, ink)
                    .tip(hint)
                    .clicked()
                {
                    self.phase = Phase::Ready;
                    self.setup_stage = if in_logbook {
                        SetupStage::Destination
                    } else {
                        SetupStage::Logbook
                    };
                }
            });
        }
        let close_slot = Rect::from_min_size(
            pos2(hdr_rect.right() - 48.0_f32, hdr_rect.top()),
            Vec2::splat(32.0_f32),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(close_slot), |ui| {
            if round_hud_circle_button(
                ui,
                super::icons::IconKind::Close,
                token_color(bp.seat_avail),
                token_color(bp.shell_fg),
            )
            .clicked()
            {
                self.map_expanded = false;
            }
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(crate::i18n::say("Focus Flight (Pomo Flight)"))
            .id_salt("focus-flight")
            .default_open(self.is_active() || !self.log.is_empty())
            .show(ui, |ui| {
                super::surfaces::frame(
                    ui,
                    16,
                    super::surfaces::Elevation::Popover,
                    egui::Margin::same(12),
                    |ui| {
                        let now = Instant::now();
                        let remaining = self.remaining(now);
                        let total_km = great_circle_km(self.from_airport(), self.to_airport());

                        ui.horizontal_wrapped(|ui| {
                            if crate::appearance::show_notesy_mascot() {
                                notesy(ui);
                            }
                            ui.vertical(|ui| {
                                let status = match self.phase {
                                    Phase::Ready => crate::i18n::fill(
                                        "Boarding Pass · {}",
                                        &[&self.flight_number()],
                                    ),
                                    Phase::Flying(_) => crate::i18n::fill(
                                        "In Flight · {}",
                                        &[&self.flight_number()],
                                    ),
                                    Phase::Paused(_) => {
                                        crate::i18n::say("Holding Pattern").to_owned()
                                    }
                                    Phase::Layover { .. } => {
                                        crate::i18n::say("Layover: take a break").to_owned()
                                    }
                                    Phase::Landed => crate::i18n::say("Arrived Safely").to_owned(),
                                };
                                ui.strong(status);
                                let seconds =
                                    remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
                                ui.label(
                                    RichText::new(format!(
                                        "{:02}:{:02}",
                                        seconds / 60,
                                        seconds % 60
                                    ))
                                    .size(22.0_f32)
                                    .monospace()
                                    .strong()
                                    .color(accent_ink()),
                                );
                                ui.weak(crate::i18n::fill(
                                    "{} · {} km · {} · {}",
                                    &[
                                        &self.route_label(),
                                        &total_km,
                                        &self.seat_code(),
                                        &crate::i18n::say(self.intent.label()),
                                    ],
                                ));
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if widgets::hover_slide_button(
                                        ui,
                                        crate::i18n::say("Open Flight Theater"),
                                        true,
                                    )
                                    .clicked()
                                    {
                                        self.map_expanded = true;
                                    }
                                },
                            );
                        });

                        ui.add_space(8.0_f32);
                        if matches!(self.phase, Phase::Ready) {
                            self.show_route_and_seat_picker(ui, false);
                            if !self.log.is_empty() {
                                ui.add_space(6.0_f32);
                                ui.weak(crate::i18n::fill(
                                    "Passport: {} flight(s) · {} total focus min",
                                    &[
                                        &self.log.len(),
                                        &(self.log.iter().map(|f| f.minutes).sum::<u32>()),
                                    ],
                                ));
                            }
                            return;
                        }

                        let goal_lbl = if self.destination.trim().is_empty() {
                            crate::i18n::say(self.intent.label())
                        } else {
                            self.destination.trim()
                        };
                        let progress = (1.0_f32
                            - remaining.as_secs_f32() / self.duration().as_secs_f32())
                        .clamp(0.0_f32, 1.0_f32);
                        let flown_km = (total_km as f32 * progress).round() as u32;
                        ui.label(crate::i18n::fill(
                            "{goal_lbl}  ·  {} ({flown_km} / {total_km} km)",
                            &[&goal_lbl, &self.route_short(), &flown_km, &total_km],
                        ));
                        route(
                            ui,
                            progress,
                            self.from_airport().code,
                            self.to_airport().code,
                        );
                        ui.horizontal(|ui| {
                            match self.phase {
                                Phase::Flying(_) => {
                                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                                    if ui.button(crate::i18n::say("Pause")).clicked() {
                                        self.phase = Phase::Paused(remaining);
                                    }
                                }
                                Phase::Paused(t)
                                    if ui.button(crate::i18n::say("Resume")).clicked() =>
                                {
                                    self.phase = Phase::Flying(now + t);
                                }
                                Phase::Paused(_) => {}
                                _ => {}
                            }
                            ui.checkbox(&mut self.pure_focus_hud, crate::i18n::say("Floating HUD"));
                            if ui
                                .button(if matches!(self.phase, Phase::Landed) {
                                    crate::i18n::say("New flight")
                                } else {
                                    crate::i18n::say("Land early")
                                })
                                .clicked()
                            {
                                self.phase = Phase::Ready;
                                self.setup_stage = SetupStage::Destination;
                                self.card_flipped = false;
                                if self.ambient_sound {
                                    self.ambient_sound = false;
                                    cabin::stop();
                                }
                            }
                        });
                    },
                );
            });
    }

    fn show_route_and_seat_picker(&mut self, ui: &mut Ui, in_theater: bool) {
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                widgets::section_label(ui, "Route & Focus");
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::i18n::say("From"));
                    egui::ComboBox::from_id_salt(("flight_from_airport", in_theater))
                        .selected_text(format!(
                            "{} · {}",
                            self.from_airport().code,
                            self.from_airport().city
                        ))
                        .width(142.0_f32)
                        .show_ui(ui, |ui| {
                            for (i, ap) in AIRPORTS.iter().enumerate() {
                                ui.selectable_value(
                                    &mut self.departure_idx,
                                    i,
                                    format!("{} · {}", ap.code, ap.city),
                                );
                            }
                        });
                    ui.label(crate::i18n::say("To"));
                    egui::ComboBox::from_id_salt(("flight_to_airport", in_theater))
                        .selected_text(format!(
                            "{} · {}",
                            self.to_airport().code,
                            self.to_airport().city
                        ))
                        .width(142.0_f32)
                        .show_ui(ui, |ui| {
                            for (i, ap) in AIRPORTS.iter().enumerate() {
                                if i != self.departure_idx {
                                    ui.selectable_value(
                                        &mut self.destination_idx,
                                        i,
                                        format!("{} · {}", ap.code, ap.city),
                                    );
                                }
                            }
                        });
                });
                ui.add_space(4.0_f32);
                ui.horizontal_wrapped(|ui| {
                    for intent in FocusIntent::ALL {
                        if ui
                            .selectable_label(
                                self.intent == intent,
                                crate::i18n::say(intent.label()),
                            )
                            .clicked()
                        {
                            self.intent = intent;
                        }
                    }
                });
                ui.add_space(4.0_f32);
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::i18n::say("Goal"));
                    ui.add(
                        crate::ui::theme::line_edit(&mut self.destination)
                            .desired_width(190.0_f32)
                            .hint_text(crate::i18n::say("What will you finish?")),
                    );
                });
                ui.add_space(6.0_f32);
                ui.horizontal_wrapped(|ui| {
                    for preset in [15u16, 25, 45, 90] {
                        if ui
                            .selectable_label(self.minutes == preset, format!("{preset}m"))
                            .clicked()
                        {
                            self.minutes = preset;
                        }
                    }
                    let mut min_i = i32::from(self.minutes);
                    if widgets::stepper(ui, ("flight_dur_step", in_theater), &mut min_i, 5, 180, 5)
                    {
                        self.minutes = min_i.clamp(5, 180) as u16;
                    }
                });
                ui.add_space(6.0_f32);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.pure_focus_hud, crate::i18n::say("Floating HUD"));
                    if in_theater {
                        if widgets::hover_slide_button(
                            ui,
                            crate::i18n::say("Issue Boarding Pass"),
                            true,
                        )
                        .clicked()
                        {
                            self.setup_stage = SetupStage::BoardingPass;
                            self.card_flipped = false;
                        }
                    } else if ui
                        .button(crate::i18n::say("Tear Boarding Pass & Take Off"))
                        .clicked()
                    {
                        self.take_off();
                    }
                });
            });

            cols[1].vertical(|ui| {
                widgets::section_label(
                    ui,
                    &crate::i18n::fill("Cabin Seat · {}", &[&crate::i18n::say(self.seat.label())]),
                );
                self.paint_fuselage_seat_map(ui, in_theater);
            });
        });
    }

    fn paint_fuselage_seat_map(&mut self, ui: &mut Ui, in_theater: bool) {
        let bp = BoardingPassPalette::DEFAULT;
        let cab_w = if in_theater { 268.0_f32 } else { 236.0_f32 };
        let cab_h = if in_theater { 276.0_f32 } else { 224.0_f32 };
        let (rect, _) = ui.allocate_exact_size(vec2(cab_w, cab_h), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let p = ui.painter();
        let cx = rect.center().x;
        let fuse_w = if in_theater { 156.0_f32 } else { 138.0_f32 };
        let half_w = fuse_w * 0.5_f32;
        let nose_y = rect.top() + 8.0_f32;
        let shoulder_y = nose_y + 48.0_f32;
        let tail_taper_y = rect.bottom() - 44.0_f32;
        let tail_y = rect.bottom() - 10.0_f32;
        let hull_fill = token_color(bp.seat_aisle);
        let hull_stroke = Stroke::new(1.2_f32, Color32::from_white_alpha(38));
        let wing_fill = token_color(bp.seat_avail);
        let stab_fill = token_color(bp.seat_occupied);
        let engine_fill = token_color(bp.seat_avail).lerp_to_gamma(Color32::WHITE, 0.06_f32);

        // Swept main wings + engine nacelles behind the fuselage
        let wing_root_top = rect.top() + rect.height() * 0.36_f32;
        let wing_root_bot = wing_root_top + 62.0_f32;
        let wing_tip_top = wing_root_top + 38.0_f32;
        let wing_tip_bot = wing_tip_top + 26.0_f32;
        for side in [-1.0_f32, 1.0_f32] {
            let wing_pts = vec![
                pos2(cx + side * (half_w - 4.0_f32), wing_root_top),
                pos2(cx + side * (cab_w * 0.49_f32), wing_tip_top),
                pos2(cx + side * (cab_w * 0.49_f32), wing_tip_bot),
                pos2(cx + side * (half_w - 4.0_f32), wing_root_bot),
            ];
            p.add(egui::Shape::convex_polygon(
                wing_pts,
                wing_fill,
                hull_stroke,
            ));
            // Engine nacelle pod
            let eng_x = cx + side * (half_w + 18.0_f32);
            let eng_r = Rect::from_center_size(
                pos2(eng_x, wing_root_top + 22.0_f32),
                vec2(12.0_f32, 24.0_f32),
            );
            p.rect(
                eng_r,
                CornerRadius::same(4),
                engine_fill,
                hull_stroke,
                egui::StrokeKind::Inside,
            );

            // Rear horizontal tailplane stabilizers
            let stab_top = tail_taper_y + 6.0_f32;
            let stab_pts = vec![
                pos2(cx + side * (half_w * 0.48_f32), stab_top),
                pos2(cx + side * (half_w + 28.0_f32), stab_top + 16.0_f32),
                pos2(cx + side * (half_w + 26.0_f32), stab_top + 28.0_f32),
                pos2(cx + side * (half_w * 0.28_f32), tail_y - 2.0_f32),
            ];
            p.add(egui::Shape::convex_polygon(
                stab_pts,
                stab_fill,
                hull_stroke,
            ));
        }

        // Tapered aerodynamic aircraft fuselage silhouette
        let mut hull = Vec::with_capacity(28);
        // Nose arc (left -> tip -> right)
        for i in 0..=10 {
            let t = i as f32 / 10.0_f32;
            let ang = std::f32::consts::PI * (1.0_f32 - t);
            let x = cx + ang.cos() * half_w;
            let y = shoulder_y - ang.sin() * (shoulder_y - nose_y);
            hull.push(pos2(x, y));
        }
        hull.push(pos2(cx + half_w, tail_taper_y));
        // Tail taper (right -> rear tip -> left)
        for i in 0..=6 {
            let t = i as f32 / 6.0_f32;
            let ang = t * std::f32::consts::PI;
            let x = cx + ang.cos() * (half_w * 0.56_f32);
            let y = tail_taper_y + ang.sin() * (tail_y - tail_taper_y);
            hull.push(pos2(x, y));
        }
        hull.push(pos2(cx - half_w, tail_taper_y));
        p.add(egui::Shape::convex_polygon(hull, hull_fill, hull_stroke));

        // Cockpit windshield panes (left & right swept glass)
        let glass_col = accent_color().gamma_multiply(0.55_f32);
        for side in [-1.0_f32, 1.0_f32] {
            let pane = vec![
                pos2(cx + side * 3.0_f32, nose_y + 12.0_f32),
                pos2(cx + side * 24.0_f32, nose_y + 20.0_f32),
                pos2(cx + side * 21.0_f32, nose_y + 29.0_f32),
                pos2(cx + side * 3.0_f32, nose_y + 23.0_f32),
            ];
            p.add(egui::Shape::convex_polygon(
                pane,
                glass_col,
                Stroke::new(0.8_f32, Color32::from_white_alpha(64)),
            ));
        }

        // Center aisle carpet runner
        let aisle_rect = Rect::from_min_max(
            pos2(cx - 8.0_f32, shoulder_y + 4.0_f32),
            pos2(cx + 8.0_f32, tail_taper_y - 4.0_f32),
        );
        p.rect_filled(
            aisle_rect,
            CornerRadius::same(4),
            Color32::from_white_alpha(10),
        );

        let rows = SEAT_ROWS;
        let top_y = shoulder_y + 6.0_f32;
        let row_h = ((tail_taper_y - top_y - 6.0_f32) / rows as f32).min(26.0_f32);
        let seat_sz = (row_h * 0.78_f32).clamp(14.0_f32, 22.0_f32);
        let inner_r = grid::nested_radius(12.0_f32, 4.0_f32, 1.0_f32);
        let acc = accent_color();
        for r in 1..=rows {
            let cy = top_y + (r as f32 - 0.5_f32) * row_h;
            for (ci, ch) in SEAT_COLS.iter().enumerate() {
                let side_x = if ci < 2 {
                    cx - 12.0_f32 - (2 - ci) as f32 * (seat_sz + 3.0_f32) + seat_sz * 0.5_f32
                } else {
                    cx + 12.0_f32 + (ci - 2) as f32 * (seat_sz + 3.0_f32) + seat_sz * 0.5_f32
                };
                let sr = Rect::from_center_size(pos2(side_x, cy), Vec2::splat(seat_sz));
                let resp = ui.interact(sr, ui.scope_id().with(("seat", r, *ch)), Sense::click());
                let is_sel = self.selected_seat_row == r && self.selected_seat_col == *ch;
                let occupied =
                    !in_theater && (usize::from(r) * 7 + ci * 3).is_multiple_of(5) && !is_sel;
                let fill = if is_sel {
                    acc
                } else if occupied {
                    token_color(bp.seat_occupied)
                } else {
                    token_color(bp.seat_avail)
                };
                let sc = motion::tactile_scale(
                    ui.ctx(),
                    resp.id,
                    resp.hovered(),
                    resp.is_pointer_button_down_on(),
                );
                let draw_r = sr.scale_from_center(sc);
                // Sculpted seat cushion + top headrest bar
                ui.painter().rect_filled(draw_r, inner_r, fill);
                let headrest = Rect::from_min_size(
                    pos2(draw_r.left() + 3.0_f32, draw_r.top() + 1.5_f32),
                    vec2((draw_r.width() - 6.0_f32).max(4.0_f32), 3.0_f32),
                );
                ui.painter().rect_filled(
                    headrest,
                    CornerRadius::same(1),
                    Color32::from_white_alpha(if is_sel { 95 } else { 32 }),
                );
                if is_sel {
                    ui.painter().rect_stroke(
                        draw_r.expand(2.0_f32),
                        inner_r + 1.0_f32,
                        Stroke::new(1.2_f32, Color32::WHITE),
                        egui::StrokeKind::Inside,
                    );
                }
                if !occupied || is_sel {
                    ui.painter().text(
                        draw_r.center() + vec2(0.0_f32, 1.5_f32),
                        Align2::CENTER_CENTER,
                        format!("{r}{ch}"),
                        FontId::monospace((seat_sz * 0.36_f32).clamp(7.0_f32, 9.0_f32)),
                        if is_sel {
                            Color32::WHITE
                        } else {
                            token_color(bp.shell_muted)
                        },
                    );
                }
                if resp.clicked() && !occupied {
                    self.select_seat(r, *ch);
                }
            }
        }
    }

    fn show_boarding_pass_stage(&mut self, ctx: &egui::Context, ui: &mut Ui, slide_dx: f32) {
        let bp = BoardingPassPalette::DEFAULT;
        let shell_bg = token_color(bp.shell_bg);
        let from = self.from_airport();
        let to = self.to_airport();
        let max_r = ui.max_rect();
        let enter_p =
            motion::enter_progress(ctx, egui::Id::unique("bp_stage_enter")).clamp(0.0_f32, 1.0_f32);

        let ctrl_bg = token_color(bp.seat_avail);
        ui.add_space(12.0_f32);
        let (hdr_rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 32.0_f32), Sense::hover());
        let left_slot = Rect::from_min_size(
            pos2(
                hdr_rect.left() + 16.0_f32 + slide_dx.max(0.0_f32),
                hdr_rect.top(),
            ),
            Vec2::splat(32.0_f32),
        );
        let right_slot = Rect::from_min_size(
            pos2(hdr_rect.right() - 48.0_f32, hdr_rect.top()),
            Vec2::splat(32.0_f32),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(left_slot), |ui| {
            if round_hud_circle_button(
                ui,
                super::icons::IconKind::ChevronLeft,
                ctrl_bg,
                token_color(bp.shell_fg),
            )
            .clicked()
            {
                if self.is_active() {
                    self.card_flipped = false;
                } else {
                    self.setup_stage = SetupStage::SeatPicker;
                }
            }
        });
        ui.painter().text(
            hdr_rect.center(),
            Align2::CENTER_CENTER,
            crate::i18n::say("BOARDING PASS"),
            FontId::new(11.5_f32, semibold_family()),
            token_color(bp.shell_muted),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(right_slot), |ui| {
            if round_hud_circle_button(
                ui,
                super::icons::IconKind::Close,
                ctrl_bg,
                token_color(bp.shell_fg),
            )
            .clicked()
            {
                self.map_expanded = false;
                self.card_flipped = false;
            }
        });

        ui.add_space(12.0_f32);
        // Same route header as the flight plan, with the codes arriving on split-flap tiles.
        let left_code = motion::split_flap_text(from.code, enter_p);
        let right_code = motion::split_flap_text(to.code, enter_p);
        let row = Rect::from_min_size(
            pos2(ui.max_rect().left() + 24.0_f32, ui.cursor().top()),
            vec2((ui.available_width() - 48.0_f32).max(160.0_f32), 52.0_f32),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
            self.paint_route_hero(ui, &left_code, &right_code, false);
        });

        ui.add_space(10.0_f32);
        // Tactile vertical Boarding Pass card with cutouts, perforation, 3D tilt, barcode & flip.
        // Boarding happens only through the slide control below, so the ticket has one job: show the pass.
        let ticket_w = (max_r.width() - 48.0_f32).clamp(260.0_f32, 324.0_f32);
        let ticket_h = (max_r.height() - 188.0_f32).clamp(210.0_f32, 300.0_f32);
        let flip_p = motion::tween(
            ctx,
            egui::Id::unique("bp_card_flip"),
            self.card_flipped as u8 as f32,
            0.28_f32,
            motion::EASE_OUT,
        );
        let (flip_sx, show_back) = motion::card_flip_scale_x(flip_p);

        ui.vertical_centered(|ui| {
            let (base_rect, resp) =
                ui.allocate_exact_size(vec2(ticket_w, ticket_h), Sense::click());
            if resp.clicked() {
                self.card_flipped = !self.card_flipped;
            }
            let ptr = ctx.input(|i| i.pointer.hover_pos());
            let tilt = motion::tilt_3d_spring(ctx, egui::Id::unique("bp_tilt"), base_rect, ptr);
            let card_rect = Rect::from_center_size(
                base_rect.center() + vec2(tilt.x * 4.0_f32, tilt.y * 3.0_f32),
                vec2(
                    (base_rect.width() * flip_sx).max(16.0_f32),
                    base_rect.height(),
                ),
            );
            let paint = ui.painter();
            paint.rect_filled(
                card_rect.translate(vec2(0.0_f32, 8.0_f32)),
                CornerRadius::same(20),
                Color32::from_black_alpha(70),
            );
            paint.rect_filled(
                card_rect,
                CornerRadius::same(20),
                token_color(bp.ticket_paper),
            );
            paint.rect_stroke(
                card_rect,
                CornerRadius::same(20),
                Stroke::new(1.0_f32, Color32::from_black_alpha(20)),
                egui::StrokeKind::Inside,
            );

            // Semicircular side notches & dashed perforation at 64% height (Kokonut NOTCH = 10.0 px)
            let perf_y = card_rect.top() + card_rect.height() * 0.64_f32;
            let notch_r = 10.0_f32;
            paint.circle_filled(pos2(card_rect.left(), perf_y), notch_r, shell_bg);
            paint.circle_filled(pos2(card_rect.right(), perf_y), notch_r, shell_bg);
            let dash_stroke = Stroke::new(1.2_f32, token_color(bp.perforation));
            let mut dx = card_rect.left() + 14.0_f32;
            while dx < card_rect.right() - 18.0_f32 {
                paint.line_segment(
                    [
                        pos2(dx, perf_y),
                        pos2((dx + 6.0_f32).min(card_rect.right() - 14.0_f32), perf_y),
                    ],
                    dash_stroke,
                );
                dx += 11.0_f32;
            }

            if flip_sx > 0.22_f32 {
                let ink = token_color(bp.ticket_ink);
                let muted = token_color(bp.ticket_muted);
                let l_col = card_rect.left() + 20.0_f32;
                if !show_back {
                    // Kokonut UI Boarding Pass header: Airline badge + Flight # + live Status Pill
                    let badge_c = pos2(l_col + 10.0_f32, card_rect.top() + 22.0_f32);
                    paint.circle_filled(badge_c, 10.0_f32, ink);
                    super::icons::paint_icon(
                        paint,
                        Rect::from_center_size(badge_c, Vec2::splat(11.0_f32)),
                        super::icons::IconKind::Airplane,
                        token_color(bp.ticket_paper),
                    );
                    paint.text(
                        pos2(l_col + 26.0_f32, card_rect.top() + 22.0_f32),
                        Align2::LEFT_CENTER,
                        crate::i18n::fill("NoteTypeSys  {}", &[&self.flight_number()]),
                        FontId::new(12.5_f32, semibold_family()),
                        ink,
                    );

                    let bp_status = if self.is_active() {
                        super::motion_components::BpStatus::Boarding
                    } else {
                        super::motion_components::BpStatus::OnTime
                    };
                    let (st_bg, st_fg) = bp_status.colors(false);
                    let st_galley = paint.layout_no_wrap(
                        crate::i18n::say(bp_status.label()).to_owned(),
                        FontId::new(10.5_f32, semibold_family()),
                        st_fg,
                    );
                    let st_w = st_galley.size().x + 16.0_f32;
                    let st_rect = Rect::from_min_size(
                        pos2(
                            card_rect.right() - 16.0_f32 - st_w,
                            card_rect.top() + 12.0_f32,
                        ),
                        vec2(st_w, 20.0_f32),
                    );
                    paint.rect_filled(st_rect, CornerRadius::same(8), st_bg);
                    paint.text(
                        st_rect.center(),
                        Align2::CENTER_CENTER,
                        crate::i18n::say(bp_status.label()),
                        FontId::new(10.5_f32, semibold_family()),
                        st_fg,
                    );

                    // Kokonut UI 4-column split-flap grid (Gate / Boards / Seat / Duration)
                    let flap_id = egui::Id::unique("kokonut_bp_flaps");
                    let mut flaps = ctx.data_mut(|d| {
                        d.get_temp::<super::motion_components::FlapTracker>(flap_id)
                            .unwrap_or_default()
                    });
                    let now_local = chrono::Local::now();
                    let board_time = now_local.format("%H:%M").to_string();
                    let gate_code = format!(
                        "B{:02}",
                        (self.departure_idx + self.destination_idx * 3) % 36 + 1
                    );
                    let cols = [
                        (crate::i18n::say("Gate"), gate_code),
                        (crate::i18n::say("Boarding"), board_time),
                        (crate::i18n::say("Seat"), self.seat_code()),
                        (crate::i18n::say("Duration"), format!("{}m", self.minutes)),
                    ];
                    let col_w = (card_rect.width() - 40.0_f32) / 4.0_f32;
                    let grid_y = card_rect.top() + 50.0_f32;
                    let val_font = FontId::new(15.0_f32, mono_family());
                    for (ci, (lbl, val)) in cols.iter().enumerate() {
                        let fx = l_col + ci as f32 * col_w;
                        paint.text(
                            pos2(fx, grid_y),
                            Align2::LEFT_TOP,
                            *lbl,
                            FontId::proportional(10.0_f32),
                            muted,
                        );
                        flaps.paint_flap(
                            ctx,
                            paint,
                            lbl,
                            val,
                            pos2(fx, grid_y + 14.0_f32),
                            &val_font,
                            ink,
                        );
                    }
                    ctx.data_mut(|d| d.insert_temp(flap_id, flaps));

                    paint.text(
                        pos2(l_col, card_rect.top() + 104.0_f32),
                        Align2::LEFT_TOP,
                        crate::i18n::fill(
                            "{}  ·  {} km  ·  Tap card to flip",
                            &[
                                &crate::i18n::say(self.intent.label()),
                                &(great_circle_km(from, to)),
                            ],
                        ),
                        FontId::proportional(10.5_f32),
                        muted,
                    );

                    // Kokonut UI deterministic LCG barcode + passenger stamp
                    let bc_rect = Rect::from_min_max(
                        pos2(l_col, perf_y + 16.0_f32),
                        pos2(card_rect.right() - 104.0_f32, card_rect.bottom() - 14.0_f32),
                    );
                    let seed = format!("{}{}{}", self.flight_number(), from.code, to.code);
                    super::motion_components::paint_kokonut_barcode(
                        paint,
                        bc_rect,
                        &seed,
                        ink.gamma_multiply(0.90_f32),
                    );
                    paint.text(
                        pos2(card_rect.right() - 18.0_f32, perf_y + 16.0_f32),
                        Align2::RIGHT_TOP,
                        crate::i18n::say("Passenger"),
                        FontId::proportional(9.5_f32),
                        muted,
                    );
                    paint.text(
                        pos2(card_rect.right() - 18.0_f32, perf_y + 29.0_f32),
                        Align2::RIGHT_TOP,
                        crate::i18n::say("Focus Pilot"),
                        FontId::new(11.5_f32, semibold_family()),
                        ink,
                    );
                    paint.text(
                        pos2(card_rect.right() - 18.0_f32, perf_y + 45.0_f32),
                        Align2::RIGHT_TOP,
                        now_local.said("%a, %d %b"),
                        FontId::monospace(9.5_f32),
                        muted,
                    );
                } else {
                    paint.text(
                        pos2(l_col, card_rect.top() + 22.0_f32),
                        Align2::LEFT_CENTER,
                        crate::i18n::say("FLIGHT MANIFEST"),
                        FontId::new(11.5_f32, semibold_family()),
                        muted,
                    );
                    let goal = if self.destination.trim().is_empty() {
                        crate::i18n::say(self.intent.label())
                    } else {
                        self.destination.trim()
                    };
                    paint.text(
                        pos2(l_col, card_rect.top() + 56.0_f32),
                        Align2::LEFT_CENTER,
                        goal,
                        FontId::new(14.5_f32, semibold_family()),
                        ink,
                    );
                    paint.text(
                        pos2(l_col, card_rect.top() + 82.0_f32),
                        Align2::LEFT_CENTER,
                        crate::i18n::fill(
                            "Distance: {} km great-circle",
                            &[&(great_circle_km(from, to))],
                        ),
                        FontId::proportional(12.0_f32),
                        muted,
                    );
                    paint.text(
                        pos2(l_col, card_rect.top() + 104.0_f32),
                        Align2::LEFT_CENTER,
                        crate::i18n::fill("Passport flights logged: {}", &[&self.log.len()]),
                        FontId::proportional(12.0_f32),
                        muted,
                    );
                    paint.text(
                        pos2(card_rect.center().x, perf_y + 34.0_f32),
                        Align2::CENTER_CENTER,
                        crate::i18n::say("Click ticket to flip back"),
                        FontId::proportional(11.5_f32),
                        muted,
                    );
                }
            }
        });

        ui.add_space(10.0_f32);
        // Bottom full-width `Tear & Board` pill button
        ui.vertical_centered(|ui| {
            let launch_confirmed = if self.is_active() {
                let btn_w = (max_r.width() - 48.0_f32).clamp(260.0_f32, 324.0_f32);
                let (b_rect, b_resp) =
                    ui.allocate_exact_size(vec2(btn_w, 40.0_f32), Sense::click());
                let sc = motion::tactile_scale(
                    ctx,
                    b_resp.id,
                    b_resp.hovered(),
                    b_resp.is_pointer_button_down_on(),
                );
                let body = b_rect.scale_from_center(sc);
                ui.painter().rect_filled(
                    body,
                    body.height() * 0.5_f32,
                    token_color(bp.ticket_paper),
                );
                ui.painter().text(
                    body.center(),
                    Align2::CENTER_CENTER,
                    crate::i18n::say("Return to Live Map"),
                    FontId::new(14.0_f32, semibold_family()),
                    token_color(bp.ticket_ink),
                );
                b_resp.clicked()
            } else {
                super::kokonut_suite::slide_to_confirm(
                    ui,
                    egui::Id::unique("flight_bp_slide_board"),
                    crate::i18n::say("Slide to board flight"),
                )
            };
            if launch_confirmed {
                if self.is_active() {
                    self.card_flipped = false;
                    self.setup_stage = SetupStage::Destination;
                } else {
                    self.card_flipped = false;
                    self.setup_stage = SetupStage::BuckleUp;
                    self.boarding_launch_at = Some(ctx.input(|i| i.time));
                }
            }
        });
    }

    fn show_live_map_stage(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        pal: FlightPalette,
        bp: BoardingPassPalette,
    ) {
        let now = Instant::now();
        let remaining = self.remaining(now);
        let paused = matches!(self.phase, Phase::Paused(_));
        let layover = matches!(self.phase, Phase::Layover { .. })
            .then(|| self.layover_at())
            .flatten();
        let progress = (1.0_f32 - remaining.as_secs_f32() / self.duration().as_secs_f32())
            .clamp(0.0_f32, 1.0_f32);
        let from = self.from_airport();
        let to = self.to_airport();

        if let Some(t0) = self.boarding_launch_at {
            let elapsed = (ctx.input(|i| i.time) - t0) as f32;
            if elapsed < 0.42_f32 && !motion::reduced(ctx) {
                let (_zscale, _zalpha) = motion::zoom_through_transform(elapsed / 0.42_f32);
                crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
            } else {
                self.boarding_launch_at = None;
            }
        }

        let ink = token_color(bp.shell_fg);
        let muted = token_color(bp.shell_muted);
        let well_bg = token_color(bp.seat_aisle);
        let ctrl_bg = token_color(bp.seat_avail);
        let success_col = token_color(design_palette().success);
        let warn_col = status_warning();

        Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
            // 1. Focus Flight 2.0 Header: Flight Number + Live Status Pill + Give Up / Collapse
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0_f32;
                let (ar, _) = ui.allocate_exact_size(Vec2::splat(16.0_f32), Sense::hover());
                super::icons::paint_icon(
                    ui.painter(),
                    ar,
                    super::icons::IconKind::Airplane,
                    accent_ink(),
                );
                ui.label(
                    RichText::new(self.flight_number())
                        .size(13.5_f32)
                        .family(semibold_family())
                        .color(ink),
                );
                let status_col = if paused { warn_col } else { success_col };
                let status_txt = match layover {
                    Some(place) => crate::i18n::fill("BREAK · {}", &[&place.code]),
                    None if paused => "PAUSED".to_owned(),
                    None => "IN FLIGHT".to_owned(),
                };
                super::widgets::status_pill(ui, &status_txt, status_col);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if round_hud_circle_button(ui, super::icons::IconKind::Minus, ctrl_bg, ink)
                        .tip("Collapse to Mini HUD")
                        .clicked()
                    {
                        self.map_expanded = false;
                        self.pure_focus_hud = true;
                    }
                    let g_label = if self.give_up_confirm {
                        crate::i18n::say("Confirm")
                    } else {
                        crate::i18n::say("Give up")
                    };
                    let g_fill = if self.give_up_confirm {
                        ACCENT_DANGER
                    } else {
                        ctrl_bg
                    };
                    let g_fg = if self.give_up_confirm {
                        Color32::WHITE
                    } else {
                        ink
                    };
                    if hud_pill_button(ui, g_label, g_fill, g_fg).clicked() {
                        if self.give_up_confirm {
                            self.phase = Phase::Ready;
                            self.setup_stage = SetupStage::Destination;
                            self.give_up_confirm = false;
                            if self.ambient_sound {
                                self.ambient_sound = false;
                                cabin::stop();
                            }
                        } else {
                            self.give_up_confirm = true;
                        }
                    }
                });
            });
            ui.add_space(10.0_f32);

            // 2. Rounded Aspect-Ratio-Correct Live Route Map
            let map_w = ui.available_width().max(240.0_f32);
            let map_h = 196.0_f32;
            let (map_rect, _) = ui.allocate_exact_size(vec2(map_w, map_h), Sense::hover());
            let map_paint = ui.painter_at(map_rect);
            paint_stylized_atlas(
                ctx,
                &map_paint,
                map_rect,
                pal,
                from,
                to,
                progress,
                self.follow_plane,
            );
            if let Some(ts) = self.theme_transition_at {
                let dt = (ctx.input(|i| i.time) - ts) as f32;
                if dt < 0.30_f32 && !motion::reduced(ctx) {
                    motion::shape_transition_paint(
                        &map_paint,
                        map_rect,
                        dt / 0.30_f32,
                        token_color(pal.contrail).gamma_multiply(0.28_f32),
                    );
                    crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
                } else {
                    self.theme_transition_at = None;
                }
            }
            map_paint.rect_stroke(
                map_rect,
                CornerRadius::same(16),
                Stroke::new(1.0_f32, Color32::from_white_alpha(28)),
                egui::StrokeKind::Inside,
            );
            ui.add_space(12.0_f32);

            // 3. 4-Stage Milestone Progress Tracker (Nexus UI Order Tracking / Kokonut AI Order Status)
            let mut stages = [
                crate::i18n::say("Departed"),
                crate::i18n::say("Cruising"),
                crate::i18n::say("Approach"),
                crate::i18n::say("Landed"),
            ];
            let active_stage = if progress >= 0.99 {
                3usize
            } else if progress >= 0.75 {
                2usize
            } else if progress >= 0.12 {
                1usize
            } else {
                0usize
            };
            // On a break the clock counts the break, not the flight.
            let clock = match (&self.phase, layover) {
                (Phase::Layover { until, .. }, Some(place)) => {
                    stages[active_stage] = place.city;
                    until.saturating_duration_since(now)
                }
                _ => remaining,
            };
            Frame::new()
                .fill(well_bg)
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::symmetric(16, 12))
                .stroke(Stroke::new(1.0_f32, Color32::from_white_alpha(18)))
                .show(ui, |ui| {
                    let km_total = great_circle_km(from, to);
                    let km_done = motion::count_up_u32(
                        ctx,
                        egui::Id::unique("flight_km_live"),
                        (km_total as f32 * progress).round() as u32,
                        0.25_f32,
                    );
                    let pct = (progress * 100.0_f32).round() as u32;

                    // Same route header as every other stage.
                    self.paint_route_hero(ui, from.code, to.code, false);
                    ui.add_space(8.0_f32);

                    // Live milestone bar
                    let bar_w = ui.available_width().max(180.0_f32);
                    let (bar_rect, _) =
                        ui.allocate_exact_size(vec2(bar_w, 28.0_f32), Sense::hover());
                    let p = ui.painter();
                    let line_y = bar_rect.top() + 8.0_f32;
                    let x0 = bar_rect.left() + 10.0_f32;
                    let x1 = bar_rect.right() - 10.0_f32;
                    p.line_segment(
                        [pos2(x0, line_y), pos2(x1, line_y)],
                        Stroke::new(3.0_f32, Color32::from_white_alpha(26)),
                    );
                    let fill_x = x0 + (x1 - x0) * progress;
                    p.line_segment(
                        [pos2(x0, line_y), pos2(fill_x, line_y)],
                        Stroke::new(3.0_f32, accent_color()),
                    );
                    for (si, lbl) in stages.iter().enumerate() {
                        let sx = x0 + (x1 - x0) * (si as f32 / (stages.len() - 1) as f32);
                        let reached = si <= active_stage;
                        let dot_col = if reached {
                            accent_color()
                        } else {
                            Color32::from_white_alpha(64)
                        };
                        p.circle_filled(
                            pos2(sx, line_y),
                            if si == active_stage { 5.0_f32 } else { 3.5_f32 },
                            dot_col,
                        );
                        let align = if si == 0 {
                            Align2::LEFT_BOTTOM
                        } else if si == stages.len() - 1 {
                            Align2::RIGHT_BOTTOM
                        } else {
                            Align2::CENTER_BOTTOM
                        };
                        p.text(
                            pos2(sx, bar_rect.bottom()),
                            align,
                            *lbl,
                            FontId::proportional(10.0_f32),
                            if si == active_stage { ink } else { muted },
                        );
                    }
                    ui.add_space(8.0_f32);

                    // Countdown odometer + km telemetry
                    ui.horizontal(|ui| {
                        let secs_rem = clock
                            .as_secs()
                            .saturating_add(u64::from(clock.subsec_nanos() != 0));
                        super::nsm::odometer(
                            ui,
                            egui::Id::unique("flight_live_odometer"),
                            secs_rem,
                            secs_rem >= 3600,
                            17.0,
                            ink,
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(crate::i18n::fill(
                                    "{km_done} / {km_total} km · {pct}%",
                                    &[&km_done, &km_total, &pct],
                                ))
                                .size(11.0_f32)
                                .family(mono_family())
                                .color(muted),
                            );
                        });
                    });
                });

            if self.ambient_sound {
                ui.add_space(8.0_f32);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(crate::i18n::say("Cabin audio"))
                            .size(11.5_f32)
                            .color(muted),
                    );
                    if ui
                        .add(
                            widgets::LiquidSlider::new(&mut self.ambient_volume, 0..=100)
                                .text("")
                                .suffix("%")
                                .width(140.0),
                        )
                        .changed()
                    {
                        cabin::set_gain(self.ambient_volume);
                    }
                });
            }

            ui.add_space(10.0_f32);

            // 4. Centered Action Controls Row (no right-edge tooltip clipping!)
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0_f32;
                let p_lbl = match (layover, paused) {
                    (Some(_), _) => crate::i18n::say("Board now"),
                    (None, true) => crate::i18n::say("Resume"),
                    (None, false) => crate::i18n::say("Pause"),
                };
                let next = paused || layover.is_some();
                let p_bg = if next { accent_color() } else { ctrl_bg };
                let p_fg = if next {
                    crate::ui::theme::on_accent()
                } else {
                    ink
                };
                if hud_pill_button(ui, p_lbl, p_bg, p_fg).clicked() {
                    match self.phase {
                        Phase::Flying(_) => self.phase = Phase::Paused(remaining),
                        Phase::Paused(t) | Phase::Layover { left: t, .. } => {
                            self.phase = Phase::Flying(now + t);
                        }
                        _ => {}
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0_f32;
                    let pill_accent = accent_color();
                    if squircle_hud_button(
                        ui,
                        "map_bp",
                        super::icons::IconKind::Ticket,
                        false,
                        ctrl_bg,
                        ink,
                        pill_accent,
                    )
                    .tip("Boarding Pass")
                    .clicked()
                    {
                        self.setup_stage = SetupStage::BoardingPass;
                        self.card_flipped = true;
                    }
                    if squircle_hud_button(
                        ui,
                        "map_thm",
                        super::icons::IconKind::PaletteFun,
                        false,
                        ctrl_bg,
                        ink,
                        pill_accent,
                    )
                    .tip("Atlas Theme")
                    .clicked()
                    {
                        self.cycle_theme();
                        self.theme_transition_at = Some(ctx.input(|i| i.time));
                    }
                    if squircle_hud_button(
                        ui,
                        "map_snd",
                        super::icons::IconKind::MusicNote,
                        self.ambient_sound,
                        ctrl_bg,
                        ink,
                        pill_accent,
                    )
                    .tip("Cabin Audio")
                    .clicked()
                    {
                        if self.ambient_sound {
                            self.ambient_sound = false;
                            cabin::stop();
                        } else {
                            cabin::set_gain(self.ambient_volume);
                            self.ambient_sound = cabin::start();
                        }
                    }
                    if squircle_hud_button(
                        ui,
                        "map_cam",
                        if self.follow_plane {
                            super::icons::IconKind::Compass
                        } else {
                            super::icons::IconKind::Globe
                        },
                        self.follow_plane,
                        ctrl_bg,
                        ink,
                        pill_accent,
                    )
                    .tip("Follow Plane")
                    .clicked()
                    {
                        self.follow_plane = !self.follow_plane;
                    }
                });
            });
        });
    }

    fn show_touchdown_stage(&mut self, ctx: &egui::Context, ui: &mut Ui, bp: BoardingPassPalette) {
        self.show_theater_header(ui, "TOUCHDOWN");
        let pal = design_palette();
        let green = token_color(pal.success);
        ui.add_space(48.0_f32);
        ui.vertical_centered(|ui| {
            let (check_r, _) = ui.allocate_exact_size(Vec2::splat(64.0_f32), Sense::hover());
            let p = motion::tween(
                ctx,
                egui::Id::unique(("touchdown_ok", self.touchdown_gen)),
                1.0_f32,
                0.35_f32,
                motion::EASE_OUT,
            );
            ui.painter()
                .circle_filled(check_r.center(), 28.0_f32, green.gamma_multiply(0.18_f32));
            ui.painter()
                .circle_stroke(check_r.center(), 28.0_f32, Stroke::new(2.0_f32, green));
            motion::paint_drawn_checkmark(
                ui.painter(),
                check_r.center(),
                28.0_f32,
                p,
                green,
                3.0_f32,
            );
            motion::paint_particle_burst(
                ctx,
                ui.painter(),
                check_r.center(),
                self.touchdown_gen,
                accent_color(),
                14,
            );

            ui.add_space(12.0_f32);
            ui.label(
                RichText::new(crate::i18n::fill(
                    "Arrived in {}",
                    &[&(self.to_airport().city)],
                ))
                .size(24.0_f32)
                .family(semibold_family())
                .color(token_color(bp.shell_fg)),
            );
            let km = motion::count_up_u32(
                ctx,
                egui::Id::unique(("td_km", self.touchdown_gen)),
                great_circle_km(self.from_airport(), self.to_airport()),
                0.55_f32,
            );
            let mins = motion::count_up_u32(
                ctx,
                egui::Id::unique(("td_min", self.touchdown_gen)),
                u32::from(self.minutes),
                0.45_f32,
            );
            ui.add_space(6.0_f32);
            ui.label(
                RichText::new(crate::i18n::fill(
                    "{km} km flown  ·  {mins} focus min  ·  Seat {}",
                    &[&km, &mins, &self.seat_code()],
                ))
                .size(14.0_f32)
                .color(token_color(bp.shell_muted)),
            );
            if let Some(last) = self.log.last() {
                ui.add_space(24.0_f32);
                Frame::new()
                    .fill(token_color(bp.seat_aisle))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(16, 12))
                    .stroke(Stroke::new(1.0_f32, Color32::from_white_alpha(18)))
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 48.0_f32).max(160.0_f32));
                        ui.label(
                            RichText::new(&last.goal)
                                .size(13.0_f32)
                                .family(semibold_family())
                                .color(token_color(bp.shell_fg)),
                        );
                        ui.add_space(4.0_f32);
                        let total: u32 = self.log.iter().map(|f| f.minutes).sum();
                        let (hours, rest) = (total / 60, total % 60);
                        let flights = self.log.len();
                        let noun = if flights == 1 {
                            crate::i18n::say("flight")
                        } else {
                            crate::i18n::say("flights")
                        };
                        ui.label(
                            RichText::new(crate::i18n::fill(
                                "Passport  ·  {flights} {noun}  ·  {hours}h {rest}m total",
                                &[&flights, &noun, &hours, &format_args!("{:02}", rest)],
                            ))
                            .size(11.5_f32)
                            .color(token_color(bp.shell_muted)),
                        );
                        let smooth = RichText::new(self.away.words()).size(11.5);
                        ui.label(smooth.color(token_color(bp.shell_muted)));
                    });
            }
            if let Some(task) = self.task {
                ui.add_space(16.0);
                let done = self.task_checked;
                let label = if done {
                    crate::i18n::say("Checked off")
                } else {
                    crate::i18n::say("Check off this task")
                };
                let icon = super::icons::IconKind::Check;
                let (fill, fg) = (token_color(bp.seat_avail), token_color(bp.shell_fg));
                let muted = token_color(bp.shell_muted);
                if toggle_chip(ui, icon, label, done, fill, fg, muted).clicked() && !done {
                    self.task_done = Some(task);
                    self.task_checked = true;
                    motion::pulse(ctx, ui.min_rect(), green);
                }
            }
        });
        let spare = ui.available_height() - BTN_HEIGHT - 16.0_f32;
        ui.add_space(spare.max(16.0_f32));
        let row = Rect::from_min_size(
            pos2(ui.max_rect().left() + 16.0_f32, ui.cursor().top()),
            vec2((ui.available_width() - 32.0_f32).max(120.0_f32), BTN_HEIGHT),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
            if widgets::full_width_button(
                ui,
                Some(super::icons::IconKind::Airplane),
                crate::i18n::say("Book next flight"),
                true,
                false,
            )
            .clicked()
            {
                self.destination.clear();
                self.task = None;
                self.next_flight();
            }
        });
    }
}

/// Formats `total_secs` into `MM:SS` on a stack buffer with zero heap allocations.
fn format_mm_ss_stack(total_secs: u64, buf: &mut [u8; 8]) -> &str {
    let mins = (total_secs / 60).min(999);
    let secs = total_secs % 60;
    let len = if mins >= 100 {
        buf[0] = b'0' + ((mins / 100) % 10) as u8;
        buf[1] = b'0' + ((mins / 10) % 10) as u8;
        buf[2] = b'0' + (mins % 10) as u8;
        buf[3] = b':';
        buf[4] = b'0' + (secs / 10) as u8;
        buf[5] = b'0' + (secs % 10) as u8;
        6
    } else {
        buf[0] = b'0' + (mins / 10) as u8;
        buf[1] = b'0' + (mins % 10) as u8;
        buf[2] = b':';
        buf[3] = b'0' + (secs / 10) as u8;
        buf[4] = b'0' + (secs % 10) as u8;
        5
    };
    std::str::from_utf8(&buf[..len]).unwrap_or("00:00")
}

fn round_hud_circle_button(
    ui: &mut Ui,
    icon: super::icons::IconKind,
    fill: Color32,
    fg: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0_f32), Sense::click());
    let sc = motion::tactile_scale(
        ui.ctx(),
        resp.id,
        resp.hovered(),
        resp.is_pointer_button_down_on(),
    );
    let c = rect.center();
    let rad = 15.0_f32 * sc;
    ui.painter().circle_filled(c, rad, fill.to_opaque());
    ui.painter()
        .circle_stroke(c, rad, Stroke::new(1.0_f32, Color32::from_white_alpha(36)));
    let ir = Rect::from_center_size(c, Vec2::splat(14.0_f32 * sc));
    super::icons::paint_icon(ui.painter(), ir, icon, fg);
    resp
}

fn hud_pill_button(ui: &mut Ui, text: &str, fill: Color32, fg: Color32) -> egui::Response {
    let font = FontId::new(12.5_f32, semibold_family());
    let tw = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), fg)
        .size()
        .x;
    let (rect, resp) = ui.allocate_exact_size(
        vec2((tw + 26.0_f32).max(84.0_f32), 32.0_f32),
        Sense::click(),
    );
    let sc = motion::tactile_scale(
        ui.ctx(),
        resp.id,
        resp.hovered(),
        resp.is_pointer_button_down_on(),
    );
    let r = rect.scale_from_center(sc);
    ui.painter().rect(
        r,
        r.height() * 0.5_f32,
        fill,
        Stroke::new(1.0_f32, Color32::from_white_alpha(24)),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .text(r.center(), Align2::CENTER_CENTER, text, font, fg);
    resp
}

/// Small icon + label pill that reads as on (accent tint) or off (plain well).
fn toggle_chip(
    ui: &mut Ui,
    icon: super::icons::IconKind,
    text: &str,
    on: bool,
    fill: Color32,
    fg: Color32,
    muted: Color32,
) -> egui::Response {
    let font = FontId::new(11.5_f32, semibold_family());
    let tw = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), fg)
        .size()
        .x;
    let (rect, resp) = ui.allocate_exact_size(vec2(tw + 44.0_f32, 28.0_f32), Sense::click());
    let sc = motion::tactile_scale(
        ui.ctx(),
        resp.id,
        resp.hovered(),
        resp.is_pointer_button_down_on(),
    );
    let r = rect.scale_from_center(sc);
    let accent = accent_color();
    let (bg, rim, ink) = if on {
        (
            accent.gamma_multiply(0.22_f32),
            accent.gamma_multiply(0.7_f32),
            fg,
        )
    } else {
        (fill, Color32::from_white_alpha(20), muted)
    };
    ui.painter().rect(
        r,
        r.height() * 0.5_f32,
        bg,
        Stroke::new(1.0_f32, rim),
        egui::StrokeKind::Inside,
    );
    let icon_rect = Rect::from_center_size(
        pos2(r.left() + 18.0_f32, r.center().y),
        Vec2::splat(14.0_f32),
    );
    super::icons::paint_icon(
        ui.painter(),
        icon_rect,
        icon,
        if on { accent } else { muted },
    );
    ui.painter().text(
        pos2(r.left() + 32.0_f32, r.center().y),
        Align2::LEFT_CENTER,
        text,
        font,
        ink,
    );
    resp
}

fn squircle_hud_button(
    ui: &mut Ui,
    salt: &str,
    icon: super::icons::IconKind,
    active: bool,
    glass: Color32,
    ink: Color32,
    accent: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(36.0_f32), Sense::click());
    let sc = motion::tactile_scale(
        ui.ctx(),
        ui.scope_id().with(salt),
        resp.hovered(),
        resp.is_pointer_button_down_on(),
    );
    let r = rect.scale_from_center(sc);
    let corner = grid::nested_radius(16.0_f32, 4.0_f32, 0.0_f32);
    let fill = if active { accent } else { glass };
    let fg = if active {
        crate::ui::theme::on_accent()
    } else {
        ink
    };
    ui.painter().rect(
        r,
        corner,
        fill,
        Stroke::new(1.0_f32, Color32::from_white_alpha(26)),
        egui::StrokeKind::Inside,
    );
    super::icons::paint_icon(
        ui.painter(),
        Rect::from_center_size(r.center(), Vec2::splat(18.0_f32 * sc)),
        icon,
        fg,
    );
    resp
}

const ATLAS_W: usize = 2048;
const ATLAS_H: usize = 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_wakes_when_the_shown_second_changes() {
        for (ms, want) in [(9_300, 304), (9_000, 4), (9_900, 904)] {
            assert_eq!(
                Flight::next_wake(Duration::from_millis(ms)),
                Duration::from_millis(want)
            );
        }
    }

    #[test]
    fn landing_fires_once_logs_passport_and_pause_never_expires() {
        let now = Instant::now();
        let mut f = Flight {
            phase: Phase::Flying(now + Duration::from_secs(5)),
            minutes: 25,
            ..Default::default()
        };
        assert!(!f.arrive(now));
        assert!(f.arrive(now + Duration::from_secs(5)));
        assert_eq!(f.log.len(), 1);
        assert_eq!(f.log[0].minutes, 25);
        assert!(!f.arrive(now + Duration::from_secs(6)));
        f.phase = Phase::Paused(Duration::from_secs(1));
        assert!(!f.arrive(now + Duration::from_secs(99)));
        assert!(great_circle_km(AIRPORTS[0], AIRPORTS[7]) > 9000);
    }

    #[test]
    fn only_a_real_absence_is_turbulence() {
        let now = Instant::now();
        let at = |s: u64| now + Duration::from_secs(s);
        let mut away = Away::default();
        assert!(away.follow(false, at(0)).is_none());
        assert!(away.follow(true, at(10)).is_none(), "a quick look");
        assert!(away.follow(false, at(20)).is_none());
        assert!(away.follow(false, at(100)).is_none());
        assert_eq!(away.follow(true, at(140)), Some(Duration::from_secs(120)));
        assert_eq!(away.words(), "Turbulence once, for 2 minutes");
    }

    #[test]
    fn the_next_flight_starts_where_the_last_one_landed() {
        let mut f = Flight {
            log_loaded: true,
            destination_idx: 27,
            phase: Phase::Flying(Instant::now()),
            ..Default::default()
        };
        assert!(f.arrive(Instant::now()));
        f.next_flight();
        assert_eq!(f.departure_idx, 27);
        assert_ne!(f.destination_idx, 27);
    }

    #[test]
    fn a_long_flight_stops_for_a_break_and_goes_on() {
        let now = Instant::now();
        let mut f = Flight {
            minutes: 90,
            phase: Phase::Flying(now + Duration::from_secs(90 * 60)),
            ..Default::default()
        };
        let later = |m: u64| now + Duration::from_secs(m * 60);
        f.change_planes(later(44));
        assert!(matches!(f.phase, Phase::Flying(_)));
        f.change_planes(later(45));
        assert!(matches!(f.phase, Phase::Layover { .. }));
        assert!(f.is_active() && f.layover_at().is_some());
        assert!(!f.arrive(later(200)), "nobody lands during a break");
        f.change_planes(later(50));
        assert!(matches!(f.phase, Phase::Flying(end) if end == later(95)));
        f.change_planes(later(94));
        assert!(!f.arrive(later(94)) && f.arrive(later(95)));
    }

    #[test]
    fn expanded_airports_seat_sync_and_themes_work() {
        assert_eq!(AIRPORTS[0].code, "ZRH");
        assert_eq!(AIRPORTS[7].code, "NRT");
        assert!(AIRPORTS.iter().any(|a| a.code == "YYZ"));
        assert!(AIRPORTS.iter().any(|a| a.code == "LAS"));
        assert!(AIRPORTS.iter().any(|a| a.code == "LAX"));

        let mut f = Flight::default();
        assert_eq!(f.seat_code(), "3A");
        f.select_seat(1, 'A');
        assert_eq!(f.seat, SeatClass::Cockpit);
        assert_eq!(f.seat_code(), "1A");
        f.select_seat(5, 'C');
        assert_eq!(f.seat, SeatClass::Aisle);
        f.select_seat(6, 'D');
        assert_eq!(f.seat, SeatClass::Window);

        let initial_theme = f.flight_theme;
        let t1 = f.cycle_theme();
        assert_ne!(t1, initial_theme);
        assert_eq!(f.cycle_theme(), FlightTheme::SunsetHorizon);
        assert_eq!(f.cycle_theme(), FlightTheme::ArcticMinimal);
        assert_eq!(f.cycle_theme(), initial_theme);

        // Slerp stays smooth between endpoints.
        let (lat0, lon0) = slerp_lat_lon(AIRPORTS[12], AIRPORTS[13], 0.0);
        let (lat1, lon1) = slerp_lat_lon(AIRPORTS[12], AIRPORTS[13], 1.0);
        assert!((lat0 - AIRPORTS[12].lat).abs() < 0.05 && (lon0 - AIRPORTS[12].lon).abs() < 0.05);
        assert!((lat1 - AIRPORTS[13].lat).abs() < 0.05 && (lon1 - AIRPORTS[13].lon).abs() < 0.05);
    }

    #[test]
    fn stress_world_map_rasterizer_and_5_step_flow() {
        let t0 = Instant::now();
        let pixel_at = |img: &egui::ColorImage, lon: f32, lat: f32| -> Color32 {
            let x = (((lon + 180.0_f32) / 360.0_f32) * (ATLAS_W as f32))
                .round()
                .clamp(0.0, (ATLAS_W - 1) as f32) as usize;
            let y = (((90.0_f32 - lat) / 180.0_f32) * (ATLAS_H as f32))
                .round()
                .clamp(0.0, (ATLAS_H - 1) as f32) as usize;
            img.pixels()[y * ATLAS_W + x]
        };
        for theme in FlightTheme::ALL {
            let pal = FlightPalette::for_theme(theme);
            let img = rasterize_world_atlas(pal);
            assert_eq!(img.resolution(), [ATLAS_W, ATLAS_H]);
            // Verify real continental vs oceanic geography across all 4 themes
            let mid_atlantic = pixel_at(&img, -35.0, 28.0);
            let central_na = pixel_at(&img, -100.0, 42.0);
            let central_eu = pixel_at(&img, 14.0, 50.0);
            let australia = pixel_at(&img, 134.0, -25.0);
            assert_ne!(
                central_na, mid_atlantic,
                "{theme:?} North America must differ from Mid-Atlantic"
            );
            assert_ne!(
                central_eu, mid_atlantic,
                "{theme:?} Europe must differ from Mid-Atlantic"
            );
            assert_ne!(
                australia, mid_atlantic,
                "{theme:?} Australia must differ from Mid-Atlantic"
            );
            let pacific = pixel_at(&img, -145.0, 0.0);
            assert_ne!(
                central_na, pacific,
                "{theme:?} Pacific ocean must differ from landmass"
            );
        }
        println!("BENCH flight_world_atlas_4_themes: {:?}", t0.elapsed());

        // Exercise 5-step flow transitions cleanly
        let mut f = Flight::default();
        assert_eq!(f.setup_stage, SetupStage::Destination);
        f.setup_stage = SetupStage::SeatPicker;
        f.select_seat(2, 'C');
        assert_eq!(f.seat, SeatClass::Cockpit);
        f.setup_stage = SetupStage::BoardingPass;
        f.setup_stage = SetupStage::BuckleUp;
        f.quick_start(25);
        assert!(f.pure_focus_hud);
    }

    /// Drives the real theater through egui with synthetic input: a slow mouse click (press and
    /// release in separate frames) and a touchscreen-style tap (move, press and release in one
    /// frame). Both must reach the swap button and the primary "Choose seat" action.
    #[test]
    fn theater_destination_controls_respond_to_clicks_and_taps() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1366.0, 768.0));
        let ctx = egui::Context::default();
        crate::ui::theme::apply_theme(&ctx);
        let mut time = 0.0_f64;
        let mut f = Flight::default();
        f.open_theater();
        let mut run = |f: &mut Flight, events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let input = egui::RawInput {
                time: Some(time),
                events,
                screen_rect: Some(screen),
                ..Default::default()
            };
            ctx.run_pass(input, |ctx| f.show_floating_hud(ctx))
                .textures_delta
                .clear();
        };
        let press = |pos: Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Let the entrance slide settle.
        for _ in 0..60 {
            run(&mut f, vec![]);
        }

        let work = notesys_design_system::flight_placement::Rect {
            left: 0.0,
            top: 36.0,
            right: 1366.0,
            bottom: 768.0,
        };
        let placed = notesys_design_system::flight_placement::place(work, None, 384.0, 512.0);
        let card = Rect::from_min_max(
            pos2(placed.left, placed.top),
            pos2(placed.right, placed.bottom),
        );

        // Swap (slow click): centred between the two airport pickers.
        let swap = pos2(card.center().x, card.top() + 140.0);
        let (from, to) = (f.departure_idx, f.destination_idx);
        run(&mut f, vec![egui::Event::PointerMoved(swap)]);
        run(&mut f, vec![press(swap, true)]);
        run(&mut f, vec![press(swap, false)]);
        assert_eq!(
            (f.departure_idx, f.destination_idx),
            (to, from),
            "swap button must respond to a click"
        );

        // Choose seat (tap): everything arrives in one frame, like a finger on a touchscreen.
        let cta = pos2(card.center().x, card.bottom() - 32.0);
        run(
            &mut f,
            vec![
                egui::Event::PointerMoved(cta),
                press(cta, true),
                press(cta, false),
            ],
        );
        run(&mut f, vec![]);
        assert_eq!(
            f.setup_stage,
            SetupStage::SeatPicker,
            "Choose seat must respond to a tap"
        );
        assert!(
            f.is_panel_open(),
            "the theater must stay open while choosing a seat"
        );
    }
}
