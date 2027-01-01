//! School in the Study section: timetable, exams, grades, study time and things to look up.

use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;
use std::collections::HashMap;
use std::time::{Duration as Wait, Instant};

use chrono::{Datelike, Duration, Local, NaiveDate, Timelike};
use egui::{
    Align, Align2, Color32, FontId, Id, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use uuid::Uuid;

use super::icons::IconKind;
use super::state::{AppScreen, LibrarySection, NoteSysApp};
use super::theme::*;
use super::widgets::{
    action_button, card, check_row, dropdown_sized, group, row, segmented, sheet, value,
};
use crate::engine::elements;
use crate::engine::school::{self as engine, DAYS, Exam, Lesson, Mark, Scale, School, Subject};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Tab {
    #[default]
    Cards,
    Timetable,
    Exams,
    Grades,
    Time,
    Habits,
    LookUp,
}

impl Tab {
    const ALL: [(Self, &'static str); 7] = [
        (Self::Cards, "Cards"),
        (Self::Timetable, "Timetable"),
        (Self::Exams, "Exams"),
        (Self::Grades, "Grades"),
        (Self::Time, "Study time"),
        (Self::Habits, "Habits"),
        (Self::LookUp, "Look up"),
    ];
}

enum Asked {
    Subject(Subject, bool),
    Lesson(Lesson, bool, [String; 2]),
    Exam(Exam, bool, String, String),
    Mark(Uuid, Mark, String),
}

/// How the pages of this section stand, and what they show.
pub struct SchoolPage {
    pub data: School,
    pub tab: Tab,
    pub habits: super::habits::Page,
    asked: Option<Asked>,
    changed: Option<Instant>,
    /// The notebook that time is counted for, since when, and the last sign of life.
    watched: Option<(Uuid, Instant)>,
    alive: Instant,
    days: i64,
    search: String,
    picked: u8,
    look: super::periodic::Look,
    /// Whether the window for looking things up is open beside a document.
    pub reference: bool,
    /// 0 the periodic table, 1 the formula booklet; and the subject of the booklet.
    part: usize,
    subject: usize,
    drawn: HashMap<(&'static str, u32), Option<egui::TextureHandle>>,
}

impl Default for SchoolPage {
    fn default() -> Self {
        Self {
            data: School::load(),
            tab: Tab::Cards,
            habits: Default::default(),
            asked: None,
            changed: None,
            watched: None,
            alive: Instant::now(),
            days: 7,
            search: String::new(),
            reference: false,
            picked: 6,
            look: Default::default(),
            part: 0,
            subject: 0,
            drawn: HashMap::new(),
        }
    }
}

/// Without a key or a pen for this long, nobody is studying.
const AWAY: Wait = Wait::from_secs(150);

impl SchoolPage {
    fn touch(&mut self) {
        self.changed = Some(Instant::now());
    }

    pub fn save_now(&mut self) -> Result<(), String> {
        if self.changed.take().is_some() {
            self.data.save()?;
        }
        Ok(())
    }
}

/// Counts the time in the open notebook and saves what has changed.
pub fn tick(app: &mut NoteSysApp, ctx: &egui::Context) {
    let now = Instant::now();
    let (used, seen) = ctx.input(|i| {
        let used = !i.events.is_empty() || i.pointer.any_down();
        (used, i.focused && i.viewport().minimized != Some(true))
    });
    let open = (app.screen == AppScreen::Workspace && seen)
        .then(|| app.active_doc().map(|d| d.notebook.id))
        .flatten();
    let page = &mut app.school;
    if used {
        page.alive = now;
    }
    let open = open.filter(|_| now - page.alive < AWAY);
    if let Some((id, since)) = page.watched {
        let secs = (now - since).as_secs();
        // A computer that slept did not study.
        if secs >= 20 || open != Some(id) {
            if (1..600).contains(&secs) {
                let day = Local::now().date_naive();
                page.data.spent(day, id, secs as u32);
                page.touch();
            }
            page.watched = open.map(|id| (id, now));
        }
    } else {
        page.watched = open.map(|id| (id, now));
    }
    if page
        .changed
        .is_some_and(|t| now - t > Wait::from_secs(3) || page.watched.is_none())
        && let Err(e) = page.save_now()
    {
        app.notify(crate::i18n::fill(
            "The timetable could not be saved: {e}",
            &[&e],
        ));
    }
}

/// The folders a notebook is in, from the inside out.
fn folders(app: &NoteSysApp, notebook: Uuid) -> Vec<Uuid> {
    let lib = &app.library;
    let mut at = lib
        .notebooks
        .iter()
        .find(|n| n.id == notebook)
        .and_then(|n| n.folder_id);
    let mut out = Vec::new();
    while let Some(id) = at.filter(|id| !out.contains(id)) {
        out.push(id);
        at = lib
            .folders
            .iter()
            .find(|f| f.id == id)
            .and_then(|f| f.parent_id);
    }
    out
}

/// Opens the notebook or folder of a subject, or asks for one.
fn open_subject(app: &mut NoteSysApp, id: Uuid) {
    let Some(subject) = app.school.data.subject(id).cloned() else {
        return;
    };
    for link in &subject.notebooks {
        if app
            .library
            .notebooks
            .iter()
            .any(|n| n.id == *link && !n.trashed)
        {
            app.open_notebook_by_id(*link, None);
            return;
        }
        if app
            .library
            .folders
            .iter()
            .any(|f| f.id == *link && !f.trashed)
        {
            app.screen = AppScreen::Library;
            app.library_ui.section = LibrarySection::Documents;
            app.library_ui.current_folder_id = Some(*link);
            return;
        }
    }
    show(app, Tab::Timetable);
    app.notify(crate::i18n::fill(
        "Choose a notebook for {}",
        &[&subject.name],
    ));
    app.school.asked = Some(Asked::Subject(subject, false));
}

/// Opens the notebook of the lesson that is on, or of the next one.
pub fn open_lesson(app: &mut NoteSysApp) {
    let now = Local::now().naive_local();
    match app.school.data.lesson_at(now).map(|(l, _)| l.subject) {
        Some(subject) => open_subject(app, subject),
        None => {
            show(app, Tab::Timetable);
            app.notify("There is no lesson in the timetable yet");
        }
    }
}

pub fn show(app: &mut NoteSysApp, tab: Tab) {
    app.screen = AppScreen::Library;
    app.library_ui.section = LibrarySection::StudyDecks;
    app.study.quiz_mode = false;
    app.study.selected_deck_id = None;
    app.school.tab = tab;
}

pub fn tabs(ui: &mut Ui, app: &mut NoteSysApp) {
    segmented(ui, &mut app.school.tab, &Tab::ALL);
}

/// The lesson that is on, for the page with the cards.
pub fn now_line(ui: &mut Ui, app: &mut NoteSysApp) {
    let now = Local::now().naive_local();
    let Some((lesson, away)) = app.school.data.lesson_at(now) else {
        return;
    };
    let (subject, room) = (lesson.subject, lesson.room.clone());
    let (from, to) = (lesson.from, lesson.to);
    let Some(name) = app.school.data.subject(subject).map(|s| s.name.clone()) else {
        return;
    };
    let when = match away {
        ..=0 => crate::i18n::fill("Now, until {}", &[&(engine::clock(to))]),
        1..=90 => crate::i18n::fill("In {away} min", &[&away]),
        _ => {
            let day =
                now.date() + Duration::minutes(away + i64::from(now.hour() * 60 + now.minute()));
            match (day - now.date()).num_days() {
                0 => crate::i18n::fill("Today at {}", &[&(engine::clock(from))]),
                1 => crate::i18n::fill("Tomorrow at {}", &[&(engine::clock(from))]),
                _ => crate::i18n::fill("{} at {}", &[&(day.said("%A")), &(engine::clock(from))]),
            }
        }
    };
    let mut go = false;
    card(ui, |ui| {
        ui.horizontal(|ui| {
            dot(ui, color_of(&app.school.data, subject), 10.0);
            ui.label(
                RichText::new(&name)
                    .size(17.0)
                    .family(semibold_family())
                    .color(text_primary()),
            );
            let mut said = when;
            if !room.is_empty() {
                said = format!("{said}  \u{b7}  {room}");
            }
            ui.label(RichText::new(said).color(text_secondary()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                go = action_button(ui, None, crate::i18n::say("Open the notebook"), away <= 10)
                    .clicked();
            });
        });
    });
    if go {
        open_subject(app, subject);
    }
}

fn color_of(s: &School, id: Uuid) -> Color32 {
    s.subject(id).map_or(text_muted(), |s| {
        Color32::from_rgb(s.color[0], s.color[1], s.color[2])
    })
}

fn dot(ui: &mut Ui, color: Color32, size: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().circle_filled(r.center(), size * 0.5, color);
}

pub(super) fn small(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(13.0).color(text_secondary()));
}

pub(super) fn head(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(17.0)
            .family(semibold_family())
            .color(text_primary()),
    );
}

/// One of the pages after the cards.
pub fn page(ui: &mut Ui, app: &mut NoteSysApp) {
    match app.school.tab {
        Tab::Cards => {}
        Tab::Timetable => timetable(ui, app),
        Tab::Exams => exams(ui, app),
        Tab::Grades => grades(ui, app),
        Tab::Time => time(ui, app),
        Tab::Habits => super::habits::page(ui, app),
        Tab::LookUp => look_up(ui, app),
    }
}

// ---------------------------------------------------------------------------------------- Timetable

fn timetable(ui: &mut Ui, app: &mut NoteSysApp) {
    let now = Local::now().naive_local();
    let week = app.school.data.week_of(now.date());
    ui.horizontal(|ui| {
        if action_button(ui, Some(IconKind::Plus), crate::i18n::say("Lesson"), true).clicked() {
            ask_lesson(app, 0, None);
        }
        if action_button(ui, Some(IconKind::Plus), crate::i18n::say("Subject"), false).clicked() {
            ask_subject(app);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut two = app.school.data.week_a.is_some();
            let label = match week {
                0 => crate::i18n::say("Two different weeks").to_owned(),
                w => crate::i18n::fill("This is week {}", &[&(if w == 1 { "A" } else { "B" })]),
            };
            if two
                && action_button(
                    ui,
                    Some(IconKind::Swap),
                    crate::i18n::say("Swap A and B"),
                    false,
                )
                .clicked()
            {
                let turned = app.school.data.week_a.map(|d| d + Duration::days(7));
                app.school.data.week_a = turned;
                app.school.touch();
            }
            if super::widgets::toggle(ui, &mut two, &label).changed() {
                app.school.data.week_a = two.then(|| now.date());
                app.school.touch();
            }
        });
    });
    ui.add_space(12.0);
    if app.school.data.lessons.is_empty() {
        if super::empty::show(
            ui,
            IconKind::Calendar,
            crate::i18n::say("No lessons yet"),
            crate::i18n::say(
                "Put your week in here once. Then the notebook of a lesson is one click away when it begins.",
            ),
            Some(crate::i18n::say("Add a lesson")),
        ) {
            ask_lesson(app, 0, None);
        }
    } else {
        now_line(ui, app);
        ui.add_space(12.0);
        week_grid(ui, app, now);
    }
    ui.add_space(8.0);
    subjects(ui, app);
}

