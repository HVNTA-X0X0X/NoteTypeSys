//! The journal: a week to pick a day from, what is on that day, and the day's page.

use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;
use chrono::{Datelike, Duration, NaiveDate, Weekday};
use eframe::egui::{
    self, Align, Align2, CornerRadius, FontId, Id, Key, Layout, Rect, RichText, Sense, Ui, pos2,
    vec2,
};
use uuid::Uuid;

use super::knowledge_panes as panes;
use super::knowledge_standalone::{
    SCREEN_TITLE, bare_button, show_notion_page_canvas, soft_button, tint_colors,
};
use super::theme::*;
use crate::engine::calendar::{fmt_time, occurrences, parse_day, week_start};
use crate::engine::knowledge_journal as journal;
use crate::engine::knowledge_standalone::{
    CategoryTint, KnowledgeNote, KnowledgeSection, KnowledgeSpace, NotionBlock, NotionBlockKind,
};

const CELL_H: f32 = 64.0;
const DISC: f32 = 34.0;

fn day_id() -> Id {
    Id::unique("journal_day")
}

/// The next time the journal is shown it opens on this day.
pub fn shown_day(ctx: &egui::Context) -> Option<NaiveDate> {
    ctx.data(|d| d.get_temp::<NaiveDate>(day_id()))
}

pub fn go_to(ctx: &egui::Context, day: NaiveDate) {
    ctx.data_mut(|d| d.insert_temp(day_id(), day));
}

/// Open the journal on today's page with the caret in an empty line at its end.
pub fn write_today(ctx: &egui::Context, ks: &mut KnowledgeSpace, today: NaiveDate) {
    ks.trash_open = false;
    ks.active_section = KnowledgeSection::Journal;
    go_to(ctx, today);
    let page = journal::open_day(ks, today);
    let times = ks.journal_times;
    let Some(n) = ks.notes.iter_mut().find(|n| n.id == page) else {
        return;
    };
    let empty = |b: &NotionBlock| b.kind == NotionBlockKind::Paragraph && b.text.is_empty();
    if !n.blocks.last().is_some_and(empty) {
        n.blocks
            .push(NotionBlock::new(NotionBlockKind::Paragraph, ""));
    }
    if let Some(last) = n.blocks.last().map(|b| b.id) {
        if times {
            super::knowledge_standalone::stamp_line(ctx, &mut n.blocks, last, false);
        }
        super::knowledge_standalone::focus_line(ctx, last);
    }
}

/// "Thursday, December 24", with the year when it is another one.
pub fn long_name(day: NaiveDate, today: NaiveDate) -> String {
    let form = if day.year() == today.year() {
        "%A, %B %-d"
    } else {
        "%A, %B %-d, %Y"
    };
    day.said(form)
}

