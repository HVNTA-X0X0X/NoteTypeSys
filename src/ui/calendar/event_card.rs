//! The card in which an event is read and changed.

use super::*;

pub(super) fn event_card(ui: &mut Ui, ks: &mut KnowledgeSpace, st: &mut State) {
    if let Some((id, day)) = ui.data_mut(|d| d.remove_temp::<(Uuid, NaiveDate)>(delete_id())) {
        st.change(ui, ks, Change::Delete(id), day);
    }
    if let Some((title, due)) = ui.data_mut(|d| d.remove_temp::<(String, String)>(new_task_id())) {
        ks.tasks.push(KnowledgeTask {
            title,
            due_date: Some(due),
            ..KnowledgeTask::default()
        });
        ks.dirty = true;
    }
    if st.ask.is_some() {
        return;
    }
    let Some(mut card) = st.card.take() else {
        return;
    };
    let ctx = ui.ctx().clone();
    let screen = ctx.content_rect().shrink(8.0);
    let id = Id::unique("cal_event_card");
    let size = ctx
        .memory(|m| m.area_rect(id))
        .map_or(vec2(CARD_W + 32.0, 440.0), |r| r.size());
    let a = card.anchor;
    let x = if a.right() + 12.0 + size.x <= screen.right() {
        a.right() + 12.0
    } else if a.left() - 12.0 - size.x >= screen.left() {
        a.left() - 12.0 - size.x
    } else {
        (a.center().x - size.x * 0.5)
            .clamp(screen.left(), (screen.right() - size.x).max(screen.left()))
    };
    let y = (a.center().y - 72.0).clamp(screen.top(), (screen.bottom() - size.y).max(screen.top()));
    let locked = read_only(ks, &card.before);
    let (mut close, mut delete) = (false, false);
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(x, y))
        .constrain_to(screen)
        .show(&ctx, |ui| {
            surfaces::frame(ui, 16, Elevation::Popover, Margin::same(16), |ui| {
                ui.set_width(CARD_W);
                egui::ScrollArea::vertical()
                    .max_height((screen.height() - 120.0).max(200.0))
                    .show(ui, |ui| {
                        ui.set_width(CARD_W);
                        ui.add_enabled_ui(!locked, |ui| {
                            card_fields(ui, ks, &mut card, &mut close);
                        });
                    });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if locked {
                        ui.label(
                            RichText::new(crate::i18n::say("From a subscribed calendar"))
                                .size(12.0)
                                .color(text_muted()),
                        );
                    } else if !card.is_new {
                        delete = nsm::button(
                            ui,
                            "cal_card_del",
                            Some(IconKind::Trash),
                            "",
                            ButtonVariant::Ghost,
                            32.0,
                        )
                        .tip("Delete")
                        .clicked();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if card.is_new {
                            crate::i18n::say("Add event")
                        } else {
                            crate::i18n::say("Done")
                        };
                        close |= nsm::button(
                            ui,
                            "cal_card_ok",
                            None,
                            label,
                            ButtonVariant::Primary,
                            32.0,
                        )
                        .clicked();
                    });
                });
            })
        });
    motion::pop_layer(
        &ctx,
        area.response.layer_id,
        id.with(card.day),
        a.center(),
        0.92,
    );
    card.fresh = false;

    if delete {
        st.change(ui, ks, Change::Delete(card.ev.id), card.day);
        return;
    }
    if !egui::Popup::is_any_open(&ctx)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
    {
        return; // drop the changes
    }
    // A press on the calendar itself closes the card; one in a list that belongs to it does not.
    let outside = super::super::motion::pressed_outside(&ctx, &area.response)
        && ctx.pointer_interact_pos().is_some_and(|p| {
            ctx.layer_id_at(p)
                .is_none_or(|l| l.order != egui::Order::Foreground)
        });
    if !(close || outside) {
        st.card = Some(card);
        return;
    }
    let untouched = card.ev == card.before;
    if locked || (untouched && !(card.is_new && close)) {
        return;
    }
    if card.is_new {
        if card.ev.title.trim().is_empty() {
            card.ev.title = crate::i18n::say("New event").to_owned();
        }
        let day = card.day;
        st.commit(ui, ks, Change::Save(card.ev), day, Scope::All);
    } else {
        st.change(ui, ks, Change::Save(card.ev), card.day);
    }
}

