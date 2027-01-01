//! Canvas submodule (split from the former canvas_view.rs).

use super::*;

/// Inline editors for active TextBox and StickyNote (including Comments thread!).
pub(super) fn show_active_textbox_and_sticky_editors(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    tab_idx: usize,
    page_rects: &[(usize, Rect)],
    px_per_mm: f32,
) {
    let Some(doc_ref) = app.open_docs.get(tab_idx) else {
        return;
    };
    let active_tb = doc_ref.active_text_box_id;
    let active_sn = doc_ref.active_sticky_id;
    let p_idx = doc_ref.active_page;
    let Some((_, page_rect)) = page_rects.iter().find(|(i, _)| *i == p_idx).copied() else {
        return;
    };

    if let Some(tb_id) = active_tb {
        match show_textbox_editor(ctx, app, tab_idx, p_idx, page_rect, px_per_mm, tb_id) {
            textbox::TextBoxClose::None => {}
            textbox::TextBoxClose::DeselectAll => {
                if let Some(doc) = app.open_docs.get_mut(tab_idx) {
                    doc.active_text_box_id = None;
                    doc.lasso = Default::default();
                    doc.dirty = true;
                }
            }
            textbox::TextBoxClose::KeepSelected => {
                if let Some(doc) = app.open_docs.get_mut(tab_idx) {
                    doc.active_text_box_id = None;
                    doc.dirty = true;
                    if let Some(tb) = doc.notebook.pages.get(p_idx).and_then(|pg| {
                        pg.text_boxes
                            .iter()
                            .find(|t| t.id == tb_id && !t.text.trim().is_empty())
                    }) {
                        let (mn, mx) = crate::model::boxes::BoxGeo::from_xywh(
                            tb.x,
                            tb.y,
                            tb.width,
                            tb.height,
                            tb.rotation_deg,
                        )
                        .aabb();
                        doc.lasso = Default::default();
                        doc.lasso.page_index = p_idx;
                        doc.lasso.text_ids = vec![tb_id];
                        doc.lasso.bounds = Some(crate::model::ink::Aabb {
                            min_x: mn.0,
                            min_y: mn.1,
                            max_x: mx.0,
                            max_y: mx.1,
                        });
                    }
                }
            }
        }
    }

    if let Some(sn_id) = active_sn {
        let mut close = false;
        let mut delete = false;
        let mut add_comment: Option<String> = None;

        if let Some(sn) = app.open_docs[tab_idx].notebook.pages[p_idx]
            .sticky_notes
            .iter_mut()
            .find(|s| s.id == sn_id)
        {
            let rect_scr = Rect::from_min_size(
                Pos2::new(
                    page_rect.left() + sn.x * px_per_mm,
                    page_rect.top() + sn.y * px_per_mm,
                ),
                Vec2::new(
                    (sn.width * px_per_mm).max(96.0),
                    (sn.height * px_per_mm).max(76.0),
                ),
            );

            // Compact action pill above the sticky note so the note itself matches its exact page size.
            egui::Area::new(egui::Id::unique(("sn_toolbar", sn_id)))
                .pivot(egui::Align2::LEFT_BOTTOM)
                .fixed_pos(Pos2::new(rect_scr.left(), (rect_scr.top() - 6.0).max(36.0)))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    crate::ui::surfaces::frame(
                        ui,
                        12,
                        crate::ui::surfaces::Elevation::Pill,
                        Margin::symmetric(8, 4),
                        |ui| {
                            let ink_mode_id = egui::Id::unique(("sn_ink_mode", sn_id));
                            let mut sn_ink_mode = ctx
                                .data(|d| d.get_temp::<bool>(ink_mode_id))
                                .unwrap_or(false);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if crate::ui::icons::dark_icon_button(
                                    ui,
                                    crate::ui::icons::IconKind::Pen,
                                    sn_ink_mode,
                                    crate::i18n::say("Handwrite inside sticky note"),
                                    24.0,
                                )
                                .clicked()
                                {
                                    sn_ink_mode = !sn_ink_mode;
                                    ctx.data_mut(|d| d.insert_temp(ink_mode_id, sn_ink_mode));
                                }
                                if !sn.strokes.is_empty()
                                    && crate::ui::icons::dark_icon_button(
                                        ui,
                                        crate::ui::icons::IconKind::Eraser,
                                        false,
                                        crate::i18n::say("Clear sticky ink"),
                                        24.0,
                                    )
                                    .clicked()
                                {
                                    sn.strokes.clear();
                                }
                                if crate::ui::icons::dark_icon_button(
                                    ui,
                                    crate::ui::icons::IconKind::Check,
                                    false,
                                    crate::i18n::say("Done"),
                                    24.0,
                                )
                                .clicked()
                                {
                                    close = true;
                                }
                                if crate::ui::icons::dark_icon_button(
                                    ui,
                                    crate::ui::icons::IconKind::Trash,
                                    false,
                                    crate::i18n::say("Delete sticky note"),
                                    24.0,
                                )
                                .clicked()
                                {
                                    delete = true;
                                }
                            });
                        },
                    );
                });

            egui::Area::new(egui::Id::unique(("sn_editor", sn_id)))
                .fixed_pos(rect_scr.min)
                .constrain(false)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(sn.color.to_egui())
                        .stroke(EguiStroke::new(1.5_f32, accent_color()))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            let inner_w = (rect_scr.width() - 16.0).max(80.0);
                            let inner_h = (rect_scr.height() - 16.0).max(60.0);
                            ui.set_min_size(Vec2::new(inner_w, inner_h));
                            ui.set_max_size(Vec2::new(inner_w, inner_h));
                            let bg = sn.color.to_egui();
                            let luma = 0.2126 * bg.r() as f32
                                + 0.7152 * bg.g() as f32
                                + 0.0722 * bg.b() as f32;
                            let ink_col = if luma < 128.0 {
                                Color32::WHITE
                            } else {
                                Color32::BLACK
                            };
                            ui.visuals_mut().override_text_color = Some(ink_col);
                            ui.visuals_mut().extreme_bg_color = Color32::TRANSPARENT;
                            ui.visuals_mut().widgets.inactive.bg_fill = Color32::TRANSPARENT;
                            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                            let sn_font_px = (10.5 * 0.3527 * px_per_mm).clamp(6.0, 48.0);
                            ui.add_sized(
                                Vec2::new(inner_w, (sn_font_px * 1.4).max(20.0)),
                                crate::ui::theme::line_edit(&mut sn.title)
                                    .hint_text(crate::i18n::say("Title (optional)..."))
                                    .font(egui::FontId::new(sn_font_px, semibold_family()))
                                    .frame(egui::Frame::NONE)
                                    .desired_width(inner_w),
                            );
                            ui.separator();
                            let edit_h = if sn.comments.is_empty() {
                                (inner_h - 52.0).max(28.0)
                            } else {
                                (inner_h * 0.48).max(28.0)
                            };
                            let sn_ink_on = ctx
                                .data(|d| {
                                    d.get_temp::<bool>(egui::Id::unique(("sn_ink_mode", sn_id)))
                                })
                                .unwrap_or(false);
                            if sn_ink_on {
                                let (pad_r, pad_resp) = ui
                                    .allocate_exact_size(Vec2::new(inner_w, edit_h), Sense::drag());
                                let p = ui.painter_at(pad_r);
                                for s in &sn.strokes {
                                    if s.samples.len() >= 2 {
                                        let pts: Vec<Pos2> = s
                                            .samples
                                            .iter()
                                            .map(|pt| {
                                                Pos2::new(
                                                    rect_scr.left() + pt.x * px_per_mm,
                                                    rect_scr.top() + pt.y * px_per_mm,
                                                )
                                            })
                                            .collect();
                                        p.add(egui::Shape::line(
                                            pts,
                                            EguiStroke::new(
                                                (s.base_width_mm * px_per_mm).max(1.2),
                                                s.color.to_egui(),
                                            ),
                                        ));
                                    }
                                }
                                if pad_resp.drag_started() {
                                    sn.strokes.push(crate::model::ink::Stroke {
                                        id: Uuid::new_v4(),
                                        tool: PenTool::BallpointPen,
                                        color: RgbaColor::rgb(28, 30, 38),
                                        base_width_mm: 0.45,
                                        ..Default::default()
                                    });
                                }
                                if pad_resp.dragged()
                                    && let Some(pos) = pad_resp.interact_pointer_pos()
                                    && let Some(cur) = sn.strokes.last_mut()
                                {
                                    let mx = (pos.x - rect_scr.left()) / px_per_mm.max(0.1);
                                    let my = (pos.y - rect_scr.top()) / px_per_mm.max(0.1);
                                    let samples_mut = std::sync::Arc::make_mut(&mut cur.samples);
                                    samples_mut.push(StrokeSample {
                                        x: mx,
                                        y: my,
                                        pressure: 0.65,
                                        tilt_x: 0.0,
                                        tilt_y: 0.0,
                                        timestamp_ms: samples_mut.len() as u64 * 4,
                                        twist: 0.0,
                                    });
                                }
                            } else {
                                egui::ScrollArea::vertical()
                                    .max_height(edit_h)
                                    .show(ui, |ui| {
                                        ui.add_sized(
                                            Vec2::new(inner_w, edit_h),
                                            egui::TextEdit::multiline(&mut sn.text)
                                                .hint_text(crate::i18n::say("Type a note..."))
                                                .font(egui::FontId::proportional(sn_font_px))
                                                .frame(egui::Frame::NONE)
                                                .desired_width(inner_w),
                                        );
                                    });
                            }
                            let detected = crate::engine::data_detect::detect_data_spans(&sn.text);
                            if !detected.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    for span in detected.iter().take(4) {
                                        let lbl = format!(
                                            "{}: {}",
                                            crate::i18n::say(span.kind.label()),
                                            span.text
                                        );
                                        if ui.small_button(lbl).clicked() {
                                            if span.kind
                                                == crate::engine::data_detect::DetectedKind::Url
                                            {
                                                crate::ui::cloud_page::open_note_link(
                                                    ui.ctx(),
                                                    &span.text,
                                                );
                                            } else {
                                                ui.ctx().copy_text(span.text.clone());
                                            }
                                        }
                                    }
                                });
                            }
                            if !sn.comments.is_empty() {
                                ui.separator();
                                for c in &sn.comments {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} ({}): {}",
                                            c.author,
                                            crate::i18n::when::shown(&c.timestamp),
                                            c.body
                                        ))
                                        .size(10.5)
                                        .color(Color32::from_rgb(50, 50, 60)),
                                    );
                                }
                            }
                            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                                ui.horizontal(|ui| {
                                    let cw = (inner_w - 30.0).max(40.0);
                                    ui.add(
                                        crate::ui::theme::line_edit(&mut app.comment_draft)
                                            .hint_text(crate::i18n::say("Reply..."))
                                            .desired_width(cw),
                                    );
                                    if crate::ui::icons::dark_icon_button(
                                        ui,
                                        crate::ui::icons::IconKind::Plus,
                                        false,
                                        crate::i18n::say("Add"),
                                        24.0,
                                    )
                                    .clicked()
                                        && !app.comment_draft.trim().is_empty()
                                    {
                                        add_comment = Some(app.comment_draft.trim().to_string());
                                        app.comment_draft.clear();
                                    }
                                });
                            });
                        });
                });

            // Bottom-right corner drag grip so sticky note size can be dragged live even while editing.
            let grip_pos = rect_scr.right_bottom() - Vec2::splat(7.0);
            egui::Area::new(egui::Id::unique(("sn_resize_grip", sn_id)))
                .fixed_pos(grip_pos)
                .constrain(false)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    let (g_rect, g_resp) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::drag());
                    if g_resp.hovered() || g_resp.dragged() {
                        ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                    }
                    ui.painter()
                        .circle_filled(g_rect.center(), 4.5, Color32::WHITE);
                    ui.painter().circle_stroke(
                        g_rect.center(),
                        4.5,
                        EguiStroke::new(1.5_f32, accent_color()),
                    );
                    if g_resp.dragged() {
                        let d = g_resp.drag_delta() / px_per_mm;
                        sn.width = (sn.width + d.x).max(24.0);
                        sn.height = (sn.height + d.y).max(20.0);
                    }
                });

            if let Some(body) = add_comment {
                sn.comments.push(CommentEntry {
                    id: Uuid::new_v4(),
                    author: crate::i18n::say("You").into(),
                    body,
                    timestamp: chrono::Local::now().format("%H:%M").to_string(),
                });
            }
        }
        if delete {
            app.open_docs[tab_idx].notebook.pages[p_idx]
                .sticky_notes
                .retain(|s| s.id != sn_id);
            app.open_docs[tab_idx].active_sticky_id = None;
            app.open_docs[tab_idx].dirty = true;
        } else if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.open_docs[tab_idx].active_sticky_id = None;
            app.open_docs[tab_idx].dirty = true;
        }
    }
}