fn week_grid(ui: &mut Ui, app: &mut NoteSysApp, now: chrono::NaiveDateTime) {
    const LEFT: f32 = 48.0;
    const TOP: f32 = 28.0;
    let data = &app.school.data;
    let week = data.week_of(now.date());
    let days = data
        .lessons
        .iter()
        .map(|l| l.day + 1)
        .max()
        .unwrap_or(5)
        .clamp(5, 7);
    let from = data.lessons.iter().map(|l| l.from / 60).min().unwrap_or(8);
    let to = data
        .lessons
        .iter()
        .map(|l| l.to.div_ceil(60))
        .max()
        .unwrap_or(16)
        .max(from + 4);
    let hour = 56.0;
    let size = Vec2::new(
        ui.available_width() - 8.0,
        TOP + f32::from(to - from) * hour,
    );
    let (area, back) = ui.allocate_exact_size(size, Sense::click());
    let wide = (area.width() - LEFT) / f32::from(days);
    let x = |d: u8| area.left() + LEFT + f32::from(d) * wide;
    let y = |m: u16| area.top() + TOP + (f32::from(m) / 60.0 - f32::from(from)) * hour;
    let p = ui.painter().clone();
    let line = Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.7));
    let today = now.weekday().num_days_from_monday() as u8;
    for d in 0..days {
        let color = if d == today {
            accent_ink()
        } else {
            text_secondary()
        };
        let name = DAYS[usize::from(d)].to_string();
        let at = Pos2::new(x(d) + wide * 0.5, area.top() + 10.0);
        p.text(
            at,
            Align2::CENTER_CENTER,
            name,
            FontId::new(13.0, semibold_family()),
            color,
        );
    }
    for h in from..=to {
        p.hline(area.left() + LEFT..=area.right(), y(h * 60), line);
        if h < to {
            let at = Pos2::new(area.left() + LEFT - 10.0, y(h * 60));
            let font = FontId::proportional(11.5);
            p.text(
                at,
                Align2::RIGHT_CENTER,
                crate::i18n::when::chosen_time(h * 60).unwrap_or_else(|| format!("{h}:00")),
                font,
                text_muted(),
            );
        }
    }
    let mut edit = None;
    let mut open = None;
    for l in &data.lessons {
        let Some(subject) = data.subject(l.subject) else {
            continue;
        };
        let other = week != 0 && l.week != 0 && l.week != week;
        // Lessons of the two weeks at the same time stand side by side.
        let halved = l.week != 0
            && data.lessons.iter().any(|o| {
                o.day == l.day && o.week != l.week && o.week != 0 && o.from < l.to && l.from < o.to
            });
        let left = x(l.day)
            + if halved && l.week == 2 {
                wide * 0.5
            } else {
                0.0
            };
        let width = if halved { wide * 0.5 } else { wide };
        let r = Rect::from_min_max(
            Pos2::new(left + 3.0, y(l.from) + 1.0),
            Pos2::new(left + width - 3.0, y(l.to).max(y(l.from) + 20.0) - 1.0),
        );
        let resp = ui.interact(r, Id::unique(("lesson", l.id)), Sense::click());
        let color = color_of(data, l.subject);
        let strong = if other { 0.35 } else { 1.0 };
        let hover = super::motion::hover_fade(ui.ctx(), resp.id, resp.hovered());
        let fill = color.gamma_multiply((0.16 + hover * 0.1) * strong);
        p.rect_filled(r, 8.0, fill);
        let bar = Rect::from_min_size(r.min, Vec2::new(3.5, r.height()));
        p.rect_filled(bar, 2.0, color.gamma_multiply(strong));
        let inner = p.with_clip_rect(r.shrink2(Vec2::new(4.0, 1.0)));
        let ink = text_primary().gamma_multiply(if other { 0.5 } else { 1.0 });
        let at = r.min + Vec2::new(11.0, 5.0);
        let name = FontId::new(13.0, semibold_family());
        inner.text(at, Align2::LEFT_TOP, &subject.name, name, ink);
        let mut under = format!("{} \u{2013} {}", engine::clock(l.from), engine::clock(l.to));
        if !l.room.is_empty() {
            under = format!("{}  \u{b7}  {under}", l.room);
        }
        if l.week != 0 {
            under.push_str(if l.week == 1 { "  A" } else { "  B" });
        }
        let small = FontId::proportional(11.5);
        let ink = text_secondary().gamma_multiply(if other { 0.5 } else { 1.0 });
        inner.text(
            at + Vec2::new(0.0, 17.0),
            Align2::LEFT_TOP,
            under,
            small,
            ink,
        );
        resp.widget_info(|| {
            let name = format!("{} {}", subject.name, engine::clock(l.from));
            egui::WidgetInfo::labeled(egui::Role::Button, true, name)
        });
        if resp.clicked() {
            open = Some(l.subject);
        }
        if resp.secondary_clicked() {
            edit = Some(l.clone());
        }
        resp.tip("Click: open the notebook. Right click: change the lesson.");
    }
    if today < days {
        let m = (now.hour() * 60 + now.minute()) as u16;
        if m >= from * 60 && m <= to * 60 {
            let c = status_danger();
            p.hline(x(today)..=x(today) + wide, y(m), Stroke::new(1.5_f32, c));
            p.circle_filled(Pos2::new(x(today), y(m)), 3.5, c);
        }
    }
    if let Some(at) = back
        .interact_pointer_pos()
        .filter(|_| back.double_clicked())
    {
        let d = ((at.x - area.left() - LEFT) / wide).max(0.0) as u8;
        let m = ((at.y - area.top() - TOP) / hour * 60.0).max(0.0) as u16 + from * 60;
        ask_lesson(app, d.min(days - 1), Some(m / 15 * 15));
    }
    if let Some(id) = open {
        open_subject(app, id);
    }
    if let Some(l) = edit {
        let times = [engine::clock(l.from), engine::clock(l.to)];
        app.school.asked = Some(Asked::Lesson(l, false, times));
    }
}