pub(super) fn card_fields(ui: &mut Ui, ks: &mut KnowledgeSpace, card: &mut Card, close: &mut bool) {
    let h12 = ks.calendar_12h;
    let sunday = ks.calendar_sunday_first;
    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
    let title = ui.add(
        egui::TextEdit::singleline(&mut card.ev.title)
            .font(FontId::new(18.0, semibold_family()))
            .hint_text(RichText::new(crate::i18n::say("New event")).color(text_muted()))
            .frame(egui::Frame::NONE)
            .margin(Margin::symmetric(0, 4))
            .desired_width(CARD_W),
    );
    if card.fresh && card.is_new {
        title.request_focus();
    }
    // "Lunch with Sam tomorrow 1pm at Cafe Rio" fills in the rest of the card.
    if card.is_new && title.has_focus() || title.lost_focus() {
        let read = cal::parse_quick_event(&card.ev.title, Local::now().date_naive());
        let found = read.title.len() < card.ev.title.trim().len() && !read.title.is_empty();
        if card.is_new && found {
            let when = format!(
                "{}{}",
                when_line(ks, &read, parse_day(&read.date).unwrap_or(card.day)),
                if read.recurrence == EventRecurrence::None {
                    String::new()
                } else {
                    format!(" · {}", repeats(&read))
                }
            );
            let hint = ui.add(
                egui::Button::new(
                    RichText::new(crate::i18n::fill("{when}   Tab", &[&when]))
                        .size(12.0)
                        .color(accent_ink()),
                )
                .fill(accent_color().gamma_multiply(0.10))
                .corner_radius(8.0),
            );
            let take = hint.clicked()
                || ui.input(|i| i.key_pressed(Key::Tab) || i.key_pressed(Key::Enter));
            if take {
                let dated = card.ev.date.clone();
                let has_day = read.date != day_key(Local::now().date_naive());
                card.ev = KnowledgeEvent {
                    id: card.ev.id,
                    category_id: card.ev.category_id,
                    date: if has_day { read.date.clone() } else { dated },
                    ..if read.all_day && !has_day {
                        KnowledgeEvent {
                            title: read.title.clone(),
                            location: read.location.clone(),
                            recurrence: read.recurrence,
                            repeat_every: read.repeat_every,
                            repeat_days: read.repeat_days,
                            ..card.ev.clone()
                        }
                    } else {
                        read
                    }
                };
            }
        }
        if title.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            *close = true;
        }
    }
    ui.add_space(4.0);
    let mut start = parse_day(&card.ev.date).unwrap_or(card.day);
    let end = start + Duration::days(i64::from(card.ev.extra_days));
    row(ui, crate::i18n::say("All day"), |ui| {
        widgets::switch(ui, &mut card.ev.all_day);
    });
    row(ui, crate::i18n::say("Starts"), |ui| {
        if let Some(d) = date_button(ui, "cal_from", start, sunday) {
            start = d;
            card.ev.date = day_key(d);
        }
        if !card.ev.all_day
            && let Some(m) = time_field(ui, &mut card.times[0], card.ev.start_min, h12, "a")
        {
            // Moving the start keeps the length.
            let ev = &mut card.ev;
            let len =
                i32::from(ev.end_min) + i32::from(ev.extra_days) * 1440 - i32::from(ev.start_min);
            let e = i32::from(m) + len.max(5);
            ev.start_min = m;
            ev.extra_days = ((e - 1) / 1440) as u16;
            ev.end_min = (e - i32::from(ev.extra_days) * 1440) as u16;
        }
    });
    row(ui, crate::i18n::say("Ends"), |ui| {
        if let Some(d) = date_button(ui, "cal_to", end, sunday) {
            card.ev.extra_days = (d - start).num_days().max(0) as u16;
            if d < start {
                card.ev.date = day_key(d);
            }
        }
        if !card.ev.all_day
            && let Some(m) = time_field(ui, &mut card.times[1], card.ev.end_min, h12, "b")
        {
            card.ev.end_min = m;
            cal::normalise(&mut card.ev);
        }
    });
    row(ui, crate::i18n::say("Repeat"), |ui| {
        let now = card.ev.recurrence;
        let label = REPEATS
            .iter()
            .find(|r| r.0 == now)
            .map_or(crate::i18n::say("Never"), |r| crate::i18n::say(r.1));
        let w = 160.0;
        if widgets::dropdown_sized(
            ui,
            "cal_repeat",
            label,
            &mut card.ev.recurrence,
            &REPEATS,
            w,
        ) {
            let ev = &mut card.ev;
            (ev.repeat_every, ev.repeat_days, ev.repeat_nth) = (1, 0, 0);
            (ev.repeat_until, ev.repeat_count) = (None, None);
        }
    });
    if card.ev.recurrence != EventRecurrence::None {
        repeat_fields(ui, &mut card.ev, start, sunday);
    }
    row(ui, crate::i18n::say("Remind"), |ui| {
        let now = card.ev.alert_min;
        let other = now.map(|m| crate::i18n::fill("{m} minutes before", &[&m]));
        let label = ALERTS
            .iter()
            .find(|a| a.0 == now)
            .map_or(other.as_deref().unwrap_or(crate::i18n::say("None")), |a| {
                a.1
            });
        widgets::dropdown_sized(
            ui,
            "cal_alert",
            label,
            &mut card.ev.alert_min,
            &ALERTS,
            160.0,
        );
    });
    row(ui, crate::i18n::say("Calendar"), |ui| {
        let names: Vec<(Uuid, String)> = ks
            .categories
            .iter()
            .filter(|c| c.source_url.is_none() || c.id == card.ev.category_id)
            .map(|c| (c.id, c.name.clone()))
            .collect();
        let items: Vec<(Uuid, &str)> = names.iter().map(|(i, n)| (*i, n.as_str())).collect();
        let label = items
            .iter()
            .find(|i| i.0 == card.ev.category_id)
            .map_or(crate::i18n::say("None"), |i| i.1);
        widgets::dropdown_sized(
            ui,
            "cal_cat",
            label,
            &mut card.ev.category_id,
            &items,
            160.0,
        );
        let (_, c, _) = tint_colors(tint_for(ks, card.ev.category_id), is_dark());
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 32.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 5.0, c);
    });
    ui.add_space(8.0);
    ui.add(field(
        &mut card.ev.location,
        crate::i18n::say("Place"),
        CARD_W,
    ));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let link = card.ev.url.trim().to_owned();
        let web = link.starts_with("https://") || link.starts_with("http://");
        let w = CARD_W - if web { 40.0 } else { 0.0 };
        ui.add(field(&mut card.ev.url, crate::i18n::say("Link"), w));
        if web
            && nsm::button(
                ui,
                "cal_url",
                Some(IconKind::Globe),
                "",
                ButtonVariant::Ghost,
                32.0,
            )
            .tip("Open the link")
            .clicked()
        {
            crate::ui::cloud_page::open_note_link(ui.ctx(), &link);
        }
    });
    ui.add_space(4.0);
    ui.add(
        egui::TextEdit::multiline(&mut card.ev.notes)
            .hint_text(crate::i18n::say("Notes"))
            .desired_rows(3)
            .margin(Margin::symmetric(8, 8))
            .desired_width(CARD_W),
    );
}

