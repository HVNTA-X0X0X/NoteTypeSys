//! The other layouts of a database: calendar, timeline, gallery, list, chart, form and feed. The
//! table and the board are in `knowledge_db`.

use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;
use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Id, Key, Layout,
    Margin, Popup, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2,
    vec2,
};
use uuid::Uuid;

use super::icons::IconKind;
use super::knowledge_db::{Outcome, add_row, cell_editor, pill_colors, row_summary};
use super::knowledge_standalone::{bare_button, cal_hairline, one_line, paint_cover_banner};
use super::nsm::{self, ButtonVariant};
use super::theme::*;
use crate::engine::calendar::{month_start, shift_months, week_start};
use crate::engine::knowledge_db::{DbReader, is_checked, list_items};
use crate::engine::knowledge_rows::ROW_PAGE;
use crate::engine::knowledge_standalone::{
    DbPropKind, KnowledgeBase, KnowledgeEvent, KnowledgeNote, NotionBlockKind, NotionCover, Page,
};

/// What a layout needs to know besides the database itself.
pub struct Scene<'a> {
    pub reader: &'a DbReader<'a>,
    pub rows: &'a [usize],
    pub notes: &'a [Page],
    pub events: &'a [KnowledgeEvent],
    pub today: NaiveDate,
    pub week_from: Weekday,
    pub compact: bool,
}

impl<'a> Scene<'a> {
    fn page(&self, base: &KnowledgeBase, ri: usize) -> Option<&'a KnowledgeNote> {
        let id = Uuid::parse_str(base.rows[ri].get(ROW_PAGE)?).ok()?;
        self.notes.iter().find(|n| n.id == id).map(|n| &**n)
    }
}

fn parse(text: &str) -> Option<NaiveDate> {
    // Edited and created times start with the day.
    NaiveDate::parse_from_str(text.trim().get(..10)?, "%Y-%m-%d").ok()
}