fn subjects(ui: &mut Ui, app: &mut NoteSysApp) {
    if app.school.data.subjects.is_empty() {
        return;
    }
    let mut edit = None;
    group(ui, "Subjects", "", |ui| {
        for (i, s) in app.school.data.subjects.iter().enumerate() {
            let link = s.notebooks.iter().find_map(|id| name_of(app, *id));
            let said = link.unwrap_or_else(|| crate::i18n::say("No notebook yet").to_owned());
            if super::widgets::nav_row(ui, i == 0, &s.name, &said) {
                edit = Some(s.clone());
            }
        }
    });
    if let Some(s) = edit {
        app.school.asked = Some(Asked::Subject(s, false));
    }
}

fn name_of(app: &NoteSysApp, id: Uuid) -> Option<String> {
    let lib = &app.library;
    let notebook = lib.notebooks.iter().find(|n| n.id == id && !n.trashed);
    notebook.map(|n| n.title.clone()).or_else(|| {
        let folder = lib.folders.iter().find(|f| f.id == id && !f.trashed);
        folder.map(|f| f.name.clone())
    })
}

fn ask_subject(app: &mut NoteSysApp) {
    let n = app.school.data.subjects.len();
    let subject = Subject {
        color: engine::COLORS[n % engine::COLORS.len()],
        ..Subject::default()
    };
    app.school.asked = Some(Asked::Subject(subject, true));
}

fn ask_lesson(app: &mut NoteSysApp, day: u8, from: Option<u16>) {
    let Some(first) = app.school.data.subjects.first().map(|s| s.id) else {
        app.notify("First a subject, then its lessons");
        ask_subject(app);
        return;
    };
    // The next one usually follows the one that was put in last.
    let last = app.school.data.lessons.last().cloned();
    let length = last
        .as_ref()
        .map_or(45, |l| l.to.saturating_sub(l.from).max(5));
    let lesson = Lesson {
        subject: last.as_ref().map_or(first, |l| l.subject),
        day: if from.is_some() {
            day
        } else {
            last.as_ref().map_or(0, |l| l.day)
        },
        from: from
            .or(last.as_ref().map(|l| l.to))
            .unwrap_or(480)
            .min(23 * 60),
        ..Lesson::default()
    };
    let times = [
        engine::clock(lesson.from),
        engine::clock((lesson.from + length).min(23 * 60 + 59)),
    ];
    app.school.asked = Some(Asked::Lesson(lesson, true, times));
}

// ---------------------------------------------------------------------------------------- Exams

