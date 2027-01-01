//! A database as a board, a gallery, a calendar or a timeline.

use super::*;

pub(super) fn view_board(
    ui: &mut Ui,
    db: &mut DatabaseSchema,
    all_dbs: &[DatabaseSchema],
    row_indices: &[usize],
    active_v: usize,
) -> bool {
    let mut changed = false;
    let group_prop = db
        .views
        .get(active_v)
        .and_then(|v| v.group_by)
        .and_then(|id| db.properties.iter().find(|p| p.id == id).cloned())
        .or_else(|| {
            db.properties
                .iter()
                .find(|p| p.kind == PropertyType::Select)
                .cloned()
        });
    let Some(gp) = group_prop else {
        ui.label(crate::i18n::say(
            "Add a Select property to group Kanban columns.",
        ));
        return false;
    };
    let columns = gp
        .options
        .iter()
        .map(|option| Some(option.as_str()))
        .chain([None]);
    let title_prop_id = db.properties.first().map(|p| p.id);
    let mut move_card: Option<(usize, String)> = None;

    let dragging_card = egui::DragAndDrop::has_payload_of_type::<usize>(ui.ctx());
    ui.horizontal(|ui| {
        for (col_idx, column) in columns.enumerate() {
            let (col_inner, dropped_ri) = ui.dnd_drop_zone::<usize, _>(
                Frame::new()
                    .fill(fill_soft())
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8)),
                |ui| {
                    ui.set_width(210.0);
                    ui.strong(column.unwrap_or(crate::i18n::say("Uncategorized")));
                    ui.separator();
                    for &ri in row_indices {
                        let cur = db.rows[ri]
                            .cells
                            .get(&gp.id)
                            .map(|c| c.text.clone())
                            .unwrap_or_default();
                        let matches_col = column
                            .map_or_else(|| !gp.options.contains(&cur), |option| cur == option);
                        if !matches_col {
                            continue;
                        }
                        let card_title = title_prop_id
                            .and_then(|tid| db.rows[ri].cells.get(&tid))
                            .map(|c| c.text.clone())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| crate::i18n::say("Untitled").into());
                        let card_resp = Frame::new()
                            .fill(card_fill())
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let grip = ui
                                        .add(
                                            egui::Label::new(
                                                RichText::new("⋮⋮").color(text_muted()),
                                            )
                                            .sense(egui::Sense::drag()),
                                        )
                                        .tip("Drag card to another column");
                                    grip.dnd_set_drag_payload(ri);
                                    open_row(ui, db, ri, &card_title);
                                });
                                let hidden = &db.views[active_v].hidden_properties;
                                for p in db
                                    .properties
                                    .iter()
                                    .skip(1)
                                    .filter(|p| !hidden.contains(&p.id))
                                    .take(3)
                                {
                                    let v = db.display_cell(all_dbs, ri, p);
                                    if !v.is_empty() {
                                        ui.weak(format!("{}: {v}", p.name));
                                    }
                                }
                                ui.horizontal_wrapped(|ui| {
                                    for target_opt in &gp.options {
                                        if *target_opt != cur
                                            && ui.small_button(format!("→ {target_opt}")).clicked()
                                        {
                                            move_card = Some((ri, target_opt.clone()));
                                        }
                                    }
                                });
                            });
                        card_resp.response.dnd_set_drag_payload(ri);
                        ui.add_space(4.0);
                    }
                    if ui.small_button(crate::i18n::say("+ Add card")).clicked() {
                        let mut cells = BTreeMap::new();
                        if let Some(option) = column {
                            cells.insert(
                                gp.id,
                                PropValue {
                                    text: option.to_owned(),
                                    ..Default::default()
                                },
                            );
                        }
                        if let Some(tid) = title_prop_id {
                            cells.insert(
                                tid,
                                PropValue {
                                    text: crate::i18n::say("New item").into(),
                                    ..Default::default()
                                },
                            );
                        }
                        db.rows.push(DatabaseRow::new(cells));
                        changed = true;
                    }
                },
            );
            let hovered = col_inner.response.hovered() && dragging_card;
            if hovered {
                ui.painter().rect_stroke(
                    col_inner.response.rect,
                    CornerRadius::same(8),
                    egui::Stroke::new(1.5_f32, accent_color()),
                    egui::StrokeKind::Inside,
                );
            }
            if let Some(dropped) = dropped_ri {
                let _ = col_idx;
                move_card = Some((*dropped, column.unwrap_or("").to_owned()));
            }
        }
    });
    if let Some((ri, dest)) = move_card {
        db.rows[ri].cells.entry(gp.id).or_default().text = dest;
        changed = true;
    }
    changed
}