fn key(day: NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

/// The property that decides a row's colour: its status, or else its first choice.
fn tint_of(base: &KnowledgeBase, ri: usize) -> Color32 {
    let pick = |kind| {
        let mut cols = base.columns.iter();
        cols.find(|c| base.effective_prop_kind(c) == kind)
    };
    let col = pick(DbPropKind::Status).or_else(|| pick(DbPropKind::Select));
    let text = col
        .and_then(|c| base.rows[ri].get(c))
        .map_or("", |s| s.trim());
    if text.is_empty() {
        text_muted()
    } else {
        pill_colors(text).1
    }
}

/// The date the layout shows a row on, worked out for every row that is shown.
fn dates(base: &KnowledgeBase, scene: &Scene, col: &str) -> Vec<(usize, Option<NaiveDate>)> {
    let cell = |ri| parse(&scene.reader.cell(base, ri, col));
    scene.rows.iter().map(|&ri| (ri, cell(ri))).collect()
}

fn no_date(ui: &mut Ui, base: &mut KnowledgeBase) -> Outcome {
    let mut out = Outcome::default();
    if super::empty::show(
        ui,
        IconKind::Calendar,
        crate::i18n::say("No date to go by"),
        crate::i18n::say(
            "This layout places rows by a date, and the database has no date property.",
        ),
        Some(crate::i18n::say("Add “Due”")),
    ) {
        base.columns.push("Due".into());
        base.prop_types.insert("Due".into(), DbPropKind::Date);
        out.dirty = true;
    }
    out
}

/// Something of a row in flight over the calendar.
#[derive(Clone)]
struct DayDrag {
    base: Uuid,
    row: usize,
}

const CHIP_H: f32 = 20.0;

pub fn calendar(ui: &mut Ui, base: &mut KnowledgeBase, scene: &Scene) -> Outcome {
    let Some(col) = base.date_col() else {
        return no_date(ui, base);
    };
    let fixed = base.effective_prop_kind(&col).is_computed();
    let mut out = Outcome::default();
    let today = scene.today;
    let month_id = Id::unique(("kdb_month", base.id, scene.compact));
    let mut month: NaiveDate = ui
        .data(|d| d.get_temp(month_id))
        .unwrap_or_else(|| month_start(today));

    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.label(
            RichText::new(month.said("%B %Y"))
                .size(17.0)
                .family(semibold_family())
                .color(text_primary()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let mut button = |icon, name: &'static str, tip| {
                let id = ("kdb_cal", base.id, scene.compact, name);
                nsm::button(
                    ui,
                    id,
                    icon,
                    if icon.is_some() { "" } else { name },
                    ButtonVariant::Ghost,
                    28.0,
                )
                .tip(tip)
                .clicked()
            };
            if button(
                Some(IconKind::ChevronRight),
                crate::i18n::say("Next"),
                crate::i18n::say("Next month"),
            ) {
                month = shift_months(month, 1);
            }
            if button(
                None,
                crate::i18n::say("Today"),
                crate::i18n::say("This month"),
            ) {
                month = month_start(today);
            }
            if button(
                Some(IconKind::ChevronLeft),
                crate::i18n::say("Previous"),
                crate::i18n::say("Previous month"),
            ) {
                month = shift_months(month, -1);
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(month_id, month));
    ui.add_space(8.0);

    let first = week_start(month, scene.week_from);
    let next = shift_months(month, 1);
    let weeks = ((next - first).num_days() + 6) / 7;
    let cell_h = if scene.compact { 76.0 } else { 104.0 };
    let head_h = 24.0;
    let size = vec2(
        ui.available_width().max(360.0),
        head_h + weeks as f32 * cell_h,
    );
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let cell_w = area.width() / 7.0;
    let line = Stroke::new(1.0_f32, cal_hairline(is_dark()));
    let grid = Rect::from_min_max(pos2(area.left(), area.top() + head_h), area.max);
    for d in 0..7_i64 {
        ui.painter().text(
            pos2(
                area.left() + (d as f32 + 1.0) * cell_w - 8.0,
                area.top() + head_h / 2.0,
            ),
            Align2::RIGHT_CENTER,
            (first + Duration::days(d)).said("%a"),
            FontId::proportional(12.0),
            text_muted(),
        );
    }
    ui.painter().rect_filled(grid, 12, card_fill());

    let mut on_day: BTreeMap<NaiveDate, Vec<usize>> = BTreeMap::new();
    for (ri, day) in dates(base, scene, &col) {
        if let Some(d) = day {
            on_day.entry(d).or_default().push(ri);
        }
    }
    let room = ((cell_h - 36.0) / (CHIP_H + 2.0)).floor() as usize;
    let mut moved: Option<(usize, NaiveDate)> = None;
    let mut add: Option<NaiveDate> = None;
    for i in 0..weeks * 7 {
        let day = first + Duration::days(i);
        let (c, r) = ((i % 7) as f32, (i / 7) as f32);
        let rect = Rect::from_min_size(
            pos2(grid.left() + c * cell_w, grid.top() + r * cell_h),
            vec2(cell_w, cell_h),
        );
        if r > 0.0 {
            ui.painter().hline(rect.x_range(), rect.top(), line);
        }
        if c > 0.0 {
            ui.painter().vline(rect.left(), rect.y_range(), line);
        }
        let id = Id::unique(("kdb_day", base.id, scene.compact, i));
        let cell = ui.interact(rect, id, Sense::click());
        if !fixed
            && cell
                .dnd_hover_payload::<DayDrag>()
                .is_some_and(|d| d.base == base.id)
        {
            ui.painter()
                .rect_filled(rect.shrink(2.0), 8, accent_color().gamma_multiply(0.12));
        }
        if let Some(d) = cell
            .dnd_release_payload::<DayDrag>()
            .filter(|d| d.base == base.id)
        {
            moved = Some((d.row, day));
        }
        let mid = pos2(rect.right() - 16.0, rect.top() + 16.0);
        if day == today {
            ui.painter().circle_filled(mid, 11.0, accent_color());
        }
        let ink = if day == today {
            crate::ui::theme::on_accent()
        } else if day.month() == month.month() {
            text_primary()
        } else {
            text_muted()
        };
        let family = if day == today {
            semibold_family()
        } else {
            FontFamily::Proportional
        };
        ui.painter().text(
            mid,
            Align2::CENTER_CENTER,
            day.day(),
            FontId::new(13.0, family),
            ink,
        );

        if !fixed && ui.rect_contains_pointer(rect) {
            let plus = Rect::from_min_size(rect.min + vec2(4.0, 4.0), vec2(24.0, 24.0));
            let mut inner = ui.new_child(UiBuilder::new().max_rect(plus).id_salt(id));
            let id = ("kdb_day_add", base.id, i);
            let b = nsm::button(
                &mut inner,
                id,
                Some(IconKind::Plus),
                "",
                ButtonVariant::Ghost,
                24.0,
            );
            if b.tip("New on this day").clicked() {
                add = Some(day);
            }
        }
        if !fixed && cell.double_clicked() {
            add = Some(day);
        }

        let rows = on_day.get(&day).map_or(&[][..], Vec::as_slice);
        let name = key(day);
        let events: Vec<&KnowledgeEvent> = scene.events.iter().filter(|e| e.date == name).collect();
        let all = rows.len() + events.len();
        let shown = if all > room {
            room.saturating_sub(1)
        } else {
            all
        };
        let place = |n: usize| {
            Rect::from_min_size(
                pos2(
                    rect.left() + 4.0,
                    rect.top() + 32.0 + n as f32 * (CHIP_H + 2.0),
                ),
                vec2(cell_w - 8.0, CHIP_H),
            )
        };
        for (n, &ri) in rows.iter().take(shown).enumerate() {
            if chip(ui, base, ri, place(n), fixed) {
                out.open_row = Some(ri);
            }
        }
        for (n, e) in events.iter().enumerate() {
            let at = rows.len() + n;
            if at < shown {
                let r = place(at);
                ui.painter()
                    .circle_filled(pos2(r.left() + 6.0, r.center().y), 2.5, text_muted());
                let text = r.with_min_x(r.left() + 14.0);
                one_line(
                    ui.painter(),
                    text,
                    &e.title,
                    FontId::proportional(11.5),
                    text_muted(),
                );
            }
        }
        if all > shown {
            let r = place(shown);
            let more = ui.interact(r, id.with("more"), Sense::click());
            let ink = if more.hovered() {
                text_primary()
            } else {
                text_muted()
            };
            let label = crate::i18n::fill("{} more", &[&(all - shown)]);
            let at = pos2(r.left() + 6.0, r.center().y);
            ui.painter().text(
                at,
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(11.5),
                ink,
            );
            Popup::menu(&more).show(|ui| {
                ui.set_width(220.0);
                ui.label(
                    RichText::new(day.said("%A, %-d %B"))
                        .size(13.0)
                        .family(semibold_family()),
                );
                ui.add_space(4.0);
                for &ri in rows {
                    let (r, _) = ui.allocate_exact_size(vec2(220.0, CHIP_H + 4.0), Sense::hover());
                    if chip(ui, base, ri, r.shrink2(vec2(0.0, 2.0)), true) {
                        out.open_row = Some(ri);
                        ui.close();
                    }
                }
                for e in &events {
                    ui.label(RichText::new(&e.title).size(12.0).color(text_muted()));
                }
            });
        }
    }
    ui.painter().rect_stroke(grid, 12, line, StrokeKind::Inside);

    if let Some((ri, day)) = moved
        && let Some(row) = base.rows.get_mut(ri)
    {
        move_day(row, &col, day);
        out.dirty = true;
    }
    if let Some(day) = add {
        out.open_row = Some(add_row(base, today, Some((&col, &key(day)))));
        out.dirty = true;
    }
    if let Some(d) = egui::DragAndDrop::payload::<DayDrag>(ui.ctx())
        && d.base == base.id
        && let Some(p) = ui.ctx().pointer_interact_pos()
    {
        let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("kdb_day_ghost"));
        let r = Rect::from_min_size(p + vec2(10.0, -10.0), vec2(cell_w - 8.0, CHIP_H));
        paint_chip(&ui.ctx().layer_painter(layer), base, d.row, r, true);
    }
    let undated = scene.rows.len() - on_day.values().map(Vec::len).sum::<usize>();
    if undated > 0 {
        ui.add_space(8.0);
        let rows = if undated == 1 {
            crate::i18n::say("row has")
        } else {
            crate::i18n::say("rows have")
        };
        ui.label(
            RichText::new(crate::i18n::fill(
                "{undated} {rows} no date in “{col}”.",
                &[&undated, &rows, &col],
            ))
            .size(12.0)
            .color(text_muted()),
        );
    }
    out
}

fn move_day(row: &mut BTreeMap<String, String>, col: &str, day: NaiveDate) {
    row.insert(col.to_owned(), key(day));
}

fn paint_chip(p: &egui::Painter, base: &KnowledgeBase, ri: usize, r: Rect, strong: bool) {
    let tint = tint_of(base, ri);
    p.rect_filled(r, 4, card_fill());
    p.rect_filled(r, 4, tint.gamma_multiply(if strong { 0.28 } else { 0.16 }));
    let bar = Rect::from_min_size(r.min + vec2(3.0, 4.0), vec2(3.0, r.height() - 8.0));
    p.rect_filled(bar, 2, tint);
    let text = Rect::from_min_max(
        pos2(r.left() + 11.0, r.top()),
        pos2(r.right() - 4.0, r.bottom()),
    );
    one_line(
        p,
        text,
        base.row_title(ri),
        FontId::proportional(12.0),
        text_primary(),
    );
}

fn chip(ui: &mut Ui, base: &KnowledgeBase, ri: usize, r: Rect, fixed: bool) -> bool {
    let id = Id::unique((
        "kdb_chip",
        base.row_id(ri).unwrap_or_default(),
        r.top() as i32,
    ));
    let sense = if fixed {
        Sense::click()
    } else {
        Sense::click_and_drag()
    };
    let resp = ui
        .interact(r, id, sense)
        .on_hover_cursor(CursorIcon::PointingHand);
    if !resp.dragged() {
        paint_chip(ui.painter(), base, ri, r, resp.hovered());
    }
    if !fixed {
        resp.dnd_set_drag_payload(DayDrag {
            base: base.id,
            row: ri,
        });
    }
    resp.clicked()
}

// ------------------------------------------------------------------------------------ timeline

/// Part of a bar that is being dragged.
#[derive(Clone, Copy, PartialEq)]
enum Grip {
    Start,
    Body,
    End,
}

#[derive(Clone, Copy)]
struct Pull {
    row: Uuid,
    grip: Grip,
    from: f32,
    start: NaiveDate,
    end: NaiveDate,
}

const LANE_H: f32 = 36.0;

pub fn timeline(ui: &mut Ui, base: &mut KnowledgeBase, scene: &Scene) -> Outcome {
    let Some(end_col) = base.date_col() else {
        return no_date(ui, base);
    };
    let start_col = base.start_col().filter(|c| *c != end_col);
    let fixed = base.effective_prop_kind(&end_col).is_computed();
    let mut out = Outcome::default();
    let today = scene.today;
    let zoom_id = Id::unique(("kdb_zoom", base.id, scene.compact));
    let mut day_w: f32 = ui.data(|d| d.get_temp(zoom_id)).unwrap_or(40.0);
    let jump_id = zoom_id.with("today");
    let mut jump = ui.data(|d| d.get_temp::<bool>(jump_id)).unwrap_or(true);
    ui.horizontal(|ui| {
        let steps = [
            (96.0, crate::i18n::say("Week")),
            (40.0, crate::i18n::say("Month")),
            (12.0, crate::i18n::say("Quarter")),
        ];
        let mut at = steps.iter().position(|s| s.0 == day_w).unwrap_or(1);
        let names: Vec<(usize, &str)> = steps.iter().enumerate().map(|(i, s)| (i, s.1)).collect();
        if super::widgets::segmented(ui, &mut at, &names) {
            day_w = steps[at].0;
            jump = true;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let id = ("kdb_tl_today", base.id, scene.compact);
            if nsm::button(
                ui,
                id,
                None,
                crate::i18n::say("Today"),
                ButtonVariant::Ghost,
                28.0,
            )
            .clicked()
            {
                jump = true;
            }
        });
    });
    ui.data_mut(|d| {
        d.insert_temp(zoom_id, day_w);
        d.insert_temp(jump_id, false);
    });
    ui.add_space(8.0);

    let spans: Vec<(usize, Option<(NaiveDate, NaiveDate)>)> = scene
        .rows
        .iter()
        .map(|&ri| {
            let end = parse(&scene.reader.cell(base, ri, &end_col));
            let start = start_col.as_ref();
            let start = start.and_then(|c| parse(&scene.reader.cell(base, ri, c)));
            let span = match (start, end) {
                (Some(a), Some(b)) => Some((a.min(b), b.max(a))),
                (Some(d), None) | (None, Some(d)) => Some((d, d)),
                (None, None) => None,
            };
            (ri, span)
        })
        .collect();
    // Two years at most either way: a wrong year must not make an endless strip.
    let limit = Duration::days(730);
    let days = spans.iter().filter_map(|s| s.1);
    let from = days
        .clone()
        .map(|s| s.0)
        .min()
        .unwrap_or(today)
        .clamp(today - limit, today);
    let to = days
        .map(|s| s.1)
        .max()
        .unwrap_or(today)
        .clamp(today, today + limit);
    let from = week_start(from - Duration::days(28), scene.week_from);
    let total = (to - from).num_days() + 57;

    let label_w = if scene.compact { 132.0 } else { 200.0 };
    let head_h = 44.0;
    let height = head_h + spans.len().max(1) as f32 * LANE_H + 12.0;
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let line = Stroke::new(1.0_f32, cal_hairline(is_dark()));
    ui.painter().rect_filled(area, 12, card_fill());
    let lane_y = |i: usize| area.top() + head_h + i as f32 * LANE_H;
    for (i, (ri, _)) in spans.iter().enumerate() {
        let r = Rect::from_min_size(pos2(area.left(), lane_y(i)), vec2(label_w, LANE_H));
        let id = Id::unique(("kdb_tl_name", base.id, scene.compact, *ri));
        let resp = ui.interact(r, id, Sense::click());
        if resp.hovered() {
            ui.painter()
                .rect_filled(r.shrink2(vec2(4.0, 2.0)), 8, fill_soft());
        }
        let text = r.shrink2(vec2(12.0, 0.0));
        let font = FontId::new(13.0, semibold_family());
        one_line(
            ui.painter(),
            text,
            base.row_title(*ri),
            font,
            text_primary(),
        );
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            out.open_row = Some(*ri);
        }
    }

    let strip = Rect::from_min_max(pos2(area.left() + label_w, area.top()), area.max);
    let pull_id = zoom_id.with("pull");
    let mut set: Option<(usize, NaiveDate, NaiveDate)> = None;
    let mut inner = ui.new_child(UiBuilder::new().max_rect(strip).id_salt(zoom_id));
    let mut scroll = ScrollArea::horizontal()
        .id_salt(("kdb_tl", base.id, scene.compact))
        .auto_shrink([false, false]);
    if jump {
        let x = (today - from).num_days() as f32 * day_w - strip.width() * 0.3;
        scroll = scroll.horizontal_scroll_offset(x.max(0.0));
    }
    scroll.show_viewport(&mut inner, |ui, view| {
        ui.set_width(total as f32 * day_w);
        ui.set_height(height - 12.0);
        let left = ui.min_rect().left();
        let x_of = |d: NaiveDate| left + (d - from).num_days() as f32 * day_w;
        let p = ui.painter().clone();
        let a = (view.left() / day_w).floor().max(0.0) as i64;
        let b = ((view.right() / day_w).ceil() as i64).min(total);
        let bottom = area.bottom();
        for n in a..b {
            let d = from + Duration::days(n);
            let x = x_of(d);
            let col = Rect::from_min_max(pos2(x, area.top() + head_h), pos2(x + day_w, bottom));
            if matches!(d.weekday(), Weekday::Sat | Weekday::Sun) && day_w > 20.0 {
                p.rect_filled(col, 0, fill_soft().gamma_multiply(0.5));
            }
            let week = d.weekday() == scene.week_from;
            if d.day() == 1 || (week && day_w > 20.0) || day_w > 60.0 {
                p.vline(x, (area.top() + head_h)..=bottom, line);
            }
            if day_w > 20.0 || week {
                let ink = if d == today {
                    Color32::WHITE
                } else {
                    text_muted()
                };
                let mid = pos2(
                    x + if day_w > 20.0 { day_w / 2.0 } else { 6.0 },
                    area.top() + 31.0,
                );
                if d == today {
                    p.circle_filled(mid, 10.0, accent_color());
                }
                let text = if day_w > 60.0 {
                    d.said("%a %-d")
                } else {
                    d.day().to_string()
                };
                let text = if d == today {
                    d.day().to_string()
                } else {
                    text
                };
                p.text(
                    mid,
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(11.5),
                    ink,
                );
            }
        }
        // The month's name stays in sight while any of it is.
        let mut m = month_start(from + Duration::days(a));
        while x_of(m) < left + view.right() {
            let next = shift_months(m, 1);
            let font = FontId::new(12.0, semibold_family());
            let text = p.layout_no_wrap(m.said("%B %Y"), font, text_primary());
            let last = x_of(next) - text.size().x - 12.0;
            let x = (left + view.left() + 8.0).max(x_of(m) + 8.0).min(last);
            if x >= x_of(m) {
                p.galley(pos2(x, area.top() + 6.0), text, text_primary());
            }
            m = next;
        }
        let now = x_of(today) + day_w / 2.0;
        p.vline(
            now,
            (area.top() + head_h)..=bottom,
            Stroke::new(1.0_f32, accent_color()),
        );

        let pull: Option<Pull> = ui.data(|d| d.get_temp(pull_id));
        for (i, (ri, span)) in spans.iter().enumerate() {
            let lane = Rect::from_min_size(
                pos2(left + view.left(), lane_y(i)),
                vec2(view.width(), LANE_H),
            );
            let row = base.row_id(*ri).unwrap_or_default();
            let Some((mut s, mut e)) = *span else {
                if fixed {
                    continue;
                }
                let id = Id::unique(("kdb_tl_set", row, scene.compact));
                let resp = ui.interact(lane, id, Sense::click());
                if let Some(at) = resp.hover_pos() {
                    let d = from + Duration::days(((at.x - left) / day_w).floor() as i64);
                    let r = Rect::from_min_size(
                        pos2(x_of(d), lane.top() + 6.0),
                        vec2(day_w, LANE_H - 12.0),
                    );
                    p.rect_stroke(
                        r,
                        8,
                        Stroke::new(1.0_f32, accent_color()),
                        StrokeKind::Inside,
                    );
                    if resp.tip("Set the date").clicked() {
                        set = Some((*ri, d, d));
                    }
                }
                continue;
            };
            let live = pull.filter(|p| p.row == row);
            if let Some(q) = live
                && let Some(at) = ui.ctx().pointer_interact_pos()
            {
                let by = Duration::days(((at.x - q.from) / day_w).round() as i64);
                (s, e) = match q.grip {
                    Grip::Body => (q.start + by, q.end + by),
                    Grip::Start => ((q.start + by).min(q.end), q.end),
                    Grip::End => (q.start, (q.end + by).max(q.start)),
                };
            }
            let r = Rect::from_min_max(
                pos2(x_of(s) + 2.0, lane.top() + 6.0),
                pos2(x_of(e) + day_w - 2.0, lane.bottom() - 6.0),
            );
            if r.right() < left + view.left() || r.left() > left + view.right() {
                continue;
            }
            let id = Id::unique(("kdb_tl_bar", row, scene.compact));
            let sense = if fixed {
                Sense::click()
            } else {
                Sense::click_and_drag()
            };
            let resp = ui.interact(r.expand2(vec2(2.0, 4.0)), id, sense);
            let tint = tint_of(base, *ri);
            let on = resp.hovered() || live.is_some();
            p.rect_filled(r, 8, tint.gamma_multiply(if on { 0.32 } else { 0.20 }));
            let text = r.shrink2(vec2(10.0, 0.0));
            // Out to the left, the name keeps to the part that shows.
            let text = text.with_min_x(text.left().max(left + view.left() + 8.0));
            if text.width() > 24.0 && !(e == s && day_w < 90.0) {
                let font = FontId::proportional(12.0);
                one_line(
                    &p.with_clip_rect(r.intersect(p.clip_rect())),
                    text,
                    base.row_title(*ri),
                    font,
                    text_primary(),
                );
            }
            // A bar too short for its name has it alongside.
            if text.width() <= 24.0 || (e == s && day_w < 90.0) {
                let beside = Rect::from_min_max(
                    pos2(r.right() + 6.0, r.top()),
                    pos2(r.right() + 240.0, r.bottom()),
                );
                one_line(
                    &p,
                    beside,
                    base.row_title(*ri),
                    FontId::proportional(12.0),
                    text_secondary(),
                );
            }
            let edge = |x: f32| {
                if fixed || start_col.is_none() || r.width() < 24.0 {
                    Grip::Body
                } else if x < r.left() + 8.0 {
                    Grip::Start
                } else if x > r.right() - 8.0 {
                    Grip::End
                } else {
                    Grip::Body
                }
            };
            if let Some(at) = resp.hover_pos() {
                let icon = match edge(at.x) {
                    Grip::Body => CursorIcon::PointingHand,
                    _ => CursorIcon::ResizeHorizontal,
                };
                ui.ctx().set_cursor_icon(icon);
            }
            if resp.drag_started()
                && let Some(at) = ui.ctx().input(|i| i.pointer.press_origin())
            {
                let pull = Pull {
                    row,
                    grip: edge(at.x),
                    from: at.x,
                    start: s,
                    end: e,
                };
                ui.data_mut(|d| d.insert_temp(pull_id, pull));
            }
            if resp.drag_stopped() {
                ui.data_mut(|d| d.remove::<Pull>(pull_id));
                if Some((s, e)) != *span {
                    set = Some((*ri, s, e));
                }
            }
            if resp.clicked() {
                out.open_row = Some(*ri);
            }
            if live.is_none() {
                let days = (e - s).num_days() + 1;
                let when = if days == 1 {
                    e.said("%a, %-d %b")
                } else {
                    crate::i18n::fill(
                        "{} to {}, {days} days",
                        &[&(s.said("%-d %b")), &(e.said("%-d %b")), &days],
                    )
                };
                resp.tip(format!("{}\n{when}", base.row_title(*ri)));
            }
        }
    });
    ui.painter().vline(strip.left(), area.y_range(), line);
    ui.painter()
        .hline(area.x_range(), area.top() + head_h, line);
    ui.painter().rect_stroke(area, 12, line, StrokeKind::Inside);
    if let Some((ri, s, e)) = set {
        let row = &mut base.rows[ri];
        move_day(row, &end_col, e);
        // Something that starts and ends on one day needs no start.
        if let Some(c) = &start_col
            && (s != e || row.get(c).is_some_and(|v| !v.trim().is_empty()))
        {
            move_day(row, c, s);
        }
        out.dirty = true;
    }
    if spans.is_empty() {
        let at = pos2(area.left() + 12.0, lane_y(0) + LANE_H / 2.0);
        let font = FontId::proportional(12.5);
        ui.painter().text(
            at,
            Align2::LEFT_CENTER,
            crate::i18n::say("No rows yet"),
            font,
            text_muted(),
        );
    }
    out
}

