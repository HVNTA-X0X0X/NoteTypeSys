//! The year: twelve small months.

use super::*;

pub(super) fn year_view(
    ui: &mut Ui,
    ks: &KnowledgeSpace,
    ix: &Index,
    act: &mut Actions,
    rect: Rect,
    anchor: NaiveDate,
    today: NaiveDate,
) {
    let gap = 24.0;
    let sized = |cols: usize| {
        let w = ((rect.width() - 48.0 - gap * (cols - 1) as f32) / cols as f32).min(280.0);
        let cell = (w / 7.0).floor();
        let block_h = 54.0 + cell * 6.0;
        let all = 24.0 + 12usize.div_ceil(cols) as f32 * (block_h + gap);
        (cols, cell * 7.0, cell, block_h, all)
    };
    // The largest months with which the whole year is in view, or else months of a good size.
    let (cols, w, cell, block_h, all) = (2..=6)
        .map(sized)
        .filter(|s| s.2 >= 22.0 && s.4 <= rect.height())
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .unwrap_or_else(|| sized(((rect.width() - 32.0) / 232.0).floor().clamp(2.0, 6.0) as usize));
    let slide = turn_offset(
        ui,
        Id::unique("cal_year_turn"),
        page_of(View::Month, anchor),
    );
    egui::ScrollArea::vertical()
        .id_salt("cal_year")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.multiply_opacity((1.0 - slide.abs()).max(0.15));
            let size = vec2(rect.width(), all);
            let (area, _) = ui.allocate_exact_size(size, Sense::hover());
            let used = cols as f32 * w + (cols - 1) as f32 * gap;
            let left = area.left() + (area.width() - used) * 0.5 + slide * 24.0;
            for m in 0..12usize {
                let Some(month) = NaiveDate::from_ymd_opt(anchor.year(), m as u32 + 1, 1) else {
                    continue;
                };
                let at = pos2(
                    left + (m % cols) as f32 * (w + gap),
                    area.top() + 24.0 + (m / cols) as f32 * (block_h + gap),
                );
                let block = Rect::from_min_size(at, vec2(cell * 7.0, block_h));
                if ui.is_rect_visible(block) {
                    year_month(ui, ks, ix, act, block, cell, month, today);
                }
            }
        });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn year_month(
    ui: &mut Ui,
    ks: &KnowledgeSpace,
    ix: &Index,
    act: &mut Actions,
    block: Rect,
    cell: f32,
    month: NaiveDate,
    today: NaiveDate,
) {
    let name = Rect::from_min_size(block.min, vec2(block.width(), 32.0));
    let head = ui.interact(
        name,
        Id::unique(("cal_year_name", month.month())),
        Sense::click(),
    );
    super::super::zoom::place(ui.ctx(), page_id(View::Grid, month, ks), block);
    let current = month.month() == today.month() && month.year() == today.year();
    ui.painter().text(
        pos2(name.left() + cell * 0.5 - 4.0, name.center().y),
        Align2::LEFT_CENTER,
        month.format("%B").to_string(),
        FontId::new(16.0, semibold_family()),
        if current || head.hovered() {
            accent_ink()
        } else {
            text_primary()
        },
    );
    if head.clicked() {
        act.go = Some(month);
        act.view = Some(View::Grid);
    }
    let first = cal::week_start(month, weekday_first(ks));
    let grid = Rect::from_min_max(block.min + vec2(0.0, 54.0), block.max);
    for c in 0..7 {
        let d = (first + Duration::days(c)).format("%a").to_string();
        ui.painter().text(
            pos2(grid.left() + (c as f32 + 0.5) * cell, block.top() + 43.0),
            Align2::CENTER_CENTER,
            &d[..1],
            FontId::proportional(10.0),
            text_muted(),
        );
    }
    let resp = ui.interact(
        grid,
        Id::unique(("cal_year_days", month.month())),
        Sense::click(),
    );
    let lead = (month - first).num_days();
    for n in 0..i64::from(cal::days_in_month(month.year(), month.month())) {
        let d = month + Duration::days(n);
        let k = lead + n;
        let r = Rect::from_min_size(
            grid.min + vec2((k % 7) as f32 * cell, (k / 7) as f32 * cell),
            vec2(cell, cell),
        );
        let c = r.center();
        super::super::zoom::place(ui.ctx(), page_id(View::List, d, ks), r);
        let hot = resp.hover_pos().is_some_and(|q| r.contains(q));
        let items = ix.on(d);
        if d == today {
            ui.painter().circle_filled(c, cell * 0.42, accent_color());
        } else if hot {
            ui.painter().circle_filled(c, cell * 0.42, fill_control());
        } else if !items.is_empty() {
            // Busier days are stronger.
            let k = 0.10 + 0.07 * items.len().min(5) as f32;
            ui.painter()
                .circle_filled(c, cell * 0.42, accent_color().gamma_multiply(k));
        }
        ui.painter().text(
            c,
            Align2::CENTER_CENTER,
            d.day(),
            FontId::proportional((cell * 0.38).clamp(10.0, 13.0)),
            if d == today {
                crate::ui::theme::on_accent()
            } else {
                text_primary()
            },
        );
        if hot && !items.is_empty() {
            let tip = if items.len() == 1 {
                "1 entry".to_owned()
            } else {
                format!("{} entries", items.len())
            };
            resp.clone()
                .on_hover_text_at_pointer(format!("{}: {tip}", d.format("%-d %B")));
        }
        if hot && resp.clicked() {
            act.go = Some(d);
            act.view = Some(View::List);
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Event card
// ------------------------------------------------------------------------------------------------

pub(super) const CARD_W: f32 = 320.0;

pub(super) fn field<'t>(text: &'t mut String, hint: &str, width: f32) -> egui::TextEdit<'t> {
    line_edit(text)
        .hint_text(RichText::new(hint).color(text_muted()))
        .margin(Margin::symmetric(8, 8))
        .desired_width(width)
}

pub(super) fn row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        let (r, _) = ui.allocate_exact_size(vec2(56.0, 32.0), Sense::hover());
        ui.painter().text(
            pos2(r.right(), r.center().y),
            Align2::RIGHT_CENTER,
            label,
            FontId::proportional(12.0),
            text_secondary(),
        );
        ui.add_space(4.0);
        add(ui)
    })
    .inner
}

