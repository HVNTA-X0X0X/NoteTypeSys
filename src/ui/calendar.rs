//! The calendar screen: day, week, month and year, the small month with the calendar list, and the
//! event card that opens beside whatever was clicked. All date logic is in `engine::calendar`.

use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;
mod account;
mod day_grid;
mod event_card;
mod month;
mod year;

use day_grid::*;
use event_card::*;
use month::*;
use year::*;

use std::sync::Arc;

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, Timelike, Utc, Weekday};
use egui::{
    Align, Align2, Color32, FontFamily, FontId, Id, Key, Layout, Margin, Painter, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use rustc_hash::FxHashMap;
use uuid::Uuid;

use super::day_picker::{DayPicker, turn_offset};
use super::icons::{IconKind, paint_icon};
use super::knowledge_standalone::tint_colors;
use super::motion;
use super::nsm::{self, ButtonVariant};
use super::surfaces::{self, Elevation};
use super::theme::*;
use super::widgets;
use crate::engine::calendar::{self as cal, DAY_MIN, Scope, day_key, parse_day};
use crate::engine::knowledge_standalone::{
    CalendarCategory, CategoryTint, EventRecurrence, KnowledgeEvent, KnowledgeSpace, KnowledgeTask,
    WodayCalendarMode as View,
};
use notesys_design_system::nsm::ButtonSize;

const HEADER_H: f32 = 56.0;
const RAIL_W: f32 = 248.0;
const GUTTER_W: f32 = 60.0;
const LANE_H: f32 = 20.0;
const DAY_HEAD_H: f32 = 28.0;
const SNAP: u16 = 15;
const UNDO_STEPS: usize = 30;

// ------------------------------------------------------------------------------------------------
// State kept between frames
// ------------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Card {
    ev: KnowledgeEvent,
    before: KnowledgeEvent,
    /// Start day of the occurrence that was opened.
    day: NaiveDate,
    is_new: bool,
    anchor: Rect,
    /// Text of the start and end time while it is typed.
    times: [String; 2],
    fresh: bool,
}

#[derive(Clone)]
enum Change {
    Save(KnowledgeEvent),
    Delete(Uuid),
}

#[derive(Clone, Copy, PartialEq)]
enum DragKind {
    Create,
    Move,
    Resize,
}

#[derive(Clone)]
struct Drag {
    kind: DragKind,
    /// The event as it would be dropped now, and the occurrence it was taken from.
    ev: KnowledgeEvent,
    day: NaiveDate,
    /// Where it was taken hold of.
    grab_day: NaiveDate,
    grab_min: i32,
    origin: KnowledgeEvent,
}

#[derive(Clone, Default)]
struct Subscribe {
    url: String,
    error: Option<String>,
}

type Download = Arc<std::sync::Mutex<Option<Result<String, String>>>>;

#[derive(Clone)]
struct State {
    card: Option<Card>,
    /// A change to a repeating event that still needs an answer: this one, later ones, or all.
    ask: Option<(Change, NaiveDate)>,
    undo: Vec<Arc<Vec<KnowledgeEvent>>>,
    drag: Option<Drag>,
    task_drag: Option<(Uuid, NaiveDate)>,
    /// Where the draft was last drawn, for the card to open beside it.
    draft_rect: Option<Rect>,
    hour_h: f32,
    scroll_to_min: Option<f32>,
    search: Option<String>,
    more: Option<(NaiveDate, Rect)>,
    rename: Option<(Uuid, String)>,
    remove: Option<Uuid>,
    subscribe: Option<Subscribe>,
    connect: Option<account::Connect>,
    running: Vec<account::Running>,
    looked_at: f64,
    downloads: Vec<(Uuid, Download)>,
    wheel: f32,
    turned_at: f64,
    quick_task: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            card: None,
            ask: None,
            undo: Vec::new(),
            drag: None,
            task_drag: None,
            draft_rect: None,
            hour_h: 56.0,
            scroll_to_min: Some(7.5 * 60.0),
            search: None,
            more: None,
            rename: None,
            remove: None,
            subscribe: None,
            connect: None,
            running: Vec::new(),
            looked_at: 0.0,
            downloads: Vec::new(),
            wheel: 0.0,
            turned_at: 0.0,
            quick_task: String::new(),
        }
    }
}

fn state_id() -> Id {
    Id::unique("calendar_state")
}

impl State {
    fn say(&self, ui: &Ui, text: impl Into<String>) {
        super::state::tell(ui.ctx(), text, None);
    }

    /// Says what a change did, with Undo.
    fn say_changed(&self, ui: &Ui, text: impl Into<String>) {
        super::state::tell(ui.ctx(), text, Some(super::state::Undo::Event));
    }

    fn remember(&mut self, ks: &KnowledgeSpace) {
        if self.undo.len() == UNDO_STEPS {
            self.undo.remove(0);
        }
        self.undo.push(Arc::new(ks.events.clone()));
    }

    /// Carry out a change, or ask first which occurrences it is for.
    fn change(&mut self, ui: &Ui, ks: &mut KnowledgeSpace, change: Change, day: NaiveDate) {
        let id = match &change {
            Change::Save(ev) => ev.id,
            Change::Delete(id) => *id,
        };
        let repeats = ks
            .events
            .iter()
            .any(|e| e.id == id && e.recurrence != EventRecurrence::None);
        if repeats {
            self.ask = Some((change, day));
        } else {
            self.commit(ui, ks, change, day, Scope::All);
        }
    }

    fn commit(
        &mut self,
        ui: &Ui,
        ks: &mut KnowledgeSpace,
        change: Change,
        day: NaiveDate,
        scope: Scope,
    ) {
        self.remember(ks);
        match change {
            Change::Save(mut ev) => {
                cal::normalise(&mut ev);
                cal::apply_edit(&mut ks.events, ev, day, scope);
            }
            Change::Delete(id) => {
                cal::delete_occurrence(&mut ks.events, id, day, scope);
                self.say_changed(ui, crate::i18n::say("Event deleted"));
            }
        }
        ks.dirty = true;
    }

    fn open(&mut self, ev: &KnowledgeEvent, day: NaiveDate, anchor: Rect, is_new: bool) {
        let mut ev = ev.clone();
        ev.date = day_key(day);
        self.more = None;
        self.card = Some(Card {
            before: ev.clone(),
            ev,
            day,
            is_new,
            anchor,
            times: Default::default(),
            fresh: true,
        });
    }
}

// ------------------------------------------------------------------------------------------------
// What is on screen
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Event(usize),
    /// The event that is being made, moved or edited right now.
    Draft,
    Task(usize),
    Row(Uuid, usize),
}

#[derive(Clone, Copy)]
struct Item {
    kind: Kind,
    /// First and last day.
    from: NaiveDate,
    to: NaiveDate,
    start: u16,
    end: u16,
    /// Drawn as a bar above the hours.
    bar: bool,
    tint: Option<CategoryTint>,
    past: bool,
}

struct Index {
    items: Vec<Item>,
    by_day: FxHashMap<NaiveDate, Vec<usize>>,
}