// ------------------------------------------------------------------------- gallery, list, feed

/// The first lines of a page, without marks.
fn excerpt(page: &KnowledgeNote, max: usize) -> String {
    let mut out = String::new();
    for b in &page.blocks {
        if b.text.trim().is_empty()
            || matches!(b.kind, NotionBlockKind::Code | NotionBlockKind::Image)
        {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        for s in crate::engine::knowledge_inline::parse(&b.text) {
            out.push_str(&s.text);
        }
        if out.chars().count() > max {
            break;
        }
    }
    out.chars().take(max).collect()
}

fn paint_cover(ui: &mut Ui, r: Rect, page: Option<&KnowledgeNote>) {
    let top = CornerRadius {
        nw: 12,
        ne: 12,
        sw: 0,
        se: 0,
    };
    ui.painter().rect_filled(r, top, fill_soft());
    let Some(page) = page else { return };
    if page.cover != NotionCover::None {
        paint_cover_banner(ui.painter(), r, page.cover, top);
        return;
    }
    let mut pictures = page
        .blocks
        .iter()
        .filter(|b| b.kind == NotionBlockKind::Image);
    if let Some(tex) = pictures
        .find(|b| !b.details.is_empty())
        .and_then(|b| super::knowledge_blocks::texture(ui.ctx(), &b.details))
    {
        // The middle of the picture fills the cover.
        let s = tex.resolution_vec2();
        let k = (r.width() / s.x).max(r.height() / s.y);
        let part = vec2(r.width() / (s.x * k), r.height() / (s.y * k));
        let uv = Rect::from_center_size(pos2(0.5, 0.5), part);
        egui::Image::new(&tex)
            .uv(uv)
            .corner_radius(top)
            .paint_at(ui, r);
        return;
    }
    let text = excerpt(page, 260);
    let area = r.shrink2(vec2(12.0, 12.0));
    let font = FontId::proportional(11.0);
    let galley = ui.painter().layout(text, font, text_muted(), area.width());
    ui.painter()
        .with_clip_rect(area.intersect(ui.clip_rect()))
        .galley(area.min, galley, text_muted());
}

pub fn gallery(ui: &mut Ui, base: &mut KnowledgeBase, scene: &Scene) -> Outcome {
    const GAP: f32 = 12.0;
    const COVER: f32 = 124.0;
    const CARD: f32 = 212.0;
    let mut out = Outcome::default();
    let room = ui.available_width().max(220.0);
    let cols = ((room + GAP) / (220.0 + GAP)).floor().max(1.0) as usize;
    let w = ((room - GAP * (cols - 1) as f32) / cols as f32).floor();
    // The last place adds a row.
    let count = scene.rows.len() + 1;
    let height = count.div_ceil(cols) as f32 * (CARD + GAP) - GAP;
    let (area, _) = ui.allocate_exact_size(vec2(room, height), Sense::hover());
    let line = Stroke::new(1.0_f32, cal_hairline(is_dark()));
    for i in 0..count {
        let at = vec2(
            (i % cols) as f32 * (w + GAP),
            (i / cols) as f32 * (CARD + GAP),
        );
        let r = Rect::from_min_size(area.min + at, vec2(w, CARD));
        if !ui.is_rect_visible(r) {
            continue;
        }
        let Some(&ri) = scene.rows.get(i) else {
            let resp = ui.interact(
                r,
                Id::unique(("kdb_g_new", base.id, scene.compact)),
                Sense::click(),
            );
            let fill = if resp.hovered() {
                fill_control()
            } else {
                fill_soft()
            };
            ui.painter().rect_filled(r, 12, fill);
            let font = FontId::proportional(13.0);
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                crate::i18n::say("+ New"),
                font,
                text_secondary(),
            );
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                out.open_row = Some(add_row(base, scene.today, None));
                out.dirty = true;
            }
            continue;
        };
        let id = Id::unique(("kdb_g", base.row_id(ri).unwrap_or_default(), scene.compact));
        let resp = ui
            .interact(r, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let lift = super::motion::hover_fade(ui.ctx(), id.with("hov"), resp.hovered());
        ui.painter().rect_filled(r, 12, card_fill());
        let page = scene.page(base, ri);
        let cover = Rect::from_min_size(r.min, vec2(w, COVER));
        paint_cover(ui, cover, page);
        let title = Rect::from_min_max(
            pos2(r.left() + 12.0, cover.bottom() + 8.0),
            pos2(r.right() - 12.0, cover.bottom() + 28.0),
        );
        let mut name = base.row_title(ri).to_owned();
        if let Some(n) = page.filter(|n| !n.icon.is_empty() && n.icon != "◇") {
            name = format!("{}  {name}", n.icon);
        }
        one_line(
            ui.painter(),
            title,
            &name,
            FontId::new(13.5, semibold_family()),
            text_primary(),
        );
        let rest = Rect::from_min_max(
            pos2(title.left(), title.bottom() + 6.0),
            r.max - vec2(12.0, 8.0),
        );
        let mut inner = ui.new_child(UiBuilder::new().max_rect(rest).id_salt(id));
        inner.set_clip_rect(rest.intersect(ui.clip_rect()));
        inner.horizontal_wrapped(|ui| row_summary(ui, base, scene.reader, ri, "", 4));
        ui.painter().rect_stroke(r, 12, line, StrokeKind::Inside);
        if lift > 0.0 {
            let edge = Stroke::new(1.0_f32, text_muted().gamma_multiply(lift));
            ui.painter().rect_stroke(r, 12, edge, StrokeKind::Inside);
        }
        if resp.clicked() {
            out.open_row = Some(ri);
        }
    }
    out
}

