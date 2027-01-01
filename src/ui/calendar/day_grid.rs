//! Day and week: hours downward, events as blocks that can be dragged.

use super::*;
use crate::ui::gestures::{self, Do};

#[allow(clippy::too_many_arguments)]
pub(super) fn time_grid(
    ui: &mut Ui,
    ks: &KnowledgeSpace,
    st: &mut State,
    ix: &Index,
    act: &mut Actions,
    rect: Rect,
    days: &[NaiveDate],
    today: NaiveDate,
) {
    let (first, n) = (days[0], days.len());
    let col_w = (rect.width() - GUTTER_W - 12.0) / n as f32;
    let grid_x = rect.left() + GUTTER_W;
    let col_at = |x: f32| (((x - grid_x) / col_w).floor().max(0.0) as usize).min(n - 1);
    let slide = turn_offset(
        ui,
        Id::unique("cal_grid_turn"),
        page_of(ks.calendar_mode, first),
    );
    let line = Stroke::new(1.0_f32, line_color());

    // Day names
    let head = Rect::from_min_size(
        rect.min,
        vec2(rect.width(), if n > 1 { 52.0 } else { 12.0 }),
    );
    if n > 1 {
        for (c, d) in days.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(grid_x + c as f32 * col_w, head.top()),
                vec2(col_w, head.height()),
            );
            let column = r.with_max_y(rect.bottom());
            super::super::zoom::place(ui.ctx(), page_id(View::List, *d, ks), column);
            let resp = ui.interact(
                r,
                Id::unique(("cal_day_head", d.num_days_from_ce())),
                Sense::click(),
            );
            let on = *d == today;
            ui.painter().text(
                pos2(r.center().x, r.top() + 14.0),
                Align2::CENTER_CENTER,
                d.said("%a"),
                FontId::proportional(11.5),
                if on { accent_ink() } else { text_secondary() },
            );
            let nc = pos2(r.center().x, r.top() + 35.0);
            if on {
                ui.painter().circle_filled(nc, 13.0, accent_color());
            } else if resp.hovered() {
                ui.painter().circle_filled(nc, 13.0, fill_soft());
            }
            ui.painter().text(
                nc,
                Align2::CENTER_CENTER,
                d.day(),
                FontId::new(15.0, semibold_family()),
                if on {
                    crate::ui::theme::on_accent()
                } else {
                    text_primary()
                },
            );
            if resp.clicked() {
                act.go = Some(*d);
                act.view = Some(View::List);
            }
        }
        if ks.calendar_week_numbers {
            ui.painter().text(
                pos2(rect.left() + GUTTER_W * 0.5, head.top() + 35.0),
                Align2::CENTER_CENTER,
                format!("W{}", first.iso_week().week()),
                FontId::proportional(11.0),
                text_muted(),
            );
        }
    }

    // Bars for whole days
    let spans = ix
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.bar)
        .map(|(k, i)| (k, i.from, i.to));
    let bars = cal::week_bars(first, n, spans);
    let lanes = bars.iter().map(|b| b.lane + 1).max().unwrap_or(0).min(6);
    let strip_h = (lanes.max(1) as f32) * LANE_H + 8.0;
    let strip = Rect::from_min_size(head.left_bottom(), vec2(rect.width(), strip_h));
    let resp = ui.interact(
        strip.with_min_x(grid_x),
        Id::unique("cal_all_day_strip"),
        Sense::click_and_drag(),
    );
    ui.painter().text(
        pos2(grid_x - 8.0, strip.top() + 4.0 + LANE_H * 0.5),
        Align2::RIGHT_CENTER,
        crate::i18n::say("all day"),
        FontId::proportional(10.5),
        text_muted(),
    );
    if resp.double_clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let mut ev = blank_event(ks, days[col_at(p.x)], 9 * 60, None);
        ev.all_day = true;
        act.create = Some((ev, Rect::from_center_size(p, vec2(8.0, 8.0))));
    }
    for b in bars.iter().filter(|b| b.lane < 6) {
        let r = Rect::from_min_max(
            pos2(
                grid_x + b.from as f32 * col_w + 2.0,
                strip.top() + 4.0 + b.lane as f32 * LANE_H,
            ),
            pos2(
                grid_x + (b.to + 1) as f32 * col_w - 2.0,
                strip.top() + 4.0 + (b.lane + 1) as f32 * LANE_H - 2.0,
            ),
        );
        let day_at = |p: Pos2| days[col_at(p.x)];
        chip(
            ui,
            ks,
            st,
            act,
            &ix.items[b.key],
            r,
            (b.starts, b.ends),
            &day_at,
        );
    }
    ui.painter().hline(rect.x_range(), strip.bottom(), line);

    // Hours
    let view = Rect::from_min_max(strip.left_bottom() + vec2(0.0, 1.0), rect.max);
    let mut hour_h = st.hour_h;
    let salt = "cal_hours";
    let zoom = if ui.rect_contains_pointer(view) {
        ui.input(|i| i.zoom_delta())
    } else {
        1.0
    };
    let scroll_id = Id::unique("cal_hours_offset");
    let mut offset = ui.data(|d| d.get_temp::<f32>(scroll_id)).unwrap_or(0.0);
    let mut force = false;
    if (zoom - 1.0).abs() > 0.001 {
        // Keep the time under the pointer where it is.
        let py = ui
            .input(|i| i.pointer.hover_pos())
            .map_or(view.height() * 0.5, |p| p.y - view.top());
        let new = (hour_h * zoom).clamp(32.0, 160.0);
        offset = (offset + py) * new / hour_h - py;
        hour_h = new;
        st.hour_h = new;
        force = true;
    }
    if let Some(min) = st.scroll_to_min.take() {
        let now = Local::now();
        let min = if days.contains(&today) && min == 7.5 * 60.0 {
            ((now.hour() * 60) as f32 - 120.0).clamp(0.0, 14.0 * 60.0)
        } else {
            min.max(0.0)
        };
        offset = min / 60.0 * hour_h;
        force = true;
    }
    let mut area = egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false]);
    if force {
        area = area.vertical_scroll_offset(offset.max(0.0));
    }
    let mut body = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("cal_hours_ui")
            .max_rect(view),
    );
    body.set_clip_rect(view.intersect(ui.clip_rect()));
    let out = area.show(&mut body, |ui| {
        let top_pad = 8.0;
        let (canvas, _) = ui.allocate_exact_size(
            vec2(view.width(), hour_h * 24.0 + top_pad * 2.0),
            Sense::hover(),
        );
        let top = canvas.top() + top_pad;
        let y_of = |min: u16| top + f32::from(min) / 60.0 * hour_h;
        let min_at = |y: f32| (y - top) / hour_h * 60.0;
        let p = ui.painter().clone();
        let now = Local::now();
        let now_min = (now.hour() * 60 + now.minute()) as u16;
        let shows_now = days.contains(&today);

        for h in 0..=24u16 {
            let y = y_of(h * 60);
            p.hline(grid_x..=canvas.right() - 12.0, y, line);
            let near_now = shows_now && (y_of(now_min) - y).abs() < 14.0;
            if h > 0 && h < 24 && !near_now {
                let label = if let Some(chosen) = crate::i18n::when::chosen_time(h * 60) {
                    chosen
                } else if ks.calendar_12h {
                    format!("{} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" })
                } else {
                    format!("{h:02}:00")
                };
                p.text(
                    pos2(grid_x - 8.0, y),
                    Align2::RIGHT_CENTER,
                    label,
                    FontId::proportional(10.5),
                    text_muted(),
                );
            }
        }
        let day_at = |q: Pos2| days[col_at(q.x)];
        for (c, d) in days.iter().enumerate() {
            let col = Rect::from_min_max(
                pos2(grid_x + c as f32 * col_w, top),
                pos2(grid_x + (c + 1) as f32 * col_w, y_of(DAY_MIN)),
            );
            if n > 1 {
                p.vline(col.left(), canvas.y_range(), line);
                if *d == today {
                    p.rect_filled(col, 0.0, accent_color().gamma_multiply(0.035));
                }
            }
            let slot = ui.interact(
                col,
                Id::unique(("cal_slot", d.num_days_from_ce())),
                Sense::click_and_drag(),
            );
            // The menu stays where it was opened, however far the pointer moves to choose.
            let spot = slot.id.with("menu");
            if slot.secondary_clicked()
                && let Some(q) = slot.interact_pointer_pos()
            {
                ui.data_mut(|m| m.insert_temp(spot, min_at(q.y)));
            }
            let chosen = day_menu(&slot, false).and_then(|_| ui.data(|m| m.get_temp(spot)));
            let at = slot.interact_pointer_pos().map(|q| min_at(q.y));
            if let Some(at) = chosen.or(at) {
                if slot.double_clicked() || chosen.is_some() {
                    let s = snap(at - 7.0).min(DAY_MIN - 60);
                    let ev = blank_event(ks, *d, s, Some(s + 60));
                    let r = Rect::from_min_max(
                        pos2(col.left(), y_of(s)),
                        pos2(col.right(), y_of(s + 60)),
                    );
                    act.create = Some((ev, r));
                } else if slot.drag_started_by(egui::PointerButton::Primary) {
                    let press = ui
                        .input(|i| i.pointer.press_origin())
                        .map_or(at, |o| min_at(o.y));
                    let s = snap(press - 7.0).min(DAY_MIN - SNAP);
                    let ev = blank_event(ks, *d, s, Some(s + SNAP));
                    st.card = None;
                    st.drag = Some(Drag {
                        kind: DragKind::Create,
                        origin: ev.clone(),
                        ev,
                        day: *d,
                        grab_day: *d,
                        grab_min: i32::from(s),
                    });
                }
            }

            // Events of this day, side by side where they overlap.
            let mut timed: Vec<(usize, u16, u16)> = ix
                .on(*d)
                .iter()
                .filter(|&&k| !ix.items[k].bar)
                .map(|&k| {
                    let i = &ix.items[k];
                    let s = if *d == i.from { i.start } else { 0 };
                    let e = if *d == i.to { i.end } else { DAY_MIN };
                    (k, s, e)
                })
                .filter(|(_, s, e)| e > s)
                .collect();
            timed.sort_by_key(|t| (t.1, std::cmp::Reverse(t.2)));
            for (n, (k, lane, of)) in cal::pack_columns(&timed).into_iter().enumerate() {
                let (_, s, e) = timed[n];
                let w = (col_w - 6.0) / of as f32;
                let r = Rect::from_min_max(
                    pos2(col.left() + 2.0 + lane as f32 * w, y_of(s) + 1.0),
                    pos2(
                        col.left() + 2.0 + (lane + 1) as f32 * w - 1.0,
                        (y_of(e) - 1.0).max(y_of(s) + 18.0),
                    ),
                )
                .translate(vec2(slide * 24.0, 0.0));
                time_block(ui, ks, st, act, &ix.items[k], *d, r, &day_at, &min_at);
            }
        }
        if shows_now {
            let y = y_of(now_min);
            let c = days.iter().position(|d| *d == today).unwrap_or(0);
            let red = status_danger();
            p.hline(
                grid_x..=canvas.right() - 12.0,
                y,
                Stroke::new(1.0_f32, red.gamma_multiply(0.35)),
            );
            let x = grid_x + c as f32 * col_w;
            p.hline(x..=x + col_w, y, Stroke::new(2.0_f32, red));
            p.circle_filled(pos2(x, y), 4.0, red);
            p.text(
                pos2(grid_x - 8.0, y),
                Align2::RIGHT_CENTER,
                cal::fmt_time(now_min, ks.calendar_12h),
                FontId::new(10.5, semibold_family()),
                red,
            );
            let left = 60 - now.second();
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(u64::from(left.max(1))));
        }

        // Follow the pointer while something is held.
        if let Some(q) = ui.input(|i| i.pointer.interact_pos())
            && let Some(drag) = st.drag.as_mut()
        {
            let at = min_at(q.y);
            let ev = &mut drag.ev;
            match drag.kind {
                DragKind::Create => {
                    let (a, b) = (drag.grab_min as f32, f32::from(snap(at)));
                    ev.start_min = snap(a.min(b)).min(DAY_MIN - SNAP);
                    ev.end_min = snap(a.max(b)).max(ev.start_min + SNAP);
                }
                DragKind::Resize => {
                    ev.extra_days = 0;
                    ev.end_min = snap(at).max(ev.start_min + SNAP);
                }
                DragKind::Move if !drag.origin.all_day => {
                    let o = &drag.origin;
                    let by = (day_at(q) - drag.grab_day).num_days();
                    ev.date = day_key(drag.day + Duration::days(by));
                    let len = i32::from(o.end_min) + i32::from(o.extra_days) * i32::from(DAY_MIN)
                        - i32::from(o.start_min);
                    let s = i32::from(o.start_min) + at as i32 - drag.grab_min;
                    let s = i32::from(snap(s.max(0) as f32)).min(i32::from(DAY_MIN - SNAP));
                    let e = s + len;
                    ev.start_min = s as u16;
                    ev.extra_days = ((e - 1) / i32::from(DAY_MIN)) as u16;
                    ev.end_min = (e - i32::from(ev.extra_days) * i32::from(DAY_MIN)) as u16;
                }
                DragKind::Move => {}
            }
            // Scroll on when it is held near an edge.
            let edge = 36.0;
            let push = (view.top() + edge - q.y).max(0.0) - (q.y - view.bottom() + edge).max(0.0);
            if push != 0.0 && drag.kind != DragKind::Create || push.abs() > 12.0 {
                ui.scroll_with_delta(vec2(0.0, push * 0.35));
                ui.ctx().request_repaint();
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(scroll_id, out.state.clamped_offset().y));
    drop_drag(ui, ks, st, act, rect);
}