impl Index {
    fn build(ks: &KnowledgeSpace, st: &State, from: NaiveDate, to: NaiveDate) -> Self {
        let looks: FxHashMap<Uuid, (CategoryTint, bool)> = ks
            .categories
            .iter()
            .map(|c| (c.id, (c.tint, c.visible)))
            .collect();
        let now = Local::now().naive_local();
        let mut items = Vec::new();
        let mut add = |ev: &KnowledgeEvent, kind: Kind, skip: Option<NaiveDate>| {
            let (tint, visible) = looks
                .get(&ev.category_id)
                .copied()
                .unwrap_or((CategoryTint::Graphite, true));
            if !visible && kind != Kind::Draft {
                return;
            }
            for day in cal::occurrences(ev, from, to) {
                if skip == Some(day) {
                    continue;
                }
                let last = day + Duration::days(i64::from(ev.extra_days));
                let overnight = ev.extra_days == 1 && ev.end_min <= ev.start_min;
                items.push(Item {
                    kind,
                    from: day,
                    to: last,
                    start: ev.start_min,
                    end: ev.end_min,
                    bar: ev.all_day || (ev.extra_days > 0 && !overnight),
                    tint: Some(tint),
                    past: ends_at(ev, last) < now,
                });
            }
        };
        // The draft stands in for the occurrence it came from, so edits show at once.
        let draft = st
            .drag
            .as_ref()
            .map(|d| (&d.ev, d.day))
            .or(st.card.as_ref().map(|c| (&c.ev, c.day)));
        for (i, ev) in ks.events.iter().enumerate() {
            let skip = draft.filter(|(d, _)| d.id == ev.id).map(|(_, day)| day);
            add(ev, Kind::Event(i), skip);
        }
        if let Some((ev, _)) = draft {
            let mut once = ev.clone();
            once.recurrence = EventRecurrence::None;
            cal::normalise(&mut once);
            add(&once, Kind::Draft, None);
        }
        for (i, t) in ks.tasks.iter().enumerate() {
            let day = match st.task_drag {
                Some((id, to)) if id == t.id => Some(to),
                _ => t.due_date.as_deref().and_then(parse_day),
            };
            if let Some(d) = day.filter(|d| (from..=to).contains(d)) {
                items.push(Item::whole_day(Kind::Task(i), d, t.done));
            }
        }
        for base in &ks.bases {
            for (i, row) in base.rows.iter().enumerate() {
                if let Some(d) = row.get("Due").and_then(|s| parse_day(s))
                    && (from..=to).contains(&d)
                {
                    items.push(Item::whole_day(Kind::Row(base.id, i), d, false));
                }
            }
        }
        items.sort_by_key(|i| (!i.bar, i.from, i.start, std::cmp::Reverse(i.to)));
        let mut by_day: FxHashMap<NaiveDate, Vec<usize>> = FxHashMap::default();
        for (n, item) in items.iter().enumerate() {
            let mut d = item.from.max(from);
            while d <= item.to.min(to) {
                by_day.entry(d).or_default().push(n);
                d += Duration::days(1);
            }
        }
        Self { items, by_day }
    }

    fn on(&self, day: NaiveDate) -> &[usize] {
        self.by_day.get(&day).map_or(&[], Vec::as_slice)
    }
}

impl Item {
    fn whole_day(kind: Kind, day: NaiveDate, past: bool) -> Self {
        Self {
            kind,
            from: day,
            to: day,
            start: 0,
            end: DAY_MIN,
            bar: true,
            tint: None,
            past,
        }
    }
}

fn ends_at(ev: &KnowledgeEvent, last: NaiveDate) -> NaiveDateTime {
    let min = if ev.all_day { DAY_MIN } else { ev.end_min };
    last.and_time(chrono::NaiveTime::MIN) + Duration::minutes(i64::from(min))
}

/// The event an item shows, and its title.
fn event_of<'a>(ks: &'a KnowledgeSpace, st: &'a State, kind: Kind) -> Option<&'a KnowledgeEvent> {
    match kind {
        Kind::Event(i) => ks.events.get(i),
        Kind::Draft => st
            .drag
            .as_ref()
            .map(|d| &d.ev)
            .or(st.card.as_ref().map(|c| &c.ev)),
        _ => None,
    }
}

fn title_of<'a>(ks: &'a KnowledgeSpace, st: &'a State, kind: Kind) -> &'a str {
    let title = match kind {
        Kind::Task(i) => ks.tasks.get(i).map(|t| t.title.as_str()),
        Kind::Row(base, i) => ks
            .bases
            .iter()
            .find(|b| b.id == base)
            .and_then(|b| b.rows.get(i))
            .and_then(|r| r.get("Name"))
            .map(String::as_str),
        _ => event_of(ks, st, kind).map(|e| e.title.as_str()),
    };
    title
        .filter(|t| !t.is_empty())
        .unwrap_or(crate::i18n::say("New event"))
}

struct Look {
    fill: Color32,
    bar: Color32,
    ink: Color32,
}

fn look(item: &Item, selected: bool) -> Look {
    let Some(tint) = item.tint else {
        return Look {
            fill: fill_control(),
            bar: text_muted(),
            ink: text_primary(),
        };
    };
    let (fill, bar, ink) = tint_colors(tint, is_dark());
    if selected {
        return Look {
            fill: bar,
            bar,
            ink: if is_dark() {
                bg_canvas_backdrop()
            } else {
                Color32::WHITE
            },
        };
    }
    let k = if item.past { 0.62 } else { 1.0 };
    Look {
        fill: fill.gamma_multiply(k),
        bar: bar.gamma_multiply(k),
        ink: ink.gamma_multiply(k.max(0.72)),
    }
}

/// Text on one line that fades out instead of being cut at the edge.
fn text_in(p: &Painter, r: Rect, text: &str, font: FontId, color: Color32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width().max(0.0));
    let g = p.ctx().fonts_mut(|f| f.layout_job(job));
    let w = g.size().x;
    p.galley(pos2(r.left(), r.center().y - g.size().y * 0.5), g, color);
    w
}

fn weekday_first(ks: &KnowledgeSpace) -> Weekday {
    weekday_first_of(ks.calendar_sunday_first)
}

pub fn weekday_first_of(sunday: bool) -> Weekday {
    if sunday { Weekday::Sun } else { Weekday::Mon }
}

fn line_color() -> Color32 {
    super::knowledge_standalone::cal_hairline(is_dark())
}

// ------------------------------------------------------------------------------------------------
// The screen
// ------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Actions {
    go: Option<NaiveDate>,
    view: Option<View>,
    open: Option<(Kind, NaiveDate, Rect)>,
    create: Option<(KnowledgeEvent, Rect)>,
    save: Option<(KnowledgeEvent, NaiveDate)>,
    move_task: Option<(Uuid, NaiveDate)>,
    toggle_task: Option<Uuid>,
}