pub fn list(ui: &mut Ui, base: &mut KnowledgeBase, scene: &Scene) -> Outcome {
    let mut out = Outcome::default();
    let line = Stroke::new(1.0_f32, cal_hairline(is_dark()));
    ui.spacing_mut().item_spacing.y = 0.0;
    for (i, &ri) in scene.rows.iter().enumerate() {
        let size = vec2(ui.available_width(), LANE_H);
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        if !ui.is_rect_visible(r) {
            continue;
        }
        let id = Id::unique(("kdb_l", base.row_id(ri).unwrap_or_default(), scene.compact));
        let resp = ui
            .interact(r, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if i > 0 {
            ui.painter()
                .hline(r.left() + 32.0..=r.right(), r.top(), line);
        }
        if resp.hovered() {
            ui.painter().rect_filled(r, 8, fill_soft());
        }
        let page = scene.page(base, ri);
        let icon = page
            .map(|n| n.icon.as_str())
            .filter(|i| !i.is_empty())
            .unwrap_or("◇");
        let mid = pos2(r.left() + 16.0, r.center().y);
        let font = FontId::proportional(14.0);
        ui.painter()
            .text(mid, Align2::CENTER_CENTER, icon, font, text_secondary());
        let half = r.left() + r.width() * 0.5;
        let name = Rect::from_min_max(pos2(r.left() + 32.0, r.top()), pos2(half, r.bottom()));
        let font = FontId::proportional(13.5);
        one_line(ui.painter(), name, base.row_title(ri), font, text_primary());
        let rest = Rect::from_min_max(pos2(half + 12.0, r.top()), r.max - vec2(8.0, 0.0));
        let layout = Layout::right_to_left(Align::Center);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(rest).layout(layout).id_salt(id));
        inner.set_clip_rect(rest.intersect(ui.clip_rect()));
        row_summary(&mut inner, base, scene.reader, ri, "", 5);
        if resp.clicked() {
            out.open_row = Some(ri);
        }
    }
    ui.add_space(8.0);
    if bare_button(ui, crate::i18n::say("+ New")).clicked() {
        add_row(base, scene.today, None);
        out.dirty = true;
    }
    out
}

