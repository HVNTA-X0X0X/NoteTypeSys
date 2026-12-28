//! The logbook: every flight, what it adds up to, and a stamp for each place.

use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;
use chrono::{Local, NaiveDate};
use egui::{Align2, CornerRadius, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use notesys_design_system::tokens::BoardingPassPalette;
use serde::{Deserialize, Serialize};

use super::{AIRPORTS, Airport, great_circle_km};
use crate::ui::motion;
use crate::ui::theme::*;

/// A break on the way of a long flight, and how long people focus before one.
pub const BREAK_MINUTES: u16 = 5;
const LEG_MINUTES: u16 = 50;
const KEEP: usize = 5000;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CompletedFlight {
    pub goal: String,
    pub from: String,
    pub to: String,
    pub minutes: u32,
    pub km: u32,
    pub day: NaiveDate,
}

/// Minutes in the air for a distance: half an hour to climb and land, the rest at cruising speed.
/// A session is five minutes at least and three hours at most.
pub fn minutes_for(km: u32) -> u16 {
    let minutes = 12.0 + km as f32 / 14.0;
    ((minutes / 5.0).round() * 5.0).clamp(15.0, 180.0) as u16
}

/// Where a session of `minutes` leads from here: a place at the right distance, best one that has no
/// stamp yet.
pub fn destination_for(from: usize, minutes: u16, log: &[CompletedFlight]) -> usize {
    let start = AIRPORTS[from.min(AIRPORTS.len() - 1)];
    let rate = |a: &Airport| {
        let away = minutes_for(great_circle_km(start, *a)).abs_diff(minutes);
        let been = log.iter().rev().position(|f| f.to == a.code);
        // A visit long ago counts for less than one of last week.
        let been = been.map_or(0, |ago| 12_u32.saturating_sub(ago as u32 / 4).max(4));
        u32::from(away) + been
    };
    let far = (0..AIRPORTS.len()).filter(|&i| i != from);
    far.min_by_key(|&i| rate(&AIRPORTS[i])).unwrap_or(0)
}

/// Minutes flown before each layover. Short flights have none.
pub fn layovers(minutes: u16) -> Vec<u16> {
    let legs = minutes.div_ceil(LEG_MINUTES + 10).max(1);
    (1..legs).map(|i| (minutes * i).div_ceil(legs)).collect()
}

/// The airport nearest to a point on the way.
pub fn nearest(lat: f32, lon: f32, not: [&str; 2]) -> Airport {
    let here = Airport {
        code: "",
        city: "",
        country: "",
        lat,
        lon,
    };
    let others = AIRPORTS.iter().filter(|a| !not.contains(&a.code));
    others
        .min_by_key(|a| great_circle_km(here, **a))
        .copied()
        .unwrap_or(AIRPORTS[0])
}

fn file() -> std::path::PathBuf {
    crate::model::archive::app_data_dir().join("flights.json")
}

pub fn load() -> Vec<CompletedFlight> {
    if cfg!(test) {
        return Vec::new();
    }
    let text = std::fs::read(file()).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

pub fn save(log: &[CompletedFlight]) -> Result<(), String> {
    let text = serde_json::to_vec(log).map_err(|e| e.to_string())?;
    crate::engine::atomic_save::write_atomic_checked(&file(), &text, None).map(|_| ())
}

pub fn add(log: &mut Vec<CompletedFlight>, flight: CompletedFlight) {
    log.push(flight);
    let extra = log.len().saturating_sub(KEEP);
    log.drain(..extra);
}

/// Days in a row up to today. Today may still be open.
pub fn streak(log: &[CompletedFlight], today: NaiveDate) -> u32 {
    let flew = |day: NaiveDate| log.iter().rev().any(|f| f.day == day);
    let mut day = if flew(today) {
        Some(today)
    } else {
        today.pred_opt()
    };
    let mut days = 0;
    while let Some(d) = day.filter(|d| flew(*d)) {
        days += 1;
        day = d.pred_opt();
    }
    days
}

/// Every place once, the newest first, with the day of the first landing.
pub fn stamps(log: &[CompletedFlight]) -> Vec<(Airport, NaiveDate, usize)> {
    let mut out: Vec<(Airport, NaiveDate, usize)> = Vec::new();
    for f in log {
        match out.iter_mut().find(|s| s.0.code == f.to) {
            Some(s) => s.2 += 1,
            None => {
                if let Some(a) = AIRPORTS.iter().find(|a| a.code == f.to) {
                    out.push((*a, f.day, 1));
                }
            }
        }
    }
    out.reverse();
    out
}

/// Focus minutes of each of the last `days` days, today last.
fn by_day(log: &[CompletedFlight], today: NaiveDate, days: u32) -> Vec<(NaiveDate, u32)> {
    let start = today - chrono::Days::new(u64::from(days - 1));
    let mut out: Vec<_> = start
        .iter_days()
        .take(days as usize)
        .map(|d| (d, 0))
        .collect();
    for f in log {
        if let Some(d) = out.iter_mut().find(|d| d.0 == f.day) {
            d.1 += f.minutes;
        }
    }
    out
}

fn long(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => crate::i18n::fill("{m} min", &[&m]),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

pub fn show(ui: &mut Ui, log: &[CompletedFlight]) {
    let bp = BoardingPassPalette::DEFAULT;
    let (ink, muted) = (token_color(bp.shell_fg), token_color(bp.shell_muted));
    let well = token_color(bp.seat_aisle);
    let today = Local::now().date_naive();
    let ctx = ui.ctx().clone();
    let small = |text: String| RichText::new(text).size(12.0).color(muted);
    if log.is_empty() {
        ui.add_space(120.0);
        ui.vertical_centered(|ui| {
            let title = RichText::new(crate::i18n::say("Your first stamp is one flight away"));
            ui.label(title.size(16.0).family(semibold_family()).color(ink));
            ui.add_space(4.0);
            ui.label(small(
                crate::i18n::say("Every finished session is kept here.").to_owned(),
            ));
        });
        return;
    }

    let minutes: u32 = log.iter().map(|f| f.minutes).sum();
    let km: u32 = log.iter().map(|f| f.km).sum();
    let numbers = [
        (long(minutes), crate::i18n::say("in focus")),
        (
            crate::engine::math::format_grouped(f64::from(km)),
            crate::i18n::say("km flown"),
        ),
        (
            streak(log, today).to_string(),
            crate::i18n::say("days in a row"),
        ),
    ];
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let third = row.width() / 3.0;
    for (i, (number, what)) in numbers.iter().enumerate() {
        let x = row.left() + third * i as f32;
        let big = FontId::new(24.0, display_family());
        let p = ui.painter();
        p.text(pos2(x, row.top()), Align2::LEFT_TOP, number, big, ink);
        let font = FontId::proportional(12.0);
        p.text(
            pos2(x, row.top() + 32.0),
            Align2::LEFT_TOP,
            what,
            font,
            muted,
        );
    }
    ui.add_space(16.0);

    // The last two weeks.
    let days = by_day(log, today, 14);
    let most = days.iter().map(|d| d.1).max().unwrap_or(0).max(1);
    let (chart, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
    let base = chart.bottom() - 18.0;
    let step = chart.width() / days.len() as f32;
    let grown = motion::enter_progress(&ctx, egui::Id::unique("flight_logbook"));
    for (i, (day, minutes)) in days.iter().enumerate() {
        let x = chart.left() + step * i as f32;
        let hit = Rect::from_min_max(pos2(x, chart.top()), pos2(x + step, chart.bottom()));
        let over = ui.interact(hit, ui.scope_id().with(("flight_day", i)), Sense::hover());
        let high = (base - chart.top()) * *minutes as f32 / most as f32 * grown.min(1.0);
        let bar = Rect::from_min_max(
            pos2(x + 2.0, base - high.max(2.0)),
            pos2(x + step - 2.0, base),
        );
        let fill = match minutes {
            0 => well,
            _ if over.hovered() => accent_color().lerp_to_gamma(ink, 0.25),
            _ => accent_color(),
        };
        let top = if *minutes == 0 { 1 } else { 4 };
        let corners = CornerRadius {
            nw: top,
            ne: top,
            sw: 0,
            se: 0,
        };
        ui.painter().rect_filled(bar, corners, fill);
        let first = i == 0;
        if first || i + 1 == days.len() {
            let (at, side, text) = if first {
                (hit.left_bottom(), Align2::LEFT_BOTTOM, day.said("%-d %b"))
            } else {
                (
                    hit.right_bottom(),
                    Align2::RIGHT_BOTTOM,
                    crate::i18n::say("Today").to_owned(),
                )
            };
            ui.painter()
                .text(at, side, text, FontId::proportional(11.0), muted);
        }
        over.tip(format!("{}: {}", day.said("%A, %-d %B"), long(*minutes)));
    }
    ui.add_space(20.0);

    let stamps = stamps(log);
    let lands: std::collections::BTreeSet<_> = stamps.iter().map(|s| s.0.country).collect();
    let title = crate::i18n::fill("{} places, {} countries", &[&stamps.len(), &lands.len()]);
    ui.label(
        RichText::new(title)
            .size(14.0)
            .family(semibold_family())
            .color(ink),
    );
    ui.add_space(8.0);
    let columns = (ui.available_width() / 80.0).floor().max(1.0);
    let cell = ui.available_width() / columns;
    for row in stamps.chunks(columns as usize) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 80.0), Sense::hover());
        for (i, (place, day, times)) in row.iter().enumerate() {
            let center = pos2(r.left() + cell * (i as f32 + 0.5), r.center().y);
            stamp(ui, center, place, *day, *times);
        }
    }
    ui.add_space(16.0);

    for f in log.iter().rev().take(12) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let route = if f.from.is_empty() {
            String::new()
        } else {
            format!("{} → {}", f.from, f.to)
        };
        let right = format!("{} · {}", long(f.minutes), f.day.said("%-d %b"));
        let line = Stroke::new(1.0, well);
        p.line_segment([r.left_top(), r.right_top()], line);
        let font = FontId::proportional(12.0);
        let right = p.text(
            r.right_center(),
            Align2::RIGHT_CENTER,
            right,
            font.clone(),
            muted,
        );
        let left = p.with_clip_rect(Rect::from_min_max(
            r.min,
            pos2(right.left() - 8.0, r.bottom()),
        ));
        left.text(
            r.left_top() + vec2(0.0, 5.0),
            Align2::LEFT_TOP,
            &f.goal,
            FontId::new(13.0, semibold_family()),
            ink,
        );
        left.text(
            r.left_bottom() - vec2(0.0, 3.0),
            Align2::LEFT_BOTTOM,
            route,
            font,
            muted,
        );
    }
}

