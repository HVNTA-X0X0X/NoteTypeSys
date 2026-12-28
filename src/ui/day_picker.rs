//! A month of days to pick from: one day or a range, by mouse or keyboard.

use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;
use chrono::{Datelike, Duration, Local, NaiveDate, Weekday};
use egui::{Align2, Color32, FontId, Id, Key, Rect, Sense, Ui, pos2, vec2};

use super::icons::IconKind;
use super::motion;
use super::nsm::{self, ButtonVariant};
use super::theme::*;
use crate::engine::calendar::{month_start, shift_months, week_start};

const HEAD_H: f32 = 28.0;
const NAMES_H: f32 = 20.0;

pub struct DayPicker<'a> {
    id: Id,
    /// First and last picked day; the same day twice for a single one.
    picked: Option<(NaiveDate, NaiveDate)>,
    sunday_first: bool,
    cell: f32,
    mark: Option<&'a dyn Fn(NaiveDate) -> Option<Color32>>,
}

impl<'a> DayPicker<'a> {
    pub fn new(id: Id) -> Self {
        Self {
            id,
            picked: None,
            sunday_first: false,
            cell: 32.0,
            mark: None,
        }
    }

    pub fn day(mut self, d: Option<NaiveDate>) -> Self {
        self.picked = d.map(|d| (d, d));
        self
    }

    pub fn range(mut self, a: NaiveDate, b: NaiveDate) -> Self {
        self.picked = Some((a.min(b), a.max(b)));
        self
    }

    pub fn sunday_first(mut self, on: bool) -> Self {
        self.sunday_first = on;
        self
    }

    pub fn cell(mut self, size: f32) -> Self {
        self.cell = size;
        self
    }

    /// A dot under days that hold something.
    pub fn marks(mut self, f: &'a dyn Fn(NaiveDate) -> Option<Color32>) -> Self {
        self.mark = Some(f);
        self
    }