/// The newest rows first, each with the start of its page.
pub fn feed(ui: &mut Ui, base: &mut KnowledgeBase, scene: &Scene) -> Outcome {
    let mut out = Outcome::default();
    let w = ui.available_width().clamp(240.0, 680.0);
    // A sorted view keeps its own order.
    let sorted = !base.views[base.active_view_index()].sorts.is_empty();
    let mut rows = scene.rows.to_vec();
    if !sorted {
        let made = |ri: &usize| base.rows[*ri].get("_created").cloned();
        rows.sort_by_cached_key(|ri| std::cmp::Reverse((made(ri), *ri)));
    }
    for ri in rows {
        let page = scene.page(base, ri);
        let shown = Frame::new()
            .fill(card_fill())
            .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(w - 32.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                let title = RichText::new(base.row_title(ri))
                    .size(16.0)
                    .family(semibold_family());
                let title = title.color(text_primary());
                ui.add(egui::Label::new(title).selectable(false).wrap());
                if let Some(text) = page.map(|n| excerpt(n, 320)).filter(|t| !t.is_empty()) {
                    let text = RichText::new(text).size(13.0).color(text_secondary());
                    ui.add(egui::Label::new(text).selectable(false).wrap());
                }
                ui.horizontal_wrapped(|ui| {
                    row_summary(ui, base, scene.reader, ri, "", usize::MAX);
                });
            });
        let id = Id::unique(("kdb_f", base.row_id(ri).unwrap_or_default(), scene.compact));
        let resp = ui.interact(shown.response.rect, id, Sense::click());
        if resp.hovered() {
            let edge = Stroke::new(1.0_f32, text_muted());
            ui.painter()
                .rect_stroke(resp.rect, 12, edge, StrokeKind::Inside);
        }
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            out.open_row = Some(ri);
        }
        ui.add_space(12.0);
    }
    out
}