pub fn show(ui: &mut Ui, ks: &mut KnowledgeSpace, width: f32) {
    let mut st = ui
        .data_mut(|d| d.remove_temp::<State>(state_id()))
        .unwrap_or_default();
    let today = Local::now().date_naive();
    let anchor = parse_day(&ks.calendar_anchor_date).unwrap_or(today);
    let (from, to) = match ks.calendar_mode {
        View::Month => (
            NaiveDate::from_ymd_opt(anchor.year(), 1, 1).unwrap_or(anchor),
            NaiveDate::from_ymd_opt(anchor.year(), 12, 31).unwrap_or(anchor),
        ),
        _ => (anchor - Duration::days(45), anchor + Duration::days(45)),
    };
    let ix = Index::build(ks, &st, from, to);
    let mut act = Actions::default();

    let full = Rect::from_min_size(
        ui.cursor().min,
        vec2(width, ui.available_height().max(320.0)),
    );
    ui.advance_cursor_after_rect(full);
    let glass = super::floating::on();
    let height = if glass {
        super::floating::TOP
    } else {
        HEADER_H
    };
    let head = Rect::from_min_size(full.min, vec2(width, height));
    if glass {
        let free = head.with_max_x(head.right() - super::floating::window_buttons(ui, head.top()));
        on_bar(ui, |ui| {
            header(ui, ks, &mut st, &mut act, free, anchor, today)
        });
    } else {
        header(ui, ks, &mut st, &mut act, head, anchor, today);
        let line = Stroke::new(1.0_f32, line_color());
        ui.painter().hline(full.x_range(), head.bottom(), line);
    }

    let mut body = full.with_min_y(head.bottom() + 1.0);
    if ks.calendar_todo_sidebar && width >= 780.0 {
        let rail = body.with_max_x(body.left() + RAIL_W);
        body.min.x = rail.right();
        left_rail(ui, ks, &mut st, &ix, &mut act, rail, anchor);
        ui.painter().vline(
            rail.right(),
            rail.y_range(),
            Stroke::new(1.0_f32, line_color()),
        );
    }
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt("cal_body").max_rect(body));
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    let ui_body = &mut child;
    match ks.calendar_mode {
        View::List => time_grid(ui_body, ks, &mut st, &ix, &mut act, body, &[anchor], today),
        View::Columns => {
            let first = cal::week_start(anchor, weekday_first(ks));
            let days: [NaiveDate; 7] = std::array::from_fn(|i| first + Duration::days(i as i64));
            time_grid(ui_body, ks, &mut st, &ix, &mut act, body, &days, today);
        }
        View::Grid => month_view(ui_body, ks, &mut st, &ix, &mut act, body, anchor, today),
        View::Month => year_view(ui_body, ks, &ix, &mut act, body, anchor, today),
    }

    keys(ui, ks, &mut st, &mut act, anchor, today);
    day_list(ui, ks, &mut st, &ix, &mut act);
    event_card(ui, ks, &mut st);
    ask_scope(ui, ks, &mut st);
    remove_calendar(ui, ks, &mut st);
    subscribe_dialog(ui, ks, &mut st);
    account::dialog(ui, ks, &mut st);
    account::keep_same(ui, ks, &mut st, None);
    finish_downloads(ui, ks, &mut st);

    if let Some(v) = act.view.filter(|v| *v != ks.calendar_mode) {
        zoom_between(
            ui.ctx(),
            (ks.calendar_mode, anchor),
            (v, act.go.unwrap_or(anchor)),
            body,
            ks,
        );
        ks.calendar_mode = v;
        ks.dirty = true;
    }
    if let Some(d) = act.go {
        ks.calendar_anchor_date = day_key(d);
    }
    if let Some((ev, day)) = act.save {
        st.change(ui, ks, Change::Save(ev), day);
    }
    if let Some((id, day)) = act.move_task
        && let Some(t) = ks.tasks.iter_mut().find(|t| t.id == id)
    {
        t.due_date = Some(day_key(day));
        ks.dirty = true;
    }
    if let Some(id) = act.toggle_task
        && let Some(t) = ks.tasks.iter_mut().find(|t| t.id == id)
    {
        t.done = !t.done;
        ks.dirty = true;
    }
    match act.open {
        Some((Kind::Event(i), day, rect)) => {
            if let Some(ev) = ks.events.get(i) {
                st.open(ev, day, rect, false);
            }
        }
        Some((Kind::Row(base, i), ..)) => {
            ks.side_peek_note_id = ks.open_or_create_row_page(base, i);
        }
        Some((Kind::Task(i), ..)) => {
            if let Some(t) = ks.tasks.get_mut(i) {
                t.done = !t.done;
                ks.dirty = true;
            }
        }
        _ => {}
    }
    if let Some((ev, rect)) = act.create {
        let day = parse_day(&ev.date).unwrap_or(today);
        st.open(&ev, day, rect, true);
    }
    ui.data_mut(|d| d.insert_temp(state_id(), st));
}

/// What the page of a view looks like in the views above it: a day, a week or a month.
fn page_id(view: View, day: NaiveDate, ks: &KnowledgeSpace) -> Id {
    let first = match view {
        View::List => day,
        View::Columns => cal::week_start(day, weekday_first(ks)),
        View::Grid | View::Month => day.with_day(1).unwrap_or(day),
    };
    Id::unique(("zoom calendar", page_depth(view), first.num_days_from_ce()))
}

fn page_depth(view: View) -> u8 {
    match view {
        View::Month => 0,
        View::Grid => 1,
        View::Columns => 2,
        View::List => 3,
    }
}

/// A day grows out of its place in the month, and shrinks back into it. So do weeks and months.
fn zoom_between(
    ctx: &egui::Context,
    old: (View, NaiveDate),
    new: (View, NaiveDate),
    region: Rect,
    ks: &KnowledgeSpace,
) {
    if page_depth(new.0) > page_depth(old.0) {
        super::zoom::open(ctx, page_id(new.0, new.1, ks), region);
    } else {
        super::zoom::close(ctx, page_id(old.0, old.1, ks), region);
    }
}

/// Start a new event from anywhere in the app.
pub fn open_new(ctx: &egui::Context, ks: &KnowledgeSpace) {
    let mut st = ctx
        .data_mut(|d| d.remove_temp::<State>(state_id()))
        .unwrap_or_default();
    let now = Local::now();
    let ev = blank_event(ks, now.date_naive(), next_hour(now.hour()), None);
    let at = Rect::from_center_size(
        ctx.content_rect().center_top() + vec2(0.0, 120.0),
        vec2(1.0, 1.0),
    );
    st.open(&ev, now.date_naive(), at, true);
    ctx.data_mut(|d| d.insert_temp(state_id(), st));
}

/// A line in a list of what is on.
pub struct Entry {
    pub title: String,
    /// The time, or nothing for something that takes the whole day.
    pub time: String,
    pub color: Color32,
    pub past: bool,
}

/// What is on from `from` to `to`, day by day. Days without anything are left out.
pub fn entries(
    ks: &KnowledgeSpace,
    from: NaiveDate,
    to: NaiveDate,
) -> Vec<(NaiveDate, Vec<Entry>)> {
    let st = State::default();
    let ix = Index::build(ks, &st, from, to);
    let entry = |n: &usize| {
        let item = &ix.items[*n];
        Entry {
            title: title_of(ks, &st, item.kind).to_owned(),
            time: if item.bar {
                String::new()
            } else {
                cal::fmt_time(item.start, ks.calendar_12h)
            },
            color: look(item, false).bar,
            past: item.past,
        }
    };
    let mut days: Vec<_> = ix.by_day.iter().filter(|d| !d.1.is_empty()).collect();
    days.sort_unstable_by_key(|d| d.0);
    days.into_iter()
        .map(|(day, on)| (*day, on.iter().map(entry).collect()))
        .collect()
}

fn next_hour(hour: u32) -> u16 {
    ((hour + 1).min(23) * 60) as u16
}

fn blank_event(
    ks: &KnowledgeSpace,
    day: NaiveDate,
    start: u16,
    end: Option<u16>,
) -> KnowledgeEvent {
    KnowledgeEvent {
        date: day_key(day),
        start_min: start,
        end_min: end.unwrap_or(start + 60).min(DAY_MIN),
        category_id: ks
            .categories
            .iter()
            .find(|c| c.visible && c.source_url.is_none())
            .or(ks.categories.first())
            .map_or(Uuid::nil(), |c| c.id),
        ..KnowledgeEvent::default()
    }
}

fn step(view: View, anchor: NaiveDate, by: i32) -> NaiveDate {
    match view {
        View::List => anchor + Duration::days(i64::from(by)),
        View::Columns => anchor + Duration::days(i64::from(by) * 7),
        View::Grid => cal::shift_months(anchor, by),
        View::Month => cal::shift_months(anchor, by * 12),
    }
}

/// Which page of a view is shown, to slide in the right direction when it changes.
fn page_of(view: View, d: NaiveDate) -> i64 {
    let days = i64::from(d.num_days_from_ce());
    match view {
        View::List => days,
        View::Columns => days / 7,
        View::Grid => i64::from(d.year()) * 12 + i64::from(d.month0()),
        View::Month => i64::from(d.year()),
    }
}