fn exams(ui: &mut Ui, app: &mut NoteSysApp) {
    let today = Local::now().date_naive();
    ui.horizontal(|ui| {
        if action_button(ui, Some(IconKind::Plus), crate::i18n::say("Exam"), true).clicked() {
            let Some(first) = app.school.data.subjects.first().map(|s| s.id) else {
                app.notify("First a subject, then its exams");
                ask_subject(app);
                return;
            };
            let exam = Exam {
                subject: first,
                date: today + Duration::days(14),
                ..Exam::default()
            };
            let date = exam.date.to_string();
            app.school.asked = Some(Asked::Exam(exam, true, date, String::new()));
        }
    });
    ui.add_space(12.0);
    if app.school.data.exams.is_empty() {
        super::empty::show(
            ui,
            IconKind::Trophy,
            crate::i18n::say("No exams yet"),
            crate::i18n::say(
                "Say when an exam is and what it is about. You get a plan for every day until then, and it changes by itself when a day goes differently.",
            ),
            None,
        );
        return;
    }
    let plan = app.school.data.plan(today);
    let mut done: Option<(Uuid, u32)> = None;
    let of_today: Vec<_> = plan.sessions.iter().filter(|s| s.day == today).collect();
    card(ui, |ui| {
        ui.set_width(ui.available_width());
        let sum: u32 = of_today.iter().map(|s| s.minutes).sum();
        head(
            ui,
            &match sum {
                0 => crate::i18n::say("Nothing planned for today").to_owned(),
                m => crate::i18n::fill("Today: {}", &[&(engine::length(m))]),
            },
        );
        for s in &of_today {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let Some(exam) = app.school.data.exams.iter().find(|e| e.id == s.exam) else {
                    return;
                };
                dot(ui, color_of(&app.school.data, exam.subject), 9.0);
                ui.label(RichText::new(title_of(&app.school.data, exam)).color(text_primary()));
                let what = if s.topic.is_empty() {
                    crate::i18n::say("Go over everything")
                } else {
                    &s.topic
                };
                small(ui, format!("{}  \u{b7}  {what}", engine::length(s.minutes)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, Some(IconKind::Check), crate::i18n::say("Done"), false)
                        .clicked()
                    {
                        done = Some((s.exam, s.minutes));
                    }
                });
            });
        }
    });
    for (id, minutes) in &plan.short {
        if let Some(exam) = app.school.data.exams.iter().find(|e| e.id == *id) {
            ui.add_space(6.0);
            let text = crate::i18n::fill(
                "{} are missing for {}. Give your days more time below, or do less.",
                &[
                    &(engine::length(*minutes)),
                    &(title_of(&app.school.data, exam)),
                ],
            );
            ui.label(RichText::new(text).size(13.5).color(status_danger()));
        }
    }
    if let Some((id, minutes)) = done
        && let Some(e) = app.school.data.exams.iter_mut().find(|e| e.id == id)
    {
        e.done += minutes;
        app.school.touch();
    }
    ui.add_space(12.0);
    let mut edit = None;
    let mut learnt = None;
    let mut list: Vec<Exam> = app.school.data.exams.clone();
    list.sort_by_key(|e| (e.date < today, e.date));
    for exam in &list {
        let away = (exam.date - today).num_days();
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                dot(ui, color_of(&app.school.data, exam.subject), 10.0);
                head(ui, &title_of(&app.school.data, exam));
                small(
                    ui,
                    match away {
                        ..0 => crate::i18n::fill("was on {}", &[&(exam.date.said("%-d %B"))]),
                        0 => crate::i18n::say("today. Good luck!").to_owned(),
                        1 => "tomorrow".to_owned(),
                        n => crate::i18n::fill(
                            "in {n} days, {}",
                            &[&n, &(exam.date.said("%A, %-d %B"))],
                        ),
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, None, crate::i18n::say("Change"), false).clicked() {
                        edit = Some(exam.clone());
                    }
                    small(
                        ui,
                        crate::i18n::fill(
                            "{} of {}",
                            &[&(engine::length(exam.done)), &(engine::length(exam.needs))],
                        ),
                    );
                });
            });
            ui.add_space(6.0);
            ui.add(
                egui::ProgressBar::new(exam.part())
                    .desired_height(6.0)
                    .fill(color_of(&app.school.data, exam.subject)),
            );
            for (i, (topic, known)) in exam.topics.iter().enumerate() {
                if check_row(ui, i == 0, topic, *known) {
                    learnt = Some((exam.id, i));
                }
            }
            if away > 0 {
                ui.add_space(8.0);
                let mine = plan.sessions.iter().filter(|s| s.exam == exam.id);
                coming(
                    ui,
                    mine,
                    today,
                    exam,
                    color_of(&app.school.data, exam.subject),
                );
            }
        });
        ui.add_space(10.0);
    }
    if let Some((id, i)) = learnt
        && let Some(e) = app.school.data.exams.iter_mut().find(|e| e.id == id)
    {
        e.topics[i].1 ^= true;
        app.school.touch();
    }
    if let Some(e) = edit {
        let date = e.date.to_string();
        app.school.asked = Some(Asked::Exam(e, false, date, String::new()));
    }
    let mut changed = false;
    let about = crate::i18n::say(
        "How long you want to study on each day of the week. The plan uses no more than that.",
    );
    group(ui, "Time for studying", about, |ui| {
        for (i, day) in DAYS.iter().enumerate() {
            let mut m = app.school.data.free[i];
            let name = match day {
                chrono::Weekday::Mon => crate::i18n::say("Monday"),
                chrono::Weekday::Tue => crate::i18n::say("Tuesday"),
                chrono::Weekday::Wed => crate::i18n::say("Wednesday"),
                chrono::Weekday::Thu => crate::i18n::say("Thursday"),
                chrono::Weekday::Fri => crate::i18n::say("Friday"),
                chrono::Weekday::Sat => crate::i18n::say("Saturday"),
                chrono::Weekday::Sun => crate::i18n::say("Sunday"),
            };
            row(ui, i == 0, name, |ui| {
                value(ui, &engine::length(u32::from(m)));
                let slider = super::widgets::LiquidSlider::new(&mut m, 0..=360);
                ui.add(slider.step_by(30.0).show_value(false).width(200.0));
            });
            if m != app.school.data.free[i] {
                app.school.data.free[i] = m;
                changed = true;
            }
        }
    });
    if changed {
        app.school.touch();
    }
}

/// A square for every day until the exam, darker the more there is to do.
fn coming<'a>(
    ui: &mut Ui,
    sessions: impl Iterator<Item = &'a engine::Session>,
    today: NaiveDate,
    exam: &Exam,
    color: Color32,
) {
    let days = (exam.date - today).num_days().clamp(1, 60) as usize;
    let mut minutes = vec![(0u32, String::new()); days];
    for s in sessions {
        if let Some(d) = minutes.get_mut((s.day - today).num_days() as usize) {
            *d = (s.minutes, s.topic.clone());
        }
    }
    let cell = ((ui.available_width() + 4.0) / days as f32).clamp(8.0, 26.0);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(cell * days as f32, 22.0), Sense::hover());
    let hover = resp.hover_pos().map(|p| ((p.x - r.left()) / cell) as usize);
    for (i, (m, _)) in minutes.iter().enumerate() {
        let at = Rect::from_min_size(
            Pos2::new(r.left() + i as f32 * cell, r.top()),
            Vec2::new(cell - 4.0, 18.0),
        );
        let fill = match m {
            0 => fill_soft(),
            m => color.gamma_multiply((0.3 + *m as f32 / 240.0).min(1.0)),
        };
        ui.painter().rect_filled(at, 4.0, fill);
        if hover == Some(i) {
            let line = Stroke::new(1.5_f32, text_primary());
            ui.painter()
                .rect_stroke(at, 4.0, line, egui::StrokeKind::Outside);
        }
    }
    if let Some((i, (m, topic))) = hover.and_then(|i| minutes.get(i).map(|d| (i, d))) {
        let day = (today + Duration::days(i as i64)).said("%A, %-d %B");
        let what = match (*m, topic.is_empty()) {
            (0, _) => "free".to_owned(),
            (m, true) => crate::i18n::fill("{}, go over everything", &[&(engine::length(m))]),
            (m, false) => format!("{}, {topic}", engine::length(m)),
        };
        resp.tip(format!("{day}: {what}"));
    }
}

fn title_of(s: &School, e: &Exam) -> String {
    let subject = s.subject(e.subject).map_or("", |s| s.name.as_str());
    match e.title.trim() {
        "" => subject.to_owned(),
        t => format!("{subject}: {t}"),
    }
}

// ---------------------------------------------------------------------------------------- Grades

