//! A database as a table.

use super::*;

impl GridColumns {
    pub(super) fn new(mut widths: Vec<f32>, viewport: f32, pin_first: bool, offset: f32) -> Self {
        if pin_first && let Some(first) = widths.first_mut() {
            *first = first.min((viewport - GRID_SELECTION_WIDTH - 64.0).max(40.0));
        }
        let mut starts = Vec::with_capacity(widths.len() + 1);
        let mut start = GRID_SELECTION_WIDTH;
        for width in &widths {
            starts.push(start);
            start += width + GRID_COLUMN_GAP;
        }
        starts.push(start);
        let frozen_end = if pin_first {
            starts.get(1).copied().unwrap_or(GRID_SELECTION_WIDTH)
        } else {
            GRID_SELECTION_WIDTH
        };
        let mut layout = Self {
            widths,
            starts,
            viewport,
            frozen_end,
            offset,
            pin_first,
        };
        layout.offset = offset.clamp(0.0, layout.max_offset());
        layout
    }

    pub(super) fn max_offset(&self) -> f32 {
        (self.starts.last().copied().unwrap_or_default() + GRID_ACTIONS_WIDTH - self.viewport)
            .max(0.0)
    }

    pub(super) fn left(&self, index: usize) -> f32 {
        self.starts[index]
            - if self.pin_first && index == 0 {
                0.0
            } else {
                self.offset
            }
    }

    pub(super) fn cell<R>(
        &self,
        ui: &mut Ui,
        row: egui::Rect,
        index: usize,
        id: impl std::hash::Hash + std::fmt::Debug,
        draw: impl FnOnce(&mut Ui) -> R,
    ) -> Option<R> {
        let frozen = self.pin_first && index == 0;
        let left = row.left() + self.left(index);
        let width = self
            .widths
            .get(index)
            .map_or(GRID_ACTIONS_WIDTH, |w| w + GRID_COLUMN_GAP);
        let rect =
            egui::Rect::from_min_size(egui::pos2(left, row.top()), Vec2::new(width, row.height()));
        let mut clip = row.intersect(ui.clip_rect());
        if !frozen {
            clip.min.x = clip.min.x.max(row.left() + self.frozen_end);
        }
        let visible = rect.intersect(clip);
        if !visible.is_positive() {
            return None;
        }
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(id)
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        child.set_clip_rect(visible);
        Some(draw(&mut child))
    }
}