fn header(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    st: &mut State,
    act: &mut Actions,
    rect: Rect,
    anchor: NaiveDate,
    today: NaiveDate,
) {
    let inner = rect.shrink2(vec2(16.0, 0.0));
    let mut bar = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("cal_head")
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let ui = &mut bar;
    let glass = super::floating::on();
    ui.spacing_mut().item_spacing.x = 8.0;
    if nsm::button(
        ui,
        "cal_rail",
        Some(IconKind::Sidebar),
        "",
        ButtonVariant::Ghost,
        32.0,
    )
    .tip("Calendars and tasks")
    .clicked()
    {
        ks.calendar_todo_sidebar = !ks.calendar_todo_sidebar;
        ks.dirty = true;
    }
    let (big, small) = match ks.calendar_mode {
        View::List => (anchor.said("%A, %-d %B"), anchor.year().to_string()),
        View::Month => (anchor.year().to_string(), String::new()),
        View::Columns | View::Grid => (anchor.said("%B"), anchor.year().to_string()),
    };
    let wide = rect.width() >= 760.0;
    let size = if wide { 22.0 } else { 17.0 };
    ui.label(
        RichText::new(big)
            .font(FontId::new(size, semibold_family()))
            .color(text_primary()),
    );
    ui.label(RichText::new(small).size(size).color(text_muted()));

    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let new = nsm::icon_button(
            ui,
            "cal_new",
            IconKind::Plus,
            true,
            ButtonSize::Md,
            crate::i18n::say("New event (N)"),
        );
        if new.clicked() {
            let day = if (0..7).contains(&(today - anchor).num_days()) {
                today
            } else {
                anchor
            };
            let ev = blank_event(ks, day, next_hour(Local::now().hour()), None);
            act.create = Some((ev, new.rect));
        }
        ui.add_space(if glass { 4.0 } else { 0.0 });
        super::floating::capsule(ui, super::floating::TOP_CAPSULE, 2.0, |ui| {
            ui.spacing_mut().item_spacing.x = if glass { 0.0 } else { 8.0 };
            options_menu(ui, ks, st);
            search_box(ui, ks, st, act, today);
        });
        super::floating::capsule(ui, 36.0, 2.0, |ui| {
            ui.allocate_ui(vec2(if wide { 248.0 } else { 208.0 }, 32.0), |ui| {
                let mut view = ks.calendar_mode;
                if nsm::button_group(
                    ui,
                    "cal_view",
                    &mut view,
                    &[
                        (View::List, crate::i18n::say("Day")),
                        (View::Columns, crate::i18n::say("Week")),
                        (View::Grid, crate::i18n::say("Month")),
                        (View::Month, crate::i18n::say("Year")),
                    ],
                ) {
                    act.view = Some(view);
                }
            })
        });
        super::floating::capsule(ui, super::floating::TOP_CAPSULE, 2.0, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (by, icon, tip) in [
                (
                    1,
                    IconKind::ChevronRight,
                    crate::i18n::say("Forward (Right)"),
                ),
                (0, IconKind::Calendar, crate::i18n::say("Today (T)")),
                (-1, IconKind::ChevronLeft, crate::i18n::say("Back (Left)")),
            ] {
                let clicked = if by == 0 {
                    nsm::button(
                        ui,
                        "cal_today",
                        None,
                        crate::i18n::say("Today"),
                        ButtonVariant::Ghost,
                        32.0,
                    )
                    .tip(tip)
                    .clicked()
                } else {
                    nsm::button(
                        ui,
                        ("cal_go", by),
                        Some(icon),
                        "",
                        ButtonVariant::Ghost,
                        32.0,
                    )
                    .tip(tip)
                    .clicked()
                };
                if clicked {
                    act.go = Some(if by == 0 {
                        today
                    } else {
                        step(ks.calendar_mode, anchor, by)
                    });
                }
            }
        });
    });
}

/// A menu in the app's own look that hangs from a button.
fn menu<R>(button: &egui::Response, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    egui::Popup::menu(button)
        .gap(6.0)
        .frame(egui::Frame::NONE)
        .show(|ui| {
            surfaces::frame(ui, 12, Elevation::Popover, Margin::same(4), |ui| {
                ui.set_width(width);
                add(ui)
            })
            .inner
        })
        .map(|r| {
            let layer = r.response.layer_id;
            motion::pop_layer(
                &button.ctx,
                layer,
                button.id.with("pop"),
                button.rect.center_bottom(),
                0.94,
            );
            r.inner
        })
}

fn options_menu(ui: &mut Ui, ks: &mut KnowledgeSpace, st: &mut State) {
    let more = nsm::button(
        ui,
        "cal_more",
        Some(IconKind::MoreDots),
        "",
        ButtonVariant::Ghost,
        32.0,
    )
    .tip("Options, import and export");
    menu(&more, 224.0, |ui| {
        for (on, label) in [
            (
                &mut ks.calendar_sunday_first,
                crate::i18n::say("Week starts on Sunday"),
            ),
            (&mut ks.calendar_12h, crate::i18n::say("12-hour clock")),
            (
                &mut ks.calendar_week_numbers,
                crate::i18n::say("Week numbers"),
            ),
        ] {
            let trail = widgets::Trail::Check(*on);
            if widgets::menu_item(ui, true, None, label, None, trail).clicked() {
                *on = !*on;
                ks.dirty = true;
            }
        }
        widgets::menu_divider(ui);
        if widgets::cmd_row_shortcut(ui, IconKind::Import, "Import .ics file…", "", false).clicked()
        {
            import_dialog(ks);
            if let Some(text) = ks.import_status.clone() {
                st.say(ui, text);
            }
        }
        let row = widgets::cmd_row_shortcut(ui, IconKind::Page, "Add a course outline…", "", false);
        if row.clicked() {
            ks.wants = Some(crate::engine::knowledge_standalone::Wants::Outline);
        }
        let row = widgets::cmd_row_shortcut(ui, IconKind::Cloud, "Connect an account…", "", false);
        if row.clicked() {
            st.connect = Some(account::Connect::default());
        }
        let row = widgets::cmd_row_shortcut(ui, IconKind::Cloud, "Subscribe to a link…", "", false);
        if row.clicked() {
            st.subscribe = Some(Subscribe::default());
        }
        let row = widgets::cmd_row_shortcut(ui, IconKind::Export, "Export all as .ics…", "", false);
        if row.clicked() {
            export_dialog(ks, None);
        }
    });
}

// ---- search --------------------------------------------------------------------------------------

/// The occurrence of an event to jump to: the next one, or the last one that has passed.
fn nearest(ev: &KnowledgeEvent, today: NaiveDate) -> Option<NaiveDate> {
    let next = cal::occurrences(ev, today, today + Duration::days(800));
    next.first().copied().or_else(|| {
        let from = parse_day(&ev.date)?.max(today - Duration::days(4000));
        cal::occurrences(ev, from, today).last().copied()
    })
}