pub(super) fn view_gallery(
    ui: &mut Ui,
    db: &mut DatabaseSchema,
    all_dbs: &[DatabaseSchema],
    row_indices: &[usize],
) -> bool {
    let title_id = db.properties.first().map(|p| p.id);
    let badge_prop = db
        .properties
        .iter()
        .find(|p| p.kind == PropertyType::Select);
    ui.horizontal_wrapped(|ui| {
        for &ri in row_indices {
            let title = title_id
                .and_then(|id| db.rows[ri].cells.get(&id))
                .map(|c| c.text.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| crate::i18n::say("Card").into());
            Frame::new()
                .fill(fill_soft())
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(192.0);
                    let (cov, _) =
                        ui.allocate_exact_size(Vec2::new(192.0, 20.0), egui::Sense::hover());
                    ui.painter().rect_filled(
                        cov,
                        CornerRadius::same(4),
                        accent_color().gamma_multiply(0.18),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        open_row(ui, db, ri, &title);
                        if let Some(bp) = badge_prop {
                            let status = db.display_cell(all_dbs, ri, bp);
                            if !status.is_empty() {
                                Frame::new()
                                    .fill(accent_color().gamma_multiply(0.16))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(8, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(status).size(10.5).color(accent_ink()),
                                        );
                                    });
                            }
                        }
                    });
                    ui.separator();
                    let hidden = db
                        .views
                        .get(db.active_view)
                        .map(|v| v.hidden_properties.as_slice())
                        .unwrap_or(&[]);
                    for p in db
                        .properties
                        .iter()
                        .skip(1)
                        .filter(|p| !hidden.contains(&p.id))
                        .take(4)
                    {
                        let val = db.display_cell(all_dbs, ri, p);
                        ui.weak(format!(
                            "{}: {}",
                            p.name,
                            if val.is_empty() { "—" } else { &val }
                        ));
                    }
                });
        }
    });
    false
}

