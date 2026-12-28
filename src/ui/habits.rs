//! Habits: today's round, the week of each habit with its streak, and a year at a glance.

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use egui::{
    Align, Align2, Color32, FontId, Id, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2,
};
use uuid::Uuid;

use super::icons::{IconKind, paint_icon};
use super::spoken::Tip as _;
use super::state::NoteSysApp;
use super::theme::*;
use super::widgets::{action_button, card, dropdown_sized, group, row, segmented, sheet, switch};
use super::{motion, school};
use crate::engine::habits::{COLORS, Day, EVERY_DAY, Habit, Rhythm};
use crate::engine::knowledge_standalone::KnowledgeSpace;
use crate::engine::school as clock;
use crate::i18n::{Said as _, fill, say};

/// What the page is asking.
#[derive(Default)]
pub struct Page {
    edit: Option<Edit>,
    /// Weeks back from this one.
    back: i64,
    /// A round number of days that was reached just now, for NoteBro.
    proud: Option<String>,
    open: Option<Uuid>,
}

struct Edit {
    habit: Habit,
    new: bool,
    time: String,
}

impl Edit {
    fn of(habit: Habit, new: bool) -> Self {
        let time = clock::clock(habit.remind.unwrap_or(19 * 60));
        Self { habit, new, time }
    }
}

fn color(h: &Habit) -> Color32 {
    Color32::from_rgb(h.color[0], h.color[1], h.color[2])
}

fn streak_text(h: &Habit, n: u32) -> String {
    match h.rhythm {
        Rhythm::Days(_) => fill("{n} day in a row¦{n} days in a row", &[&n]),
        Rhythm::PerWeek(_) => fill("{n} week in a row¦{n} weeks in a row", &[&n]),
    }
}

fn rhythm_text(h: &Habit) -> String {
    let mut out = match h.rhythm {
        Rhythm::Days(EVERY_DAY) => say("Every day").to_owned(),
        Rhythm::Days(days) => {
            let on = (0..7).filter(|d| days >> d & 1 == 1);
            let names: Vec<_> = on.map(|d| clock::DAYS[d].to_string()).collect();
            names.join(", ")
        }
        Rhythm::PerWeek(n) => fill("{n} time a week¦{n} times a week", &[&n]),
    };
    if h.times > 1 {
        out = format!("{out}  \u{b7}  {}", fill("{n} times a day", &[&h.times]));
    }
    if let Some(at) = h.remind {
        out = format!("{out}  \u{b7}  {}", clock::clock(at));
    }
    out
}

/// The circle to tick a habit off with: a ring that fills with every time, and a tick at the end.
fn circle(ui: &mut Ui, h: &Habit, day: NaiveDate, size: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let id = Id::unique(("habit_circle", h.id, day));
    let n = h.done.get(&day).copied().unwrap_or(0).min(h.times);
    let part = motion::spring_to(ui.ctx(), id, f32::from(n) / f32::from(h.times), 0.32, 0.72);
    let press = motion::tactile_scale(
        ui.ctx(),
        id.with("press"),
        resp.hovered(),
        resp.is_pointer_button_down_on(),
    );
    let (c, radius, ink) = (r.center(), size * 0.5 * press - 1.0, color(h));
    let p = ui.painter();
    let line = (size * 0.09).max(1.5);
    let done = h.is_done(day);
    if h.on(day) == Day::Off {
        p.circle_filled(c, radius, fill_control());
        let bar = Vec2::new(radius * 0.45, 0.0);
        p.line_segment([c - bar, c + bar], Stroke::new(line, text_muted()));
    } else {
        p.circle_filled(
            c,
            radius,
            ink.gamma_multiply(if resp.hovered() { 0.24 } else { 0.13 }),
        );
        let ring = Stroke::new(1.5_f32, ink.gamma_multiply(0.55));
        p.circle_stroke(c, radius - 0.75, ring);
        if done {
            p.circle_filled(c, radius * part.clamp(0.0, 1.12), ink);
            let mark = Rect::from_center_size(c, Vec2::splat(size * 0.56 * part.clamp(0.0, 1.1)));
            let on = if luma(ink) > 0.62 {
                Color32::BLACK
            } else {
                Color32::WHITE
            };
            paint_icon(p, mark, IconKind::Check, on);
        } else if part > 0.005 {
            let steps = (40.0 * part).ceil().max(2.0) as usize;
            let arc = (0..=steps).map(|i| {
                let a = (i as f32 / steps as f32 * part - 0.25) * std::f32::consts::TAU;
                c + (radius - line * 0.5) * Vec2::angled(a)
            });
            p.add(egui::Shape::line(arc.collect(), Stroke::new(line, ink)));
        }
        if !done && h.times > 1 && size > 28.0 {
            let font = FontId::new(size * 0.34, semibold_family());
            p.text(
                c,
                Align2::CENTER_CENTER,
                format!("{n}/{}", h.times),
                font,
                text_primary(),
            );
        }
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, done, &h.name));
    let when = day.said("%A, %-d %B");
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .tip(when)
}