/// BoardUI-grade Knowledge Data Grid:
/// row virtualization (`ScrollArea::show_rows`), keyboard cell navigation (arrow keys), Shift-click
/// range selection, bulk edits (Toggle Done / Delete), click-to-sort headers, inline quick filter,
/// pinned first column, draggable column resize seams, and per-column Calculate summary footer.
pub(super) fn view_table(
    ui: &mut Ui,
    db: &mut DatabaseSchema,
    all_dbs: &[DatabaseSchema],
    row_indices: &[usize],
) -> bool {
    let mut changed = false;
    let hidden = db.views.get(db.active_view).map(|v| &v.hidden_properties);
    let props_snapshot: Vec<_> = db
        .properties
        .iter()
        .filter(|prop| hidden.is_none_or(|h| !h.contains(&prop.id)))
        .cloned()
        .collect();
    if props_snapshot.is_empty() {
        ui.weak(crate::i18n::say("Add a property to display table columns."));
        return false;
    }

    let state_id = ui.scope_id().with(("board_data_grid_state", db.id));
    let mut gs = ui
        .data(|d| d.get_temp::<DataGridUiState>(state_id))
        .unwrap_or_default();

    let mut bulk_delete = false;
    let mut bulk_toggle_bool = false;
    let mut grid_focus = state_id.with("keyboard");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let navigate = super::super::nsm::button(ui, (db.id, "grid_navigation"), None,
            crate::i18n::say("Select cells"), super::super::nsm::ButtonVariant::Secondary, 28.0)
            .tip("Arrow keys move · Shift+arrow selects · Enter or F2 edits · Ctrl+C copies · Ctrl+V pastes");
        grid_focus = navigate.id;
        if navigate.clicked() {
            navigate.request_focus();
            gs.editing_cell = None;
        }
        Frame::new()
            .fill(fill_soft())
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(8, 4))
            .stroke(Stroke::new(1.0_f32, border_subtle()))
            .show(ui, |ui| {
                if ui.add(crate::ui::theme::line_edit(&mut gs.filter)
                    .frame(egui::Frame::NONE).hint_text(crate::i18n::say("Filter rows…")).desired_width(180.0)).changed()
                {
                    gs.cell_anchor = None;
                    gs.editing_cell = None;
                }
            });
        if super::super::nsm::button(
            ui,
            ("grid_pin", db.id),
            None,
            if gs.pin_first { crate::i18n::say("Pinned col 1") } else { crate::i18n::say("Pin col 1") },
            if gs.pin_first {
                super::super::nsm::ButtonVariant::Primary
            } else {
                super::super::nsm::ButtonVariant::Secondary
            },
            28.0,
        )
        .clicked()
        {
            gs.pin_first = !gs.pin_first;
        }
        if !gs.selected_rows.is_empty() {
            let sel_n = gs.selected_rows.len();
            super::super::nsm::status_badge(
                ui,
                notesys_design_system::nsm::ControlStatus::Loading,
                &crate::i18n::fill("{sel_n} selected", &[&sel_n]),
            );
            if props_snapshot.iter().any(|p| p.kind == PropertyType::Checkbox)
                && super::super::nsm::button(
                    ui,
                    ("grid_bulk_chk", db.id),
                    Some(super::super::icons::IconKind::Check),
                    crate::i18n::say("Toggle Done"),
                    super::super::nsm::ButtonVariant::Secondary,
                    28.0,
                )
                .clicked()
            {
                bulk_toggle_bool = true;
            }
            if super::super::nsm::button(
                ui,
                ("grid_bulk_del", db.id),
                Some(super::super::icons::IconKind::Trash),
                crate::i18n::say("Delete selected"),
                super::super::nsm::ButtonVariant::Danger,
                28.0,
            )
            .clicked()
            {
                bulk_delete = true;
            }
            if super::super::nsm::button(
                ui,
                ("grid_bulk_clr", db.id),
                None,
                crate::i18n::say("Clear"),
                super::super::nsm::ButtonVariant::Ghost,
                28.0,
            )
            .clicked()
            {
                gs.selected_rows.clear();
                gs.anchor_row = None;
            }
        }
    });
    ui.add_space(4.0);

    let needle = gs.filter.trim().to_ascii_lowercase();
    let mut rows_view: Vec<usize> = row_indices
        .iter()
        .copied()
        .filter(|&ri| {
            if ri >= db.rows.len() {
                return false;
            }
            if needle.is_empty() {
                return true;
            }
            props_snapshot.iter().any(|p| {
                db.display_cell(all_dbs, ri, p)
                    .to_ascii_lowercase()
                    .contains(&needle)
            })
        })
        .collect();

    if let Some((sort_pid, asc)) = gs.sort_col
        && let Some(sp) = props_snapshot.iter().find(|p| p.id == sort_pid)
    {
        if sp.kind == PropertyType::Number {
            let mut keyed: Vec<(usize, f64)> = rows_view
                .iter()
                .map(|&ri| {
                    let v = db
                        .rows
                        .get(ri)
                        .and_then(|r| r.cells.get(&sp.id))
                        .map(|c| c.number)
                        .unwrap_or(f64::NAN);
                    (ri, v)
                })
                .collect();
            keyed.sort_by(|a, b| {
                let ord = a.1.total_cmp(&b.1);
                if asc { ord } else { ord.reverse() }
            });
            rows_view.clear();
            rows_view.extend(keyed.into_iter().map(|(ri, _)| ri));
        } else {
            let mut keyed: Vec<(usize, String)> = rows_view
                .iter()
                .map(|&ri| (ri, db.display_cell(all_dbs, ri, sp).to_ascii_lowercase()))
                .collect();
            keyed.sort_by(|a, b| {
                let ord = a.1.cmp(&b.1);
                if asc { ord } else { ord.reverse() }
            });
            rows_view.clear();
            rows_view.extend(keyed.into_iter().map(|(ri, _)| ri));
        }
    }

    let num_rows = rows_view.len();
    let num_cols = props_snapshot.len();
    let row_h = 34.0;
    let row_stride = row_h + ui.spacing().item_spacing.y;
    let mut scroll_to_row = None;
    let mut reveal_column = false;
    let mut focus_editor = ui
        .data_mut(|data| data.remove_temp::<bool>(state_id.with("focus_cell_editor")))
        .unwrap_or(false);
    if gs.editing_cell.is_some() && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        gs.editing_cell = None;
        ui.memory_mut(|memory| memory.request_focus(grid_focus));
    }
    if num_rows > 0 && num_cols > 0 {
        gs.cursor = (gs.cursor.0.min(num_rows - 1), gs.cursor.1.min(num_cols - 1));
        gs.cell_anchor = gs
            .cell_anchor
            .map(|(r, c)| (r.min(num_rows - 1), c.min(num_cols - 1)));
        if ui.memory(|memory| memory.has_focus(grid_focus)) {
            use egui::{Event, Key, Modifiers};
            let old = gs.cursor;
            let (extend, editing, copy, paste) = ui.input_mut(|input| {
                let modifiers = if input.modifiers.shift {
                    Modifiers::SHIFT
                } else {
                    Modifiers::NONE
                };
                if input.consume_key(modifiers, Key::ArrowDown) {
                    gs.cursor.0 = (gs.cursor.0 + 1).min(num_rows - 1);
                } else if input.consume_key(modifiers, Key::ArrowUp) {
                    gs.cursor.0 = gs.cursor.0.saturating_sub(1);
                } else if input.consume_key(modifiers, Key::ArrowRight) {
                    gs.cursor.1 = (gs.cursor.1 + 1).min(num_cols - 1);
                } else if input.consume_key(modifiers, Key::ArrowLeft) {
                    gs.cursor.1 = gs.cursor.1.saturating_sub(1);
                }
                let editing = input.consume_key(Modifiers::NONE, Key::F2)
                    || input.consume_key(Modifiers::NONE, Key::Enter);
                let mut copy = input.consume_key(Modifiers::COMMAND, Key::C);
                let mut paste = None;
                input.events.retain(|event| match event {
                    Event::Copy => {
                        copy = true;
                        false
                    }
                    Event::Paste(text) => {
                        paste = Some(text.clone());
                        false
                    }
                    _ => true,
                });
                (input.modifiers.shift, editing, copy, paste)
            });
            if gs.cursor != old {
                if extend {
                    gs.cell_anchor.get_or_insert(old);
                } else {
                    gs.cell_anchor = None;
                }
                gs.editing_cell = None;
                reveal_column = true;
                if !gs.visible_rows.contains(&gs.cursor.0) {
                    scroll_to_row = Some(gs.cursor.0.saturating_sub(3) as f32 * row_stride);
                }
            }
            if editing {
                gs.editing_cell = Some((
                    db.rows[rows_view[gs.cursor.0]].id,
                    props_snapshot[gs.cursor.1].id,
                ));
                focus_editor = true;
            }
            let range = CellRange::between(gs.cell_anchor.unwrap_or(gs.cursor), gs.cursor);
            if copy {
                match database_clipboard::copy(db, all_dbs, &rows_view, &props_snapshot, &range) {
                    Ok(text) => {
                        ui.ctx().copy_text(text);
                        gs.clipboard_feedback = Some(crate::i18n::say("Copied cells").to_owned());
                    }
                    Err(error) => gs.clipboard_feedback = Some(error),
                }
            }
            if let Some(text) = paste {
                let start = (*range.rows.start(), *range.columns.start());
                match database_clipboard::paste(db, &rows_view, &props_snapshot, start, &text) {
                    Ok(result) => {
                        changed |= result.written > 0;
                        gs.clipboard_feedback = Some(crate::i18n::fill(
                            "Pasted {} · skipped {}",
                            &[&result.written, &result.skipped],
                        ));
                    }
                    Err(error) => gs.clipboard_feedback = Some(error),
                }
            }
        }
    }
    if let Some(message) = &gs.clipboard_feedback {
        ui.label(RichText::new(message).size(11.0).color(text_muted()));
    }
    let active_range = gs
        .cell_anchor
        .map(|anchor| CellRange::between(anchor, gs.cursor));

    let col_width = |widths: &BTreeMap<Uuid, f32>, pid: Uuid| -> f32 {
        widths
            .get(&pid)
            .copied()
            .unwrap_or(148.0)
            .clamp(80.0, 420.0)
    };

    let mut action_row = None;
    let mut delete_row: Option<usize> = None;

    // Leave room for the vertical scrollbar in both the body and its fixed header.
    let viewport = (ui.available_width() - 12.0).max(1.0);
    let mut columns = GridColumns::new(
        props_snapshot
            .iter()
            .map(|p| col_width(&gs.col_widths, p.id))
            .collect(),
        viewport,
        gs.pin_first,
        gs.horizontal_offset,
    );
    let max_offset = columns.max_offset();
    if reveal_column && !(columns.pin_first && gs.cursor.1 == 0) {
        let left = columns.starts[gs.cursor.1];
        let right = left + columns.widths[gs.cursor.1];
        let minimum = right - columns.viewport;
        let maximum = left - columns.frozen_end;
        columns.offset = columns
            .offset
            .max(minimum)
            .min(maximum)
            .clamp(0.0, max_offset.max(0.0));
    }
    if max_offset > 0.0 {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(crate::i18n::say("Horizontal scroll"))
                    .size(11.0)
                    .color(text_muted()),
            );
            let slider_width = ui.available_width().clamp(72.0, 236.0);
            ui.add(
                super::super::nsm::slider(&mut columns.offset, 0.0..=max_offset)
                    .width(slider_width)
                    .show_value(false),
            )
            .tip("Scroll table columns");
        });
    }
    gs.horizontal_offset = columns.offset;

    let (header, _) = ui.allocate_exact_size(Vec2::new(viewport, 28.0), egui::Sense::hover());
    let selection_rect = |row: egui::Rect| {
        egui::Rect::from_min_size(row.min, Vec2::new(GRID_SELECTION_WIDTH, row.height()))
    };
    let selection_layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut selection = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("grid_select_all")
            .max_rect(selection_rect(header))
            .layout(selection_layout),
    );
    let mut all_visible_selected =
        !rows_view.is_empty() && rows_view.iter().all(|ri| gs.selected_rows.contains(ri));
    if selection
        .checkbox(&mut all_visible_selected, "")
        .tip("Select all visible rows")
        .changed()
    {
        if all_visible_selected {
            gs.selected_rows.extend(rows_view.iter().copied());
        } else {
            gs.selected_rows.retain(|ri| !rows_view.contains(ri));
        }
    }
    for (ci, p) in props_snapshot.iter().enumerate() {
        let width = columns.widths[ci];
        columns.cell(ui, header, ci, ("header", p.id), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let sort_glyph = match gs.sort_col {
                Some((id, true)) if id == p.id => " ↑",
                Some((id, false)) if id == p.id => " ↓",
                _ => "",
            };
            let pin_tag = if ci == 0 && gs.pin_first {
                " [Pin]"
            } else {
                ""
            };
            let label = format!("{}{pin_tag}{sort_glyph}", p.name);
            if ui
                .add_sized(
                    Vec2::new(width, 26.0),
                    egui::Button::new(RichText::new(label).size(12.0).color(text_primary()))
                        .fill(fill_soft())
                        .corner_radius(CornerRadius::same(4)),
                )
                .tip(crate::i18n::fill(
                    "Sort by {} ({})",
                    &[&p.name, &crate::i18n::say(p.kind.label())],
                ))
                .clicked()
            {
                gs.cell_anchor = None;
                gs.editing_cell = None;
                gs.sort_col = match gs.sort_col {
                    Some((id, true)) if id == p.id => Some((p.id, false)),
                    Some((id, false)) if id == p.id => None,
                    _ => Some((p.id, true)),
                };
            }
            let (seam, drag) =
                ui.allocate_exact_size(Vec2::new(6.0, 26.0), egui::Sense::click_and_drag());
            drag.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Slider,
                    ui.is_enabled(),
                    crate::i18n::fill("Resize {} column", &[&p.name]),
                )
            });
            if drag.clicked() {
                drag.request_focus();
            }
            let width_id = drag.id.with("starting_column_width");
            if drag.drag_started() {
                let original = col_width(&gs.col_widths, p.id);
                ui.data_mut(|data| data.insert_temp(width_id, original));
            }
            if drag.hovered() || drag.dragged() || drag.has_focus() {
                if drag.hovered() || drag.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                ui.painter().vline(
                    seam.center().x,
                    seam.y_range(),
                    Stroke::new(2.0_f32, accent_color()),
                );
            }
            if drag.dragged() {
                let original = ui
                    .data(|data| data.get_temp::<f32>(width_id))
                    .unwrap_or(width);
                gs.col_widths
                    .insert(p.id, (original + drag.drag_delta().x).clamp(80.0, 420.0));
            }
            if drag.has_focus() {
                use egui::{Key, Modifiers};
                let change = ui.input_mut(|input| {
                    if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                        -8.0
                    } else if input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                        8.0
                    } else {
                        0.0
                    }
                });
                if change != 0.0 {
                    gs.col_widths.insert(
                        p.id,
                        (col_width(&gs.col_widths, p.id) + change).clamp(80.0, 420.0),
                    );
                }
            }
        });
    }
    columns.cell(ui, header, num_cols, "header_actions", |ui| {
        ui.label(
            RichText::new(crate::i18n::say("Actions"))
                .size(11.5)
                .color(text_muted()),
        );
    });
    super::super::nsm::divider(ui, None);

    let shift_held = ui.input(|i| i.modifiers.shift);
    let mut scrolling = egui::ScrollArea::vertical()
        .id_salt(("board_grid_scroll", db.id))
        .max_height(380.0);
    if let Some(offset) = scroll_to_row {
        scrolling = scrolling.vertical_scroll_offset(offset);
    }
    let body = scrolling.show_rows(ui, row_h, rows_view.len(), |ui, row_range| {
        gs.visible_rows = row_range.clone();
        for vis_idx in row_range {
            let ri = rows_view[vis_idx];
            let row_id = db.rows[ri].id;
            let (row, _) = ui.allocate_exact_size(Vec2::new(viewport, row_h), egui::Sense::hover());
            let is_row_selected = gs.selected_rows.contains(&ri);
            let row_bg = if is_row_selected {
                accent_color().gamma_multiply(0.10)
            } else if vis_idx % 2 == 1 {
                fill_soft().gamma_multiply(0.55)
            } else {
                egui::Color32::TRANSPARENT
            };
            ui.painter().rect_filled(row, 4.0, row_bg);

            let mut selection = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(("select_row", row_id))
                    .max_rect(selection_rect(row))
                    .layout(selection_layout),
            );
            let mut checked = is_row_selected;
            if selection
                .checkbox(&mut checked, "")
                .tip("Select row")
                .changed()
            {
                if shift_held && let Some(anchor) = gs.anchor_row {
                    let lo = anchor.min(vis_idx);
                    let hi = anchor.max(vis_idx).min(rows_view.len() - 1);
                    for &idx in rows_view.get(lo..=hi).unwrap_or_default() {
                        gs.selected_rows.insert(idx);
                    }
                } else if checked {
                    gs.selected_rows.insert(ri);
                    gs.anchor_row = Some(vis_idx);
                } else {
                    gs.selected_rows.remove(&ri);
                }
            }

            for (pi, property) in props_snapshot.iter().enumerate() {
                columns.cell(ui, row, pi, (row_id, property.id), |ui| {
                    let focused = gs.cursor == (vis_idx, pi);
                    let selected = active_range
                        .as_ref()
                        .is_some_and(|range| range.contains(vis_idx, pi));
                    let editable =
                        !matches!(property.kind, PropertyType::Formula | PropertyType::Rollup);
                    let editing = editable && gs.editing_cell == Some((row_id, property.id));
                    let width = columns.widths[pi];
                    let fill = if selected {
                        accent_color().gamma_multiply(0.15)
                    } else if pi == 0 && gs.pin_first {
                        sidebar_active()
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    if editing {
                        ui.set_width(width);
                        if let Some(row_mut) = db.rows.get_mut(ri) {
                            changed |= edit_cell_widget(
                                ui,
                                &props_snapshot,
                                all_dbs,
                                row_mut,
                                pi,
                                focus_editor,
                            );
                            focus_editor = false;
                        }
                    } else {
                        let display = db.display_cell(all_dbs, ri, property);
                        let response = ui
                            .add_sized(
                                [width, 28.0],
                                egui::Button::new(RichText::new(&display).color(text_primary()))
                                    .fill(fill)
                                    .stroke(if focused {
                                        Stroke::new(1.0_f32, accent_color())
                                    } else {
                                        Stroke::NONE
                                    })
                                    .truncate(),
                            )
                            .tip(if display.is_empty() {
                                &property.name
                            } else {
                                &display
                            });
                        if response.clicked() {
                            if shift_held {
                                gs.cell_anchor.get_or_insert(gs.cursor);
                            } else {
                                gs.cell_anchor = None;
                            }
                            gs.cursor = (vis_idx, pi);
                            gs.editing_cell = None;
                            ui.memory_mut(|memory| memory.request_focus(grid_focus));
                        }
                        if editable && response.double_clicked() {
                            gs.editing_cell = Some((row_id, property.id));
                            ui.data_mut(|data| {
                                data.insert_temp(state_id.with("focus_cell_editor"), true)
                            });
                        } else if !editable {
                            super::super::widgets::clean_context_menu(
                                &response,
                                ("db_cell_ctx", row_id, property.id),
                                |ui| {
                                    if property.kind == PropertyType::Formula {
                                        render_formula(ui, db, ri, property);
                                    } else {
                                        ui.label(&display);
                                    }
                                },
                            );
                        }
                    }
                });
            }

            columns.cell(ui, row, num_cols, ("row_actions", row_id), |ui| {
                open_row(ui, db, ri, crate::i18n::say("Open"));
                if let Some(button) = &db.row_button
                    && super::super::nsm::button(
                        ui,
                        ("db_row_btn", row_id),
                        None,
                        &button.label,
                        super::super::nsm::ButtonVariant::Secondary,
                        24.0,
                    )
                    .clicked()
                {
                    action_row = Some(ri);
                }
                if super::super::nsm::button(
                    ui,
                    ("db_del_row", row_id),
                    Some(super::super::icons::IconKind::Trash),
                    "",
                    super::super::nsm::ButtonVariant::Ghost,
                    24.0,
                )
                .tip("Delete row")
                .clicked()
                {
                    delete_row = Some(ri);
                }
            });
        }
    });
    if max_offset > 0.0 && ui.rect_contains_pointer(body.inner_rect) {
        let horizontal_delta =
            ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta.x));
        if horizontal_delta != 0.0 {
            gs.horizontal_offset =
                (columns.offset - horizontal_delta).clamp(0.0, max_offset.max(0.0));
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
        }
    }

    // Per-column Calculate summary footer row (aligned to column widths)
    super::super::nsm::divider(ui, None);
    let agg_store_id = ui.scope_id().with(("db_table_agg", db.id));
    let mut aggs = ui
        .data(|d| d.get_temp::<BTreeMap<Uuid, u8>>(agg_store_id))
        .unwrap_or_default();
    let mut aggs_changed = false;
    let (footer, _) = ui.allocate_exact_size(Vec2::new(viewport, 24.0), egui::Sense::hover());
    for (ci, p) in props_snapshot.iter().enumerate() {
        columns.cell(ui, footer, ci, ("totals", p.id), |ui| {
            let mode = *aggs.get(&p.id).unwrap_or(&0);
            let label = match mode {
                1 => crate::i18n::fill("Count {}", &[&rows_view.len()]),
                2..=5 => {
                    let mut nums = Vec::with_capacity(rows_view.len());
                    for &ri in &rows_view {
                        if let Some(row) = db.rows.get(ri) {
                            if p.kind == PropertyType::Number {
                                if let Some(c) = row.cells.get(&p.id)
                                    && c.number.is_finite()
                                {
                                    nums.push(c.number);
                                }
                            } else if let Ok(v) = db
                                .display_cell(all_dbs, ri, p)
                                .replace(',', "")
                                .parse::<f64>()
                                && v.is_finite()
                            {
                                nums.push(v);
                            }
                        }
                    }
                    if nums.is_empty() {
                        crate::i18n::say("No nums").to_owned()
                    } else {
                        match mode {
                            2 => crate::i18n::fill(
                                "Sum {}",
                                &[&format_args!("{:.2}", nums.iter().sum::<f64>())],
                            ),
                            3 => crate::i18n::fill(
                                "Avg {}",
                                &[&format_args!(
                                    "{:.2}",
                                    nums.iter().sum::<f64>() / nums.len() as f64
                                )],
                            ),
                            4 => crate::i18n::fill(
                                "Min {}",
                                &[&format_args!(
                                    "{:.2}",
                                    nums.iter().copied().fold(f64::INFINITY, f64::min)
                                )],
                            ),
                            _ => crate::i18n::fill(
                                "Max {}",
                                &[&format_args!(
                                    "{:.2}",
                                    nums.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                                )],
                            ),
                        }
                    }
                }
                6 => {
                    let total = rows_view.len().max(1);
                    let checked = rows_view
                        .iter()
                        .filter(|&&ri| {
                            db.rows
                                .get(ri)
                                .and_then(|r| r.cells.get(&p.id))
                                .is_some_and(|c| c.checked)
                        })
                        .count();
                    format!("{:.0}%", (checked as f64 / total as f64) * 100.0)
                }
                _ => crate::i18n::say("Calculate").to_owned(),
            };
            ui.menu_button(
                RichText::new(label)
                    .size(11.0)
                    .family(mono_family())
                    .color(if mode == 0 {
                        text_muted()
                    } else {
                        accent_color()
                    }),
                |ui| {
                    for (m, lbl) in [
                        (0u8, "None"),
                        (1, "Count"),
                        (2, crate::i18n::say("Sum")),
                        (3, crate::i18n::say("Average")),
                        (4, "Min"),
                        (5, "Max"),
                        (6, "% Checked"),
                    ] {
                        if ui.selectable_label(mode == m, lbl).clicked() {
                            aggs.insert(p.id, m);
                            aggs_changed = true;
                            ui.close();
                        }
                    }
                },
            );
        });
    }
    if aggs_changed {
        ui.data_mut(|d| d.insert_temp(agg_store_id, aggs));
    }

    if bulk_toggle_bool
        && let Some(bool_prop) = props_snapshot
            .iter()
            .find(|p| p.kind == PropertyType::Checkbox)
    {
        for &ri in &gs.selected_rows {
            if let Some(row) = db.rows.get_mut(ri) {
                let entry = row.cells.entry(bool_prop.id).or_default();
                entry.checked = !entry.checked;
                changed = true;
            }
        }
    }
    if bulk_delete {
        let mut to_del: Vec<usize> = gs
            .selected_rows
            .iter()
            .copied()
            .filter(|&ri| ri < db.rows.len())
            .collect();
        to_del.sort_unstable_by(|a, b| b.cmp(a));
        for ri in to_del {
            let id = db.rows.remove(ri).id;
            for row in &mut db.rows {
                if row.parent == Some(id) {
                    row.parent = None;
                }
                row.dependencies.retain(|d| *d != id);
            }
            changed = true;
        }
        gs.selected_rows.clear();
        gs.anchor_row = None;
    }
    ui.data_mut(|d| d.insert_temp(state_id, gs.clone()));
    if let Some(row) = action_row
        && let Some(button) = &db.row_button
    {
        match button.action {
            RowButtonAction::ToggleCheckbox(id) => {
                if db
                    .properties
                    .iter()
                    .any(|property| property.id == id && property.kind == PropertyType::Checkbox)
                    && let Some(r) = db.rows.get_mut(row)
                {
                    let checked = &mut r.cells.entry(id).or_default().checked;
                    *checked = !*checked;
                    changed = true;
                }
            }
            RowButtonAction::AddFromTemplate(id) => {
                if let Some(template) = db.row_templates.iter().find(|template| template.id == id) {
                    let mut new = template.clone();
                    new.id = Uuid::new_v4();
                    db.rows.push(new);
                    changed = true;
                }
            }
        }
    }
    if let Some(ri) = delete_row
        && ri < db.rows.len()
    {
        let id = db.rows.remove(ri).id;
        for row in &mut db.rows {
            if row.parent == Some(id) {
                row.parent = None;
            }
            row.dependencies.retain(|dependency| *dependency != id);
        }
        gs.selected_rows.clear();
        gs.anchor_row = None;
        gs.cursor = (0, 0);
        gs.cell_anchor = None;
        gs.visible_rows = 0..0;
        ui.data_mut(|d| d.insert_temp(state_id, gs));
        changed = true;
    }
    changed
}