pub(super) fn view_calendar(
    ui: &mut Ui,
    db: &mut DatabaseSchema,
    all_dbs: &[DatabaseSchema],
    row_indices: &[usize],
    st: &mut DatabaseUiState,
    active_v: usize,
) -> bool {
    let mut changed = false;
    let date_prop_id = db.views[active_v].date_prop.or_else(|| {
        db.properties
            .iter()
            .find(|p| p.kind == PropertyType::Date)
            .map(|p| p.id)
    });
    let Some(dp_id) = date_prop_id else {
        ui.label(crate::i18n::say(
            "Add a Date property (YYYY-MM-DD) to use Calendar view.",
        ));
        return false;
    };
    let title_id = db.properties.first().map(|p| p.id);
    ui.horizontal(|ui| {
        if ui.small_button("◀").clicked() {
            if st.cal_month == 1 {
                st.cal_month = 12;
                st.cal_year -= 1;
            } else {
                st.cal_month -= 1;
            }
        }
        ui.strong(format!("{:04}-{:02}", st.cal_year, st.cal_month));
        if ui.small_button("▶").clicked() {
            if st.cal_month == 12 {
                st.cal_month = 1;
                st.cal_year += 1;
            } else {
                st.cal_month += 1;
            }
        }
    });
    use chrono::{Datelike, NaiveDate};
    let weekday_offset = NaiveDate::from_ymd_opt(st.cal_year, st.cal_month, 1)
        .map_or(0, |date| date.weekday().num_days_from_monday());
    let days_in_month = match st.cal_month {
        2 => {
            if st.cal_year.rem_euclid(4) == 0
                && (st.cal_year.rem_euclid(100) != 0 || st.cal_year.rem_euclid(400) == 0)
            {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let mut add_date: Option<String> = None;
    let _ = all_dbs;
    egui::Grid::new(("db_cal", db.id))
        .spacing(Vec2::new(4.0, 4.0))
        .show(ui, |ui| {
            for name in [
                crate::i18n::say("Mon"),
                crate::i18n::say("Tue"),
                crate::i18n::say("Wed"),
                crate::i18n::say("Thu"),
                crate::i18n::say("Fri"),
                crate::i18n::say("Sat"),
                crate::i18n::say("Sun"),
            ] {
                ui.strong(name);
            }
            ui.end_row();
            for _ in 0..weekday_offset {
                ui.allocate_space(Vec2::new(92.0, 56.0));
            }
            for day in 1..=days_in_month {
                let date_str = format!("{:04}-{:02}-{:02}", st.cal_year, st.cal_month, day);
                Frame::new()
                    .fill(fill_soft())
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ui.set_min_size(Vec2::new(92.0, 56.0));
                        ui.horizontal(|ui| {
                            ui.weak(format!("{day}"));
                            if ui.small_button("+").tip("Add item on this date").clicked() {
                                add_date = Some(date_str.clone());
                            }
                        });
                        for &ri in row_indices {
                            let row_date = db.rows[ri]
                                .cells
                                .get(&dp_id)
                                .map(|c| c.text.as_str())
                                .unwrap_or("");
                            if row_date == date_str {
                                let t = title_id
                                    .and_then(|id| db.rows[ri].cells.get(&id))
                                    .map(|c| c.text.as_str())
                                    .unwrap_or(crate::i18n::say("Item"));
                                open_row(ui, db, ri, t);
                            }
                        }
                    });
                if (day + weekday_offset).is_multiple_of(7) {
                    ui.end_row();
                }
            }
        });
    if let Some(d) = add_date {
        let mut cells = BTreeMap::new();
        cells.insert(
            dp_id,
            PropValue {
                text: d,
                ..Default::default()
            },
        );
        if let Some(tid) = title_id {
            cells.insert(
                tid,
                PropValue {
                    text: crate::i18n::say("Scheduled item").into(),
                    ..Default::default()
                },
            );
        }
        db.rows.push(DatabaseRow::new(cells));
        changed = true;
    }
    changed
}

pub(super) fn view_list(
    ui: &mut Ui,
    db: &mut DatabaseSchema,
    all_dbs: &[DatabaseSchema],
    row_indices: &[usize],
) -> bool {
    let mut changed = false;
    let title_id = db.properties.first().map(|p| p.id);
    for &ri in row_indices {
        ui.horizontal(|ui| {
            let hidden = db
                .views
                .get(db.active_view)
                .map(|v| v.hidden_properties.as_slice())
                .unwrap_or(&[]);
            if let Some(tid) = title_id.filter(|id| !hidden.contains(id))
                && let Some(row) = db.rows.get_mut(ri)
            {
                let cell = row.cells.entry(tid).or_default();
                changed |= ui
                    .add(crate::ui::theme::line_edit(&mut cell.text).desired_width(220.0))
                    .changed();
            }
            open_row(ui, db, ri, "Open");
            for p in db
                .properties
                .iter()
                .skip(1)
                .filter(|p| !hidden.contains(&p.id))
            {
                let v = db.display_cell(all_dbs, ri, p);
                if !v.is_empty() {
                    ui.weak(format!("{}: {v}", p.name));
                }
            }
        });
    }
    changed
}

pub(super) fn view_timeline(
    ui: &mut Ui,
    db: &mut DatabaseSchema,
    all_dbs: &[DatabaseSchema],
    row_indices: &[usize],
    active_v: usize,
) -> bool {
    let date_prop = db
        .views
        .get(active_v)
        .and_then(|v| v.date_prop)
        .or_else(|| {
            db.properties
                .iter()
                .find(|p| p.kind == PropertyType::Date)
                .map(|p| p.id)
        });
    let title_id = db.properties.first().map(|p| p.id);
    let _ = all_dbs;
    let mut dated: Vec<(usize, String, chrono::NaiveDate)> = Vec::new();
    let mut unscheduled: Vec<(usize, String)> = Vec::new();
    for &ri in row_indices {
        let title = title_id
            .and_then(|id| db.rows[ri].cells.get(&id))
            .map(|c| c.text.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| crate::i18n::say("Item").into());
        let date_str = date_prop
            .and_then(|id| db.rows[ri].cells.get(&id))
            .map(|c| c.text.trim())
            .unwrap_or("");
        if let Ok(d) = chrono::NaiveDate::parse_from_str(date_str, "%Y-%m-%d") {
            dated.push((ri, title, d));
        } else {
            unscheduled.push((ri, title));
        }
    }
    if let (Some(min_d), Some(max_d)) = (
        dated.iter().map(|x| x.2).min(),
        dated.iter().map(|x| x.2).max(),
    ) {
        let span = (max_d - min_d).num_days().max(6) as f32;
        let mid_d = min_d + chrono::Duration::days((span * 0.5).round() as i64);
        ui.horizontal(|ui| {
            ui.weak(crate::i18n::Said::said(&min_d, "%Y-%m-%d"));
            ui.with_layout(
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                |ui| {
                    ui.weak(crate::i18n::Said::said(&mid_d, "%Y-%m-%d"));
                },
            );
            ui.weak(crate::i18n::Said::said(&max_d, "%Y-%m-%d"));
        });
        ui.separator();
        let track_w = (ui.available_width() - 120.0).max(160.0);
        dated.sort_by_key(|x| x.2);
        for (ri, title, d) in &dated {
            let offset_px = (((*d - min_d).num_days() as f32 / span) * (track_w * 0.68))
                .clamp(0.0, (track_w * 0.72).max(0.0));
            ui.horizontal(|ui| {
                ui.weak(format!("{d}"));
                ui.add_space(offset_px);
                Frame::new()
                    .fill(accent_color().gamma_multiply(0.18))
                    .stroke(egui::Stroke::new(1.0_f32, accent_color()))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        open_row(ui, db, *ri, title);
                    });
            });
        }
    }
    if !unscheduled.is_empty() {
        ui.add_space(6.0);
        ui.weak(crate::i18n::say("Unscheduled"));
        ui.horizontal_wrapped(|ui| {
            for (ri, title) in &unscheduled {
                open_row(ui, db, *ri, title);
            }
        });
    }
    false
}

#[cfg(test)]
mod grid_layout_tests {
    use super::super::*;

    #[test]
    fn pinning_holds_only_the_first_column_still() {
        let frozen = GridColumns::new(vec![140.0, 200.0], 280.0, true, 65.0);
        let free = GridColumns::new(vec![140.0, 200.0], 280.0, false, 65.0);
        assert_eq!(frozen.left(0), GRID_SELECTION_WIDTH);
        assert_eq!(free.left(0), GRID_SELECTION_WIDTH - 65.0);
        assert_eq!(frozen.left(1), 119.0);
        assert_eq!(frozen.frozen_end, 184.0);
    }

    #[test]
    fn narrow_grids_keep_room_for_scrollable_cells() {
        let layout = GridColumns::new(vec![420.0, 100.0], 180.0, true, 10_000.0);
        assert!(layout.frozen_end < layout.viewport);
        assert_eq!(layout.offset, layout.max_offset());
        assert_eq!(layout.left(0), GRID_SELECTION_WIDTH);
    }
}