fn search_box(
    ui: &mut Ui,
    ks: &KnowledgeSpace,
    st: &mut State,
    act: &mut Actions,
    today: NaiveDate,
) {
    let Some(query) = st.search.as_mut() else {
        let b = nsm::button(
            ui,
            "cal_search",
            Some(IconKind::Search),
            "",
            ButtonVariant::Ghost,
            32.0,
        );
        if b.tip("Search events (/)").clicked() {
            st.search = Some(String::new());
        }
        return;
    };
    let field = ui.add(field(query, crate::i18n::say("Search events"), 176.0));
    if query.is_empty() && !field.has_focus() && !field.lost_focus() {
        field.request_focus();
    }
    let needle = query.trim().to_lowercase();
    let mut close =
        ui.input(|i| i.key_pressed(Key::Escape)) || (field.lost_focus() && needle.is_empty());
    if !needle.is_empty() {
        let mut hits: Vec<(NaiveDate, usize)> = ks
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                [&e.title, &e.location, &e.notes]
                    .iter()
                    .any(|t| t.to_lowercase().contains(&needle))
            })
            .filter_map(|(i, e)| Some((nearest(e, today)?, i)))
            .collect();
        // What is coming up first, then the past, latest first.
        hits.sort_by_key(|(d, _)| (*d < today, (*d - today).num_days().abs()));
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let area = egui::Area::new(Id::unique("cal_search_hits"))
            .order(egui::Order::Foreground)
            .fixed_pos(field.rect.left_bottom() + vec2(-64.0, 8.0))
            .constrain_to(ui.ctx().content_rect().shrink(8.0))
            .show(ui.ctx(), |ui| {
                surfaces::frame(ui, 12, Elevation::Popover, Margin::same(4), |ui| {
                    ui.set_width(304.0);
                    if hits.is_empty() {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(crate::i18n::say("  No matching events"))
                                .color(text_muted()),
                        );
                        ui.add_space(8.0);
                    }
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for (n, &(day, i)) in hits.iter().take(60).enumerate() {
                                let ev = &ks.events[i];
                                let (r, resp) =
                                    ui.allocate_exact_size(vec2(304.0, 40.0), Sense::click());
                                if resp.hovered() || (n == 0 && enter) {
                                    ui.painter().rect_filled(r, 8.0, fill_soft());
                                }
                                let tint = tint_for(ks, ev.category_id);
                                let (_, bar, _) = tint_colors(tint, is_dark());
                                let mark =
                                    Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(3.0, 24.0));
                                ui.painter().rect_filled(mark, 2.0, bar);
                                let text = r.shrink2(vec2(20.0, 4.0));
                                let (top, low) = text.split_top_bottom_at_fraction(0.5);
                                let bold = FontId::new(12.5, semibold_family());
                                text_in(ui.painter(), top, &ev.title, bold, text_primary());
                                let when = when_line(ks, ev, day);
                                let small = FontId::proportional(11.0);
                                text_in(ui.painter(), low, &when, small, text_secondary());
                                if resp.clicked() || (n == 0 && enter) {
                                    act.go = Some(day);
                                    if ks.calendar_mode == View::Month {
                                        act.view = Some(View::Columns);
                                    }
                                    st.scroll_to_min = Some(f32::from(ev.start_min) - 90.0);
                                    act.open = Some((Kind::Event(i), day, field.rect));
                                    close = true;
                                }
                            }
                        });
                });
            });
        close |= area.response.clicked_elsewhere() && !field.clicked() && !field.has_focus();
    }
    if close {
        st.search = None;
    }
}

fn when_line(ks: &KnowledgeSpace, ev: &KnowledgeEvent, day: NaiveDate) -> String {
    let mut s = day.said("%a %-d %b %Y");
    if !ev.all_day {
        s.push_str(&format!(
            ", {} – {}",
            cal::fmt_time(ev.start_min, ks.calendar_12h),
            cal::fmt_time(ev.end_min, ks.calendar_12h)
        ));
    }
    if !ev.location.is_empty() {
        s.push_str(" · ");
        s.push_str(&ev.location);
    }
    s
}

fn tint_for(ks: &KnowledgeSpace, id: Uuid) -> CategoryTint {
    ks.categories
        .iter()
        .find(|c| c.id == id)
        .map_or(CategoryTint::Graphite, |c| c.tint)
}

// ------------------------------------------------------------------------------------------------
// Left side: small month, calendars, tasks
// ------------------------------------------------------------------------------------------------

fn left_rail(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    st: &mut State,
    ix: &Index,
    act: &mut Actions,
    rect: Rect,
    anchor: NaiveDate,
) {
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("cal_rail_ui")
            .max_rect(rect.shrink2(vec2(12.0, 0.0))),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical()
        .id_salt("cal_rail_scroll")
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let w = 224.0;
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(12.0);
            let mark = |d: NaiveDate| ix.on(d).first().map(|&i| look(&ix.items[i], false).bar);
            let mut picker = DayPicker::new(Id::unique("cal_mini"))
                .sunday_first(ks.calendar_sunday_first)
                .cell(32.0)
                .marks(&mark);
            picker = if ks.calendar_mode == View::Columns {
                let a = cal::week_start(anchor, weekday_first(ks));
                picker.range(a, a + Duration::days(6))
            } else {
                picker.day(Some(anchor))
            };
            if let Some(d) = picker.show(ui) {
                act.go = Some(d);
            }
            calendar_list(ui, ks, st, w);
            task_list(ui, ks, st, act, anchor, w);
            ui.add_space(24.0);
        });
}