fn grades(ui: &mut Ui, app: &mut NoteSysApp) {
    let mut scale = app.school.data.scale;
    ui.horizontal(|ui| {
        if action_button(ui, Some(IconKind::Plus), crate::i18n::say("Subject"), true).clicked() {
            ask_subject(app);
        }
        let name = Scale::ALL
            .iter()
            .find(|s| s.0 == scale)
            .map_or("", |s| crate::i18n::say(s.1));
        dropdown_sized(ui, "grade_scale", name, &mut scale, &Scale::ALL, 190.0);
    });
    if scale != app.school.data.scale {
        app.school.data.scale = scale;
        app.school.touch();
    }
    ui.add_space(12.0);
    if app.school.data.subjects.is_empty() {
        super::empty::show(
            ui,
            IconKind::Trophy,
            crate::i18n::say("No grades yet"),
            crate::i18n::say(
                "Add your subjects and their grades. You see your averages, and what the next test needs.",
            ),
            None,
        );
        return;
    }
    if let Some(a) = app.school.data.average() {
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(number(a))
                        .size(34.0)
                        .family(display_family())
                        .color(text_primary()),
                );
                small(ui, crate::i18n::say("Average over all subjects"));
            });
        });
        ui.add_space(10.0);
    }
    let mut ask = None;
    let mut gone = None;
    let mut edit = None;
    let mut goals: Vec<(Uuid, Option<f64>)> = Vec::new();
    for s in &app.school.data.subjects {
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            let average = s.average();
            ui.horizontal(|ui| {
                dot(ui, color_of(&app.school.data, s.id), 10.0);
                head(ui, &s.name);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if action_button(ui, None, crate::i18n::say("Change"), false).clicked() {
                        edit = Some(s.clone());
                    }
                    if action_button(ui, Some(IconKind::Plus), crate::i18n::say("Grade"), false)
                        .clicked()
                    {
                        ask = Some(s.id);
                    }
                    if let Some(a) = average {
                        let ink = if scale.passes(a) {
                            text_primary()
                        } else {
                            status_danger()
                        };
                        let text = RichText::new(number(a))
                            .size(20.0)
                            .family(semibold_family());
                        ui.label(text.color(ink));
                    }
                });
            });
            if s.marks.is_empty() {
                return;
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for (i, m) in s.marks.iter().enumerate() {
                    let mut text = number(m.value);
                    if (m.weight - 1.0).abs() > 1e-6 {
                        text = format!("{text}  \u{d7}{}", number(m.weight));
                    }
                    let chip = super::widgets::tool_chip(ui, &text, false);
                    let name = if m.name.is_empty() {
                        crate::i18n::say("Grade")
                    } else {
                        &m.name
                    };
                    if chip
                        .tip(crate::i18n::fill("{name}. Click to remove.", &[&name]))
                        .clicked()
                    {
                        gone = Some((s.id, i));
                    }
                }
            });
            ui.add_space(6.0);
            let (worst, best, _) = scale.marks();
            let mut goal = s.goal.unwrap_or_else(|| {
                let a = average.unwrap_or((worst + best) / 2.0);
                let step = (best - worst) / 10.0;
                ((a + step) * 2.0).round() / 2.0
            });
            goal = goal.clamp(worst.min(best), worst.max(best));
            let was = goal;
            ui.horizontal(|ui| {
                small(ui, crate::i18n::say("Goal"));
                let step = if (best - worst).abs() > 30.0 {
                    1.0
                } else {
                    0.1
                };
                let range = worst.min(best)..=worst.max(best);
                let slider = super::widgets::LiquidSlider::new(&mut goal, range);
                ui.add(slider.step_by(step).fixed_decimals(1).width(160.0));
                if let Some(need) = s.needed(goal, 1.0) {
                    let easy = if best > worst {
                        need <= worst
                    } else {
                        need >= worst
                    };
                    small(
                        ui,
                        if easy {
                            crate::i18n::say("You reach it whatever the next grade is").to_owned()
                        } else if scale.holds(need) {
                            crate::i18n::fill("The next grade has to be {}", &[&(number(need))])
                        } else {
                            let two = s.needed(goal, 2.0).filter(|n| scale.holds(*n));
                            match two {
                                Some(n) => crate::i18n::fill(
                                    "Not with one grade; two times {} would do",
                                    &[&(number(n))],
                                ),
                                None => crate::i18n::say("Out of reach with the next two grades")
                                    .to_owned(),
                            }
                        },
                    );
                }
            });
            if (goal - was).abs() > 1e-9 {
                goals.push((s.id, Some(goal)));
            }
        });
        ui.add_space(10.0);
    }
    for (id, goal) in goals {
        if let Some(s) = app.school.data.subjects.iter_mut().find(|s| s.id == id) {
            s.goal = goal;
        }
        app.school.touch();
    }
    if let Some((id, i)) = gone {
        if let Some(s) = app.school.data.subjects.iter_mut().find(|s| s.id == id) {
            s.marks.remove(i);
        }
        app.school.touch();
    }
    if let Some(id) = ask {
        app.school.asked = Some(Asked::Mark(id, Mark::default(), String::new()));
    }
    if let Some(s) = edit {
        app.school.asked = Some(Asked::Subject(s, false));
    }
}

