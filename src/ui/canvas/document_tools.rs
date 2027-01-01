//! Step 2D Canvas UI & Modals: Document Builder, Permanent Area/Text Redaction,
//! Flatten Annotations, PDF Compression, Revision Diff, and Custom Paper Templates.

use crate::ui::spoken::Tip as _;
use std::ops::RangeInclusive;

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, Vec2};
use uuid::Uuid;

use crate::engine::doc_builder::{
    add_or_update_watermark, delete_pages, extend_page_margins, extract_pages, merge_notebooks,
    overlay_page_onto_layer, remove_watermark, reorder_pages, rotate_pages, split_notebook,
};
use crate::engine::formats::import_any_document;
use crate::engine::pdf_files::Source;
use crate::engine::pdf_io::{ExportLayers, PdfQuality, export_pdf_layers};
use crate::engine::pdf_ops::{apply_area_redaction, flatten_page_annotations};
use crate::engine::pdf_shrink::{Detail, shrink};
use crate::model::custom_templates::CustomPaperTemplate;
use crate::model::document::{Page, PaperSize, PaperTemplate, WatermarkSpec};
use crate::model::ink::RgbaColor;

use super::super::state::{ActiveTool, NoteSysApp};
use crate::ui::theme::{
    ACCENT_DANGER, FONT_BUTTON, FONT_SUBTITLE, status_success_text, text_muted, text_secondary,
};

/// Render watermarks either below (`above_content == false`) or above page content.
pub(super) fn paint_watermarks(
    painter: &egui::Painter,
    page: &Page,
    page_rect: Rect,
    px_per_mm: f32,
    above_content: bool,
) {
    for wm in &page.watermarks {
        let Some(txt) = wm.text.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        if wm.above_content != above_content {
            continue;
        }
        let alpha = (wm.opacity.clamp(0.04, 1.0) * 255.0).round() as u8;
        let col = Color32::from_rgba_unmultiplied(wm.color.r, wm.color.g, wm.color.b, alpha);
        let font_px = (wm.font_size_pt * px_per_mm * 0.3528).clamp(2.0, 420.0);
        let galley = painter.layout_no_wrap(txt.to_string(), FontId::proportional(font_px), col);
        let c = page_rect.center();
        let half = galley.size() * 0.5;
        let ang = wm.rotation_deg.to_radians();
        let (sin, cos) = ang.sin_cos();
        let pos = Pos2::new(
            c.x - (half.x * cos - half.y * sin),
            c.y - (half.x * sin + half.y * cos),
        );
        painter.add(egui::epaint::TextShape::new(pos, galley, col).with_angle(ang));
    }
}

/// Render burned-in permanent redaction boxes and live redaction drag preview.
pub(super) fn paint_redactions(
    painter: &egui::Painter,
    page: &Page,
    page_idx: usize,
    page_rect: Rect,
    px_per_mm: f32,
    app: &NoteSysApp,
) {
    let to_px = |x: f32, y: f32| -> Pos2 {
        Pos2::new(
            page_rect.left() + x * px_per_mm,
            page_rect.top() + y * px_per_mm,
        )
    };
    paint_compare_mark(painter, page_idx, page_rect, px_per_mm, app);
    for red in &page.redactions {
        let [x0, y0, x1, y1] = red.rect_mm;
        let r = Rect::from_two_pos(to_px(x0, y0), to_px(x1, y1));
        painter.rect_filled(r, CornerRadius::ZERO, red.fill_color.to_egui());
        if !red.applied {
            painter.rect_stroke(
                r,
                CornerRadius::ZERO,
                egui::Stroke::new(2.0, Color32::YELLOW),
                egui::StrokeKind::Inside,
            );
        }
        let label = if red.applied {
            red.label()
        } else {
            Some(crate::i18n::say("Pending redaction"))
        };
        if let Some(label) = label {
            let luma = 0.299 * red.fill_color.r as f32
                + 0.587 * red.fill_color.g as f32
                + 0.114 * red.fill_color.b as f32;
            let tc = if luma < 128.0 {
                Color32::WHITE
            } else {
                Color32::BLACK
            };
            let fs = (r.height() * 0.45).clamp(2.0, 36.0);
            let clip_p = painter.with_clip_rect(r.intersect(painter.clip_rect()));
            clip_p.text(
                r.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(fs),
                tc,
            );
        }
    }

    if app.tools.active_tool == ActiveTool::Redact
        && let Some((pi, [x0, y0, x1, y1])) = app.pdf_ops.redact_draft_rect_mm
        && pi == page_idx
    {
        let r = Rect::from_two_pos(to_px(x0, y0), to_px(x1, y1));
        painter.rect_filled(
            r,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(180, 20, 20, 90),
        );
        painter.rect_stroke(
            r,
            CornerRadius::ZERO,
            Stroke::new(1.5_f32, Color32::from_rgb(220, 38, 38)),
            egui::StrokeKind::Outside,
        );
    }
}

/// Marks the words of the change that was chosen in the comparison.
fn paint_compare_mark(
    painter: &egui::Painter,
    page_idx: usize,
    page_rect: Rect,
    px_per_mm: f32,
    app: &NoteSysApp,
) {
    let Some((doc, page, rects)) = &app.pdf_ops.diff_mark else {
        return;
    };
    let open = app.open_docs.get(app.active_tab);
    if *page != page_idx || open.is_none_or(|d| d.notebook.id != *doc) {
        return;
    }
    for &[x0, y0, x1, y1] in rects {
        let min = page_rect.min + Vec2::new(x0, y0) * px_per_mm;
        let max = page_rect.min + Vec2::new(x1, y1) * px_per_mm;
        painter.rect_filled(
            Rect::from_min_max(min, max).expand(1.5),
            CornerRadius::same(2),
            Color32::from_rgba_unmultiplied(255, 190, 0, 70),
        );
    }
}