/// A round stamp, a little crooked, always the same way for the same place.
fn stamp(ui: &Ui, center: egui::Pos2, place: &Airport, day: NaiveDate, times: usize) {
    let seed = place
        .code
        .bytes()
        .fold(7_u32, |s, b| s.wrapping_mul(31) + u32::from(b));
    let tilt = ((seed % 100) as f32 / 100.0 - 0.5) * 0.5;
    let inks = [
        accent_color(),
        token_color(design_palette().success),
        token_color(design_palette().warning),
    ];
    let ink = inks[seed as usize % inks.len()].lerp_to_gamma(egui::Color32::WHITE, 0.2);
    let p = ui.painter();
    p.circle_stroke(center, 34.0, Stroke::new(1.5, ink));
    p.circle_stroke(center, 30.0, Stroke::new(0.75, ink.gamma_multiply(0.7)));
    let turned = |text: String, size: f32, family, down: f32| {
        let galley = p.layout_no_wrap(text, FontId::new(size, family), ink);
        let turn = egui::emath::Rot2::from_angle(tilt);
        let at = center + turn * (vec2(0.0, down) - galley.size() * 0.5);
        p.add(egui::epaint::TextShape::new(at, galley, ink).with_angle(tilt));
    };
    turned(place.code.to_owned(), 17.0, display_family(), -2.0);
    turned(place.country.to_owned(), 9.0, semibold_family(), -17.0);
    turned(
        day.format("%d %m %y").to_string(),
        9.0,
        egui::FontFamily::Proportional,
        14.0,
    );
    let hit = Rect::from_center_size(center, vec2(68.0, 68.0));
    let id = ui.scope_id().with(("flight_stamp", place.code));
    let landings = if times == 1 {
        crate::i18n::say("1 landing").to_owned()
    } else {
        crate::i18n::fill("{times} landings", &[&times])
    };
    ui.interact(hit, id, Sense::hover())
        .tip(format!("{}, {landings}", place.city));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flight(to: &str, day: NaiveDate) -> CompletedFlight {
        CompletedFlight {
            to: to.into(),
            minutes: 50,
            day,
            ..Default::default()
        }
    }

    #[test]
    fn the_route_fits_the_session_and_leads_somewhere_new() {
        for minutes in [25, 45, 60, 90, 120] {
            let to = destination_for(0, minutes, &[]);
            let there = minutes_for(great_circle_km(AIRPORTS[0], AIRPORTS[to]));
            assert!(there.abs_diff(minutes) <= 10, "{minutes}: {there}");
        }
        let today = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let first = destination_for(0, 45, &[]);
        let next = destination_for(0, 45, &[flight(AIRPORTS[first].code, today)]);
        assert_ne!(first, next);
    }

    #[test]
    fn long_flights_have_breaks_and_short_ones_none() {
        assert!(layovers(25).is_empty());
        assert!(layovers(60).is_empty());
        assert_eq!(layovers(90), [45]);
        assert_eq!(layovers(120), [60]);
        assert_eq!(layovers(180), [60, 120]);
    }

    #[test]
    fn days_in_a_row_and_stamps() {
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let log = [
            flight("LHR", day(20)),
            flight("CDG", day(24)),
            flight("LHR", day(25)),
        ];
        assert_eq!(streak(&log, day(26)), 2);
        assert_eq!(streak(&log, day(25)), 2);
        assert_eq!(streak(&log, day(27)), 0);
        let stamps = stamps(&log);
        assert_eq!(stamps.len(), 2);
        assert_eq!((stamps[1].0.code, stamps[1].2), ("LHR", 2));
    }
}