fn luma(c: Color32) -> f32 {
    let [r, g, b, _] = c.to_array().map(|v| f32::from(v) / 255.0);
    0.299 * r + 0.587 * g + 0.114 * b
}

fn flame(ui: &mut Ui, h: &Habit, today: NaiveDate) {
    let n = h.streak(today);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(54.0, 22.0), Sense::hover());
    let lit = if n > 0 {
        rgb_orange()
    } else {
        text_muted().gamma_multiply(0.6)
    };
    let sign = Rect::from_center_size(pos2(r.left() + 9.0, r.center().y), Vec2::splat(17.0));
    paint_icon(ui.painter(), sign, IconKind::Flame, lit);
    let font = FontId::new(15.0, semibold_family());
    let ink = if n > 0 { text_primary() } else { text_muted() };
    ui.painter().text(
        pos2(sign.right() + 4.0, r.center().y),
        Align2::LEFT_CENTER,
        n.to_string(),
        font,
        ink,
    );
    resp.tip(streak_text(h, n));
}

fn rgb_orange() -> Color32 {
    Color32::from_rgb(255, 128, 20)
}

pub fn page(ui: &mut Ui, app: &mut NoteSysApp) {
    let today = Local::now().date_naive();
    let ks = &mut app.knowledge_space;
    let page = &mut app.school.habits;
    ui.horizontal(|ui| {
        if action_button(ui, Some(IconKind::Plus), say("Habit"), true).clicked() {
            page.edit = Some(Edit::of(Habit::default(), true));
        }
        if ks.habits.is_empty() {
            return;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(page.back > 0, |ui| {
                let next = action_button(ui, Some(IconKind::ChevronRight), "", false);
                page.back -= i64::from(next.tip(say("Next week")).clicked());
            });
            let label = match page.back {
                0 => say("This week").to_owned(),
                1 => say("Last week").to_owned(),
                n => fill("{n} weeks ago", &[&n]),
            };
            school::small(ui, label);
            let before = action_button(ui, Some(IconKind::ChevronLeft), "", false);
            page.back += i64::from(before.tip(say("Previous week")).clicked());
        });
    });
    ui.add_space(12.0);
    if ks.habits.is_empty() {
        first(ui, page);
        return;
    }
    round(ui, ks, today);
    ui.add_space(12.0);
    let monday = today - Duration::days(i64::from(today.weekday().num_days_from_monday()));
    let from = monday - Duration::days(7 * page.back);
    let mut moved = None;
    for i in 0..ks.habits.len() {
        let id = ks.habits[i].id;
        let mut step = 0;
        card(ui, |ui| step = line(ui, ks, page, i, from, today));
        if step != 0 {
            moved = Some((i, step));
        }
        ui.add_space(8.0);
        if page.open == Some(id) {
            card(ui, |ui| year(ui, &ks.habits[i], today));
            ui.add_space(8.0);
        }
    }
    if let Some((i, step)) = moved {
        let to = i.saturating_add_signed(step).min(ks.habits.len() - 1);
        ks.habits.swap(i, to);
        ks.dirty = true;
    }
    if let Some(streak) = page.proud.take() {
        app.notesy
            .say(fill("{streak}! I am proud of you.", &[&streak]), 3.5);
    }
}