/// Interactive drag-to-redact input handler for `ActiveTool::Redact`.
pub(super) fn handle_redact_input(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    tab_idx: usize,
    page_rects: &[(usize, Rect)],
    px_per_mm: f32,
    response: &egui::Response,
) {
    let pointer_pos = ctx.input(|i| i.pointer.latest_pos());
    let primary_down = ctx.input(|i| i.pointer.primary_down());

    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(pos) = pointer_pos
    {
        for &(p_idx, pr) in page_rects {
            if pr.contains(pos) {
                let x = ((pos.x - pr.left()) / px_per_mm).max(0.0);
                let y = ((pos.y - pr.top()) / px_per_mm).max(0.0);
                app.pdf_ops.redact_drag_start_mm = Some((p_idx, (x, y)));
                app.pdf_ops.redact_draft_rect_mm = Some((p_idx, [x, y, x, y]));
                if let Some(d) = app.open_docs.get_mut(tab_idx) {
                    d.active_page = p_idx;
                }
                break;
            }
        }
    } else if primary_down
        && let Some((p_idx, start)) = app.pdf_ops.redact_drag_start_mm
        && let Some(pos) = pointer_pos
        && let Some((_, pr)) = page_rects.iter().find(|(pi, _)| *pi == p_idx)
    {
        let w_mm = pr.width() / px_per_mm;
        let h_mm = pr.height() / px_per_mm;
        let x = ((pos.x - pr.left()) / px_per_mm).clamp(0.0, w_mm);
        let y = ((pos.y - pr.top()) / px_per_mm).clamp(0.0, h_mm);
        app.pdf_ops.redact_draft_rect_mm = Some((
            p_idx,
            [
                start.0.min(x),
                start.1.min(y),
                start.0.max(x),
                start.1.max(y),
            ],
        ));
    } else if !primary_down
        && app.pdf_ops.redact_drag_start_mm.take().is_some()
        && let Some((p_idx, rect_mm)) = app.pdf_ops.redact_draft_rect_mm.take()
        && (rect_mm[2] - rect_mm[0]) > 1.5
        && (rect_mm[3] - rect_mm[1]) > 1.5
        && let Some(doc) = app.open_docs.get_mut(tab_idx)
        && p_idx < doc.notebook.pages.len()
    {
        doc.push_undo_snapshot(p_idx);
        let fill = app.pdf_ops.redact_fill_color;
        let overlay = app.pdf_ops.redact_overlay_text.clone();
        apply_area_redaction(&mut doc.notebook.pages[p_idx], rect_mm, fill, &overlay);
        doc.invalidate_quadtree(p_idx);
        doc.notebook.touch();
        doc.dirty = true;
        // The message comes when what lies below is gone and that was checked.
        doc.redaction.drew(1);
    }
}

pub(super) fn show_step2d_modals(ctx: &egui::Context, app: &mut NoteSysApp) {
    show_doc_builder_modal(ctx, app);
    show_pdf_ops_modal(ctx, app);
}

fn color_swatch_row(ui: &mut egui::Ui, current: &mut RgbaColor, choices: &[(&str, RgbaColor)]) {
    ui.horizontal(|ui| {
        for &(name, col) in choices {
            let selected = *current == col;
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::click());
            ui.painter()
                .rect_filled(r, CornerRadius::same(4), col.to_egui());
            ui.painter().rect_stroke(
                r,
                CornerRadius::same(4),
                Stroke::new(
                    if selected { 2.0_f32 } else { 1.0_f32 },
                    if selected {
                        crate::ui::theme::accent_color()
                    } else {
                        Color32::GRAY
                    },
                ),
                egui::StrokeKind::Inside,
            );
            if resp.tip(name).clicked() {
                *current = col;
            }
        }
    });
}