/// Two places after the point at most.
fn number(v: f64) -> String {
    let text = format!("{v:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

// ---------------------------------------------------------------------------------------- Time

fn time(ui: &mut Ui, app: &mut NoteSysApp) {
    let today = Local::now().date_naive();
    segmented(
        ui,
        &mut app.school.days,
        &[
            (7, crate::i18n::say("7 days")),
            (30, crate::i18n::say("30 days")),
            (365, crate::i18n::say("A year")),
        ],
    );
    ui.add_space(12.0);
    let from = today - Duration::days(app.school.days - 1);
    let sums = app
        .school
        .data
        .time_by_subject(from, today, |id| folders(app, id));
    let all: u32 = sums.iter().map(|s| s.1).sum();
    if all == 0 {
        super::empty::show(
            ui,
            IconKind::Clock,
            crate::i18n::say("Nothing counted yet"),
            crate::i18n::say(
                "The time you write in a notebook is counted by itself. It stays on this computer.",
            ),
            None,
        );
        return;
    }
    card(ui, |ui| {
        ui.set_width(ui.available_width());
        head(ui, &engine::length(all));
        small(
            ui,
            crate::i18n::fill(
                "{} a day on average",
                &[&(engine::length(all / app.school.days as u32))],
            ),
        );
        ui.add_space(12.0);
        if app.school.days <= 30 {
            day_bars(ui, app, from, today);
        }
    });
    let most = sums.first().map_or(1, |s| s.1).max(1) as f32;
    let about = crate::i18n::say(
        "Counted while you write, draw or type in a notebook, and stopped after two and a half minutes without. A notebook counts for the subject it belongs to, or the folder it is in.",
    );
    group(ui, "By subject", about, |ui| {
        for (i, (subject, minutes)) in sums.iter().enumerate() {
            let s = subject.and_then(|id| app.school.data.subject(id));
            let name = s.map_or(crate::i18n::say("Other notebooks"), |s| s.name.as_str());
            row(ui, i == 0, name, |ui| {
                value(ui, &engine::length(*minutes));
                let color = s.map_or(text_muted(), |s| color_of(&app.school.data, s.id));
                let (r, _) = ui.allocate_exact_size(Vec2::new(220.0, 8.0), Sense::hover());
                let wide = r.width() * *minutes as f32 / most;
                let bar = Rect::from_min_max(Pos2::new(r.right() - wide, r.top()), r.max);
                ui.painter().rect_filled(bar, 4.0, color);
            });
        }
    });
}

fn day_bars(ui: &mut Ui, app: &NoteSysApp, from: NaiveDate, today: NaiveDate) {
    let days = (today - from).num_days() + 1;
    let data = &app.school.data;
    let of = |d: NaiveDate| data.time_by_subject(d, d, |id| folders(app, id));
    let list: Vec<_> = (0..days).map(|n| of(from + Duration::days(n))).collect();
    let sum = |d: &[(Option<Uuid>, u32)]| d.iter().map(|s| s.1).sum::<u32>();
    let top = list.iter().map(|d| sum(d)).max().unwrap_or(0).max(30) as f32;
    let cell = ((ui.available_width() - 8.0) / days as f32).min(90.0);
    let size = Vec2::new(cell * days as f32, 130.0);
    let (r, resp) = ui.allocate_exact_size(size, Sense::hover());
    let hover = resp.hover_pos().map(|p| ((p.x - r.left()) / cell) as usize);
    for (i, d) in list.iter().enumerate() {
        let x = r.left() + i as f32 * cell;
        let wide = (cell - 6.0).clamp(3.0, 34.0);
        let left = x + (cell - wide) * 0.5;
        let mut y = r.bottom() - 20.0;
        let floor = Rect::from_min_max(Pos2::new(left, y), Pos2::new(left + wide, y + 2.0));
        ui.painter().rect_filled(floor, 1.0, fill_soft());
        for (subject, m) in d {
            let tall = *m as f32 / top * 104.0;
            let bar = Rect::from_min_max(Pos2::new(left, y - tall), Pos2::new(left + wide, y));
            let color = subject.map_or(text_muted(), |s| color_of(data, s));
            let color = if hover == Some(i) {
                color
            } else {
                color.gamma_multiply(0.85)
            };
            ui.painter().rect_filled(bar, 3.0, color);
            y -= tall + 1.5;
        }
        let day = from + Duration::days(i as i64);
        if days <= 7 || day.weekday() == chrono::Weekday::Mon {
            let name = if days <= 7 {
                day.said("%a")
            } else {
                day.said("%-d.%-m.")
            };
            ui.painter().text(
                Pos2::new(x + cell * 0.5, r.bottom() - 6.0),
                Align2::CENTER_CENTER,
                name.to_string(),
                FontId::proportional(11.0),
                if day == today {
                    accent_ink()
                } else {
                    text_muted()
                },
            );
        }
    }
    if let Some(i) = hover.filter(|i| *i < list.len()) {
        let day = (from + Duration::days(i as i64)).said("%A, %-d %B");
        let mut text = format!("{day}: {}", engine::length(sum(&list[i])));
        for (subject, m) in &list[i] {
            let name = subject
                .and_then(|s| data.subject(s))
                .map_or(crate::i18n::say("Other"), |s| &s.name);
            text.push_str(&format!("\n{name}: {}", engine::length(*m)));
        }
        resp.tip(text);
    }
}

// ---------------------------------------------------------------------------------------- Look up

fn look_up(ui: &mut Ui, app: &mut NoteSysApp) {
    if reference(ui, &mut app.school) {
        app.notify("Copied. Paste it into a page or a text document.");
    }
}

/// The periodic table and the formula booklet. True when a formula was copied.
fn reference(ui: &mut Ui, page: &mut SchoolPage) -> bool {
    ui.add(
        line_edit(&mut page.search)
            .hint_text(crate::i18n::say("Search elements and formulas"))
            .desired_width(320.0),
    );
    ui.add_space(12.0);
    let find = page.search.trim().to_lowercase();
    ui.add_space(10.0);
    let parts = [
        crate::i18n::say("Periodic table"),
        crate::i18n::say("Formula booklet"),
    ];
    super::motion_components::tab_pill(ui, "look_up_part", &parts, &mut page.part);
    ui.add_space(12.0);
    if page.part == 0 {
        super::periodic::show(ui, &mut page.look, &mut page.picked, &find);
        return false;
    }
    let subjects = ["All", "Maths", "Physics", "Statistics", "Chemistry"];
    let names = subjects.map(crate::i18n::say);
    super::motion_components::tab_pill_compact(ui, "booklet_subject", &names, &mut page.subject);
    ui.add_space(8.0);
    let only = subjects[page.subject.min(4)];
    let mut copied = None;
    let ink = text_primary();
    for (subject, chapter, formulas) in elements::SHEETS {
        if only != "All" && *subject != only {
            continue;
        }
        let title = format!(
            "{}: {}",
            crate::i18n::say(subject),
            crate::i18n::say(chapter)
        );
        let whole = title.to_lowercase().contains(&find);
        let list: Vec<_> = formulas
            .iter()
            .filter(|f| {
                let own = |s| crate::i18n::say(s).to_lowercase().contains(&find);
                whole
                    || own(f.name)
                    || own(f.about)
                    || f.name.to_lowercase().contains(&find)
                    || f.about.to_lowercase().contains(&find)
            })
            .collect();
        if list.is_empty() {
            continue;
        }
        group(ui, &title, "", |ui| {
            for (i, f) in list.iter().enumerate() {
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::click());
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let p = ui.painter();
                if i > 0 {
                    let line = Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6));
                    p.hline(r.x_range(), r.top(), line);
                }
                let up = if f.about.is_empty() { 0.0 } else { 9.0 };
                let at = Pos2::new(r.left(), r.center().y - up);
                p.text(
                    at,
                    Align2::LEFT_CENTER,
                    crate::i18n::say(f.name),
                    FontId::proportional(FONT_ROW),
                    ink,
                );
                if !f.about.is_empty() {
                    let at = Pos2::new(r.left(), r.center().y + 10.0);
                    p.text(
                        at,
                        Align2::LEFT_CENTER,
                        crate::i18n::say(f.about),
                        FontId::proportional(12.5),
                        text_secondary(),
                    );
                }
                let key = (f.latex, u32::from_le_bytes(ink.to_array()));
                let ctx = ui.ctx();
                let drawn = page.drawn.entry(key).or_insert_with(|| {
                    let color = crate::model::ink::RgbaColor::rgb(ink.r(), ink.g(), ink.b());
                    let (png, ..) =
                        crate::engine::latex_svg::rasterize_latex_to_png(f.latex, color, 1.2)
                            .ok()?;
                    let img = image::load_from_memory(&png).ok()?.to_rgba8();
                    let size = [img.width() as usize, img.height() as usize];
                    let img = egui::ColorImage::from_rgba_unmultiplied(size, &img);
                    Some(ctx.load_texture(f.latex, img, egui::TextureOptions::LINEAR))
                });
                if let Some(t) = drawn {
                    let full = t.resolution_vec2() / 2.4;
                    let k = (50.0 / full.y).min(r.width() * 0.62 / full.x).min(1.0);
                    let size = full * k;
                    let at = Rect::from_min_size(
                        Pos2::new(r.right() - size.x, r.center().y - size.y * 0.5),
                        size,
                    );
                    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                    ui.painter().image(t.id(), at, uv, Color32::WHITE);
                }
                if resp.tip("Click to copy it as LaTeX").clicked() {
                    copied = Some(f.latex);
                }
            }
        });
    }
    if let Some(latex) = copied {
        ui.ctx().copy_text(latex.to_owned());
    }
    copied.is_some()
}

/// The window beside a document, notebook or canvas. It can be moved aside and resized.
fn reference_window(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !app.school.reference || app.screen != crate::ui::state::AppScreen::Workspace {
        return;
    }
    let area = ctx.content_rect();
    let size = Vec2::new(area.width().min(820.0), area.height().min(620.0));
    let mut copied = false;
    let mut close = false;
    egui::Window::new(crate::i18n::say("Look up"))
        .id(egui::Id::unique("look_up_window"))
        .order(egui::Order::Foreground)
        .title_bar(false)
        .resizable(true)
        .frame(egui::Frame::NONE)
        .default_pos(area.right_bottom() - size - Vec2::splat(12.0))
        .default_size(size)
        .constrain_to(area)
        .show(ctx, |ui| {
            let (elevation, margin) = (super::surfaces::Elevation::Sheet, egui::Margin::same(16));
            super::surfaces::frame(ui, 16, elevation, margin, |ui| {
                ui.horizontal(|ui| {
                    let title = RichText::new(crate::i18n::say("Look up")).size(17.0);
                    ui.label(title.strong().color(text_primary()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.button(crate::i18n::say("Close")).clicked();
                    });
                });
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| copied = reference(ui, &mut app.school));
            });
        });
    if copied {
        app.notify("Copied. Paste it into a page or a text document.");
    }
    if close {
        app.school.reference = false;
    }
}