pub fn show(ui: &mut Ui, ks: &mut KnowledgeSpace, today: NaiveDate, dark: bool, width: f32) {
    let mut day = ui
        .ctx()
        .data(|d| d.get_temp::<NaiveDate>(day_id()))
        .unwrap_or(today);
    // Midnight passed while today's page was open: go on with the new day.
    let shown = Id::unique("journal_today");
    let was = ui.data_mut(|d| {
        let was = d.get_temp::<NaiveDate>(shown);
        d.insert_temp(shown, today);
        was
    });
    if was.is_some_and(|w| w != today && w == day) {
        day = today;
    }
    let column = (width - 112.0).clamp(280.0, 720.0);
    let side = ((width - column) * 0.5).max(24.0);
    let mut open: Option<Uuid> = None;
    let mut back_to = None;

    let typing = ui.ctx().memory(|m| m.focused().is_some());
    if !typing {
        ui.input_mut(|i| {
            for (key, days) in [
                (Key::ArrowLeft, -1),
                (Key::ArrowRight, 1),
                (Key::ArrowUp, -7),
                (Key::ArrowDown, 7),
            ] {
                if i.consume_key(egui::Modifiers::NONE, key) {
                    day += Duration::days(days);
                }
            }
            if i.consume_key(egui::Modifiers::NONE, Key::T) {
                day = today;
            }
        });
    }

    ui.add_space(20.0);
    ui.horizontal(|ui| {
        ui.add_space(side);
        ui.allocate_ui_with_layout(vec2(column, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(column);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(day.said("%B %Y"))
                        .size(SCREEN_TITLE)
                        .family(display_family())
                        .color(text_primary()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if bare_button(ui, "›").tip("Next week").clicked() {
                        day += Duration::days(7);
                    }
                    if soft_button(ui, crate::i18n::say("Today")).clicked() {
                        day = today;
                    }
                    if bare_button(ui, "‹").tip("Previous week").clicked() {
                        day -= Duration::days(7);
                    }
                    if bare_button(ui, crate::i18n::say("Template"))
                        .tip("What every new day starts with")
                        .clicked()
                    {
                        open = Some(template_page(ks));
                    }
                });
            });
            ui.add_space(8.0);
            week(ui, ks, today, &mut day, column);
            agenda(ui, ks, day);
            let earlier = journal::earlier_years(ks, day);
            if !earlier.is_empty() {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    for (years, page) in earlier {
                        let label = match years {
                            1 => crate::i18n::say("One year ago").to_owned(),
                            n => crate::i18n::fill("{n} years ago", &[&n]),
                        };
                        if soft_button(ui, &label).clicked() {
                            back_to = ks
                                .notes
                                .iter()
                                .find(|n| n.id == page)
                                .and_then(|n| n.journal_day());
                        }
                    }
                });
            }
        });
    });

    let day = back_to.unwrap_or(day);
    go_to(ui.ctx(), day);
    let page = journal::open_day(ks, day);
    if ks.journal_page != Some(page) {
        ks.journal_page = Some(page);
        journal::drop_untouched(ks, Some(page));
    }
    show_notion_page_canvas(ui, ks, today, dark, width, None);
    if let Some(page) = open {
        panes::open_page(ks, page);
    }
}

/// Seven days in a row. The filled disc slides to the day that is chosen.
fn week(ui: &mut Ui, ks: &KnowledgeSpace, today: NaiveDate, day: &mut NaiveDate, width: f32) {
    let first = if ks.calendar_sunday_first {
        Weekday::Sun
    } else {
        Weekday::Mon
    };
    let start = week_start(*day, first);
    let written = journal::written_days(ks);
    let (band, _) = ui.allocate_exact_size(vec2(width, CELL_H), Sense::hover());
    let cell = width / 7.0;
    let middle = |i: i64| pos2(band.left() + cell * (i as f32 + 0.5), band.bottom() - 26.0);

    let chosen = (*day - start).num_days();
    let x = super::motion::spring_to(
        ui.ctx(),
        Id::unique("journal_disc"),
        cell * (chosen as f32 + 0.5),
        0.28,
        0.86,
    );
    let p = ui.painter().clone();
    p.circle_filled(
        pos2(band.left() + x, middle(0).y),
        DISC * 0.5,
        accent_color(),
    );
    for i in 0..7 {
        let d = start + Duration::days(i);
        let area = Rect::from_min_size(
            pos2(band.left() + cell * i as f32, band.top()),
            vec2(cell, CELL_H),
        );
        let hit = ui
            .interact(area, Id::unique(("journal_cell", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let words = long_name(d, today);
        hit.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, d == *day, words.clone())
        });
        let at = middle(i);
        let hover = super::motion::hover_fade(ui.ctx(), hit.id, hit.hovered() && d != *day);
        if hover > 0.0 {
            p.circle_filled(at, DISC * 0.5, toolbar_hover().gamma_multiply(hover));
        }
        p.text(
            pos2(at.x, band.top() + 8.0),
            Align2::CENTER_CENTER,
            d.said("%a"),
            FontId::proportional(11.0),
            text_muted(),
        );
        // White only once the disc has arrived under the number.
        let covered = 1.0 - ((band.left() + x - at.x).abs() / DISC).min(1.0);
        let plain = if d == today {
            accent_ink()
        } else {
            text_primary()
        };
        p.text(
            at,
            Align2::CENTER_CENTER,
            d.day().to_string(),
            FontId::new(16.0, semibold_family()),
            plain.lerp_to_gamma(crate::ui::theme::on_accent(), covered),
        );
        if written.contains(&d) {
            p.circle_filled(pos2(at.x, band.bottom() - 4.0), 2.0, text_muted());
        }
        if hit.clicked() {
            *day = d;
        }
    }
}