/// Floating Lasso Action Menu: Recolor, Scale/Rotate, Duplicate, Cut/Copy/Paste, PNG Screenshot, Save as Element, Delete.
pub(super) fn show_lasso_floating_menu(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    tab_idx: usize,
    page_rects: &[(usize, Rect)],
    px_per_mm: f32,
) {
    let Some(doc) = app.open_docs.get(tab_idx) else {
        return;
    };
    let single_image = doc.lasso.image_ids.len() == 1
        && doc.lasso.stroke_ids.is_empty()
        && doc.lasso.shape_ids.is_empty()
        && doc.lasso.text_ids.is_empty()
        && doc.lasso.sticky_ids.is_empty();
    if doc.lasso.is_empty() || single_image {
        return;
    }
    let Some(bounds) = doc.lasso.bounds else {
        return;
    };
    let p_idx = doc.lasso.page_index;
    let Some((_, page_rect)) = page_rects.iter().find(|(i, _)| *i == p_idx).copied() else {
        return;
    };

    let screen = ctx.content_rect();
    // Above the selection with room for its handles, or below it when there is no room above.
    const GAP: f32 = 18.0;
    let tall = ctx
        .memory(|m| m.area_rect(egui::Id::unique("lasso_floating_menu")))
        .map_or(56.0, |r| r.height());
    let above = page_rect.top() + bounds.min_y * px_per_mm - GAP - tall;
    let below = page_rect.top() + bounds.max_y * px_per_mm + GAP;
    let bars = screen.top() + 116.0;
    let menu_pos = Pos2::new(
        (page_rect.left() + bounds.min_x * px_per_mm).clamp(
            screen.left() + 12.0,
            (screen.right() - 260.0).max(screen.left() + 12.0),
        ),
        if above >= bars { above } else { below }
            .clamp(bars, (screen.bottom() - tall - 8.0).max(bars)),
    );

    let mut action: Option<&'static str> = None;

    let has_strokes = !app.open_docs[tab_idx].lasso.stroke_ids.is_empty();
    let has_text = !app.open_docs[tab_idx].lasso.text_ids.is_empty();
    let has_clip = !app.clipboard.strokes.is_empty()
        || !app.clipboard.shapes.is_empty()
        || !app.clipboard.text_boxes.is_empty();
    let area = egui::Area::new(egui::Id::unique("lasso_floating_menu"))
        .fixed_pos(menu_pos)
        .constrain_to(screen.shrink(8.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            crate::ui::surfaces::frame(
                ui,
                24,
                crate::ui::surfaces::Elevation::Pill,
                Margin::same(8),
                |ui| {
                    use crate::ui::icons::{IconKind as I, dark_icon_button as btn};
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let sz = crate::ui::grid::CONTROL;
                        let b =
                            |ui: &mut Ui,
                             icon: I,
                             tip: &str,
                             key: &'static str,
                             action: &mut Option<&'static str>| {
                                if btn(ui, icon, false, tip, sz).clicked() {
                                    *action = Some(key);
                                }
                            };
                        b(
                            ui,
                            I::Palette,
                            crate::i18n::say("Recolor with the pen color"),
                            "recolor",
                            &mut action,
                        );
                        if !app.open_docs[tab_idx].lasso.stroke_ids.is_empty() {
                            if ui
                                .small_button("−W")
                                .tip(
                                    "Thinner vector stroke width (preserves pressure samples)",
                                )
                                .clicked()
                            {
                                action = Some("thin_stroke");
                            }
                            if ui
                                .small_button("+W")
                                .tip(
                                    "Thicker vector stroke width (preserves pressure samples)",
                                )
                                .clicked()
                            {
                                action = Some("thick_stroke");
                            }
                        }
                        b(ui, I::ScaleUp, crate::i18n::say("Scale up 15%"), "scale_up", &mut action);
                        b(
                            ui,
                            I::ScaleDown,
                            crate::i18n::say("Scale down 15%"),
                            "scale_down",
                            &mut action,
                        );
                        b(ui, I::Rotate, crate::i18n::say("Rotate 15\u{b0}"), "rotate", &mut action);
                        b(ui, I::Mirror, crate::i18n::say("Mirror horizontally"), "mirror_h", &mut action);
                        b(ui, I::Swap, crate::i18n::say("Mirror vertically"), "mirror_v", &mut action);
                        b(ui, I::ReadOnly, crate::i18n::say("Lock / Unlock objects"), "toggle_lock", &mut action);
                        if has_strokes {
                            b(ui, I::AlignLeft, crate::i18n::say("Reflow & straighten handwriting"), "reflow_ink", &mut action);
                        }
                        if has_text {
                            b(ui, I::FrontLayer, crate::i18n::say("Bring to front"), "front", &mut action);
                            b(ui, I::BackLayer, crate::i18n::say("Send to back"), "back", &mut action);
                        }
                        ui.separator();
                        b(ui, I::Duplicate, crate::i18n::say("Duplicate"), "duplicate", &mut action);
                        b(ui, I::Copy, crate::i18n::say("Copy"), "copy", &mut action);
                        b(ui, I::Link, crate::i18n::say("Copy a link to this spot"), "link", &mut action);
                        b(ui, I::Cut, crate::i18n::say("Cut"), "cut", &mut action);
                        if has_clip {
                            b(ui, I::Paste, crate::i18n::say("Paste"), "paste", &mut action);
                        }
                        ui.separator();
                        b(
                            ui,
                            I::Translate,
                            crate::i18n::say("Translate selection"),
                            "translate",
                            &mut action,
                        );
                        b(ui, I::Image, crate::i18n::say("Capture as PNG"), "png", &mut action);
                        b(ui, I::Elements, crate::i18n::say("Save as element"), "element", &mut action);
                        if has_strokes {
                            let cvt_id = ui.make_persistent_id("lasso_convert_menu");
                            let cvt_btn = crate::ui::nsm::button(
                                ui,
                                "lasso_convert_btn",
                                Some(I::Sparkles),
                                crate::i18n::say("Convert ▾"),
                                crate::ui::nsm::ButtonVariant::Primary,
                                26.0,
                            )
                            .tip("Convert handwritten selection to typed Text or color-matched LaTeX Math");
                            let mut cvt_open = ui
                                .ctx()
                                .data(|d| d.get_temp::<bool>(cvt_id))
                                .unwrap_or(false);
                            let cvt_clicked = cvt_btn.clicked();
                            if cvt_clicked {
                                cvt_open = !cvt_open;
                                ui.ctx().data_mut(|d| d.insert_temp(cvt_id, cvt_open));
                            }
                            if cvt_open {
                                let mut picked = false;
                                let pop = egui::Area::new(cvt_id.with("popover"))
                                    .order(egui::Order::Foreground)
                                    .fixed_pos(cvt_btn.rect.left_bottom() + Vec2::new(0.0, 6.0))
                                    .constrain_to(ui.ctx().content_rect().shrink(8.0))
                                    .show(ui.ctx(), |ui| {
                                        crate::ui::surfaces::frame(
                                            ui,
                                            14,
                                            crate::ui::surfaces::Elevation::Popover,
                                            Margin::same(4),
                                            |ui| {
                                                crate::ui::widgets::fit_menu(ui);
                                                if crate::ui::widgets::cmd_row_shortcut(
                                                    ui,
                                                    I::TextBox,
                                                    "Convert to Text",
                                                    "",
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    action = Some("convert_text");
                                                    picked = true;
                                                }
                                                if crate::ui::widgets::cmd_row_shortcut(
                                                    ui,
                                                    I::Sparkles,
                                                    "Convert to Math (LaTeX)",
                                                    "",
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    action = Some("convert_math");
                                                    picked = true;
                                                }
                                                crate::ui::widgets::menu_divider(ui);
                                                if crate::ui::widgets::cmd_row_shortcut(
                                                    ui,
                                                    I::Grid,
                                                    "Page to LaTeX (notes2latex)…",
                                                    "",
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    action = Some("convert_math_edit");
                                                    picked = true;
                                                }
                                            },
                                        );
                                    });
                                if picked
                                    || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
                                    || (pop.response.clicked_elsewhere() && !cvt_clicked)
                                {
                                    ui.ctx().data_mut(|d| d.insert_temp(cvt_id, false));
                                }
                            }
                        }
                        if crate::ui::nsm::button(
                            ui,
                            "lasso_add_card",
                            Some(I::Flashcards),
                            crate::i18n::say("Card"),
                            crate::ui::nsm::ButtonVariant::Secondary,
                            26.0,
                        )
                        .tip("Create source-linked flashcard from selection")
                        .clicked()
                        {
                            action = Some("make_card");
                        }
                        super::selection_tools::show_lasso_step2b_buttons(ui, app, tab_idx, p_idx);
                        ui.separator();
                        // Delete is the only red control, and it has its own gap.
                        let del = crate::ui::icons::icon_button_tinted(
                            ui,
                            I::Trash,
                            "Delete",
                            sz,
                            ACCENT_DANGER,
                        );
                        if del.clicked() {
                            action = Some("delete");
                        }
                    });
                },
            );
        });
    crate::ui::motion::pop_layer(
        ctx,
        area.response.layer_id,
        egui::Id::unique("lasso_floating_menu_pop"),
        area.response.rect.center_bottom(),
        0.94,
    );

    // Stacking order of the selected text boxes.
    if let Some(dir) = action.filter(|a| matches!(*a, "front" | "back")) {
        action = None;
        let doc = &mut app.open_docs[tab_idx];
        let p = doc.lasso.page_index;
        doc.push_undo_snapshot(p);
        let ids = doc.lasso.text_ids.clone();
        let page = &mut doc.notebook.pages[p];
        let (lo, hi) = (
            page.text_boxes.iter().map(|t| t.z).min().unwrap_or(0),
            page.text_boxes.iter().map(|t| t.z).max().unwrap_or(0),
        );
        for t in page.text_boxes.iter_mut().filter(|t| ids.contains(&t.id)) {
            t.z = if dir == "front" { hi + 1 } else { lo - 1 };
        }
        doc.notebook.touch();
        doc.dirty = true;
    }

    if let Some(act) = action {
        match act {
            "recolor" => {
                let c = app.tools.active_pen_color();
                let doc = &mut app.open_docs[tab_idx];
                doc.push_undo_snapshot(p_idx);
                let sel = doc.lasso.clone();
                recolor_selection(&sel, &mut doc.notebook.pages[p_idx], c);
            }
            "thin_stroke" | "thick_stroke" => {
                let factor = if act == "thick_stroke" {
                    1.22_f32
                } else {
                    0.82_f32
                };
                if let Some(doc) = app.open_docs.get_mut(tab_idx)
                    && p_idx < doc.notebook.pages.len()
                {
                    let sel_ids = doc.lasso.stroke_ids.clone();
                    let indices: Vec<usize> = doc.notebook.pages[p_idx]
                        .strokes
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| sel_ids.contains(&s.id))
                        .map(|(i, _)| i)
                        .collect();
                    if !indices.is_empty() {
                        doc.push_undo_snapshot(p_idx);
                        for &si in &indices {
                            let next_w = (doc.notebook.pages[p_idx].strokes[si].base_width_mm
                                * factor)
                                .clamp(0.2, 12.0);
                            crate::engine::smart_ink::restyle_strokes(
                                &mut doc.notebook.pages[p_idx].strokes,
                                &[si],
                                None,
                                Some(next_w),
                            );
                        }
                        doc.notebook.pages[p_idx].bump_ink();
                        doc.invalidate_quadtree(p_idx);
                        doc.notebook.touch();
                        doc.dirty = true;
                    }
                }
            }
            "scale_up" => {
                let doc = &mut app.open_docs[tab_idx];
                doc.push_undo_snapshot(p_idx);
                let mut sel = doc.lasso.clone();
                scale_rotate_selection(&mut sel, &mut doc.notebook.pages[p_idx], 1.15, 0.0);
                doc.lasso = sel;
                doc.invalidate_quadtree(p_idx);
            }
            "scale_down" => {
                let doc = &mut app.open_docs[tab_idx];
                doc.push_undo_snapshot(p_idx);
                let mut sel = doc.lasso.clone();
                scale_rotate_selection(&mut sel, &mut doc.notebook.pages[p_idx], 0.85, 0.0);
                doc.lasso = sel;
                doc.invalidate_quadtree(p_idx);
            }
            "rotate" => {
                let doc = &mut app.open_docs[tab_idx];
                doc.push_undo_snapshot(p_idx);
                let mut sel = doc.lasso.clone();
                scale_rotate_selection(
                    &mut sel,
                    &mut doc.notebook.pages[p_idx],
                    1.0,
                    15.0_f32.to_radians(),
                );
                doc.lasso = sel;
                doc.invalidate_quadtree(p_idx);
            }
            "duplicate" => {
                let doc = &mut app.open_docs[tab_idx];
                doc.push_undo_snapshot(p_idx);
                let clip = copy_selection(&doc.lasso, &doc.notebook.pages[p_idx], &doc.assets);
                doc.lasso = paste_clipboard(
                    &clip,
                    p_idx,
                    &mut doc.notebook.pages[p_idx],
                    8.0,
                    &mut doc.assets,
                );
                doc.invalidate_quadtree(p_idx);
            }
            "link" => {
                let id = app.open_docs[tab_idx].notebook.id;
                let uri = crate::engine::win_shell::build_page_uri(id, p_idx + 1);
                let title = app.open_docs[tab_idx]
                    .notebook
                    .title
                    .replace(['[', ']'], " ");
                let name = crate::i18n::fill("{title}, page {}", &[&title, &(p_idx + 1)]);
                ctx.copy_text(format!("[{name}]({uri}?y={:.0})", bounds.min_y));
                app.notify("Link copied. Paste it into a page of Knowledge");
            }
            "copy" | "cut" => {
                super::clipboard::copy(ctx, app, tab_idx, p_idx, act == "cut");
            }
            "paste" => {
                let doc = &mut app.open_docs[tab_idx];
                doc.push_undo_snapshot(p_idx);
                doc.lasso = paste_clipboard(
                    &app.clipboard,
                    p_idx,
                    &mut doc.notebook.pages[p_idx],
                    8.0,
                    &mut doc.assets,
                );
                doc.invalidate_quadtree(p_idx);
            }
            "png" => {
                if let Some(save_path) = rfd::FileDialog::new()
                    .set_file_name("lasso_capture.png")
                    .add_filter("PNG Image", &["png"])
                    .save_file()
                {
                    let doc = &app.open_docs[tab_idx];
                    match crate::engine::lasso::capture_png(
                        &doc.lasso,
                        &doc.notebook.pages[p_idx],
                        &doc.assets,
                    )
                    .and_then(|bytes| std::fs::write(save_path, bytes).map_err(|e| e.to_string()))
                    {
                        Ok(()) => app.notify("Saved selected objects as PNG"),
                        Err(e) => app.notify(crate::i18n::fill("PNG export failed: {e}", &[&e])),
                    }
                }
            }
            "translate" if has_strokes || !app.open_docs[tab_idx].lasso.image_ids.is_empty() => {
                // Ink and pictures have to be read first.
                let around = [
                    bounds.min_x - 1.0,
                    bounds.min_y - 1.0,
                    bounds.max_x + 1.0,
                    bounds.max_y + 1.0,
                ];
                super::snip::translate(ctx, app, tab_idx, p_idx, around);
            }
            "translate" => {
                let doc = &app.open_docs[tab_idx];
                let pg = &doc.notebook.pages[p_idx];
                let mut parts: Vec<String> = Vec::new();
                for tb in &pg.text_boxes {
                    if doc.lasso.text_ids.contains(&tb.id) && !tb.text.trim().is_empty() {
                        parts.push(tb.text.trim().to_string());
                    }
                }
                for sn in &pg.sticky_notes {
                    if doc.lasso.sticky_ids.contains(&sn.id) && !sn.text.trim().is_empty() {
                        parts.push(sn.text.trim().to_string());
                    }
                }
                for rec in &pg.recognized_ink {
                    if rec
                        .stroke_ids
                        .iter()
                        .any(|id| doc.lasso.stroke_ids.contains(id))
                        && !rec.text.trim().is_empty()
                    {
                        parts.push(rec.text.trim().to_string());
                    }
                }
                let joined = parts.join(" ");
                app.open_translate(Some(joined));
            }
            "element" => {
                app.pending_save_as_element = true;
            }
            "make_card" => {
                let (nb_id, nb_title, prompt, selected_strokes) = {
                    let Some(doc) = app.open_docs.get(tab_idx) else {
                        return;
                    };
                    let Some(pg) = doc.notebook.pages.get(p_idx) else {
                        return;
                    };
                    let mut parts: Vec<String> = Vec::new();
                    for tb in &pg.text_boxes {
                        if doc.lasso.text_ids.contains(&tb.id) && !tb.text.trim().is_empty() {
                            parts.push(tb.text.trim().to_string());
                        }
                    }
                    for sn in &pg.sticky_notes {
                        if doc.lasso.sticky_ids.contains(&sn.id) && !sn.text.trim().is_empty() {
                            parts.push(sn.text.trim().to_string());
                        }
                    }
                    let strokes: Vec<Stroke> = pg
                        .strokes
                        .iter()
                        .filter(|s| doc.lasso.stroke_ids.contains(&s.id))
                        .cloned()
                        .collect();
                    let prompt = if parts.is_empty() {
                        crate::i18n::fill(
                            "{} — Page {} selection",
                            &[&doc.notebook.title, &(p_idx + 1)],
                        )
                    } else {
                        parts.join(" ")
                    };
                    (doc.notebook.id, doc.notebook.title.clone(), prompt, strokes)
                };
                let mut card = crate::model::library::Flashcard::new(prompt.clone(), "");
                card.source_notebook_id = Some(nb_id);
                card.source_page = Some(p_idx);
                card.source_excerpt_hash = Some(crate::engine::provenance::content_hash64(&prompt));
                card.question_strokes = selected_strokes;
                app.library.set_named(&nb_title).cards.push(card);
                app.persist_library();
                app.notify("Card added. Write its answer in Study.");
            }
            "convert_text" => {
                super::selection_tools::start_lasso_convert(ctx, app, tab_idx, p_idx, false);
            }
            "convert_math" => {
                super::selection_tools::start_lasso_convert(ctx, app, tab_idx, p_idx, true);
            }
            "convert_math_edit" => {
                super::selection_tools::open_notes2latex_sheet(ctx, app);
            }
            "reflow_ink" => {
                let doc = &mut app.open_docs[tab_idx];
                doc.push_undo_snapshot(p_idx);
                let ids = doc.lasso.stroke_ids.clone();
                let target_w = doc
                    .lasso
                    .bounds
                    .map(|b| (b.width() * 0.92).clamp(48.0, 175.0))
                    .unwrap_or(140.0);
                let moved = crate::engine::smart_ink::reflow_handwriting_selection(
                    &mut doc.notebook.pages[p_idx],
                    &ids,
                    target_w,
                );
                if moved > 0 {
                    let mut sel = doc.lasso.clone();
                    sel.recompute_bounds(&doc.notebook.pages[p_idx]);
                    doc.lasso = sel;
                    doc.invalidate_quadtree(p_idx);
                    doc.notebook.touch();
                    doc.dirty = true;
                    app.notify(crate::i18n::fill(
                        "Reflowed & straightened {moved} handwritten strokes",
                        &[&moved],
                    ));
                }
            }
            "mirror_h" | "mirror_v" => {
                let horiz = act == "mirror_h";
                let doc = &mut app.open_docs[tab_idx];
                doc.push_undo_snapshot(p_idx);
                let mut sel = doc.lasso.clone();
                crate::engine::lasso::mirror_selection(
                    &mut sel,
                    &mut doc.notebook.pages[p_idx],
                    horiz,
                );
                doc.lasso = sel;
                doc.invalidate_quadtree(p_idx);
                doc.notebook.touch();
                doc.dirty = true;
            }
            "toggle_lock" => {
                let doc = &mut app.open_docs[tab_idx];
                let (locked_now, cnt) = crate::engine::lasso::toggle_lock_selection(
                    &doc.lasso,
                    &mut doc.notebook.pages[p_idx],
                );
                if cnt > 0 {
                    doc.notebook.touch();
                    doc.dirty = true;
                    app.notify(if locked_now {
                        crate::i18n::fill("Locked {cnt} object(s) in place", &[&cnt])
                    } else {
                        crate::i18n::fill("Unlocked {cnt} object(s)", &[&cnt])
                    });
                } else {
                    app.notify("Select a shape, image, text box, or sticky note to lock");
                }
            }
            "delete" => {
                let before = app.page_areas(p_idx);
                let doc = &mut app.open_docs[tab_idx];
                doc.push_undo_snapshot(p_idx);
                let mut sel = doc.lasso.clone();
                delete_selection(&mut sel, &mut doc.notebook.pages[p_idx]);
                doc.lasso = sel;
                doc.invalidate_quadtree(p_idx);
                app.dust_removed(ctx, p_idx, &before);
                app.notify_undoable("Selection deleted", crate::ui::state::Undo::Edit);
            }
            _ => {}
        }
    }
}