fn show_doc_builder_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    use crate::ui::icons::IconKind;
    use crate::ui::widgets::{action_button, group, row_icon, section_label, settings_sheet};
    if !app.doc_builder.open {
        return;
    }
    let tab_idx = app.active_tab;
    if app.open_docs.get(tab_idx).is_none() {
        app.doc_builder.open = false;
        return;
    }

    let mut close = false;
    let out = settings_sheet(
        ctx,
        "step2d_doc_builder",
        "Document Builder",
        "Done",
        680.0,
        680.0,
        |ui| {
            let (page_count, active_page, page_infos) = {
                let doc = &app.open_docs[tab_idx];
                let infos: Vec<(usize, f32, f32, u16, usize, usize)> = doc
                    .notebook
                    .pages
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let (w, h) = p.effective_dimensions_mm();
                        (
                            i,
                            w,
                            h,
                            p.rotation_deg,
                            p.strokes.len() + p.shapes.len(),
                            p.watermarks.len(),
                        )
                    })
                    .collect();
                (doc.notebook.pages.len(), doc.active_page, infos)
            };
            app.doc_builder.selected.retain(|&i| i < page_count);
            if app.doc_builder.selected.is_empty() && page_count > 0 {
                app.doc_builder
                    .selected
                    .insert(active_page.min(page_count - 1));
            }

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if action_button(
                    ui,
                    Some(IconKind::CheckList),
                    crate::i18n::say("Select All"),
                    false,
                )
                .clicked()
                {
                    app.doc_builder.selected = (0..page_count).collect();
                }
                if action_button(
                    ui,
                    Some(IconKind::Page),
                    crate::i18n::say("Current Only"),
                    false,
                )
                .clicked()
                {
                    app.doc_builder.selected.clear();
                    app.doc_builder
                        .selected
                        .insert(active_page.min(page_count.saturating_sub(1)));
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(crate::i18n::fill(
                        "{} / {} pages selected",
                        &[&app.doc_builder.selected.len(), &page_count],
                    ))
                    .size(FONT_SUBTITLE)
                    .color(text_secondary()),
                );
            });

            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(170.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                        for (i, w, h, rot, objs, wms) in page_infos {
                            let sel = app.doc_builder.selected.contains(&i);
                            let label = crate::i18n::fill(
                                "Page {}\n{}×{}mm · {}°\n{} items · {} wm",
                                &[
                                    &(i + 1),
                                    &format_args!("{:.0}", w),
                                    &format_args!("{:.0}", h),
                                    &rot,
                                    &objs,
                                    &wms,
                                ],
                            );
                            let resp =
                                ui.selectable_label(sel, RichText::new(label).size(FONT_SUBTITLE));
                            if resp.clicked() {
                                if sel && app.doc_builder.selected.len() > 1 {
                                    app.doc_builder.selected.remove(&i);
                                } else {
                                    app.doc_builder.selected.insert(i);
                                }
                                if let Some(d) = app.open_docs.get_mut(tab_idx) {
                                    d.active_page = i;
                                }
                            }
                        }
                    });
                });

            let sel_vec: Vec<usize> = app.doc_builder.selected.iter().copied().collect();
            section_label(ui, "Page & Document Actions");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.menu_button(
                    RichText::new(crate::i18n::say("Document \u{25be}")).size(FONT_BUTTON),
                    |ui| {
                        if crate::ui::widgets::cmd_row(
                            ui,
                            IconKind::Import,
                            "Merge PDF / .notes\u{2026}",
                            false,
                        )
                        .clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter(
                                    "Documents",
                                    &["pdf", "notes", "docx", "txt", "html", "rtf"],
                                )
                                .pick_file()
                        {
                            let ws = app.library.active_workspace.clone();
                            match import_any_document(&path, app.library_ui.current_folder_id, &ws)
                            {
                                Ok((src_nb, src_assets)) => {
                                    if let Some(doc) = app.open_docs.get_mut(tab_idx) {
                                        let at = doc.notebook.pages.len();
                                        let added = merge_notebooks(
                                            &mut doc.notebook,
                                            &mut doc.assets,
                                            &src_nb,
                                            &src_assets,
                                            at,
                                        );
                                        doc.quadtrees.resize(doc.notebook.pages.len(), None);
                                        doc.dirty = true;
                                        app.notify(crate::i18n::fill(
                                            "Merged {added} pages from {}",
                                            &[&added, &src_nb.title],
                                        ));
                                    }
                                }
                                Err(e) => app.notify(crate::i18n::fill("Merge failed: {e}", &[&e])),
                            }
                        }
                        if crate::ui::widgets::cmd_row(
                            ui,
                            IconKind::Export,
                            "Extract Selected to New Doc",
                            false,
                        )
                        .clicked()
                        {
                            let (nb, assets) = {
                                let d = &app.open_docs[tab_idx];
                                extract_pages(
                                    &d.notebook,
                                    &d.assets,
                                    &sel_vec,
                                    &crate::i18n::fill("{} (Extracted)", &[&d.notebook.title]),
                                )
                            };
                            app.create_and_open_notebook(nb, assets);
                            close = true;
                        }
                        if page_count >= 2
                            && crate::ui::widgets::cmd_row(
                                ui,
                                IconKind::Cut,
                                "Split at Selection",
                                false,
                            )
                            .clicked()
                        {
                            let mid = sel_vec
                                .first()
                                .copied()
                                .unwrap_or(0)
                                .clamp(0, page_count.saturating_sub(2));
                            let r1: RangeInclusive<usize> = 0..=mid;
                            let r2: RangeInclusive<usize> = (mid + 1)..=(page_count - 1);
                            let parts = {
                                let d = &app.open_docs[tab_idx];
                                split_notebook(&d.notebook, &d.assets, &[r1, r2])
                            };
                            for (nb, assets) in parts.into_iter().rev() {
                                app.create_and_open_notebook(nb, assets);
                            }
                            close = true;
                        }
                    },
                );
                ui.menu_button(
                    RichText::new(crate::i18n::say("Selected Pages \u{25be}")).size(FONT_BUTTON),
                    |ui| {
                        if crate::ui::widgets::cmd_row(
                            ui,
                            IconKind::ChevronUp,
                            "Move Earlier",
                            false,
                        )
                        .clicked()
                            && !sel_vec.is_empty()
                        {
                            let first = sel_vec[0];
                            if first > 0 {
                                let mut order: Vec<usize> = (0..page_count).collect();
                                for &idx in &sel_vec {
                                    order.swap(idx, idx - 1);
                                }
                                if let Some(doc) = app.open_docs.get_mut(tab_idx)
                                    && reorder_pages(&mut doc.notebook, &order).is_ok()
                                {
                                    doc.quadtrees.resize(doc.notebook.pages.len(), None);
                                    doc.quadtrees.fill(None);
                                    doc.active_page = doc.active_page.saturating_sub(1);
                                    doc.dirty = true;
                                    app.doc_builder.selected =
                                        sel_vec.iter().map(|i| i - 1).collect();
                                }
                            }
                        }
                        if crate::ui::widgets::cmd_row(
                            ui,
                            IconKind::ChevronDown,
                            "Move Later",
                            false,
                        )
                        .clicked()
                            && let Some(&last) = sel_vec.last()
                            && last + 1 < page_count
                        {
                            let mut order: Vec<usize> = (0..page_count).collect();
                            for &idx in sel_vec.iter().rev() {
                                order.swap(idx, idx + 1);
                            }
                            if let Some(doc) = app.open_docs.get_mut(tab_idx)
                                && reorder_pages(&mut doc.notebook, &order).is_ok()
                            {
                                doc.quadtrees.resize(doc.notebook.pages.len(), None);
                                doc.quadtrees.fill(None);
                                doc.active_page = (doc.active_page + 1).min(page_count - 1);
                                doc.dirty = true;
                                app.doc_builder.selected = sel_vec.iter().map(|i| i + 1).collect();
                            }
                        }
                        if crate::ui::widgets::cmd_row(
                            ui,
                            IconKind::Rotate,
                            "Rotate 90\u{b0} CW",
                            false,
                        )
                        .clicked()
                            && let Some(doc) = app.open_docs.get_mut(tab_idx)
                        {
                            rotate_pages(&mut doc.notebook, &sel_vec, 90);
                            doc.dirty = true;
                        }
                        if crate::ui::widgets::cmd_row(
                            ui,
                            IconKind::Rotate,
                            "Rotate 90\u{b0} CCW",
                            false,
                        )
                        .clicked()
                            && let Some(doc) = app.open_docs.get_mut(tab_idx)
                        {
                            rotate_pages(&mut doc.notebook, &sel_vec, -90);
                            doc.dirty = true;
                        }
                        if page_count > sel_vec.len()
                            && crate::ui::widgets::cmd_row(
                                ui,
                                IconKind::Trash,
                                "Delete Selected",
                                true,
                            )
                            .clicked()
                            && let Some(doc) = app.open_docs.get_mut(tab_idx)
                        {
                            let removed = delete_pages(&mut doc.notebook, &sel_vec);
                            doc.quadtrees.resize(doc.notebook.pages.len(), None);
                            doc.quadtrees.fill(None);
                            doc.active_page = doc
                                .active_page
                                .min(doc.notebook.pages.len().saturating_sub(1));
                            doc.dirty = true;
                            app.doc_builder.selected.clear();
                            app.notify(crate::i18n::fill("Deleted {removed} page(s)", &[&removed]));
                        }
                    },
                );
            });

            section_label(ui, "Margins");
            group(ui, "", "", |ui| {
                row_icon(
                    ui,
                    true,
                    Some(IconKind::Page),
                    "Extend (T / R / B / L mm)",
                    |ui| {
                        for idx in (0..4).rev() {
                            ui.add(
                                egui::DragValue::new(&mut app.doc_builder.margins[idx])
                                    .range(0.0..=200.0)
                                    .speed(0.5),
                            );
                        }
                    },
                );
                row_icon(ui, false, Some(IconKind::Palette), "Margin Fill", |ui| {
                    if action_button(
                        ui,
                        Some(IconKind::Check),
                        crate::i18n::say("Apply Margins"),
                        true,
                    )
                    .clicked()
                    {
                        let [t, r, b, l] = app.doc_builder.margins;
                        let fill = app.doc_builder.margin_color;
                        if let Some(doc) = app.open_docs.get_mut(tab_idx) {
                            for &pi in &sel_vec {
                                if pi < doc.notebook.pages.len() {
                                    doc.push_undo_snapshot(pi);
                                    extend_page_margins(
                                        &mut doc.notebook.pages[pi],
                                        t,
                                        r,
                                        b,
                                        l,
                                        fill,
                                    );
                                    doc.invalidate_quadtree(pi);
                                }
                            }
                            doc.notebook.touch();
                            doc.dirty = true;
                        }
                        app.notify("Margins extended");
                    }
                    ui.add_space(6.0);
                    color_swatch_row(
                        ui,
                        &mut app.doc_builder.margin_color,
                        &[
                            (crate::i18n::say("White"), RgbaColor::rgb(255, 255, 255)),
                            (crate::i18n::say("Cream"), RgbaColor::rgb(253, 249, 238)),
                            (crate::i18n::say("Slate"), RgbaColor::rgb(235, 238, 245)),
                            (crate::i18n::say("Dark"), RgbaColor::rgb(34, 36, 40)),
                        ],
                    );
                });
            });

            section_label(ui, "Watermark");
            group(ui, "", "", |ui| {
                row_icon(ui, true, Some(IconKind::TextBox), "Text & Style", |ui| {
                    crate::ui::widgets::switch(ui, &mut app.doc_builder.wm_above);
                    ui.label(
                        RichText::new(crate::i18n::say("Above"))
                            .size(FONT_SUBTITLE)
                            .color(text_secondary()),
                    );
                    ui.add(
                        egui::DragValue::new(&mut app.doc_builder.wm_opacity)
                            .range(0.05..=1.0)
                            .speed(0.02),
                    );
                    ui.add(
                        egui::DragValue::new(&mut app.doc_builder.wm_rot)
                            .range(-90.0..=90.0)
                            .speed(1.0)
                            .suffix("\u{b0}"),
                    );
                    ui.add(
                        egui::DragValue::new(&mut app.doc_builder.wm_size)
                            .range(8.0..=160.0)
                            .speed(1.0)
                            .suffix(" pt"),
                    );
                    ui.add(
                        crate::ui::theme::line_edit(&mut app.doc_builder.wm_text)
                            .desired_width(120.0),
                    );
                });
                row_icon(ui, false, Some(IconKind::Palette), "Color & Apply", |ui| {
                    if action_button(ui, Some(IconKind::Trash), crate::i18n::say("Clear"), false)
                        .clicked()
                        && let Some(doc) = app.open_docs.get_mut(tab_idx)
                    {
                        for &pi in &sel_vec {
                            if let Some(page) = doc.notebook.pages.get_mut(pi) {
                                let ids: Vec<Uuid> = page.watermarks.iter().map(|w| w.id).collect();
                                for id in ids {
                                    remove_watermark(page, id);
                                }
                            }
                        }
                        doc.notebook.touch();
                        doc.dirty = true;
                    }
                    ui.add_space(6.0);
                    if action_button(
                        ui,
                        Some(IconKind::Check),
                        crate::i18n::say("Apply Watermark"),
                        true,
                    )
                    .clicked()
                    {
                        let spec = WatermarkSpec {
                            id: Uuid::new_v4(),
                            text: Some(app.doc_builder.wm_text.clone()),
                            font_size_pt: app.doc_builder.wm_size,
                            rotation_deg: app.doc_builder.wm_rot,
                            opacity: app.doc_builder.wm_opacity,
                            color: app.doc_builder.wm_color,
                            above_content: app.doc_builder.wm_above,
                            image_asset: None,
                            scale: 1.0,
                        };
                        if let Some(doc) = app.open_docs.get_mut(tab_idx) {
                            for &pi in &sel_vec {
                                if let Some(page) = doc.notebook.pages.get_mut(pi) {
                                    add_or_update_watermark(page, spec.clone());
                                }
                            }
                            doc.notebook.touch();
                            doc.dirty = true;
                        }
                    }
                    ui.add_space(6.0);
                    color_swatch_row(
                        ui,
                        &mut app.doc_builder.wm_color,
                        &[
                            (crate::i18n::say("Crimson"), RgbaColor::rgb(190, 30, 45)),
                            (crate::i18n::say("Gray"), RgbaColor::rgb(110, 114, 122)),
                            (crate::i18n::say("Navy"), RgbaColor::rgb(30, 75, 160)),
                            (crate::i18n::say("Black"), RgbaColor::rgb(20, 20, 24)),
                        ],
                    );
                });
            });

            section_label(ui, "Overlay on Layer");
            group(ui, "", "", |ui| {
                row_icon(ui, true, Some(IconKind::Grid), "Layer Name", |ui| {
                    if action_button(
                        ui,
                        Some(IconKind::Import),
                        crate::i18n::say("Overlay File\u{2026}"),
                        false,
                    )
                    .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter(
                                "Overlay Source",
                                &["pdf", "notes", "png", "jpg", "jpeg", "tif", "tiff"],
                            )
                            .pick_file()
                    {
                        let ws = app.library.active_workspace.clone();
                        match import_any_document(&path, app.library_ui.current_folder_id, &ws) {
                            Ok((src_nb, src_assets)) => {
                                let lname = if app.doc_builder.overlay_layer.trim().is_empty() {
                                    crate::i18n::say("Overlay").to_string()
                                } else {
                                    app.doc_builder.overlay_layer.trim().to_string()
                                };
                                if let Some(doc) = app.open_docs.get_mut(tab_idx) {
                                    let target = doc
                                        .active_page
                                        .min(doc.notebook.pages.len().saturating_sub(1));
                                    match overlay_page_onto_layer(
                                        &mut doc.notebook,
                                        &mut doc.assets,
                                        target,
                                        &src_nb,
                                        &src_assets,
                                        0,
                                        &lname,
                                    ) {
                                        Ok(_) => {
                                            doc.dirty = true;
                                            app.notify(crate::i18n::fill(
                                                "Overlaid page 1 onto layer '{lname}'",
                                                &[&lname],
                                            ));
                                        }
                                        Err(e) => app.notify(crate::i18n::fill(
                                            "Overlay failed: {e}",
                                            &[&e],
                                        )),
                                    }
                                }
                            }
                            Err(e) => {
                                app.notify(crate::i18n::fill("Overlay import failed: {e}", &[&e]))
                            }
                        }
                    }
                    ui.add_space(6.0);
                    ui.add(
                        crate::ui::theme::line_edit(&mut app.doc_builder.overlay_layer)
                            .desired_width(140.0),
                    );
                });
            });
        },
    );
    if close || out.done || out.cancel {
        app.doc_builder.open = false;
    }
}