// --------------------------------------------------------------------------------- chart, form

/// Rows for each value of the view's group, in the order of the options.
fn groups(base: &KnowledgeBase, scene: &Scene, col: &str, sum: &str) -> Vec<(String, f32)> {
    let kind = base.effective_prop_kind(col);
    let mut found: Vec<(String, f32)> = match kind {
        DbPropKind::Status => base
            .status_options
            .iter()
            .map(|s| (s.clone(), 0.0))
            .collect(),
        _ => Vec::new(),
    };
    let mut none = 0.0;
    for &ri in scene.rows {
        let worth = if sum.is_empty() {
            1.0
        } else {
            let text = scene.reader.cell(base, ri, sum);
            text.trim().replace(',', "").parse::<f32>().unwrap_or(0.0)
        };
        let cell = scene.reader.cell(base, ri, col);
        let mut add = |name: &str| match found.iter_mut().find(|f| f.0.eq_ignore_ascii_case(name)) {
            Some(f) => f.1 += worth,
            None => found.push((name.to_owned(), worth)),
        };
        match kind {
            DbPropKind::Checkbox => add(if is_checked(&cell) {
                crate::i18n::say("Checked")
            } else {
                crate::i18n::say("Unchecked")
            }),
            DbPropKind::MultiSelect | DbPropKind::Person if !cell.trim().is_empty() => {
                list_items(&cell).for_each(add);
            }
            _ if cell.trim().is_empty() => none += worth,
            _ => add(cell.trim()),
        }
    }
    if kind != DbPropKind::Status {
        found.sort_by(|a, b| b.1.total_cmp(&a.1));
    }
    if none > 0.0 {
        found.push((crate::i18n::fill("No {}", &[&col.to_lowercase()]), none));
    }
    found.retain(|f| f.1 > 0.0);
    found
}