pub(super) fn date_button(
    ui: &mut Ui,
    id: &str,
    day: NaiveDate,
    sunday_first: bool,
) -> Option<NaiveDate> {
    let b = nsm::button(
        ui,
        id,
        None,
        &day.format("%a %-d %b %Y").to_string(),
        ButtonVariant::Secondary,
        32.0,
    );
    egui::Popup::from_toggle_button_response(&b)
        .gap(6.0)
        .frame(egui::Frame::NONE)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let picked = surfaces::frame(ui, 16, Elevation::Popover, Margin::same(12), |ui| {
                DayPicker::new(b.id.with("days"))
                    .day(Some(day))
                    .sunday_first(sunday_first)
                    .show(ui)
            })
            .inner;
            // The arrow keys keep it open; a click is a decision.
            if picked.is_some() && ui.input(|i| i.pointer.any_released()) {
                ui.close();
            }
            picked
        })
        .and_then(|r| r.inner)
}

pub(super) fn time_field(
    ui: &mut Ui,
    text: &mut String,
    value: u16,
    h12: bool,
    id: &str,
) -> Option<u16> {
    let id = Id::unique(("cal_time", id));
    let editing = ui.memory(|m| m.has_focus(id));
    if !editing {
        *text = cal::fmt_time(value, h12);
    }
    let r = ui.add(field(text, "", if h12 { 84.0 } else { 64.0 }).id(id));
    if r.gained_focus() {
        let mut s = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let all = egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(text.chars().count()),
        );
        s.cursor.set_char_range(Some(all));
        s.store(ui.ctx(), id);
    }
    if editing {
        for (key, by) in [(Key::ArrowUp, 1), (Key::ArrowDown, -1)] {
            if ui.input(|i| i.key_pressed(key)) {
                let next = i32::from(value) + by * i32::from(SNAP);
                let next = next.rem_euclid(i32::from(DAY_MIN)) as u16;
                *text = cal::fmt_time(next, h12);
                return Some(next);
            }
        }
    }
    // The wheels come with the field, for everyone who would rather turn than type.
    let mut turned = value;
    let typed =
        r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Tab));
    let open = (r.gained_focus() && !typed)
        .then_some(true)
        .or(typed.then_some(false));
    let picked = egui::Popup::from_response(&r)
        .open_memory(open.map(egui::SetOpenCommand::Bool))
        .frame(egui::Frame::NONE)
        .gap(6.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            surfaces::frame(ui, 16, Elevation::Popover, Margin::same(12), |ui| {
                crate::ui::wheel::time(ui, id.with("wheels"), &mut turned, h12)
            })
            .inner
        });
    if picked.is_some_and(|p| p.inner) {
        *text = cal::fmt_time(turned, h12);
        return Some(turned);
    }
    r.lost_focus().then(|| cal::parse_time(text)).flatten()
}

pub(super) const REPEATS: [(EventRecurrence, &str); 5] = [
    (EventRecurrence::None, "Never"),
    (EventRecurrence::Daily, "Every day"),
    (EventRecurrence::Weekly, "Every week"),
    (EventRecurrence::Monthly, "Every month"),
    (EventRecurrence::Yearly, "Every year"),
];

pub(super) const ALERTS: [(Option<u16>, &str); 8] = [
    (None, "None"),
    (Some(0), "At the start"),
    (Some(5), "5 minutes before"),
    (Some(15), "15 minutes before"),
    (Some(30), "30 minutes before"),
    (Some(60), "1 hour before"),
    (Some(1440), "1 day before"),
    (Some(10_080), "1 week before"),
];