fn caption(ui: &mut Ui, w: f32, text: &str) -> Rect {
    ui.add_space(24.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
    ui.painter().text(
        pos2(r.left() + 8.0, r.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::new(11.0, semibold_family()),
        text_muted(),
    );
    ui.add_space(4.0);
    r
}

fn calendar_list(ui: &mut Ui, ks: &mut KnowledgeSpace, st: &mut State, w: f32) {
    let cap = caption(ui, w, crate::i18n::say("Calendars"));
    let mut head = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(cap)
            .layout(Layout::right_to_left(Align::Center)),
    );
    if nsm::button(
        &mut head,
        "cal_add",
        Some(IconKind::Plus),
        "",
        ButtonVariant::Ghost,
        24.0,
    )
    .tip("Add a calendar")
    .clicked()
    {
        let used: Vec<CategoryTint> = ks.categories.iter().map(|c| c.tint).collect();
        let c = CalendarCategory {
            name: crate::i18n::say("New calendar").to_owned(),
            tint: *CategoryTint::ALL
                .iter()
                .min_by_key(|t| used.iter().filter(|u| u == t).count())
                .unwrap_or(&CategoryTint::Sky),
            ..CalendarCategory::default()
        };
        st.rename = Some((c.id, c.name.clone()));
        ks.categories.push(c);
        ks.dirty = true;
    }
    let mut export = None;
    let mut refresh = None;
    for i in 0..ks.categories.len() {
        let cat = &mut ks.categories[i];
        let id = cat.id;
        let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
        let (_, color, _) = tint_colors(cat.tint, is_dark());
        let on = motion::tween(
            ui.ctx(),
            resp.id.with("on"),
            f32::from(u8::from(cat.visible)),
            0.16,
            motion::EASE_OUT,
        );
        let hot = resp.hovered() || ui.rect_contains_pointer(r);
        if hot {
            ui.painter().rect_filled(r, 8.0, fill_soft());
        }
        let boxed = Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), vec2(16.0, 16.0));
        ui.painter().rect(
            boxed,
            5.0,
            color.gamma_multiply(on),
            Stroke::new(1.5_f32, color),
            StrokeKind::Inside,
        );
        if on > 0.4 {
            let tick = Rect::from_center_size(boxed.center(), vec2(10.0, 10.0));
            paint_icon(ui.painter(), tick, IconKind::Check, Color32::WHITE);
        }
        let text = Rect::from_min_max(
            pos2(r.left() + 32.0, r.top()),
            pos2(r.right() - 32.0, r.bottom()),
        );
        if let Some((rid, name)) = st.rename.as_mut().filter(|(rid, _)| *rid == id) {
            let _ = rid;
            let edit = ui.put(
                text.shrink2(vec2(0.0, 4.0)),
                line_edit(name).desired_width(text.width()),
            );
            if !edit.has_focus() && !edit.lost_focus() {
                edit.request_focus();
            }
            if edit.lost_focus() {
                if !name.trim().is_empty() && !ui.input(|i| i.key_pressed(Key::Escape)) {
                    cat.name = name.trim().to_owned();
                    ks.dirty = true;
                }
                st.rename = None;
            }
            continue;
        }
        let ink = if cat.visible {
            text_primary()
        } else {
            text_muted()
        };
        text_in(
            ui.painter(),
            text,
            &cat.name,
            FontId::proportional(13.0),
            ink,
        );
        let more_r = Rect::from_center_size(pos2(r.right() - 16.0, r.center().y), vec2(24.0, 24.0));
        let more = ui.interact(more_r, resp.id.with("more"), Sense::click());
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&more));
        if hot || open {
            if more.hovered() || open {
                ui.painter().rect_filled(more_r, 8.0, fill_control());
            }
            let dots = Rect::from_center_size(more_r.center(), vec2(14.0, 14.0));
            paint_icon(ui.painter(), dots, IconKind::MoreDots, text_secondary());
        } else if cat.source_url.is_some() || cat.account.is_some() {
            let cloud = Rect::from_center_size(more_r.center(), vec2(13.0, 13.0));
            paint_icon(ui.painter(), cloud, IconKind::Cloud, text_muted());
        }
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, true, cat.visible, &cat.name)
        });
        if resp.clicked() {
            cat.visible = !cat.visible;
            ks.dirty = true;
        }
        let cat = &mut ks.categories[i];
        let mut dirty = false;
        menu(&more, 208.0, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for t in CategoryTint::ALL {
                    let (_, c, _) = tint_colors(t, is_dark());
                    let (sr, s) = ui.allocate_exact_size(vec2(26.0, 28.0), Sense::click());
                    let k = motion::hover_fade(ui.ctx(), s.id, s.hovered());
                    ui.painter().circle_filled(sr.center(), 8.0 + k, c);
                    if t == cat.tint {
                        ui.painter()
                            .circle_stroke(sr.center(), 11.0, Stroke::new(1.5_f32, c));
                    }
                    if s.tip(crate::i18n::say(t.label())).clicked() {
                        cat.tint = t;
                        dirty = true;
                    }
                }
            });
            ui.add_space(4.0);
            widgets::menu_divider(ui);
            if widgets::cmd_row_shortcut(ui, IconKind::Pen, "Rename", "", false).clicked() {
                st.rename = Some((id, cat.name.clone()));
            }
            if (cat.source_url.is_some() || cat.account.is_some())
                && widgets::cmd_row_shortcut(ui, IconKind::Rotate, "Refresh now", "", false)
                    .clicked()
            {
                refresh = Some(id);
            }
            if widgets::cmd_row_shortcut(ui, IconKind::Export, "Export as .ics…", "", false)
                .clicked()
            {
                export = Some(id);
            }
            if widgets::cmd_row_shortcut(ui, IconKind::Trash, "Delete…", "", true).clicked() {
                st.remove = Some(id);
            }
        });
        ks.dirty |= dirty;
    }
    if let Some(id) = export {
        export_dialog(ks, Some(id));
    }
    if refresh.is_some_and(|id| {
        ks.categories
            .iter()
            .any(|c| c.id == id && c.account.is_some())
    }) {
        account::keep_same(ui, ks, st, refresh);
    }
    let old = Utc::now() - Duration::hours(1);
    for c in &ks.categories {
        let due = c.refreshed_at.is_none_or(|t| t < old);
        let waiting = st.downloads.iter().any(|(id, _)| *id == c.id);
        if let Some(url) = &c.source_url
            && (due || refresh == Some(c.id))
            && !waiting
        {
            st.downloads.push((c.id, download(ui.ctx(), url)));
        }
    }
}

fn task_list(
    ui: &mut Ui,
    ks: &KnowledgeSpace,
    st: &mut State,
    act: &mut Actions,
    anchor: NaiveDate,
    w: f32,
) {
    caption(ui, w, crate::i18n::say("Tasks"));
    let mut open: Vec<&KnowledgeTask> = ks.tasks.iter().collect();
    open.sort_by_key(|t| (t.done, t.due_date.is_none(), t.due_date.clone()));
    for t in open.into_iter().take(14) {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 8.0, fill_soft());
        }
        let c = pos2(r.left() + 16.0, r.center().y);
        paint_task_ring(ui, c, t.done, resp.id);
        let due = t.due_date.as_deref().and_then(parse_day);
        let mut right = r.right() - 8.0;
        if let Some(d) = due {
            let late = d < Local::now().date_naive() && !t.done;
            let g = ui.painter().text(
                pos2(right, r.center().y),
                Align2::RIGHT_CENTER,
                d.said("%-d %b"),
                FontId::proportional(11.0),
                if late { status_danger() } else { text_muted() },
            );
            right = g.left() - 8.0;
        }
        let text = Rect::from_min_max(pos2(r.left() + 32.0, r.top()), pos2(right, r.bottom()));
        let ink = if t.done { text_muted() } else { text_primary() };
        text_in(
            ui.painter(),
            text,
            &t.title,
            FontId::proportional(13.0),
            ink,
        );
        if resp.clicked() {
            act.toggle_task = Some(t.id);
        }
    }
    ui.add_space(4.0);
    let hint = crate::i18n::fill("Add a task for {}", &[&anchor.said("%-d %b")]);
    let field = ui.add(field(&mut st.quick_task, &hint, w));
    if field.lost_focus()
        && ui.input(|i| i.key_pressed(Key::Enter))
        && !st.quick_task.trim().is_empty()
    {
        let title = std::mem::take(&mut st.quick_task).trim().to_owned();
        ui.data_mut(|d| d.insert_temp(new_task_id(), (title, day_key(anchor))));
        field.request_focus();
    }
}

fn new_task_id() -> Id {
    Id::unique("cal_new_task")
}

fn paint_task_ring(ui: &Ui, c: Pos2, done: bool, id: Id) {
    let t = motion::tween(
        ui.ctx(),
        id.with("done"),
        f32::from(u8::from(done)),
        0.18,
        motion::EASE_OUT,
    );
    ui.painter().circle_stroke(
        c,
        7.0,
        Stroke::new(1.5_f32, text_muted().gamma_multiply(1.0 - t)),
    );
    if t > 0.01 {
        ui.painter().circle_filled(c, 7.0 * t, status_success());
        let tick = Rect::from_center_size(c, vec2(9.0, 9.0) * t);
        paint_icon(ui.painter(), tick, IconKind::Check, Color32::WHITE);
    }
}

// ------------------------------------------------------------------------------------------------
// Day and week
// ------------------------------------------------------------------------------------------------

fn snap(min: f32) -> u16 {
    ((min / f32::from(SNAP)).round() * f32::from(SNAP)).clamp(0.0, f32::from(DAY_MIN)) as u16
}

/// The whole day in a small card, for months where it does not fit in the cell.
fn day_list(ui: &mut Ui, ks: &KnowledgeSpace, st: &mut State, ix: &Index, act: &mut Actions) {
    let Some((day, anchor)) = st.more else { return };
    let id = Id::unique("cal_day_list");
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(anchor.left_top() - vec2(8.0, 48.0))
        .constrain_to(ui.ctx().content_rect().shrink(8.0))
        .show(ui.ctx(), |ui| {
            surfaces::frame(ui, 16, Elevation::Popover, Margin::same(12), |ui| {
                ui.set_width(240.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                let title = day.said("%A, %-d %B");
                let head = ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .font(FontId::new(14.0, semibold_family()))
                            .color(text_primary()),
                    )
                    .sense(Sense::click()),
                );
                if head.tip("Open this day").clicked() {
                    act.go = Some(day);
                    act.view = Some(View::List);
                    st.more = None;
                }
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for &k in ix.on(day) {
                            let (r, _) = ui.allocate_exact_size(vec2(240.0, 22.0), Sense::hover());
                            chip(ui, ks, st, act, &ix.items[k], r, (true, true), &|_| day);
                        }
                    });
            });
        });
    motion::pop_layer(ui.ctx(), area.response.layer_id, id, anchor.center(), 0.94);
    if act.open.is_some()
        || st.drag.is_some()
        || ui.input(|i| i.key_pressed(Key::Escape))
        || (area.response.clicked_elsewhere() && !egui::Popup::is_any_open(ui.ctx()))
    {
        st.more = None;
    }
}