pub fn chart(ui: &mut Ui, base: &mut KnowledgeBase, scene: &Scene) -> Outcome {
    let view = &base.views[base.active_view_index()];
    let col = view.group_col().to_owned();
    let sum = Some(&view.measure)
        .filter(|m| base.columns.contains(m))
        .cloned()
        .unwrap_or_default();
    let found = groups(base, scene, &col, &sum);
    let items: Vec<(&str, f32)> = found.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let title = if sum.is_empty() {
        crate::i18n::fill("Rows by {}", &[&col.to_lowercase()])
    } else {
        crate::i18n::fill("{sum} by {}", &[&sum, &col.to_lowercase()])
    };
    let n = scene.rows.len();
    let sub = if n == 1 {
        crate::i18n::say("1 row").to_owned()
    } else {
        crate::ui::count_of(n, "row")
    };
    let w = ui.available_width().max(320.0);
    if w >= 620.0 && !scene.compact {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let half = (w - 12.0) * 0.5;
            ui.vertical(|ui| {
                ui.set_width(half);
                nsm::bar_list_card(ui, &title, Some(&sub), &items);
            });
            ui.vertical(|ui| {
                ui.set_width(half);
                nsm::donut_chart_card(ui, crate::i18n::say("Share"), Some(&col), &items);
            });
        });
    } else {
        nsm::bar_list_card(ui, &title, Some(&sub), &items);
    }
    Outcome::default()
}