/// How often, on which days, and until when an event repeats.
pub(super) fn repeat_fields(
    ui: &mut Ui,
    ev: &mut KnowledgeEvent,
    start: NaiveDate,
    sunday_first: bool,
) {
    let unit = match ev.recurrence {
        EventRecurrence::Daily => "days",
        EventRecurrence::Weekly => "weeks",
        EventRecurrence::Monthly => "months",
        _ => "years",
    };
    row(ui, crate::i18n::say("Every"), |ui| {
        ui.add(
            egui::DragValue::new(&mut ev.repeat_every)
                .range(1..=99)
                .speed(0.05),
        );
        ui.label(RichText::new(unit).size(12.0).color(text_secondary()));
    });
    if ev.recurrence == EventRecurrence::Weekly {
        row(ui, crate::i18n::say("On"), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let shift = if sunday_first { 6 } else { 0 };
            let own = 1u8 << start.weekday().num_days_from_monday();
            if ev.repeat_days == 0 {
                ev.repeat_days = own;
            }
            for i in 0..7u8 {
                let day = (i + shift) % 7;
                let bit = 1u8 << day;
                let on = ev.repeat_days & bit != 0;
                let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                let name = ["M", "T", "W", "T", "F", "S", "S"][usize::from(day)];
                let fill = if on { accent_color() } else { fill_control() };
                ui.painter().circle_filled(r.center(), 13.0, fill);
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    name,
                    FontId::new(11.5, semibold_family()),
                    if on {
                        crate::ui::theme::on_accent()
                    } else {
                        text_secondary()
                    },
                );
                if resp.clicked() && ev.repeat_days != bit {
                    ev.repeat_days ^= bit;
                }
            }
        });
    }
    if matches!(
        ev.recurrence,
        EventRecurrence::Monthly | EventRecurrence::Yearly
    ) {
        row(ui, crate::i18n::say("On"), |ui| {
            let nth = ((start.day() - 1) / 7 + 1) as i8;
            let last = start.day() + 7 > cal::days_in_month(start.year(), start.month());
            let day = start.said("%A");
            let word = ["first", "second", "third", "fourth", "fifth"][nth as usize - 1];
            let by_day = crate::i18n::fill("the {}", &[&(start.format("%-d."))]);
            let by_nth = crate::i18n::fill("the {word} {day}", &[&word, &day]);
            let by_last = crate::i18n::fill("the last {day}", &[&day]);
            let mut items = vec![(0i8, by_day.as_str()), (nth, by_nth.as_str())];
            if last {
                items.push((-1, by_last.as_str()));
            }
            if ev.repeat_nth > 0 {
                ev.repeat_nth = nth; // follows the start day
            }
            let label = items
                .iter()
                .find(|i| i.0 == ev.repeat_nth)
                .map_or("", |i| i.1);
            widgets::dropdown_sized(ui, "cal_nth", label, &mut ev.repeat_nth, &items, 176.0);
        });
    }
    row(ui, crate::i18n::say("Until"), |ui| {
        let mut mode = match (&ev.repeat_until, ev.repeat_count) {
            (Some(_), _) => 1,
            (None, Some(_)) => 2,
            _ => 0,
        };
        let items = [
            (0, crate::i18n::say("Forever")),
            (1, crate::i18n::say("A date")),
            (2, crate::i18n::say("A number of times")),
        ];
        let w = if mode == 0 { 160.0 } else { 104.0 };
        if widgets::dropdown_sized(ui, "cal_until", items[mode].1, &mut mode, &items, w) {
            ev.repeat_until = (mode == 1).then(|| day_key(cal::shift_months(start, 3)));
            ev.repeat_count = (mode == 2).then_some(10);
        }
        if let Some(u) = ev.repeat_until.as_deref().and_then(parse_day)
            && let Some(d) = date_button(ui, "cal_until_day", u, sunday_first)
        {
            ev.repeat_until = Some(day_key(d.max(start)));
        }
        if let Some(n) = ev.repeat_count.as_mut() {
            ui.add(egui::DragValue::new(n).range(1..=999).speed(0.1));
            ui.label(RichText::new("times").size(12.0).color(text_secondary()));
        }
    });
}