/// Finish a drag: open the card for a new event, or store the moved one.
pub(super) fn drop_drag(
    ui: &Ui,
    ks: &KnowledgeSpace,
    st: &mut State,
    act: &mut Actions,
    rect: Rect,
) {
    if st.drag.is_none() && st.task_drag.is_none() {
        return;
    }
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        (st.drag, st.task_drag) = (None, None);
        return;
    }
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    if ui.input(|i| i.pointer.any_down()) {
        return;
    }
    act.move_task = st.task_drag.take();
    let Some(drag) = st.drag.take() else { return };
    let at = ui
        .input(|i| i.pointer.latest_pos())
        .unwrap_or(rect.center());
    if drag.kind == DragKind::Create {
        let beside = st
            .draft_rect
            .unwrap_or(Rect::from_center_size(at, vec2(16.0, 16.0)));
        act.create = Some((drag.ev, beside));
    } else if drag.ev != drag.origin && ks.events.iter().any(|e| e.id == drag.ev.id) {
        act.save = Some((drag.ev, drag.day));
    }
}

pub(super) fn read_only(ks: &KnowledgeSpace, ev: &KnowledgeEvent) -> bool {
    ks.categories
        .iter()
        .any(|c| c.id == ev.category_id && c.source_url.is_some())
}

