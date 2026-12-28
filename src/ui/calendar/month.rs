//! The month: weeks as rows, long events as bars.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn month_view(
    ui: &mut Ui,
    ks: &KnowledgeSpace,
    st: &mut State,
    ix: &Index,
    act: &mut Actions,
    rect: Rect,
    anchor: NaiveDate,
    today: NaiveDate,
) {
    let month = cal::month_start(anchor);
    let first = cal::week_start(month, weekday_first(ks));
    let last =
        month + Duration::days(i64::from(cal::days_in_month(month.year(), month.month())) - 1);
    let weeks = ((last - first).num_days() / 7 + 1) as usize;
    let num_w = if ks.calendar_week_numbers { 32.0 } else { 0.0 };
    let grid = Rect::from_min_max(rect.min + vec2(num_w, 28.0), rect.max);
    let (cw, ch) = (grid.width() / 7.0, grid.height() / weeks as f32);
    let line = Stroke::new(1.0_f32, line_color());
    let slide = turn_offset(ui, Id::unique("cal_month_turn"), page_of(View::Grid, month));
    let alpha = 1.0 - slide.abs();
    let day_at = |p: Pos2| {
        let c = (((p.x - grid.left()) / cw).floor() as i64).clamp(0, 6);
        let r = (((p.y - grid.top()) / ch).floor() as i64).clamp(0, weeks as i64 - 1);
        first + Duration::days(r * 7 + c)
    };

    for c in 0..7 {
        let d = first + Duration::days(c);
        ui.painter().text(
            pos2(
                grid.left() + (c as f32 + 1.0) * cw - 10.0,
                rect.top() + 14.0,
            ),
            Align2::RIGHT_CENTER,
            d.said("%a"),
            FontId::proportional(11.5),
            text_secondary(),
        );
    }
    ui.scope(|ui| {
        ui.multiply_opacity(alpha.max(0.15));
        let shift = vec2(0.0, slide * 28.0);
        for w in 0..weeks {
            let monday = first + Duration::days(7 * w as i64);
            let row =
                Rect::from_min_size(grid.min + vec2(0.0, w as f32 * ch), vec2(grid.width(), ch))
                    .translate(shift);
            ui.painter()
                .hline(rect.left()..=row.right(), row.top(), line);
            if num_w > 0.0 {
                ui.painter().text(
                    pos2(rect.left() + num_w * 0.5, row.top() + 16.0),
                    Align2::CENTER_CENTER,
                    monday.iso_week().week(),
                    FontId::proportional(10.5),
                    text_muted(),
                );
            }
            for c in 0..7usize {
                let d = monday + Duration::days(c as i64);
                let cell = Rect::from_min_size(row.min + vec2(c as f32 * cw, 0.0), vec2(cw, ch));
                if c > 0 || num_w > 0.0 {
                    ui.painter().vline(cell.left(), cell.y_range(), line);
                }
                super::super::zoom::place(ui.ctx(), page_id(View::List, d, ks), cell);
                month_cell(ui, ks, st, act, cell, d, month, today);
            }
            super::super::zoom::place(ui.ctx(), page_id(View::Columns, monday, ks), row);
            month_row(ui, ks, st, ix, act, row, monday, cw, &day_at);
        }
    });

    // Drawing a range over several days makes a longer event.
    if let Some(q) = ui.input(|i| i.pointer.interact_pos())
        && let Some(d) = st.drag.as_mut().filter(|d| d.kind == DragKind::Create)
    {
        let to = day_at(q);
        let (a, b) = (d.day.min(to), d.day.max(to));
        d.ev.date = day_key(a);
        d.ev.extra_days = (b - a).num_days() as u16;
        d.ev.all_day = true;
    }
    if let Some(q) = ui.input(|i| i.pointer.interact_pos())
        && let Some((_, to)) = st.task_drag.as_mut()
    {
        *to = day_at(q);
    }
    drop_drag(ui, ks, st, act, rect);

    // One turn of the wheel is one month.
    if ui.rect_contains_pointer(rect) && st.more.is_none() {
        let (dy, now) = ui.input(|i| (i.smooth_scroll_delta().y, i.time));
        st.wheel = if dy == 0.0 { 0.0 } else { st.wheel + dy };
        if st.wheel.abs() > 40.0 && now - st.turned_at > 0.35 {
            let by = if st.wheel > 0.0 { -1 } else { 1 };
            act.go = Some(cal::shift_months(month, by));
            (st.wheel, st.turned_at) = (0.0, now);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn month_cell(
    ui: &mut Ui,
    ks: &KnowledgeSpace,
    st: &mut State,
    act: &mut Actions,
    cell: Rect,
    d: NaiveDate,
    month: NaiveDate,
    today: NaiveDate,
) {
    let resp = ui.interact(
        cell,
        Id::unique(("cal_cell", d.num_days_from_ce())),
        Sense::click_and_drag(),
    );
    let inside = d.month() == month.month();
    let chosen = day_menu(&resp, true);
    if chosen == Some(DayMenu::Open) {
        act.go = Some(d);
        act.view = Some(View::List);
    }
    if resp.double_clicked() || chosen == Some(DayMenu::New) {
        act.create = Some((blank_event(ks, d, 9 * 60, None), cell.shrink(8.0)));
    } else if resp.drag_started_by(egui::PointerButton::Primary) {
        let mut ev = blank_event(ks, d, 9 * 60, None);
        ev.all_day = true;
        st.card = None;
        st.drag = Some(Drag {
            kind: DragKind::Create,
            origin: ev.clone(),
            ev,
            day: d,
            grab_day: d,
            grab_min: 0,
        });
    } else if resp.clicked() && st.card.is_none() {
        act.go = inside.then_some(d);
    }
    if !inside {
        ui.painter()
            .rect_filled(cell.shrink(0.5), 0.0, fill_soft().gamma_multiply(0.45));
    }
    let c = pos2(cell.right() - 16.0, cell.top() + 15.0);
    // The number opens the day.
    let number = ui
        .interact(
            Rect::from_center_size(c, vec2(26.0, 26.0)),
            Id::unique(("cal_cell_number", d.num_days_from_ce())),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if number.clicked() {
        act.go = Some(d);
        act.view = Some(View::List);
    }
    if d == today {
        ui.painter().circle_filled(c, 11.0, accent_color());
    } else if number.hovered() && d.day() != 1 {
        ui.painter().circle_filled(c, 11.0, fill_soft());
    }
    let label = if d.day() == 1 && d != today {
        d.said("%-d %b")
    } else {
        d.day().to_string()
    };
    let (at, align) = if d.day() == 1 && d != today {
        (pos2(cell.right() - 8.0, c.y), Align2::RIGHT_CENTER)
    } else {
        (c, Align2::CENTER_CENTER)
    };
    let strong = d == today || d.day() == 1;
    ui.painter().text(
        at,
        align,
        label,
        FontId::new(
            13.0,
            if strong {
                semibold_family()
            } else {
                FontFamily::Proportional
            },
        ),
        if d == today {
            on_accent()
        } else if inside {
            text_primary()
        } else {
            text_muted()
        },
    );
}

/// Everything that takes place in one week of the month.
#[allow(clippy::too_many_arguments)]
pub(super) fn month_row(
    ui: &mut Ui,
    ks: &KnowledgeSpace,
    st: &mut State,
    ix: &Index,
    act: &mut Actions,
    row: Rect,
    first: NaiveDate,
    cw: f32,
    day_at: &dyn Fn(Pos2) -> NaiveDate,
) {
    let spans = ix
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.bar)
        .map(|(k, i)| (k, i.from, i.to));
    let bars = cal::week_bars(first, 7, spans);
    let room = (((row.height() - DAY_HEAD_H - 2.0) / LANE_H)
        .floor()
        .max(0.0)) as usize;
    // What each day holds, lane by lane.
    let mut taken: [Vec<bool>; 7] = Default::default();
    let mut total = [0usize; 7];
    for b in &bars {
        for c in b.from..=b.to {
            if taken[c].len() <= b.lane {
                taken[c].resize(b.lane + 1, false);
            }
            taken[c][b.lane] = true;
            total[c] += 1;
        }
    }
    let mut placed: Vec<(usize, usize, usize)> = Vec::new();
    for c in 0..7usize {
        let d = first + Duration::days(c as i64);
        for &k in ix.on(d) {
            if ix.items[k].bar || ix.items[k].from != d {
                continue;
            }
            let lane = taken[c].iter().position(|t| !t).unwrap_or(taken[c].len());
            if lane == taken[c].len() {
                taken[c].push(true);
            } else {
                taken[c][lane] = true;
            }
            total[c] += 1;
            placed.push((k, c, lane));
        }
    }
    // The last line becomes "3 more" on days that do not fit.
    let limit = |c: usize| {
        if taken[c].len() > room {
            room.saturating_sub(1)
        } else {
            room
        }
    };
    let mut shown = [0usize; 7];
    let lane_rect = |a: usize, b: usize, lane: usize| {
        Rect::from_min_max(
            row.min + vec2(a as f32 * cw + 3.0, DAY_HEAD_H + lane as f32 * LANE_H),
            row.min
                + vec2(
                    (b + 1) as f32 * cw - 3.0,
                    DAY_HEAD_H + (lane + 1) as f32 * LANE_H - 2.0,
                ),
        )
    };
    for b in &bars {
        // A bar that does not fit on some of its days is cut there.
        let mut c = b.from;
        while c <= b.to {
            if b.lane >= limit(c) {
                c += 1;
                continue;
            }
            let start = c;
            while c <= b.to && b.lane < limit(c) {
                shown[c] += 1;
                c += 1;
            }
            let mut r = lane_rect(start, c - 1, b.lane);
            let (starts, ends) = (b.starts && start == b.from, b.ends && c - 1 == b.to);
            if !starts {
                r.min.x -= 3.0;
            }
            if !ends {
                r.max.x += 3.0;
            }
            chip(ui, ks, st, act, &ix.items[b.key], r, (starts, ends), day_at);
        }
    }
    for (k, c, lane) in placed {
        if lane < limit(c) {
            shown[c] += 1;
            let r = lane_rect(c, c, lane);
            chip(ui, ks, st, act, &ix.items[k], r, (true, true), day_at);
        }
    }
    for c in 0..7usize {
        let hidden = total[c] - shown[c];
        if hidden == 0 {
            continue;
        }
        let d = first + Duration::days(c as i64);
        let r = lane_rect(c, c, room.saturating_sub(1));
        let resp = ui.interact(
            r,
            Id::unique(("cal_more", d.num_days_from_ce())),
            Sense::click(),
        );
        if resp.hovered() {
            ui.painter().rect_filled(r, 5.0, fill_soft());
        }
        ui.painter().text(
            pos2(r.left() + 8.0, r.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::fill("{hidden} more", &[&hidden]),
            FontId::proportional(11.0),
            text_secondary(),
        );
        if resp.clicked() {
            st.more = Some((d, r));
        }
    }
}