fn show_pdf_ops_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    use crate::ui::icons::IconKind;
    use crate::ui::widgets::{
        action_button, action_button_colored, dropdown, group, row_icon, section_label,
        settings_sheet,
    };
    if !app.pdf_ops.open {
        return;
    }
    let tab_idx = app.active_tab;
    if app.open_docs.get(tab_idx).is_none() {
        app.pdf_ops.open = false;
        return;
    }
    app.pdf_ops.diff_mark = None;
    take_comparison(app);
    let mut close = false;
    let out = settings_sheet(
        ctx,
        "step2d_pdf_ops",
        "PDF Tools",
        "Done",
        600.0,
        680.0,
        |ui| {
            section_label(ui, "Permanent Area & Text Redaction");
            let pending = app.active_doc().is_some_and(|doc| {
                doc.notebook
                    .pages
                    .iter()
                    .any(|p| p.redactions.iter().any(|r| !r.applied))
            });
            if pending {
                ui.label(crate::i18n::say(
                    "Pending redactions must be resolved before export",
                ));
                if ui
                    .button(crate::i18n::say("Retry pending redactions"))
                    .clicked()
                    && let Some(doc) = app.active_doc_mut()
                {
                    let mut count = 0;
                    let pending: Vec<_> = doc
                        .notebook
                        .pages
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| p.redactions.iter().any(|r| !r.applied))
                        .map(|(index, _)| index)
                        .collect();
                    for index in pending {
                        doc.push_undo_snapshot(index);
                        let page = &mut doc.notebook.pages[index];
                        for mark in &mut page.redactions {
                            if !mark.applied {
                                mark.applied = true;
                                count += 1;
                            }
                        }
                        if page.redactions.iter().any(|r| r.applied) {
                            page.bump_dirty();
                        }
                    }
                    doc.notebook.touch();
                    doc.dirty = true;
                    doc.redaction.drew(count);
                }
            }

            group(ui, "", "", |ui| {
                row_icon(
                    ui,
                    true,
                    Some(IconKind::ReadOnly),
                    "Area Redact Tool",
                    |ui| {
                        let on = app.tools.active_tool == ActiveTool::Redact;
                        if action_button(
                            ui,
                            Some(IconKind::ReadOnly),
                            if on {
                                crate::i18n::say("Tool Active")
                            } else {
                                crate::i18n::say("Activate Area Redact")
                            },
                            on,
                        )
                        .clicked()
                        {
                            app.tools.active_tool = ActiveTool::Redact;
                            close = true;
                        }
                    },
                );
                row_icon(ui, false, Some(IconKind::Palette), "Overlay & Fill", |ui| {
                    color_swatch_row(
                        ui,
                        &mut app.pdf_ops.redact_fill_color,
                        &[
                            (crate::i18n::say("Black"), RgbaColor::rgb(18, 18, 22)),
                            (crate::i18n::say("White"), RgbaColor::rgb(255, 255, 255)),
                            (crate::i18n::say("Crimson"), RgbaColor::rgb(160, 24, 30)),
                        ],
                    );
                    ui.add_space(6.0);
                    ui.add(
                        crate::ui::theme::line_edit(&mut app.pdf_ops.redact_overlay_text)
                            .hint_text(crate::i18n::say("Label"))
                            .desired_width(110.0),
                    );
                });
                row_icon(ui, false, Some(IconKind::Search), "Find & Redact", |ui| {
                    if action_button_colored(
                        ui,
                        Some(IconKind::Trash),
                        crate::i18n::say("Redact All"),
                        false,
                        true,
                    )
                    .clicked()
                    {
                        let words = app.pdf_ops.redact_search_query.clone();
                        if let Some(doc) = app.open_docs.get_mut(tab_idx) {
                            crate::ui::redaction::redact_words(ctx, doc, words);
                        }
                    }
                    ui.add_space(6.0);
                    ui.add(
                        crate::ui::theme::line_edit(&mut app.pdf_ops.redact_search_query)
                            .hint_text(crate::i18n::say("Term / SSN / phrase\u{2026}"))
                            .desired_width(170.0),
                    );
                });
            });

            section_label(ui, "Flatten & Optimize PDF Size");
            group(ui, "", "", |ui| {
                row_icon(
                    ui,
                    true,
                    Some(IconKind::Page),
                    "Flatten Active Page",
                    |ui| {
                        if action_button(
                            ui,
                            Some(IconKind::Check),
                            crate::i18n::say("Flatten Page"),
                            false,
                        )
                        .clicked()
                            && let Some(doc) = app.open_docs.get_mut(tab_idx)
                        {
                            let pi = doc
                                .active_page
                                .min(doc.notebook.pages.len().saturating_sub(1));
                            doc.push_undo_snapshot(pi);
                            match flatten_page_annotations(
                                &mut doc.notebook,
                                &mut doc.assets,
                                pi,
                                1400,
                            ) {
                                Ok(()) => {
                                    doc.invalidate_quadtree(pi);
                                    doc.dirty = true;
                                    app.notify("Active page flattened to permanent layer");
                                }
                                Err(e) => {
                                    app.notify(crate::i18n::fill("Flatten failed: {e}", &[&e]))
                                }
                            }
                        }
                    },
                );
                row_icon(ui, false, Some(IconKind::Export), "Compress Preset", |ui| {
                    let lbl = match app.pdf_ops.compress_quality {
                        PdfQuality::Original => "Original",
                        PdfQuality::Balanced => crate::i18n::say("Balanced"),
                        PdfQuality::Small => crate::i18n::say("Small"),
                    };
                    dropdown(
                        ui,
                        "pdf_compress_dd",
                        lbl,
                        &mut app.pdf_ops.compress_quality,
                        &[
                            (PdfQuality::Original, "Original"),
                            (PdfQuality::Balanced, crate::i18n::say("Balanced")),
                            (PdfQuality::Small, crate::i18n::say("Small")),
                        ],
                    );
                });
                row_icon(
                    ui,
                    false,
                    Some(IconKind::Export),
                    "Export Compressed PDF",
                    |ui| {
                        if action_button(
                            ui,
                            Some(IconKind::Export),
                            crate::i18n::say("Export\u{2026}"),
                            true,
                        )
                        .clicked()
                        {
                            let layers = ExportLayers {
                                background: true,
                                annotations: true,
                                searchable_ink: true,
                                quality: app.pdf_ops.compress_quality,
                                reveal_layers: false,
                            };
                            let doc = &app.open_docs[tab_idx];
                            let idxs: Vec<usize> = (0..doc.notebook.pages.len()).collect();
                            if let Ok(tmp) = tempfile::NamedTempFile::new() {
                                let res = export_pdf_layers(
                                    tmp.path(),
                                    &doc.notebook,
                                    &doc.assets,
                                    &idxs,
                                    layers,
                                )
                                .and_then(|()| std::fs::read(tmp.path()).map_err(|e| e.to_string()))
                                .and_then(|raw| {
                                    let orig_len = raw.len();
                                    let file = Source::open(crate::i18n::say("The export"), raw)?;
                                    let detail = match layers.quality {
                                        PdfQuality::Original => None,
                                        PdfQuality::Balanced => Some(Detail::FINE),
                                        PdfQuality::Small => Some(Detail::SMALL),
                                    };
                                    let comp = shrink(&file, detail);
                                    Ok((orig_len, comp))
                                });
                                match res {
                                    Ok((orig_len, comp)) => {
                                        let comp_len = comp.len();
                                        app.pdf_ops.compress_report = Some(crate::i18n::fill(
                                            "Raw {} KB -> Compressed {} KB ({}% saved)",
                                            &[
                                                &format_args!("{:.1}", orig_len as f64 / 1024.0),
                                                &format_args!("{:.1}", comp_len as f64 / 1024.0),
                                                &format_args!(
                                                    "{:.0}",
                                                    if orig_len > 0 {
                                                        (1.0 - comp_len as f64 / orig_len as f64)
                                                            * 100.0
                                                    } else {
                                                        0.0
                                                    }
                                                ),
                                            ],
                                        ));
                                        if let Some(save_p) = rfd::FileDialog::new()
                                            .set_file_name(format!(
                                                "{}_compressed.pdf",
                                                doc.notebook.title.replace(['/', '\\', ':'], "_")
                                            ))
                                            .add_filter("PDF", &["pdf"])
                                            .save_file()
                                        {
                                            let _ = std::fs::write(&save_p, comp);
                                            app.notify("Saved compressed PDF");
                                        }
                                    }
                                    Err(e) => {
                                        app.notify(crate::i18n::fill("Compress failed: {e}", &[&e]))
                                    }
                                }
                            }
                        }
                    },
                );
            });
            if let Some(rep) = &app.pdf_ops.compress_report {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(rep)
                        .size(FONT_SUBTITLE)
                        .color(status_success_text()),
                );
            }

            section_label(ui, "Revision Comparison / Diff");
            group(ui, "", "", |ui| {
                row_icon(
                    ui,
                    true,
                    Some(IconKind::SplitView),
                    "Compare With File",
                    |ui| {
                        if app.pdf_ops.diff_job.is_some() {
                            ui.label(
                                RichText::new(crate::i18n::say("Comparing…"))
                                    .size(FONT_SUBTITLE)
                                    .color(text_secondary()),
                            );
                        } else if action_button(
                            ui,
                            Some(IconKind::Import),
                            crate::i18n::say("Choose .notes / .pdf\u{2026}"),
                            false,
                        )
                        .clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter(crate::i18n::say("Documents"), &["notes", "pdf"])
                                .pick_file()
                        {
                            start_comparison(ui.ctx(), app, tab_idx, path);
                        }
                        if !app.pdf_ops.diff_results.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(crate::i18n::fill(
                                    "vs {} ({} pages)",
                                    &[
                                        &app.pdf_ops.diff_partner_name,
                                        &app.pdf_ops.diff_results.len(),
                                    ],
                                ))
                                .size(FONT_SUBTITLE)
                                .color(text_secondary()),
                            );
                        }
                    },
                );
            });

            if app.open_docs[tab_idx].notebook.id == app.pdf_ops.diff_doc
                && !app.pdf_ops.diff_changes.is_empty()
            {
                close |= show_text_changes(ui, app, tab_idx);
            }

            if !app.pdf_ops.diff_results.is_empty() {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    for i in 0..app.pdf_ops.diff_results.len() {
                        let d = &app.pdf_ops.diff_results[i];
                        let only = match (d.old_page, d.new_page) {
                            (None, _) => "+",
                            (_, None) => "-",
                            _ => "",
                        };
                        let txt = format!(
                            "{only}P{} ({:.1}%)",
                            d.page_index + 1,
                            d.pixel_diff_ratio * 100.0
                        );
                        if ui
                            .selectable_label(
                                app.pdf_ops.diff_selected_page == i,
                                RichText::new(txt).size(FONT_SUBTITLE),
                            )
                            .clicked()
                        {
                            app.pdf_ops.diff_selected_page = i;
                            app.pdf_ops.diff_preview_tex = None;
                        }
                    }
                });
                if let Some(diff) = app.pdf_ops.diff_results.get(app.pdf_ops.diff_selected_page) {
                    if app.pdf_ops.diff_preview_tex.is_none()
                        && let Ok(img) = image::load_from_memory(&diff.diff_overlay_png)
                    {
                        let rgba = img.to_rgba8();
                        let ci = egui::ColorImage::from_rgba_unmultiplied(
                            [rgba.width() as usize, rgba.height() as usize],
                            rgba.as_raw(),
                        );
                        app.pdf_ops.diff_preview_tex = Some(ctx.load_texture(
                            "step2d_diff_preview",
                            ci,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                    ui.add_space(6.0);
                    ui.columns(2, |cols| {
                        if let Some(tex) = &app.pdf_ops.diff_preview_tex {
                            let sz = tex.resolution_vec2();
                            let w = 220.0f32.min(cols[0].available_width());
                            let h = w * (sz.y / sz.x.max(1.0));
                            cols[0].image(egui::load::SizedTexture::new(tex.id(), Vec2::new(w, h)));
                        }
                        egui::ScrollArea::vertical()
                            .max_height(200.0)
                            .show(&mut cols[1], |ui| {
                                if diff.added_text.is_empty() && diff.removed_text.is_empty() {
                                    ui.label(
                                        RichText::new(crate::i18n::say(
                                            "No text differences on this page.",
                                        ))
                                        .size(FONT_SUBTITLE)
                                        .color(text_secondary()),
                                    );
                                }
                                for line in &diff.added_text {
                                    ui.label(
                                        RichText::new(format!("+ {line}"))
                                            .size(FONT_SUBTITLE)
                                            .color(Color32::from_rgb(20, 140, 60)),
                                    );
                                }
                                for line in &diff.removed_text {
                                    ui.label(
                                        RichText::new(format!("- {line}"))
                                            .size(FONT_SUBTITLE)
                                            .color(Color32::from_rgb(190, 40, 40)),
                                    );
                                }
                            });
                    });
                }
            }
        },
    );
    if close || out.done || out.cancel {
        app.pdf_ops.open = false;
    }
}