/// Take hold of an event. `day` is the day under the pointer.
pub(super) fn grab(
    ks: &KnowledgeSpace,
    st: &mut State,
    item: &Item,
    day: NaiveDate,
    min: i32,
    resize: bool,
) {
    let Kind::Event(i) = item.kind else {
        if let Kind::Task(i) = item.kind {
            st.task_drag = ks.tasks.get(i).map(|t| (t.id, item.from));
        }
        return;
    };
    let Some(ev) = ks.events.get(i).filter(|e| !read_only(ks, e)) else {
        return;
    };
    let mut ev = ev.clone();
    ev.date = day_key(item.from);
    st.card = None;
    st.drag = Some(Drag {
        kind: if resize {
            DragKind::Resize
        } else {
            DragKind::Move
        },
        origin: ev.clone(),
        ev,
        day: item.from,
        grab_day: day,
        grab_min: min,
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn time_block(
    ui: &mut Ui,
    ks: &KnowledgeSpace,
    st: &mut State,
    act: &mut Actions,
    item: &Item,
    day: NaiveDate,
    r: Rect,
    day_at: &dyn Fn(Pos2) -> NaiveDate,
    min_at: &dyn Fn(f32) -> f32,
) {
    let held = item.kind == Kind::Draft;
    if held {
        st.draft_rect = Some(r);
    }
    let Some(ev) = event_of(ks, st, item.kind) else {
        return;
    };
    let id = Id::unique((
        "cal_block",
        ev.id,
        day.num_days_from_ce(),
        item.kind == Kind::Draft,
    ));
    let resp = ui.interact(r, id, Sense::click_and_drag());
    let l = look(item, held);
    let hov = motion::hover_fade(ui.ctx(), id, resp.hovered() && !held);
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    if held {
        ui.painter().add(Elevation::Pill.shadow().as_shape(r, 6));
    }
    p.rect_filled(r, 6.0, bg_library_main());
    p.rect_filled(r, 6.0, l.fill);
    if hov > 0.0 {
        p.rect_filled(r, 6.0, l.bar.gamma_multiply(0.14 * hov));
    }
    if !held {
        let mark = Rect::from_min_max(
            r.min + vec2(3.0, 3.0),
            pos2(r.left() + 6.0, r.bottom() - 3.0),
        );
        p.rect_filled(mark, 1.5, l.bar);
    }
    let text = Rect::from_min_max(r.min + vec2(11.0, 2.0), r.max - vec2(5.0, 1.0));
    let title = title_of(ks, st, item.kind);
    let bold = FontId::new(12.0, semibold_family());
    let small = FontId::proportional(11.0);
    let times = format!(
        "{} – {}",
        cal::fmt_time(ev.start_min, ks.calendar_12h),
        cal::fmt_time(ev.end_min, ks.calendar_12h)
    );
    let line = |k: usize| {
        Rect::from_min_size(
            text.min + vec2(0.0, 16.0 * k as f32),
            vec2(text.width(), 16.0),
        )
    };
    if r.height() < 34.0 {
        let row = line(0).with_max_y(text.bottom().max(text.top() + 14.0));
        let w = text_in(&p, row, title, bold, l.ink);
        let rest = row.with_min_x(row.left() + w + 6.0);
        if rest.width() > 40.0 {
            text_in(
                &p,
                rest,
                &cal::fmt_time(ev.start_min, ks.calendar_12h),
                small,
                l.ink.gamma_multiply(0.8),
            );
        }
    } else {
        text_in(&p, line(0), title, bold, l.ink);
        text_in(
            &p,
            line(1),
            &times,
            small.clone(),
            l.ink.gamma_multiply(0.85),
        );
        if r.height() > 54.0 && !ev.location.is_empty() {
            text_in(&p, line(2), &ev.location, small, l.ink.gamma_multiply(0.85));
        }
    }
    let grip = r.with_min_y((r.bottom() - 7.0).max(r.center().y));
    let on_grip = resp.hover_pos().is_some_and(|q| grip.contains(q)) && item.kind != Kind::Draft;
    if on_grip {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    if resp.drag_started_by(egui::PointerButton::Primary)
        && let Some(o) = ui.input(|i| i.pointer.press_origin())
    {
        grab(
            ks,
            st,
            item,
            day_at(o),
            min_at(o.y) as i32,
            grip.contains(o),
        );
    } else if resp.clicked() {
        act.open = Some((item.kind, item.from, r));
    }
    context(ui, ks, st, item, &resp);
}

/// A one-line bar: all-day and long events, tasks and database rows.
#[allow(clippy::too_many_arguments)]
pub(super) fn chip(
    ui: &mut Ui,
    ks: &KnowledgeSpace,
    st: &mut State,
    act: &mut Actions,
    item: &Item,
    r: Rect,
    (starts, ends): (bool, bool),
    day_at: &dyn Fn(Pos2) -> NaiveDate,
) {
    let key = match item.kind {
        Kind::Event(i) => ks.events.get(i).map_or(0, |e| e.id.as_u128() as u64),
        Kind::Draft => 1,
        Kind::Task(i) => ks.tasks.get(i).map_or(0, |t| t.id.as_u128() as u64),
        Kind::Row(b, i) => b.as_u128() as u64 ^ i as u64,
    };
    let id = Id::unique((
        "cal_chip",
        key,
        item.from.num_days_from_ce(),
        r.top() as i32,
    ));
    let resp = ui.interact(r, id, Sense::click_and_drag());
    let held = item.kind == Kind::Draft;
    if held {
        st.draft_rect = Some(r);
    }
    let l = look(item, held && item.bar);
    let hov = motion::hover_fade(ui.ctx(), id, resp.hovered());
    let p = ui.painter();
    let mut text = r.shrink2(vec2(7.0, 0.0));
    let title = title_of(ks, st, item.kind).to_owned();
    if item.bar {
        let (a, b) = (if starts { 5 } else { 0 }, if ends { 5 } else { 0 });
        let round = egui::CornerRadius {
            nw: a,
            sw: a,
            ne: b,
            se: b,
        };
        p.rect_filled(r, round, l.fill);
        if hov > 0.0 {
            p.rect_filled(r, round, l.bar.gamma_multiply(0.14 * hov));
        }
        match item.kind {
            Kind::Task(i) => {
                let done = ks.tasks.get(i).is_some_and(|t| t.done);
                let c = pos2(r.left() + 11.0, r.center().y);
                p.circle_stroke(c, 4.5, Stroke::new(1.2_f32, l.ink.gamma_multiply(0.7)));
                if done {
                    p.circle_filled(c, 4.5, status_success());
                }
                text.min.x += 14.0;
            }
            Kind::Row(..) => {
                let ic =
                    Rect::from_center_size(pos2(r.left() + 11.0, r.center().y), vec2(11.0, 11.0));
                paint_icon(p, ic, IconKind::DatabaseGrid, text_secondary());
                text.min.x += 14.0;
            }
            _ => {}
        }
        text_in(p, text, &title, FontId::new(11.5, semibold_family()), l.ink);
    } else {
        if hov > 0.0 || held {
            p.rect_filled(r, 5.0, l.fill.gamma_multiply(if held { 1.0 } else { hov }));
        }
        let mark = Rect::from_min_size(r.min + vec2(4.0, 3.0), vec2(3.0, r.height() - 6.0));
        p.rect_filled(mark, 1.5, l.bar);
        text.min.x += 4.0;
        let mut right = text.right();
        if r.width() > 96.0 {
            let t = p.text(
                pos2(right, r.center().y),
                Align2::RIGHT_CENTER,
                cal::fmt_time(item.start, ks.calendar_12h),
                FontId::proportional(10.5),
                text_muted(),
            );
            right = t.left() - 4.0;
        }
        let ink = if item.past {
            text_secondary()
        } else {
            text_primary()
        };
        text_in(
            p,
            text.with_max_x(right),
            &title,
            FontId::proportional(11.5),
            ink,
        );
    }
    if resp.drag_started_by(egui::PointerButton::Primary)
        && let Some(o) = ui.input(|i| i.pointer.press_origin())
    {
        grab(ks, st, item, day_at(o), i32::from(item.start), false);
    } else if resp.clicked() {
        act.open = Some((item.kind, item.from, r));
    }
    // A whole-day event follows the pointer from day to day.
    if let Some(q) = ui.input(|i| i.pointer.interact_pos())
        && held
        && let Some(d) = st.drag.as_mut().filter(|d| d.kind == DragKind::Move)
        && (d.origin.all_day || ks.calendar_mode == View::Grid)
    {
        d.ev.date = day_key(d.day + (day_at(q) - d.grab_day));
    }
    context(ui, ks, st, item, &resp);
}

/// Right-click menu of an event.
pub(super) fn context(
    ui: &Ui,
    ks: &KnowledgeSpace,
    st: &mut State,
    item: &Item,
    resp: &egui::Response,
) {
    let Kind::Event(i) = item.kind else { return };
    let Some(ev) = ks.events.get(i) else { return };
    let locked = read_only(ks, ev);
    let can: &[Do] = if locked {
        &[Do::Open, Do::Duplicate]
    } else {
        &[Do::Open, Do::Duplicate, Do::Trash]
    };
    // Space shows an event as it shows a document: its card is all there is to it.
    let over = [&[Do::Look], can].concat();
    let mut todo = st
        .card
        .is_none()
        .then(|| gestures::keys(resp, &over))
        .flatten();
    egui::Popup::context_menu(resp)
        .frame(egui::Frame::NONE)
        .show(|ui| {
            surfaces::frame(ui, 12, Elevation::Popover, Margin::same(4), |ui| {
                crate::ui::widgets::fit_menu(ui);
                if let Some(chosen) = gestures::rows(ui, can) {
                    todo = Some(chosen);
                }
            })
        });
    match todo {
        Some(Do::Open | Do::Look) => st.open(ev, item.from, resp.rect, false),
        Some(Do::Duplicate) => {
            let mut twin = ev.clone();
            twin.id = Uuid::new_v4();
            twin.uid.clear();
            twin.recurrence = EventRecurrence::None;
            st.open(&twin, item.from, resp.rect, true);
        }
        Some(Do::Trash) => {
            ui.data_mut(|d| d.insert_temp(delete_id(), (ev.id, item.from)));
        }
        Some(Do::Rename) | None => {}
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum DayMenu {
    New,
    Open,
}

/// A right-click on an empty spot of a day.
pub(super) fn day_menu(resp: &egui::Response, can_open: bool) -> Option<DayMenu> {
    use crate::ui::icons::IconKind;
    let mut chosen = None;
    egui::Popup::context_menu(resp)
        .frame(egui::Frame::NONE)
        .show(|ui| {
            surfaces::frame(ui, 12, Elevation::Popover, Margin::same(4), |ui| {
                crate::ui::widgets::fit_menu(ui);
                if crate::ui::widgets::cmd_row(ui, IconKind::Plus, "New event", false).clicked() {
                    chosen = Some(DayMenu::New);
                    ui.close();
                }
                if can_open
                    && crate::ui::widgets::cmd_row(ui, IconKind::Calendar, "Open this day", false)
                        .clicked()
                {
                    chosen = Some(DayMenu::Open);
                    ui.close();
                }
            })
        });
    chosen
}

pub(super) fn delete_id() -> Id {
    Id::unique("cal_delete_request")
}

// ------------------------------------------------------------------------------------------------
// Month
// ------------------------------------------------------------------------------------------------