// ------------------------------------------------------------------------------------------------
// Year
// ------------------------------------------------------------------------------------------------

fn ask_scope(ui: &mut Ui, ks: &mut KnowledgeSpace, st: &mut State) {
    let Some((change, day)) = st.ask.clone() else {
        return;
    };
    let delete = matches!(change, Change::Delete(_));
    // A different repeat pattern cannot apply to a single occurrence.
    let pattern = match &change {
        Change::Save(ev) => ks.events.iter().find(|e| e.id == ev.id).is_some_and(|o| {
            (o.recurrence, o.repeat_every, o.repeat_days, o.repeat_nth)
                != (
                    ev.recurrence,
                    ev.repeat_every,
                    ev.repeat_days,
                    ev.repeat_nth,
                )
                || (&o.repeat_until, o.repeat_count) != (&ev.repeat_until, ev.repeat_count)
        }),
        Change::Delete(_) => false,
    };
    let mut answer = None;
    let modal = surfaces::nsm_modal_dialog(ui.ctx(), Id::unique("cal_ask"), |ui| {
        ui.set_width(296.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(
            RichText::new(if delete {
                crate::i18n::say("Delete a repeating event")
            } else {
                crate::i18n::say("Change a repeating event")
            })
            .font(FontId::new(16.0, semibold_family()))
            .color(text_primary()),
        );
        ui.label(
            RichText::new(crate::i18n::say("Which of its dates is this for?"))
                .size(13.0)
                .color(text_secondary()),
        );
        ui.add_space(8.0);
        for (scope, label) in [
            (Scope::Only, crate::i18n::say("Only this one")),
            (Scope::Future, crate::i18n::say("This and all later ones")),
            (Scope::All, crate::i18n::say("All of them")),
        ] {
            if pattern && scope == Scope::Only {
                continue;
            }
            if widgets::full_width_button(ui, None, label, false, delete && scope == Scope::All)
                .clicked()
            {
                answer = Some(Some(scope));
            }
        }
        if widgets::full_width_button(ui, None, crate::i18n::say("Cancel"), false, false).clicked()
        {
            answer = Some(None);
        }
    });
    if modal.should_close() {
        answer = Some(None);
    }
    if let Some(choice) = answer {
        st.ask = None;
        if let Some(scope) = choice {
            st.commit(ui, ks, change, day, scope);
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Undo, keys
// ------------------------------------------------------------------------------------------------

/// Takes back the last change to the events, for the Undo of a message.
pub fn take_back(ctx: &egui::Context, ks: &mut KnowledgeSpace) {
    let st = ctx.data_mut(|d| d.remove_temp::<State>(state_id()));
    if let Some(mut st) = st {
        undo(ctx, ks, &mut st);
        ctx.data_mut(|d| d.insert_temp(state_id(), st));
    }
}

fn undo(ctx: &egui::Context, ks: &mut KnowledgeSpace, st: &mut State) {
    if let Some(old) = st.undo.pop() {
        ks.events = Arc::unwrap_or_clone(old);
        ks.dirty = true;
        st.card = None;
        ctx.request_repaint();
    }
}

fn keys(
    ui: &Ui,
    ks: &mut KnowledgeSpace,
    st: &mut State,
    act: &mut Actions,
    anchor: NaiveDate,
    today: NaiveDate,
) {
    let ctx = ui.ctx();
    let busy = ctx.memory(|m| m.focused().is_some())
        || st.card.is_some()
        || st.ask.is_some()
        || st.subscribe.is_some()
        || st.remove.is_some()
        || egui::Popup::is_any_open(ctx);
    if busy {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)) {
        undo(ctx, ks, st);
        return;
    }
    // Each command answers to its plain letter and to Ctrl with it, as in other calendars.
    let pressed = |k| {
        ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, k) || i.consume_key(egui::Modifiers::COMMAND, k)
        })
    };
    for (letter, number, view) in [
        (Key::D, Key::Num1, View::List),
        (Key::W, Key::Num2, View::Columns),
        (Key::M, Key::Num3, View::Grid),
        (Key::Y, Key::Num4, View::Month),
    ] {
        if pressed(letter) || pressed(number) {
            act.view = Some(view);
        }
    }
    if pressed(Key::T) {
        act.go = Some(today);
    } else if pressed(Key::ArrowLeft) {
        act.go = Some(step(ks.calendar_mode, anchor, -1));
    } else if pressed(Key::ArrowRight) {
        act.go = Some(step(ks.calendar_mode, anchor, 1));
    } else if pressed(Key::Slash) || pressed(Key::F) {
        st.search = Some(String::new());
    } else if pressed(Key::N) {
        let ev = blank_event(ks, anchor, next_hour(Local::now().hour()), None);
        let at = ctx.content_rect().center_top() + vec2(0.0, 160.0);
        act.create = Some((ev, Rect::from_center_size(at, vec2(1.0, 1.0))));
    }
}

// ------------------------------------------------------------------------------------------------
// Files, links, removing a calendar
// ------------------------------------------------------------------------------------------------

pub fn export_dialog(ks: &KnowledgeSpace, only: Option<Uuid>) {
    let name = only
        .and_then(|id| ks.categories.iter().find(|c| c.id == id))
        .map_or(crate::i18n::say("Calendar"), |c| c.name.as_str());
    let Some(dest) = rfd::FileDialog::new()
        .set_file_name(format!("{name}.ics"))
        .add_filter(crate::i18n::say("Calendar"), &["ics"])
        .save_file()
    else {
        return;
    };
    let events: Vec<KnowledgeEvent> = ks
        .events
        .iter()
        .filter(|e| only.is_none_or(|id| e.category_id == id))
        .cloned()
        .collect();
    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        if let Err(e) = std::fs::write(&dest, cal::export_ics(&events, Utc::now())) {
            crate::logging::emit(
                crate::logging::LogLevel::Warn,
                "calendar",
                format_args!("export failed: {e}"),
            );
        }
    });
}

/// Pick an `.ics` file and add its events to a calendar of the same name. Returns how many.
pub fn import_dialog(ks: &mut KnowledgeSpace) -> usize {
    let Some(path) = rfd::FileDialog::new()
        .add_filter(crate::i18n::say("Calendar"), &["ics"])
        .pick_file()
    else {
        ks.import_status = None;
        return 0;
    };
    match std::fs::read(&path) {
        Ok(raw) => {
            let name = path
                .file_stem()
                .map_or(crate::i18n::say("Imported").into(), |s| {
                    s.to_string_lossy().into_owned()
                });
            let id = calendar_named(ks, &name, None);
            let n = ks.import_ics(&String::from_utf8_lossy(&raw), id);
            ks.import_status = Some(match n {
                0 => crate::i18n::say("That file holds no events").to_owned(),
                1 => crate::i18n::fill("1 event added to {name}", &[&name]),
                n => crate::i18n::fill("{n} events added to {name}", &[&n, &name]),
            });
            n
        }
        Err(e) => {
            ks.import_status = Some(crate::i18n::fill("Could not read the file: {e}", &[&e]));
            0
        }
    }
}