/// Before there are any: a few to begin with.
fn first(ui: &mut Ui, page: &mut Page) {
    if super::empty::show(
        ui,
        IconKind::Flame,
        say("Small things, every day"),
        say(
            "Tick off a habit when it is done and watch the streak grow. Days off do not break it.",
        ),
        Some(say("Add a habit")),
    ) {
        page.edit = Some(Edit::of(Habit::default(), true));
    }
    ui.add_space(8.0);
    let ideas = [
        (say("Review flashcards"), 0, Rhythm::Days(EVERY_DAY), 1),
        (say("Read 20 pages"), 4, Rhythm::Days(EVERY_DAY), 1),
        (say("Drink a glass of water"), 5, Rhythm::Days(EVERY_DAY), 8),
        (say("Exercise"), 1, Rhythm::PerWeek(3), 1),
        (say("Learn vocabulary"), 3, Rhythm::Days(0b1_1111), 1),
    ];
    ui.horizontal_wrapped(|ui| {
        for (name, ink, rhythm, times) in ideas {
            if action_button(ui, Some(IconKind::Plus), name, false).clicked() {
                let habit = Habit {
                    name: name.to_owned(),
                    color: COLORS[ink],
                    rhythm,
                    times,
                    ..Habit::default()
                };
                page.edit = Some(Edit::of(habit, true));
            }
        }
    });
}

/// How far today is.
fn round(ui: &mut Ui, ks: &KnowledgeSpace, today: NaiveDate) {
    let wanted = |h: &&Habit| h.is_done(today) || (h.is_due(today) && h.on(today) != Day::Off);
    let all: Vec<&Habit> = ks.habits.iter().filter(wanted).collect();
    let done = all.iter().filter(|h| h.is_done(today)).count();
    let part = done as f32 / all.len().max(1) as f32;
    let shown = motion::spring_to(ui.ctx(), Id::unique("habits_round"), part, 0.45, 0.85);
    card(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            super::widgets::progress_ring(ui, shown.clamp(0.0, 1.0), 46.0, accent_color());
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(3.0);
                let title = match (done, all.len()) {
                    (_, 0) => say("Nothing to do today").to_owned(),
                    (a, b) if a == b => say("All done for today").to_owned(),
                    (a, b) => fill("{a} of {b} done today", &[&a, &b]),
                };
                school::head(ui, &title);
                let best = ks.habits.iter().max_by_key(|h| h.streak(today));
                if let Some((h, n)) = best.map(|h| (h, h.streak(today))).filter(|b| b.1 > 1) {
                    let text = fill(
                        "Longest streak now: {name}, {streak}",
                        &[&h.name, &streak_text(h, n)],
                    );
                    school::small(ui, text);
                } else {
                    school::small(ui, today.said("%A, %-d %B"));
                }
            });
        });
    });
}