pub fn form(ui: &mut Ui, base: &mut KnowledgeBase, scene: &Scene) -> Outcome {
    let mut out = Outcome::default();
    let id = Id::unique(("kdb_form", base.id, scene.compact));
    let draft: BTreeMap<String, String> = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let hidden = &base.views[base.active_view_index()].hidden;
    let asked: Vec<(String, DbPropKind)> = base
        .columns
        .iter()
        .map(|c| (c.clone(), base.effective_prop_kind(c)))
        .filter(|(c, k)| !k.is_computed() && !hidden.contains(c))
        .collect();
    // The answers use the same editors as the table, on a row that is not kept.
    base.rows.push(draft);
    let ri = base.rows.len() - 1;
    let mut send = false;
    Frame::new()
        .fill(card_fill())
        .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width((ui.available_width() - 32.0).clamp(220.0, 480.0));
            for (col, kind) in &asked {
                ui.label(
                    RichText::new(col)
                        .size(12.5)
                        .family(semibold_family())
                        .color(text_secondary()),
                );
                ui.add_space(4.0);
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
                if *kind != DbPropKind::Checkbox {
                    ui.painter().rect_filled(r, 8, fill_control());
                }
                let layout = Layout::left_to_right(Align::Center);
                let child = UiBuilder::new()
                    .max_rect(r)
                    .layout(layout)
                    .id_salt((id, col));
                let mut inner = ui.new_child(child);
                cell_editor(&mut inner, base, scene.reader, ri, col, *kind, id.with(col));
                ui.add_space(12.0);
            }
            let button = ("kdb_form_add", base.id, scene.compact);
            send = nsm::button(
                ui,
                button,
                None,
                crate::i18n::say("Add to database"),
                ButtonVariant::Primary,
                32.0,
            )
            .clicked()
                || ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
        });
    let answers = base.rows.pop().unwrap_or_default();
    let filled = answers.values().any(|v| !v.trim().is_empty());
    if send && filled {
        ui.data_mut(|d| d.remove::<BTreeMap<String, String>>(id));
        let at = add_row(base, scene.today, None);
        base.rows[at].extend(answers.into_iter().filter(|a| !a.1.trim().is_empty()));
        out.dirty = true;
    } else {
        ui.data_mut(|d| d.insert_temp(id, answers));
    }
    out
}