/// "Every 2 weeks · Mon, Wed · until 3 Mar 2027", in the language of the app.
fn repeats(ev: &KnowledgeEvent) -> String {
    use crate::i18n::{Said, fill, say};
    let n = ev.repeat_every.max(1);
    let (one, more) = match ev.recurrence {
        EventRecurrence::None => return say("Never").to_owned(),
        EventRecurrence::Daily => ("Every day", "Every {n} days"),
        EventRecurrence::Weekly => ("Every week", "Every {n} weeks"),
        EventRecurrence::Monthly => ("Every month", "Every {n} months"),
        EventRecurrence::Yearly => ("Every year", "Every {n} years"),
    };
    let mut parts = vec![if n == 1 {
        say(one).to_owned()
    } else {
        fill(more, &[&n])
    }];
    if ev.recurrence == EventRecurrence::Weekly && ev.repeat_days & 0x7f != 0 {
        let monday = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap_or_default();
        let days: Vec<String> = (0..7u8)
            .filter(|i| ev.repeat_days & (1 << i) != 0)
            .map(|i| (monday + chrono::Duration::days(i64::from(i))).said("%a"))
            .collect();
        parts.push(days.join(", "));
    }
    if let Some(day) = ev.repeat_until.as_deref().and_then(parse_day) {
        parts.push(fill("until {}", &[&day.said("%-d %b %Y")]));
    } else if let Some(n) = ev.repeat_count {
        parts.push(fill("{n} times", &[&n]));
    }
    parts.join(" · ")
}