/// One habit. Returns by how much it is to be moved.
fn line(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    page: &mut Page,
    i: usize,
    monday: NaiveDate,
    today: NaiveDate,
) -> isize {
    const ONE: f32 = 30.0;
    let mut step = 0;
    let last = ks.habits.len() - 1;
    let h = &mut ks.habits[i];
    let mut changed = false;
    let before = h.streak(today);
    ui.horizontal(|ui| {
        let mark = circle(ui, h, today, 40.0);
        if mark.clicked() {
            h.tap(today);
            changed = true;
            if h.is_done(today) {
                motion::pulse(ui.ctx(), mark.rect, color(h));
            }
        }
        ui.add_space(6.0);
        let days = 7.0 * (ONE + 6.0);
        let wide = (ui.available_width() - days - 110.0).max(90.0);
        let names =
            ui.allocate_ui_with_layout(Vec2::new(wide, 40.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(wide);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(2.0);
                let name = RichText::new(&h.name).size(16.0).family(semibold_family());
                ui.add(egui::Label::new(name.color(text_primary())).truncate());
                let about = RichText::new(rhythm_text(h))
                    .size(12.5)
                    .color(text_secondary());
                ui.add(egui::Label::new(about).truncate());
            });
        let id = Id::unique(("habit_name", h.id));
        let names = ui.interact(names.response.rect, id, Sense::click());
        if names
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            page.open = (page.open != Some(h.id)).then_some(h.id);
        }
        flame(ui, h, today);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let more = action_button(ui, Some(IconKind::MoreDots), "", false);
            egui::Popup::menu(&more).show(|ui| {
                step = menu(ui, h, page, today, (i > 0, i < last), &mut changed);
            });
            ui.spacing_mut().item_spacing.x = 6.0;
            for n in (0..7).rev() {
                let day = monday + Duration::days(n);
                ui.allocate_ui_with_layout(
                    Vec2::new(ONE, 44.0),
                    Layout::top_down(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let ink = if day == today {
                            accent_ink()
                        } else {
                            text_muted()
                        };
                        let name = clock::DAYS[n as usize].to_string();
                        ui.label(RichText::new(name).size(11.0).color(ink));
                        let free = h.on(day) == Day::Free || day > today;
                        let dim = if free { 0.45 } else { 1.0 };
                        ui.scope(|ui| {
                            ui.multiply_opacity(dim);
                            let one = circle(ui, h, day, 24.0);
                            if one.clicked() && day <= today {
                                h.tap(day);
                                changed = true;
                            }
                            if one.secondary_clicked() && day <= today {
                                h.take_off(day);
                                changed = true;
                            }
                        });
                    },
                );
            }
        });
    });
    if changed {
        ks.dirty = true;
        let now = ks.habits[i].streak(today);
        if now > before && matches!(now, 7 | 30 | 50 | 100 | 200 | 365 | 500 | 1000) {
            page.proud = Some(streak_text(&ks.habits[i], now));
        }
    }
    step
}

fn menu(
    ui: &mut Ui,
    h: &mut Habit,
    page: &mut Page,
    today: NaiveDate,
    (up, down): (bool, bool),
    changed: &mut bool,
) -> isize {
    use super::widgets::cmd_row;
    ui.set_width(210.0);
    let mut step = 0;
    if cmd_row(ui, IconKind::Pen, say("Edit\u{2026}"), false).clicked() {
        page.edit = Some(Edit::of(h.clone(), false));
    }
    if cmd_row(ui, IconKind::Calendar, say("Show the year"), false).clicked() {
        page.open = Some(h.id);
    }
    let off = match h.on(today) {
        Day::Off => say("Not a day off"),
        _ => say("Take today off"),
    };
    if cmd_row(ui, IconKind::Pause, off, false).clicked() {
        h.take_off(today);
        *changed = true;
    }
    if up && cmd_row(ui, IconKind::ChevronUp, say("Move up"), false).clicked() {
        step = -1;
    }
    if down && cmd_row(ui, IconKind::ChevronDown, say("Move down"), false).clicked() {
        step = 1;
    }
    step
}

/// The last 53 weeks, one square for each day.
fn year(ui: &mut Ui, h: &Habit, today: NaiveDate) {
    let numbers = [
        (h.streak(today).to_string(), say("Streak now")),
        (h.best(today).to_string(), say("Longest streak")),
        (h.count().to_string(), say("Days done")),
        (
            h.part(today, 30)
                .map_or("\u{2013}".into(), |p| format!("{:.0} %", p * 100.0)),
            say("Last 30 days"),
        ),
    ];
    ui.columns(numbers.len(), |cols| {
        for (ui, (n, what)) in cols.iter_mut().zip(numbers) {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(n)
                        .size(22.0)
                        .family(semibold_family())
                        .color(text_primary()),
                );
                school::small(ui, what);
            });
        }
    });
    ui.add_space(12.0);
    const TOP: f32 = 18.0;
    let step = ((ui.available_width() - 4.0) / 53.0).clamp(6.0, 18.0);
    let size = Vec2::new(53.0 * step, TOP + 7.0 * step);
    let (area, resp) = ui.allocate_exact_size(size, Sense::hover());
    let monday = today - Duration::days(i64::from(today.weekday().num_days_from_monday()));
    let from = monday - Duration::weeks(52);
    let p = ui.painter();
    let (mut month, mut room) = (0, area.left());
    for day in from.iter_days().take_while(|d| *d <= today) {
        let n = (day - from).num_days();
        let at = pos2(
            area.left() + (n / 7) as f32 * step,
            area.top() + TOP + (n % 7) as f32 * step,
        );
        if n % 7 == 0 && day.month() != month {
            month = day.month();
            if at.x >= room && at.x < area.right() - 24.0 {
                let font = FontId::proportional(11.0);
                let r = p.text(
                    pos2(at.x, area.top()),
                    Align2::LEFT_TOP,
                    day.said("%b"),
                    font,
                    text_muted(),
                );
                room = r.right() + 6.0;
            }
        }
        let ink = match h.on(day) {
            Day::Done => color(h),
            Day::Part(n) => color(h).gamma_multiply(0.25 + 0.5 * f32::from(n) / f32::from(h.times)),
            Day::Off => text_muted().gamma_multiply(0.45),
            Day::Open | Day::Free => fill_control(),
        };
        let square = Rect::from_min_size(at, Vec2::splat(step - 2.0));
        p.rect_filled(square, 2, ink);
    }
    let over = resp.hover_pos().and_then(|m: Pos2| {
        let (x, y) = ((m.x - area.left()) / step, (m.y - area.top() - TOP) / step);
        let day = from + Duration::days(x as i64 * 7 + y as i64);
        (y >= 0.0 && day <= today).then_some(day)
    });
    if let Some(day) = over {
        resp.tip(day.said("%A, %-d %B %Y"));
    }
}