// ---------------------------------------------------------------------------------------- Sheets

/// The sheet for a subject, lesson, exam or grade. Call this every frame.
pub fn sheets(ctx: &egui::Context, app: &mut NoteSysApp) {
    super::habits::sheets(ctx, app);
    reference_window(ctx, app);
    let Some(asked) = app.school.asked.take() else {
        return;
    };
    let keep = match asked {
        Asked::Subject(s, new) => subject_sheet(ctx, app, s, new),
        Asked::Lesson(l, new, times) => lesson_sheet(ctx, app, l, new, times),
        Asked::Exam(e, new, date, topic) => exam_sheet(ctx, app, e, new, date, topic),
        Asked::Mark(id, m, text) => mark_sheet(ctx, app, id, m, text),
    };
    if keep.is_some() {
        app.school.asked = keep;
    }
}

pub(super) fn swatches(ui: &mut Ui, picked: &mut [u8; 3]) {
    ui.spacing_mut().item_spacing.x = 5.0;
    for c in engine::COLORS.iter().rev() {
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
        let color = Color32::from_rgb(c[0], c[1], c[2]);
        ui.painter().circle_filled(r.center(), 8.0, color);
        if picked == c {
            let line = Stroke::new(2.0_f32, text_primary());
            ui.painter().circle_stroke(r.center(), 10.0, line);
        }
        if resp.clicked() {
            *picked = *c;
        }
    }
}

pub(super) fn field(ui: &mut Ui, text: &mut String, hint: &str, wide: f32) -> egui::Response {
    ui.add(line_edit(text).hint_text(hint).desired_width(wide))
}

pub(super) fn remove_button(ui: &mut Ui, label: &str) -> bool {
    ui.add_space(14.0);
    super::widgets::action_button_colored(ui, Some(IconKind::Trash), label, false, true).clicked()
}