/// Reads the other file and compares it with the open one in the background.
fn start_comparison(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    tab_idx: usize,
    path: std::path::PathBuf,
) {
    let doc = &app.open_docs[tab_idx];
    let (mut notebook, mut assets) = (doc.notebook.clone(), doc.assets.clone());
    let folder = app.library_ui.current_folder_id;
    let workspace = app.library.active_workspace.clone();
    let (send, receive) = std::sync::mpsc::channel();
    app.pdf_ops.diff_doc = notebook.id;
    app.pdf_ops.diff_job = Some(receive);
    app.pdf_ops.diff_results.clear();
    app.pdf_ops.diff_changes.clear();
    app.pdf_ops.diff_preview_tex = None;
    let ctx = ctx.clone();
    crate::engine::job_pool::JobPool::global().spawn_interactive(
        crate::engine::job_pool::CancelToken::new(),
        move || {
            let done = import_any_document(&path, folder, &workspace)
                .map_err(|e| crate::i18n::fill("Load failed: {e}", &[&e]))
                .and_then(|(mut other, mut other_assets)| {
                    crate::engine::pdf_compare::report(
                        &mut notebook,
                        &mut assets,
                        &mut other,
                        &mut other_assets,
                    )
                    .map(|report| (other.title, report))
                    .map_err(|e| crate::i18n::fill("Compare failed: {e}", &[&e]))
                });
            let _ = send.send(done);
            ctx.request_repaint();
        },
    );
}