pub(super) fn show_save_as_element_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !app.pending_save_as_element {
        return;
    }
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "save_element_sheet",
        "Save as Element",
        "Save",
        440.0,
        320.0,
        |ui| {
            crate::ui::widgets::section_label(ui, "Element Details");
            crate::ui::widgets::group(ui, "", "", |ui| {
                crate::ui::widgets::row_icon(
                    ui,
                    true,
                    Some(IconKind::Elements),
                    "Sticker Name",
                    |ui| {
                        ui.add(
                            crate::ui::theme::line_edit(&mut app.new_element_name)
                                .desired_width(200.0),
                        );
                    },
                );
                crate::ui::widgets::row_icon(
                    ui,
                    false,
                    Some(IconKind::Folder),
                    "Collection",
                    |ui| {
                        ui.add(
                            crate::ui::theme::line_edit(&mut app.new_element_collection)
                                .desired_width(200.0),
                        );
                    },
                );
            });
        },
    );

    if out.done {
        let tab = app.active_tab;
        if let Some(doc) = app.open_docs.get(tab) {
            let p_idx = doc.lasso.page_index;
            if let Some(elem) = selection_to_element(
                &doc.lasso,
                &doc.notebook.pages[p_idx],
                app.new_element_name.trim().to_string(),
                app.new_element_collection.trim().to_string(),
                &doc.assets,
            ) {
                app.active_element_id = Some(elem.id);
                app.library.elements.push(elem);
                app.persist_library();
                app.notify("Saved to Elements collection!");
            }
        }
        app.pending_save_as_element = false;
    } else if out.cancel {
        app.pending_save_as_element = false;
    }
}