/// The sheet for a new or a known habit. Call this every frame.
pub fn sheets(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(mut e) = app.school.habits.edit.take() else {
        return;
    };
    let title = if e.new {
        say("New habit")
    } else {
        say("Habit")
    };
    let h = &mut e.habit;
    let mut gone = false;
    let at = clock::minutes(&e.time);
    let out = sheet(ctx, "habit", title, "Save", 500.0, 560.0, |ui| {
        group(ui, "", "", |ui| {
            row(ui, true, say("Name"), |ui| {
                school::field(ui, &mut h.name, say("Read 20 pages"), 240.0)
            });
            row(ui, false, say("Colour"), |ui| {
                school::swatches(ui, &mut h.color)
            });
        });
        ui.add_space(8.0);
        group(ui, "", "", |ui| {
            row(ui, true, say("How often"), |ui| {
                let kind = match h.rhythm {
                    Rhythm::Days(EVERY_DAY) => 0u8,
                    Rhythm::Days(_) => 1,
                    Rhythm::PerWeek(_) => 2,
                };
                let mut now = kind;
                segmented(
                    ui,
                    &mut now,
                    &[
                        (0, say("Every day")),
                        (1, say("Some days")),
                        (2, say("Per week")),
                    ],
                );
                if now != kind {
                    h.rhythm = match now {
                        0 => Rhythm::Days(EVERY_DAY),
                        1 => Rhythm::Days(0b1_1111),
                        _ => Rhythm::PerWeek(3),
                    };
                }
            });
            match &mut h.rhythm {
                Rhythm::Days(EVERY_DAY) => {}
                Rhythm::Days(days) => row(ui, false, say("Days"), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for d in (0..7).rev() {
                        let on = *days >> d & 1 == 1;
                        let name = clock::DAYS[d].to_string();
                        // At least one day stays.
                        if action_button(ui, None, &name, on).clicked() && *days != 1 << d {
                            *days ^= 1 << d;
                        }
                    }
                }),
                Rhythm::PerWeek(n) => row(ui, false, say("Times a week"), |ui| {
                    let items: Vec<(u8, String)> = (1..=7).map(|n| (n, n.to_string())).collect();
                    let items: Vec<(u8, &str)> = items.iter().map(|(n, t)| (*n, &**t)).collect();
                    let label = n.to_string();
                    dropdown_sized(ui, "habit_week", &label, n, &items, 90.0);
                }),
            }
            row(ui, false, say("Times a day"), |ui| {
                ui.add(egui::DragValue::new(&mut h.times).range(1..=99).speed(0.1));
            });
        });
        ui.add_space(8.0);
        group(ui, "", "", |ui| {
            row(ui, true, say("Remind me"), |ui| {
                let mut on = h.remind.is_some();
                switch(ui, &mut on);
                h.remind = on.then_some(at.unwrap_or(19 * 60));
            });
            if h.remind.is_some() {
                row(ui, false, say("At"), |ui| {
                    school::field(ui, &mut e.time, "19:00", 80.0)
                });
            }
        });
        if h.remind.is_some() {
            ui.add_space(6.0);
            school::small(
                ui,
                say(
                    "Only on days when it is still open. To be reminded while NoteTypeSys is closed, switch on “Remind me when the app is closed” in Settings.",
                ),
            );
        }
        if h.remind.is_some() && at.is_none() {
            ui.add_space(4.0);
            ui.label(
                RichText::new(say("Write the time like 19:30."))
                    .size(13.0)
                    .color(status_danger()),
            );
        }
        if !e.new {
            gone = school::remove_button(ui, say("Delete this habit and its days"));
        }
    });
    let ks = &mut app.knowledge_space;
    if gone {
        if let Some(i) = ks.habits.iter().position(|o| o.id == e.habit.id) {
            let was = ks.habits.remove(i);
            ks.dirty = true;
            let told = fill("“{name}” deleted", &[&was.name]);
            ks.removed_habit = Some((i, was));
            app.notify_undoable(told, super::state::Undo::Habit);
        }
        return;
    }
    let ready = !e.habit.name.trim().is_empty() && (e.habit.remind.is_none() || at.is_some());
    if out.done && ready {
        let mut h = e.habit;
        h.name = h.name.trim().to_owned();
        h.remind = h.remind.and(at);
        h.tidy();
        match ks.habits.iter_mut().find(|o| o.id == h.id) {
            Some(o) => *o = h,
            None => ks.habits.push(h),
        }
        ks.dirty = true;
        return;
    }
    if !out.cancel {
        app.school.habits.edit = Some(e);
    }
}