/// Takes over the result of the comparison once it is there.
fn take_comparison(app: &mut NoteSysApp) {
    use std::sync::mpsc::TryRecvError;
    let Some(job) = &app.pdf_ops.diff_job else {
        return;
    };
    let done = match job.try_recv() {
        Err(TryRecvError::Empty) => return,
        done => done,
    };
    app.pdf_ops.diff_job = None;
    match done {
        Ok(Ok((title, report))) => {
            app.pdf_ops.diff_partner_name = title;
            app.pdf_ops.diff_results = report.pages;
            app.pdf_ops.diff_changes = report.changes;
            app.pdf_ops.diff_selected_page = 0;
            app.pdf_ops.diff_preview_tex = None;
        }
        Ok(Err(why)) => app.notify(why),
        Err(_) => {}
    }
}

/// The words that differ. A click goes to them and marks them; returns whether one was clicked.
fn show_text_changes(ui: &mut egui::Ui, app: &mut NoteSysApp, tab_idx: usize) -> bool {
    let changes = &app.pdf_ops.diff_changes;
    ui.add_space(8.0);
    ui.label(
        RichText::new(crate::i18n::fill("Text changes: {}", &[&changes.len()]))
            .size(FONT_SUBTITLE)
            .color(text_secondary()),
    );
    let short = |text: &str| -> String {
        match text.char_indices().nth(60) {
            Some((end, _)) => format!("{}…", &text[..end]),
            None => text.to_owned(),
        }
    };
    let mut chosen = None;
    let row = ui.spacing().interact_size.y;
    egui::ScrollArea::vertical()
        .id_salt("compare_text_changes")
        .max_height(200.0)
        .show_rows(ui, row, changes.len(), |ui, rows| {
            for i in rows {
                let c = &changes[i];
                let (old, new) = (short(&c.old.text), short(&c.new.text));
                let what = match (old.is_empty(), new.is_empty()) {
                    (true, _) => format!("+ {new}"),
                    (_, true) => format!("- {old}"),
                    _ => format!("{old} → {new}"),
                };
                let line = format!("P{}  {what}", c.old.page + 1);
                let label =
                    egui::Button::selectable(false, RichText::new(line).size(FONT_SUBTITLE));
                if ui.add(label.truncate()).clicked() {
                    chosen = Some(i);
                }
            }
        });
    let Some(change) = chosen.map(|i| &changes[i]) else {
        return false;
    };
    // The open document is the old side.
    let page = change.old.page;
    let rects = change.old.rects.iter().filter(|r| r.0 == page);
    let mut rects: Vec<[f32; 4]> = rects.map(|r| r.1).collect();
    rects.extend(change.old.near.filter(|_| rects.is_empty()));
    let top = change.old.place().map(|r| r[1]);
    let doc = &mut app.open_docs[tab_idx];
    doc.jump_to_page_with_history(page);
    doc.go_to_page(page);
    if let Some(top) = top {
        doc.show_height(top);
    }
    app.pdf_ops.diff_mark = Some((app.pdf_ops.diff_doc, page, rects));
    true
}