    /// Draw the month and return the day that was picked.
    pub fn show(self, ui: &mut Ui) -> Option<NaiveDate> {
        let today = Local::now().date_naive();
        let month_id = self.id.with("month");
        let shown_for = self.id.with("shown_for");
        let start = self.picked.map_or(today, |p| p.0);
        // Follow the picked day when it changes from outside, but let the arrows browse freely.
        let last_start = ui.data(|d| d.get_temp::<NaiveDate>(shown_for));
        let mut month = ui
            .data(|d| d.get_temp::<NaiveDate>(month_id))
            .filter(|_| last_start == Some(start))
            .unwrap_or_else(|| month_start(start));
        ui.data_mut(|d| d.insert_temp(shown_for, start));

        let (cell, width) = (self.cell, self.cell * 7.0);
        let mut picked = None;
        let (head, _) = ui.allocate_exact_size(vec2(width, HEAD_H), Sense::hover());
        ui.painter().text(
            pos2(head.left() + 8.0, head.center().y),
            Align2::LEFT_CENTER,
            month.said("%B %Y"),
            FontId::new(13.0, semibold_family()),
            text_primary(),
        );
        let mut head_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(head)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        head_ui.spacing_mut().item_spacing.x = 2.0;
        for (by, icon, tip) in [
            (1, IconKind::ChevronRight, crate::i18n::say("Next month")),
            (
                -1,
                IconKind::ChevronLeft,
                crate::i18n::say("Previous month"),
            ),
        ] {
            let key = (self.id, by);
            if nsm::button(
                &mut head_ui,
                key,
                Some(icon),
                "",
                ButtonVariant::Ghost,
                28.0,
            )
            .tip(tip)
            .clicked()
            {
                month = shift_months(month, by);
            }
        }

        let first = if self.sunday_first {
            Weekday::Sun
        } else {
            Weekday::Mon
        };
        let (names, _) = ui.allocate_exact_size(vec2(width, NAMES_H), Sense::hover());
        let grid_start = week_start(month, first);
        for i in 0..7 {
            let name = crate::i18n::day_letter(grid_start + Duration::days(i));
            ui.painter().text(
                pos2(names.left() + (i as f32 + 0.5) * cell, names.center().y),
                Align2::CENTER_CENTER,
                name,
                FontId::new(10.5, semibold_family()),
                text_muted(),
            );
        }

        let (grid, resp) = ui.allocate_exact_size(vec2(width, cell * 6.0), Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                ui.is_enabled(),
                crate::i18n::say("Days of the month"),
            )
        });
        let at = |d: NaiveDate| {
            let n = (d - grid_start).num_days();
            Rect::from_min_size(
                grid.min + vec2((n % 7) as f32 * cell, (n / 7) as f32 * cell),
                vec2(cell, cell),
            )
        };
        let day_under = |p: egui::Pos2| {
            let (c, r) = (
                ((p.x - grid.left()) / cell) as i64,
                ((p.y - grid.top()) / cell) as i64,
            );
            grid_start + Duration::days(r.clamp(0, 5) * 7 + c.clamp(0, 6))
        };
        let hover = resp.hover_pos().map(day_under);
        if resp.clicked()
            && let Some(p) = resp.interact_pointer_pos()
        {
            picked = Some(day_under(p));
            resp.request_focus();
        }
        if resp.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    resp.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            for (key, days) in [
                (Key::ArrowLeft, -1),
                (Key::ArrowRight, 1),
                (Key::ArrowUp, -7),
                (Key::ArrowDown, 7),
            ] {
                if ui.input(|i| i.key_pressed(key)) {
                    picked = Some(start + Duration::days(days));
                }
            }
            for (key, by) in [(Key::PageUp, -1), (Key::PageDown, 1)] {
                if ui.input(|i| i.key_pressed(key)) {
                    picked = Some(shift_months(start, by));
                }
            }
        }

        // A new month fades and slides in a little from the side it came from.
        let turn = i64::from(month.year()) * 12 + i64::from(month.month0());
        let shift = turn_offset(ui, self.id.with("turn"), turn);
        let p = ui.painter().with_clip_rect(grid.expand(1.0));
        let (dx, alpha) = (shift * 14.0, 1.0 - shift.abs());
        let r = cell * 0.5 - 2.0;
        if let Some((a, b)) = self.picked
            && a != b
        {
            // One continuous band per week.
            for row in 0..6 {
                let (ws, we) = (
                    grid_start + Duration::days(row * 7),
                    grid_start + Duration::days(row * 7 + 6),
                );
                if a <= we && b >= ws {
                    let band = at(a.max(ws)).union(at(b.min(we))).shrink(2.0);
                    p.rect_filled(
                        band.translate(vec2(dx, 0.0)),
                        r,
                        accent_color().gamma_multiply(0.14 * alpha),
                    );
                }
            }
        }
        for n in 0..42 {
            let d = grid_start + Duration::days(n);
            let c = at(d).center() + vec2(dx, 0.0);
            let end = self.picked.is_some_and(|(a, b)| d == a || d == b);
            let inside = d.month() == month.month();
            let ink = if end {
                p.circle_filled(c, r, accent_color().gamma_multiply(alpha));
                crate::ui::theme::on_accent()
            } else {
                if hover == Some(d) {
                    p.circle_filled(c, r, fill_soft());
                }
                if d == today {
                    accent_ink()
                } else if inside {
                    text_primary()
                } else {
                    text_muted().gamma_multiply(0.6)
                }
            };
            let bold = end || d == today;
            p.text(
                c,
                Align2::CENTER_CENTER,
                d.day(),
                FontId::new(
                    12.0,
                    if bold {
                        semibold_family()
                    } else {
                        egui::FontFamily::Proportional
                    },
                ),
                ink.gamma_multiply(alpha),
            );
            if let Some(dot) = self.mark.and_then(|f| f(d)).filter(|_| inside) {
                let dot = if end { Color32::WHITE } else { dot };
                p.circle_filled(c + vec2(0.0, r - 4.0), 1.6, dot.gamma_multiply(alpha));
            }
        }
        if resp.has_focus() {
            nsm::paint_nsm_focus_ring(ui.painter(), grid, 12.0);
        }
        if let Some(d) = picked {
            month = month_start(d);
        }
        ui.data_mut(|d| d.insert_temp(month_id, month));
        picked
    }
}

/// How far a page that was just turned still has to travel: 1 or -1 at the turn, 0 at rest.
pub fn turn_offset(ui: &Ui, id: Id, page: i64) -> f32 {
    const SECS: f64 = 0.22;
    let ctx = ui.ctx();
    let now = ctx.input(|i| i.time);
    let (mut last, mut since, mut dir) = ctx
        .data(|d| d.get_temp::<(i64, f64, f32)>(id))
        .unwrap_or((page, f64::MIN / 2.0, 0.0));
    if last != page {
        dir = if page > last { 1.0 } else { -1.0 };
        (last, since) = (page, now);
    }
    ctx.data_mut(|d| d.insert_temp(id, (last, since, dir)));
    let t = ((now - since) / SECS).clamp(0.0, 1.0) as f32;
    if t >= 1.0 || motion::reduced(ctx) {
        return 0.0;
    }
    ctx.request_repaint();
    dir * (1.0 - t).powi(3)
}