/// What the calendar has for the day, on one line.
fn agenda(ui: &mut Ui, ks: &mut KnowledgeSpace, day: NaiveDate) {
    let mut today: Vec<(u16, String, CategoryTint)> = ks
        .events
        .iter()
        .filter(|e| {
            ks.categories
                .iter()
                .find(|c| c.id == e.category_id)
                .is_none_or(|c| c.visible)
        })
        .filter(|e| !occurrences(e, day, day).is_empty())
        .map(|e| {
            let tint = ks
                .categories
                .iter()
                .find(|c| c.id == e.category_id)
                .map_or(CategoryTint::Sky, |c| c.tint);
            let words = if e.all_day {
                e.title.clone()
            } else {
                format!("{}  {}", fmt_time(e.start_min, ks.calendar_12h), e.title)
            };
            (if e.all_day { 0 } else { e.start_min }, words, tint)
        })
        .collect();
    if today.is_empty() {
        return;
    }
    today.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    ui.add_space(12.0);
    let mut show = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (_, words, tint) in &today {
            let text = ui.painter().layout_no_wrap(
                words.clone(),
                FontId::proportional(12.0),
                text_secondary(),
            );
            let (area, hit) =
                ui.allocate_exact_size(vec2(text.size().x + 32.0, 24.0), Sense::click());
            let hover = super::motion::hover_fade(ui.ctx(), hit.id, hit.hovered());
            let (_, color, _) = tint_colors(*tint, is_dark());
            ui.painter().rect_filled(
                area,
                CornerRadius::same(12),
                color.gamma_multiply(0.10 + 0.08 * hover),
            );
            ui.painter()
                .circle_filled(pos2(area.left() + 12.0, area.center().y), 3.5, color);
            ui.painter().galley(
                pos2(area.left() + 20.0, area.center().y - text.size().y * 0.5),
                text,
                text_secondary(),
            );
            show |= hit.tip("Show in the calendar").clicked();
        }
    });
    if show {
        ks.calendar_anchor_date = crate::engine::calendar::day_key(day);
        ks.active_section = KnowledgeSection::Calendar;
    }
}

fn template_page(ks: &mut KnowledgeSpace) -> Uuid {
    if let Some(n) = ks
        .notes
        .iter()
        .find(|n| !n.trashed && n.title.trim().eq_ignore_ascii_case(journal::TEMPLATE))
    {
        return n.id;
    }
    let mut page = KnowledgeNote {
        title: journal::TEMPLATE.to_owned(),
        folder: crate::i18n::say("Workspace").to_owned(),
        icon: "✎".to_owned(),
        blocks: vec![
            NotionBlock::new(NotionBlockKind::Heading2, crate::i18n::say("Plan")),
            NotionBlock::new(NotionBlockKind::Todo, ""),
            NotionBlock::new(NotionBlockKind::Heading2, crate::i18n::say("Notes")),
            NotionBlock::new(NotionBlockKind::Paragraph, ""),
        ],
        ..KnowledgeNote::default()
    };
    page.sync_body_from_blocks();
    let id = page.id;
    ks.notes.push(page.into());
    ks.dirty = true;
    id
}

/// A link to a day that has no page yet leads to a journal page.
pub fn page_for_title(ks: &mut KnowledgeSpace, title: &str) -> Option<Uuid> {
    let day = parse_day(title.trim())?;
    Some(journal::open_day(ks, day))
}