pub fn calendar_named(ks: &mut KnowledgeSpace, name: &str, url: Option<String>) -> Uuid {
    if url.is_none()
        && let Some(c) = ks.categories.iter().find(|c| {
            c.name.eq_ignore_ascii_case(name) && c.source_url.is_none() && c.account.is_none()
        })
    {
        return c.id;
    }
    let c = CalendarCategory {
        name: name.to_owned(),
        tint: CategoryTint::ALL[ks.categories.len() % CategoryTint::ALL.len()],
        source_url: url,
        ..CalendarCategory::default()
    };
    let id = c.id;
    ks.categories.push(c);
    ks.dirty = true;
    id
}

/// Fetch a link in the background.
fn download(ctx: &egui::Context, url: &str) -> Download {
    let slot = Download::default();
    let (out, ctx, url) = (slot.clone(), ctx.clone(), url.to_owned());
    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        let res = crate::cloud::http::default_client()
            .send(&crate::cloud::http::HttpRequest::get(url))
            .and_then(|r| r.checked())
            .map(|r| r.text())
            .map_err(|e| e.to_string().chars().take(140).collect());
        if let Ok(mut s) = out.lock() {
            *s = Some(res);
        }
        ctx.request_repaint();
    });
    slot
}

fn finish_downloads(ui: &Ui, ks: &mut KnowledgeSpace, st: &mut State) {
    let mut done = Vec::new();
    st.downloads.retain(|(id, slot)| {
        let res = slot.lock().ok().and_then(|mut s| s.take());
        let waiting = res.is_none();
        done.extend(res.map(|r| (*id, r)));
        waiting
    });
    for (id, res) in done {
        let name = ks
            .categories
            .iter()
            .find(|c| c.id == id)
            .map_or(String::new(), |c| c.name.clone());
        match res {
            Ok(raw) if raw.contains("BEGIN:VCALENDAR") => {
                ks.refresh_subscription(id, &raw);
            }
            // Keep the events from last time; try again in an hour.
            other => {
                if let Some(c) = ks.categories.iter_mut().find(|c| c.id == id) {
                    c.refreshed_at = Some(Utc::now());
                }
                let why = other
                    .err()
                    .unwrap_or_else(|| crate::i18n::say("it is not a calendar").to_owned());
                st.say(
                    ui,
                    crate::i18n::fill("{name} could not be refreshed: {why}", &[&name, &why]),
                );
            }
        }
    }
}

fn subscribe_dialog(ui: &mut Ui, ks: &mut KnowledgeSpace, st: &mut State) {
    let Some(mut s) = st.subscribe.take() else {
        return;
    };
    let mut go = false;
    let mut cancel = false;
    let modal = surfaces::nsm_modal_dialog(ui.ctx(), Id::unique("cal_subscribe"), |ui| {
        ui.set_width(384.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(
            RichText::new(crate::i18n::say("Subscribe to a calendar"))
                .font(FontId::new(16.0, semibold_family()))
                .color(text_primary()),
        );
        ui.label(
            RichText::new(crate::i18n::say("Paste its https or webcal link. It is refreshed every hour while the calendar is open."))
                .size(13.0)
                .color(text_secondary()),
        );
        let f = ui.add(field(&mut s.url, "https://example.com/holidays.ics", 384.0));
        go = f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if let Some(e) = &s.error {
            ui.label(RichText::new(e).size(12.0).color(status_danger()));
        }
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            go |= nsm::button(
                ui,
                "cal_sub_go",
                None,
                crate::i18n::say("Subscribe"),
                ButtonVariant::Primary,
                32.0,
            )
            .clicked();
            cancel = nsm::button(
                ui,
                "cal_sub_no",
                None,
                crate::i18n::say("Cancel"),
                ButtonVariant::Ghost,
                32.0,
            )
            .clicked();
        });
    });
    if cancel || modal.should_close() {
        return;
    }
    if go {
        let url = s.url.trim();
        let url = url
            .strip_prefix("webcal://")
            .or(url.strip_prefix("webcals://"))
            .map_or(url.to_owned(), |rest| format!("https://{rest}"));
        if url.starts_with("https://") || url.starts_with("http://") {
            let host = url
                .split('/')
                .nth(2)
                .unwrap_or(crate::i18n::say("Subscribed"))
                .to_owned();
            let id = calendar_named(ks, &host, Some(url.clone()));
            st.downloads.push((id, download(ui.ctx(), &url)));
            return;
        }
        s.error =
            Some(crate::i18n::say("The link has to start with https:// or webcal://").to_owned());
    }
    st.subscribe = Some(s);
}

fn remove_calendar(ui: &mut Ui, ks: &mut KnowledgeSpace, st: &mut State) {
    let Some(id) = st.remove else { return };
    let Some(cat) = ks.categories.iter().find(|c| c.id == id) else {
        st.remove = None;
        return;
    };
    let n = ks.events.iter().filter(|e| e.category_id == id).count();
    let title = crate::i18n::fill("Delete “{}”?", &[&cat.name]);
    let there = cat.account.is_some();
    let body = match n {
        _ if there => {
            crate::i18n::say("It stays in your account and is only removed from here.").to_owned()
        }
        0 => crate::i18n::say("It holds no events.").to_owned(),
        1 => crate::i18n::say("Its one event is deleted with it.").to_owned(),
        n => crate::i18n::fill("Its {n} events are deleted with it.", &[&n]),
    };
    let mut answer = None;
    let modal = surfaces::nsm_modal_dialog(ui.ctx(), Id::unique("cal_remove"), |ui| {
        ui.set_width(296.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(
            RichText::new(title)
                .font(FontId::new(16.0, semibold_family()))
                .color(text_primary()),
        );
        ui.label(RichText::new(body).size(13.0).color(text_secondary()));
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if nsm::button(
                ui,
                "cal_rm_yes",
                None,
                crate::i18n::say("Delete"),
                ButtonVariant::Danger,
                32.0,
            )
            .clicked()
            {
                answer = Some(true);
            }
            if nsm::button(
                ui,
                "cal_rm_no",
                None,
                crate::i18n::say("Cancel"),
                ButtonVariant::Ghost,
                32.0,
            )
            .clicked()
            {
                answer = Some(false);
            }
        });
    });
    if modal.should_close() {
        answer = Some(false);
    }
    if let Some(yes) = answer {
        st.remove = None;
        if yes {
            ks.events.retain(|e| e.category_id != id);
            ks.categories.retain(|c| c.id != id);
            st.undo.clear(); // its events have no calendar to come back to
            ks.dirty = true;
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Reminders
// ------------------------------------------------------------------------------------------------

/// Reminders that came due since the last call. Asks for another look within half a minute while any
/// event has one.
pub fn due_reminders(ctx: &egui::Context, ks: &KnowledgeSpace) -> Vec<String> {
    if !ks.events.iter().any(|e| e.alert_min.is_some()) {
        return Vec::new();
    }
    let id = Id::unique("cal_reminders_seen");
    let now = Local::now().naive_local();
    let seen = ctx
        .data(|d| d.get_temp::<NaiveDateTime>(id))
        .unwrap_or(now - Duration::minutes(1));
    ctx.request_repaint_after(std::time::Duration::from_secs(20));
    if now - seen < Duration::seconds(15) {
        return Vec::new();
    }
    ctx.data_mut(|d| d.insert_temp(id, now));
    cal::due_alerts(&ks.events, seen, now)
        .into_iter()
        .map(|(i, min)| {
            let title = &ks.events[i].title;
            match min {
                0 => crate::i18n::fill("{title} starts now", &[&title]),
                1 => crate::i18n::fill("{title} starts in 1 minute", &[&title]),
                2..=90 => crate::i18n::fill("{title} starts in {min} minutes", &[&title, &min]),
                91..=2000 => {
                    crate::i18n::fill("{title} starts in {} hours", &[&title, &((min + 30) / 60)])
                }
                _ => crate::i18n::fill(
                    "{title} starts in {} days",
                    &[&title, &((min + 720) / 1440)],
                ),
            }
        })
        .collect()
}