/// Reminders that came due since the last call.
pub fn due_reminders(ctx: &egui::Context, ks: &KnowledgeSpace) -> Vec<String> {
    if ks.habits.iter().all(|h| h.remind.is_none()) {
        return Vec::new();
    }
    let id = Id::unique("habit_reminders_seen");
    let now = Local::now().naive_local();
    let seen = ctx.data(|d| d.get_temp::<NaiveDateTime>(id));
    let seen = seen.unwrap_or(now - Duration::minutes(1));
    ctx.request_repaint_after(std::time::Duration::from_secs(20));
    if now - seen < Duration::seconds(15) {
        return Vec::new();
    }
    ctx.data_mut(|d| d.insert_temp(id, now));
    let due = |h: &&Habit| {
        let at = h.remind.unwrap_or(0);
        let at = now.date().and_time(NaiveTime::MIN) + Duration::minutes(i64::from(at));
        h.wants_reminder(now.date()) && at > seen && at <= now
    };
    ks.habits
        .iter()
        .filter(due)
        .map(|h| reminder(h, now.date()))
        .collect()
}

/// "Read 20 pages: keep your streak of 6 days".
pub fn reminder(h: &Habit, day: NaiveDate) -> String {
    match h.streak(day) {
        0 => fill("Time for: {name}", &[&h.name]),
        n => fill(
            "Time for: {name}. So far {streak}",
            &[&h.name, &streak_text(h, n)],
        ),
    }
}

/// The tile on the home screen.
pub fn tile(ui: &mut Ui, ks: &mut KnowledgeSpace, today: NaiveDate) {
    if ks.habits.is_empty() {
        ui.label(
            RichText::new(say("Add habits under Study \u{203a} Habits."))
                .size(12.0)
                .color(text_muted()),
        );
        return;
    }
    let mut dirty = false;
    egui::ScrollArea::vertical()
        .id_salt("home_habits")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for h in ks
                .habits
                .iter_mut()
                .filter(|h| h.is_done(today) || h.is_due(today))
            {
                ui.horizontal(|ui| {
                    if circle(ui, h, today, 26.0).clicked() {
                        h.tap(today);
                        dirty = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        flame(ui, h, today);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let name = RichText::new(&h.name).size(13.5).color(text_primary());
                            ui.add(egui::Label::new(name).truncate());
                        });
                    });
                });
            }
        });
    ks.dirty |= dirty;
}