pub(crate) fn show_custom_templates_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    use crate::ui::icons::IconKind;
    use crate::ui::widgets::{
        action_button, dropdown, group, row_icon, section_label, settings_sheet,
    };
    if !app.custom_tpl.open {
        return;
    }
    let out = settings_sheet(
        ctx,
        "step2d_custom_templates",
        "Custom Paper Templates",
        "Done",
        1020.0,
        840.0,
        |ui| {
            ui.columns(2, |cols| {
                // Left column: Configuration & Saved Templates
                let ui_l = &mut cols[0];
                section_label(
                    ui_l,
                    if app.custom_tpl.editing_id.is_some() {
                        crate::i18n::say("Edit Template")
                    } else {
                        crate::i18n::say("New Custom Template")
                    },
                );
                group(ui_l, "", "", |ui| {
                    row_icon(ui, true, Some(IconKind::TextBox), "Name", |ui| {
                        ui.add(
                            crate::ui::theme::line_edit(&mut app.custom_tpl.name)
                                .margin(egui::Margin::symmetric(8, 4))
                                .desired_width(176.0),
                        );
                    });
                    row_icon(ui, false, Some(IconKind::Grid), "Pattern", |ui| {
                        let items: Vec<(PaperTemplate, &'static str)> = PaperTemplate::ALL
                            .iter()
                            .map(|&t| (t, crate::i18n::say(t.label())))
                            .collect();
                        dropdown(
                            ui,
                            "ctpl_base",
                            crate::i18n::say(app.custom_tpl.base.label()),
                            &mut app.custom_tpl.base,
                            &items,
                        );
                    });
                    row_icon(ui, false, Some(IconKind::Page), "Paper Size", |ui| {
                        let items: Vec<(PaperSize, &'static str)> = PaperSize::ALL
                            .iter()
                            .map(|&sz| (sz, crate::i18n::say(sz.label())))
                            .collect();
                        if dropdown(
                            ui,
                            "ctpl_size",
                            crate::i18n::say(app.custom_tpl.size.label()),
                            &mut app.custom_tpl.size,
                            &items,
                        ) {
                            let (w, h) = app.custom_tpl.size.dimensions_mm();
                            app.custom_tpl.custom_w = w;
                            app.custom_tpl.custom_h = h;
                        }
                    });
                    row_icon(ui, false, Some(IconKind::Ruler), "Size (W × H mm)", |ui| {
                        ui.add(
                            egui::DragValue::new(&mut app.custom_tpl.custom_h)
                                .range(40.0..=1800.0)
                                .speed(1.0)
                                .suffix(" mm"),
                        );
                        ui.label(RichText::new("×").size(12.0).color(text_muted()));
                        ui.add(
                            egui::DragValue::new(&mut app.custom_tpl.custom_w)
                                .range(40.0..=1200.0)
                                .speed(1.0)
                                .suffix(" mm"),
                        );
                    });
                    row_icon(ui, false, Some(IconKind::Ruler), "Line Step (mm)", |ui| {
                        ui.spacing_mut().slider_width = 110.0;
                        ui.add(
                            crate::ui::widgets::LiquidSlider::new(
                                &mut app.custom_tpl.line_spacing,
                                2.0..=25.0,
                            )
                            .step_by(0.5)
                            .fixed_decimals(1)
                            .suffix(" mm")
                            .width(112.0),
                        );
                    });
                    row_icon(ui, false, Some(IconKind::Palette), "Paper Color", |ui| {
                        color_swatch_row(
                            ui,
                            &mut app.custom_tpl.bg,
                            &[
                                (crate::i18n::say("White"), RgbaColor::rgb(255, 255, 255)),
                                (crate::i18n::say("Cream"), RgbaColor::rgb(252, 248, 236)),
                                (crate::i18n::say("Blue"), RgbaColor::rgb(236, 244, 255)),
                                (crate::i18n::say("Dark"), RgbaColor::rgb(30, 32, 36)),
                            ],
                        );
                        ui.menu_button(crate::i18n::say("Custom…"), |ui| {
                            let mut hsva = crate::ui::kit_widgets::Hsva::from_rgb(
                                app.custom_tpl.bg.r,
                                app.custom_tpl.bg.g,
                                app.custom_tpl.bg.b,
                                app.custom_tpl.bg.a,
                            );
                            if crate::ui::kit_widgets::color_picker(ui, &mut hsva) {
                                let c = hsva.to_color32();
                                app.custom_tpl.bg = RgbaColor::rgb(c.r(), c.g(), c.b());
                            }
                        });
                    });
                    row_icon(ui, false, Some(IconKind::Pen), "Rule Color", |ui| {
                        color_swatch_row(
                            ui,
                            &mut app.custom_tpl.line,
                            &[
                                (crate::i18n::say("Soft Blue"), RgbaColor::rgb(198, 212, 232)),
                                (crate::i18n::say("Gray"), RgbaColor::rgb(190, 194, 200)),
                                (crate::i18n::say("Teal"), RgbaColor::rgb(130, 185, 185)),
                                (crate::i18n::say("Light"), RgbaColor::rgb(95, 102, 114)),
                            ],
                        );
                        ui.menu_button(crate::i18n::say("Custom…"), |ui| {
                            let mut hsva = crate::ui::kit_widgets::Hsva::from_rgb(
                                app.custom_tpl.line.r,
                                app.custom_tpl.line.g,
                                app.custom_tpl.line.b,
                                app.custom_tpl.line.a,
                            );
                            if crate::ui::kit_widgets::color_picker(ui, &mut hsva) {
                                let c = hsva.to_color32();
                                app.custom_tpl.line = RgbaColor::rgb(c.r(), c.g(), c.b());
                            }
                        });
                    });
                });
                ui_l.add_space(10.0);
                ui_l.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if action_button(
                        ui,
                        Some(IconKind::Check),
                        if app.custom_tpl.editing_id.is_some() {
                            crate::i18n::say("Update Template")
                        } else {
                            crate::i18n::say("Save Template")
                        },
                        true,
                    )
                    .clicked()
                    {
                        let tpl = CustomPaperTemplate {
                            id: app.custom_tpl.editing_id.unwrap_or_else(Uuid::new_v4),
                            name: app.custom_tpl.name.clone(),
                            width_mm: app.custom_tpl.custom_w,
                            height_mm: app.custom_tpl.custom_h,
                            bg_color: app.custom_tpl.bg,
                            line_color: app.custom_tpl.line,
                            base_template: app.custom_tpl.base,
                            line_spacing_mm: app.custom_tpl.line_spacing,
                            margin_left_mm: 24.0,
                        };
                        if app.custom_tpl.editing_id.is_some() {
                            app.custom_tpl.store.update(tpl);
                        } else {
                            app.custom_tpl.store.create(tpl);
                        }
                        let _ = app.custom_tpl.store.save();
                        app.custom_tpl.editing_id = None;
                        app.notify("Custom paper template saved");
                    }
                    if app.custom_tpl.editing_id.is_some()
                        && action_button(
                            ui,
                            Some(IconKind::Close),
                            crate::i18n::say("Cancel"),
                            false,
                        )
                        .clicked()
                    {
                        app.custom_tpl.editing_id = None;
                    }
                });

                section_label(ui_l, "Saved Templates");
                let mut action: Option<(u8, Uuid)> = None;
                group(ui_l, "", "", |ui| {
                    if app.custom_tpl.store.templates.is_empty() {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(crate::i18n::say(
                                "No custom templates yet. Configure one above and save.",
                            ))
                            .size(FONT_SUBTITLE)
                            .color(text_muted()),
                        );
                        ui.add_space(10.0);
                    } else {
                        for (idx, t) in app.custom_tpl.store.templates.iter().enumerate() {
                            row_icon(ui, idx == 0, Some(IconKind::Page), &t.name, |ui| {
                                if crate::ui::icons::icon_button_tinted(
                                    ui,
                                    IconKind::Trash,
                                    "Delete",
                                    26.0,
                                    ACCENT_DANGER,
                                )
                                .clicked()
                                {
                                    action = Some((2, t.id));
                                }
                                if app.active_doc().is_some()
                                    && crate::ui::icons::dark_icon_button(
                                        ui,
                                        IconKind::AddPage,
                                        false,
                                        crate::i18n::say("Insert Page"),
                                        26.0,
                                    )
                                    .clicked()
                                {
                                    action = Some((1, t.id));
                                }
                                if crate::ui::icons::dark_icon_button(
                                    ui,
                                    IconKind::TextBox,
                                    false,
                                    crate::i18n::say("Edit"),
                                    26.0,
                                )
                                .clicked()
                                {
                                    action = Some((0, t.id));
                                }
                            });
                        }
                    }
                });

                if let Some((kind, id)) = action {
                    match kind {
                        0 => {
                            if let Some(t) = app
                                .custom_tpl
                                .store
                                .templates
                                .iter()
                                .find(|t| t.id == id)
                                .cloned()
                            {
                                app.custom_tpl.editing_id = Some(t.id);
                                app.custom_tpl.name = t.name;
                                app.custom_tpl.custom_w = t.width_mm;
                                app.custom_tpl.custom_h = t.height_mm;
                                app.custom_tpl.base = t.base_template;
                                app.custom_tpl.bg = t.bg_color;
                                app.custom_tpl.line = t.line_color;
                                app.custom_tpl.line_spacing = t.line_spacing_mm;
                            }
                        }
                        1 => {
                            if let Some(t) = app
                                .custom_tpl
                                .store
                                .templates
                                .iter()
                                .find(|t| t.id == id)
                                .cloned()
                                && let Some(doc) = app.open_docs.get_mut(app.active_tab)
                            {
                                let p =
                                    crate::model::custom_templates::CustomTemplateStore::build_page(
                                        &t,
                                    );
                                let idx = (doc.active_page + 1).min(doc.notebook.pages.len());
                                doc.notebook.pages.insert(idx, p);
                                doc.quadtrees.insert(idx, None);
                                doc.active_page = idx;
                                doc.notebook.touch();
                                doc.dirty = true;
                                app.notify(crate::i18n::fill(
                                    "Inserted custom page '{}'",
                                    &[&t.name],
                                ));
                            }
                        }
                        _ => {
                            app.custom_tpl.store.delete(id);
                            let _ = app.custom_tpl.store.save();
                            if app.custom_tpl.editing_id == Some(id) {
                                app.custom_tpl.editing_id = None;
                            }
                        }
                    }
                }

                // Right column: Live Paper Preview
                let ui_r = &mut cols[1];
                section_label(ui_r, "Live Paper Preview");
                let live_tpl = CustomPaperTemplate {
                    id: app.custom_tpl.editing_id.unwrap_or_else(Uuid::new_v4),
                    name: app.custom_tpl.name.clone(),
                    width_mm: app.custom_tpl.custom_w,
                    height_mm: app.custom_tpl.custom_h,
                    bg_color: app.custom_tpl.bg,
                    line_color: app.custom_tpl.line,
                    base_template: app.custom_tpl.base,
                    line_spacing_mm: app.custom_tpl.line_spacing,
                    margin_left_mm: 24.0,
                };
                super::super::widgets::card(ui_r, |ui| {
                    let preview_w = ui.available_width().max(220.0);
                    let (preview_rect, _) =
                        ui.allocate_exact_size(Vec2::new(preview_w, 480.0), egui::Sense::hover());
                    crate::ui::canvas::paper::paint_custom_paper_preview(
                        ui.painter(),
                        preview_rect.shrink(12.0),
                        &live_tpl,
                    );
                    ui.add_space(6.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::fill(
                                "{} × {} mm  ·  {}  ·  {} mm step",
                                &[
                                    &format_args!("{:.0}", live_tpl.width_mm),
                                    &format_args!("{:.0}", live_tpl.height_mm),
                                    &crate::i18n::say(live_tpl.base_template.label()),
                                    &format_args!("{:.1}", live_tpl.line_spacing_mm),
                                ],
                            ))
                            .size(FONT_SUBTITLE)
                            .color(text_secondary()),
                        );
                    });
                });
            });
        },
    );
    if out.done || out.cancel {
        app.custom_tpl.open = false;
    }
}