fn subject_sheet(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    mut s: Subject,
    new: bool,
) -> Option<Asked> {
    let title = if new {
        crate::i18n::say("New subject")
    } else {
        crate::i18n::say("Subject")
    };
    let mut gone = false;
    let mut links: Vec<(Uuid, String)> = Vec::new();
    let lib = &app.library;
    links.extend(
        lib.folders
            .iter()
            .filter(|f| !f.trashed)
            .map(|f| (f.id, crate::i18n::fill("{} (folder)", &[&f.name]))),
    );
    links.extend(
        lib.notebooks
            .iter()
            .filter(|n| !n.trashed)
            .map(|n| (n.id, n.title.clone())),
    );
    let find = Id::unique("school_notebook_search");
    let out = sheet(ctx, "school_subject", title, "Save", 480.0, 620.0, |ui| {
        group(ui, "", "", |ui| {
            row(ui, true, crate::i18n::say("Name"), |ui| {
                field(ui, &mut s.name, crate::i18n::say("Physics"), 220.0)
            });
            row(ui, false, crate::i18n::say("Teacher"), |ui| {
                field(ui, &mut s.teacher, "", 220.0)
            });
            row(ui, false, crate::i18n::say("Counts in the average"), |ui| {
                ui.add(
                    egui::DragValue::new(&mut s.weight)
                        .range(0.0..=20.0)
                        .speed(0.1)
                        .prefix("\u{d7} "),
                );
            });
            row(ui, false, crate::i18n::say("Colour"), |ui| {
                swatches(ui, &mut s.color);
            });
        });
        let about = crate::i18n::say(
            "The first one opens from the timetable. Time in all of them counts for this subject.",
        );
        let mut text = ui.data(|d| d.get_temp::<String>(find)).unwrap_or_default();
        group(ui, "Notebooks and folders", about, |ui| {
            row(ui, true, crate::i18n::say("Search"), |ui| {
                field(ui, &mut text, "", 220.0)
            });
            let low = text.trim().to_lowercase();
            links.sort_by_key(|(id, name)| (!s.notebooks.contains(id), name.to_lowercase()));
            let shown: Vec<_> = links
                .iter()
                .filter(|(id, n)| s.notebooks.contains(id) || n.to_lowercase().contains(&low))
                .take(12)
                .collect();
            for (id, name) in shown {
                if check_row(ui, false, name, s.notebooks.contains(id)) {
                    match s.notebooks.iter().position(|n| n == id) {
                        Some(i) => drop(s.notebooks.remove(i)),
                        None => s.notebooks.push(*id),
                    }
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(find, text));
        if !new {
            gone = remove_button(
                ui,
                crate::i18n::say("Delete the subject, its lessons, exams and grades"),
            );
        }
    });
    if gone {
        app.school.data.remove_subject(s.id);
        app.school.touch();
        return None;
    }
    if out.done && !s.name.trim().is_empty() {
        s.name = s.name.trim().to_owned();
        match app.school.data.subjects.iter_mut().find(|o| o.id == s.id) {
            Some(o) => *o = s,
            None => app.school.data.subjects.push(s),
        }
        app.school.touch();
        return None;
    }
    (!out.cancel).then_some(Asked::Subject(s, new))
}

fn pick_subject(ui: &mut Ui, app: &NoteSysApp, id: &mut Uuid) {
    let data = &app.school.data;
    let items: Vec<_> = data
        .subjects
        .iter()
        .map(|s| (s.id, s.name.as_str()))
        .collect();
    let name = data.subject(*id).map_or("", |s| s.name.as_str());
    dropdown_sized(ui, "school_subject_pick", name, id, &items, 180.0);
}

fn lesson_sheet(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    mut l: Lesson,
    new: bool,
    mut times: [String; 2],
) -> Option<Asked> {
    let title = if new {
        crate::i18n::say("New lesson")
    } else {
        crate::i18n::say("Lesson")
    };
    let mut gone = false;
    let read = |t: &[String; 2]| {
        let (a, b) = (engine::minutes(&t[0])?, engine::minutes(&t[1])?);
        (a < b).then_some((a, b))
    };
    let two = app.school.data.week_a.is_some();
    let out = sheet(ctx, "school_lesson", title, "Save", 460.0, 520.0, |ui| {
        group(ui, "", "", |ui| {
            row(ui, true, crate::i18n::say("Subject"), |ui| {
                pick_subject(ui, app, &mut l.subject)
            });
            row(ui, false, crate::i18n::say("Day"), |ui| {
                let items: [(u8, &str); 7] = [
                    (0, crate::i18n::say("Mon")),
                    (1, crate::i18n::say("Tue")),
                    (2, crate::i18n::say("Wed")),
                    (3, crate::i18n::say("Thu")),
                    (4, crate::i18n::say("Fri")),
                    (5, crate::i18n::say("Sat")),
                    (6, crate::i18n::say("Sun")),
                ];
                segmented(ui, &mut l.day, &items);
            });
            row(ui, false, crate::i18n::say("From"), |ui| {
                field(ui, &mut times[0], "8:00", 80.0)
            });
            row(ui, false, crate::i18n::say("To"), |ui| {
                field(ui, &mut times[1], "8:45", 80.0)
            });
            row(ui, false, crate::i18n::say("Room"), |ui| {
                field(ui, &mut l.room, "", 160.0)
            });
            if two {
                row(ui, false, crate::i18n::say("Weeks"), |ui| {
                    segmented(
                        ui,
                        &mut l.week,
                        &[(0, crate::i18n::say("All")), (1, "A"), (2, "B")],
                    );
                });
            }
        });
        if read(&times).is_none() {
            ui.add_space(6.0);
            let text =
                crate::i18n::say("Write the times like 8:15, and the end after the beginning.");
            ui.label(RichText::new(text).size(13.0).color(status_danger()));
        }
        if !new {
            gone = remove_button(ui, crate::i18n::say("Delete this lesson"));
        }
    });
    if gone {
        app.school.data.lessons.retain(|o| o.id != l.id);
        app.school.touch();
        return None;
    }
    if let (true, Some((from, to))) = (out.done, read(&times)) {
        (l.from, l.to) = (from, to);
        match app.school.data.lessons.iter_mut().find(|o| o.id == l.id) {
            Some(o) => *o = l,
            None => app.school.data.lessons.push(l),
        }
        app.school.touch();
        return None;
    }
    (!out.cancel).then_some(Asked::Lesson(l, new, times))
}

fn exam_sheet(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    mut e: Exam,
    new: bool,
    mut date: String,
    mut topic: String,
) -> Option<Asked> {
    let title = if new {
        crate::i18n::say("New exam")
    } else {
        crate::i18n::say("Exam")
    };
    let mut gone = false;
    let mut calendar = false;
    let out = sheet(ctx, "school_exam", title, "Save", 480.0, 620.0, |ui| {
        group(ui, "", "", |ui| {
            row(ui, true, crate::i18n::say("Subject"), |ui| {
                pick_subject(ui, app, &mut e.subject)
            });
            row(ui, false, crate::i18n::say("Title"), |ui| {
                field(ui, &mut e.title, crate::i18n::say("Chapter 4 to 6"), 220.0)
            });
            row(ui, false, crate::i18n::say("Date"), |ui| {
                super::nsm::forms::date_field(
                    ui,
                    Id::unique("school_exam_date"),
                    crate::i18n::say("Date of the exam"),
                    &mut date,
                );
            });
            row(ui, false, crate::i18n::say("Time it needs"), |ui| {
                let mut hours = e.needs as f32 / 60.0;
                let drag = egui::DragValue::new(&mut hours)
                    .range(0.5..=300.0)
                    .speed(0.25);
                if ui.add(drag.suffix(" h").max_decimals(1)).changed() {
                    e.needs = (hours * 60.0).round() as u32;
                }
            });
            row(ui, false, crate::i18n::say("Already done"), |ui| {
                let mut hours = e.done as f32 / 60.0;
                let drag = egui::DragValue::new(&mut hours)
                    .range(0.0..=300.0)
                    .speed(0.25);
                if ui.add(drag.suffix(" h").max_decimals(1)).changed() {
                    e.done = (hours * 60.0).round() as u32;
                }
            });
        });
        let about = crate::i18n::say(
            "The plan goes through them in this order. The last day is for going over everything.",
        );
        group(ui, "Topics", about, |ui| {
            let mut away = None;
            for (i, (t, _)) in e.topics.iter_mut().enumerate() {
                row(ui, i == 0, &format!("{}", i + 1), |ui| {
                    if super::nsm::widgets::close_button(ui, i, crate::i18n::say("Remove"))
                        .clicked()
                    {
                        away = Some(i);
                    }
                    field(ui, t, "", 300.0);
                });
            }
            if let Some(i) = away {
                e.topics.remove(i);
            }
            row(ui, e.topics.is_empty(), crate::i18n::say("New"), |ui| {
                let f = field(ui, &mut topic, crate::i18n::say("Topic, then Enter"), 300.0);
                let enter = f.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if enter && !topic.trim().is_empty() {
                    e.topics.push((topic.trim().to_owned(), false));
                    topic.clear();
                    f.request_focus();
                }
            });
        });
        ui.add_space(12.0);
        calendar = action_button(
            ui,
            Some(IconKind::Calendar),
            crate::i18n::say("Put it in the calendar"),
            false,
        )
        .clicked();
        if !new {
            gone = remove_button(ui, crate::i18n::say("Delete this exam"));
        }
    });
    let day = date.trim().parse::<NaiveDate>().ok();
    if let (true, Some(day)) = (calendar, day) {
        e.date = day;
        to_calendar(app, &e);
    }
    if gone {
        app.school.data.exams.retain(|o| o.id != e.id);
        app.school.touch();
        return None;
    }
    if let (true, Some(day)) = (out.done, day) {
        e.date = day;
        if !topic.trim().is_empty() {
            e.topics.push((topic.trim().to_owned(), false));
        }
        e.topics.retain(|t| !t.0.trim().is_empty());
        match app.school.data.exams.iter_mut().find(|o| o.id == e.id) {
            Some(o) => *o = e,
            None => app.school.data.exams.push(e),
        }
        app.school.touch();
        return None;
    }
    (!out.cancel).then_some(Asked::Exam(e, new, date, topic))
}

fn to_calendar(app: &mut NoteSysApp, e: &Exam) {
    let title = title_of(&app.school.data, e);
    let ks = &mut app.knowledge_space;
    let calendar = super::calendar::calendar_named(ks, crate::i18n::say("Exams"), None);
    let event = crate::engine::knowledge_standalone::KnowledgeEvent {
        id: e.id,
        title: title.clone(),
        date: e.date.to_string(),
        all_day: true,
        category_id: calendar,
        // The day before, at nine.
        alert_min: Some(24 * 60),
        ..Default::default()
    };
    match ks.events.iter_mut().find(|o| o.id == e.id) {
        Some(o) => (o.title, o.date) = (event.title, event.date),
        None => ks.events.push(event),
    }
    ks.dirty = true;
    app.notify(crate::i18n::fill("{title} is in the calendar", &[&title]));
}

fn mark_sheet(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    id: Uuid,
    mut m: Mark,
    mut text: String,
) -> Option<Asked> {
    let scale = app.school.data.scale;
    let read = |t: &str| {
        let v = t.trim().replace(',', ".").parse::<f64>().ok();
        v.filter(|v| scale.holds(*v))
    };
    let mut enter = false;
    let out = sheet(
        ctx,
        "school_mark",
        "New grade",
        "Save",
        420.0,
        420.0,
        |ui| {
            group(ui, "", "", |ui| {
                row(ui, true, crate::i18n::say("Grade"), |ui| {
                    let f = field(ui, &mut text, "", 100.0);
                    enter = f.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.memory(|m| m.focused().is_none()) && text.is_empty() {
                        f.request_focus();
                    }
                });
                row(ui, false, crate::i18n::say("Counts"), |ui| {
                    ui.add(
                        egui::DragValue::new(&mut m.weight)
                            .range(0.1..=20.0)
                            .speed(0.1)
                            .prefix("\u{d7} "),
                    );
                });
                row(ui, false, crate::i18n::say("For"), |ui| {
                    field(ui, &mut m.name, crate::i18n::say("Test on heat"), 200.0)
                });
            });
            if !text.trim().is_empty() && read(&text).is_none() {
                let (a, b, _) = scale.marks();
                ui.add_space(6.0);
                let said =
                    crate::i18n::fill("A number from {} to {}.", &[&(a.min(b)), &(a.max(b))]);
                ui.label(RichText::new(said).size(13.0).color(status_danger()));
            }
        },
    );
    if let (true, Some(v)) = (out.done || enter, read(&text)) {
        m.value = v;
        if let Some(s) = app.school.data.subjects.iter_mut().find(|s| s.id == id) {
            s.marks.push(m);
        }
        app.school.touch();
        return None;
    }
    (!out.cancel).then_some(Asked::Mark(id, m, text))
}
