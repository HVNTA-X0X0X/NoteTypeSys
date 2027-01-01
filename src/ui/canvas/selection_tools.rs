//! Step 2B canvas rendering, tools (`TextSelect`, `Eyedropper`, `FormatPainter`, `Snapshot`,
//! `Hyperlink`), lasso vector actions, and modals (`LaTeX`, `Signatures`, `Webcam`, `Cropper`,
//! `ExternalUrl` prompt, `PDFTextOverride` editor).

use crate::ui::spoken::Tip as _;
use std::collections::HashMap;

use chrono::Utc;
use egui::{
    Color32, CornerRadius, FontId, Margin, Pos2, Rect, RichText, Sense, Shape as EguiShape,
    Stroke as EguiStroke, Vec2,
};
use image::ImageEncoder as _;
use uuid::Uuid;

use crate::engine::{lasso, latex_svg, richtext, smoothing_core, webcam};
use crate::model::ink::{
    HyperlinkTarget, PageHyperlink, PageImage, PdfTextOverride, PenTool, RgbaColor, ShapeKind,
    StrokeSample, TextMarkup, TextMarkupKind, VectorShape,
};
use crate::model::signatures::SignaturePreset;
use crate::ui::state::{ActiveTool, NoteSysApp};
use crate::ui::theme::{
    ACCENT_DANGER, FONT_SUBTITLE, accent_color, accent_ink, border_subtle, text_muted,
    text_secondary,
};

pub fn paint_page_markups_and_links(
    painter: &egui::Painter,
    page_idx: usize,
    page: &crate::model::document::Page,
    layer_ctx: (&[crate::model::layers::DocLayer], Option<Uuid>),
    page_geom: (Rect, f32),
    app: &NoteSysApp,
) {
    let (layers, focus_layer_id) = layer_ctx;
    let (page_rect, px_per_mm) = page_geom;
    let to_scr = |x: f32, y: f32| {
        Pos2::new(
            page_rect.left() + x * px_per_mm,
            page_rect.top() + y * px_per_mm,
        )
    };

    if app.tools.show_annotations {
        let vis_layer = |lid: Option<Uuid>| -> bool {
            crate::model::layers::is_layer_visible(layers, focus_layer_id, lid)
        };
        // Text review markups (Highlight / Underline / Strikeout / Squiggly)
        for tm in &page.text_markups {
            if !vis_layer(tm.layer_id) {
                continue;
            }
            let op = tm.opacity.clamp(0.1, 1.0);
            let col = tm.color.to_egui().gamma_multiply(op);
            for &[x0, y0, x1, y1] in &tm.quads_mm {
                let mut r = Rect::from_two_pos(to_scr(x0, y0), to_scr(x1, y1));
                if r.height() < 2.0 {
                    r = r.expand2(egui::Vec2::new(0.0, 1.0));
                }
                match tm.kind {
                    TextMarkupKind::Highlight => {
                        painter.rect_filled(r, CornerRadius::same(2), col.gamma_multiply(0.45));
                    }
                    TextMarkupKind::Underline => {
                        painter.line_segment(
                            [
                                Pos2::new(r.left(), r.bottom() - 1.0),
                                Pos2::new(r.right(), r.bottom() - 1.0),
                            ],
                            EguiStroke::new((0.35 * px_per_mm).clamp(0.6, 6.0), col),
                        );
                    }
                    TextMarkupKind::Strikeout => {
                        painter.line_segment(
                            [
                                Pos2::new(r.left(), r.center().y),
                                Pos2::new(r.right(), r.center().y),
                            ],
                            EguiStroke::new((0.35 * px_per_mm).clamp(0.6, 6.0), col),
                        );
                    }
                    TextMarkupKind::Squiggly => {
                        let y = r.bottom() - (0.35 * px_per_mm).clamp(0.5, 2.0);
                        let step = (1.1 * px_per_mm).clamp(1.5, 10.0);
                        let amp = (0.45 * px_per_mm).clamp(0.6, 4.0);
                        let mut pts = Vec::new();
                        let mut x = r.left();
                        let mut up = true;
                        while x <= r.right() {
                            pts.push(Pos2::new(x, y + if up { -amp } else { amp }));
                            up = !up;
                            x += step;
                        }
                        if pts.len() >= 2 {
                            painter.add(EguiShape::line(
                                pts,
                                EguiStroke::new((0.35 * px_per_mm).clamp(0.6, 5.0), col),
                            ));
                        }
                    }
                }
            }
        }

        // Uncertain OCR lines highlighted during scan review
        if app.markup_ui.show_scan_review {
            let fill = RgbaColor::new(235, 160, 20, 64).to_egui();
            let edge = RgbaColor::new(215, 130, 10, 200).to_egui();
            for sp in &page.ocr_spans {
                if sp.confidence.is_finite()
                    && sp.confidence <= crate::engine::pdf_searchable::DOUBTFUL_CONFIDENCE
                {
                    let r = Rect::from_two_pos(
                        to_scr(sp.bounds.min_x, sp.bounds.min_y),
                        to_scr(sp.bounds.max_x, sp.bounds.max_y),
                    );
                    painter.rect_filled(r, CornerRadius::same(2), fill);
                    painter.rect_stroke(
                        r,
                        CornerRadius::same(2),
                        EguiStroke::new(1.0_f32, edge),
                        egui::StrokeKind::Outside,
                    );
                }
            }
        }

        // Direct inline PDF text replacement overrides
        for ov in &page.pdf_text_overrides {
            if !vis_layer(ov.layer_id) {
                continue;
            }
            let r = Rect::from_two_pos(
                to_scr(ov.rect_mm[0], ov.rect_mm[1]),
                to_scr(ov.rect_mm[2], ov.rect_mm[3]),
            );
            painter.rect_filled(r, CornerRadius::same(2), ov.bg_color.to_egui());
            let fpx = (ov.font_size_pt * 0.3527 * px_per_mm).clamp(1.5, 220.0);
            let clip_p = painter.with_clip_rect(r.intersect(painter.clip_rect()));
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = (r.width() - (1.0 * px_per_mm).max(1.0)).max(4.0);
            let font_id = if ov.bold {
                FontId::new(fpx, egui::FontFamily::Name("semibold".into()))
            } else {
                FontId::proportional(fpx)
            };
            job.append(
                &ov.replacement_text,
                0.0,
                egui::TextFormat {
                    font_id,
                    color: ov.color.to_egui(),
                    italics: ov.italic,
                    ..Default::default()
                },
            );
            let galley = clip_p.layout_job(job);
            let pos = Pos2::new(
                r.left() + (0.5 * px_per_mm).max(0.5),
                if ov.replacement_text.contains('\n') {
                    r.top() + (0.4 * px_per_mm).max(0.5)
                } else {
                    (r.center().y - galley.size().y * 0.5).max(r.top())
                },
            );
            clip_p.galley(pos, galley, ov.color.to_egui());
        }

        // Custom interactive page / external hyperlinks
        let show_boxes = app.tools.active_tool == ActiveTool::Hyperlink;
        for hl in &page.hyperlinks {
            if !vis_layer(hl.layer_id) {
                continue;
            }
            let r = Rect::from_two_pos(
                to_scr(hl.rect_mm[0], hl.rect_mm[1]),
                to_scr(hl.rect_mm[2], hl.rect_mm[3]),
            );
            let stroke_col = if show_boxes {
                accent_color()
            } else {
                accent_color().gamma_multiply(0.35)
            };
            painter.rect_stroke(
                r,
                CornerRadius::same(2),
                EguiStroke::new(1.2_f32, stroke_col),
                egui::StrokeKind::Outside,
            );
            if show_boxes && !hl.label.is_empty() {
                painter.text(
                    Pos2::new(r.left(), r.top() - 2.0),
                    egui::Align2::LEFT_BOTTOM,
                    &hl.label,
                    FontId::proportional(10.0),
                    accent_ink(),
                );
            }
        }
    }

    super::snip::paint(painter, app, page, to_scr);

    // Active TextSelect highlight quads / drag rectangle
    if let Some((dp_idx, a, b)) = app.text_select.drag
        && dp_idx == page_idx
    {
        let r = Rect::from_two_pos(to_scr(a.0, a.1), to_scr(b.0, b.1));
        painter.rect_filled(
            r,
            CornerRadius::same(4),
            accent_color().gamma_multiply(0.18),
        );
        painter.rect_stroke(
            r,
            CornerRadius::same(4),
            EguiStroke::new(1.4_f32, accent_color()),
            egui::StrokeKind::Outside,
        );
    } else if let Some((sp_idx, _)) = app.text_select.rect
        && sp_idx == page_idx
    {
        let acc = accent_color();
        for &[x0, y0, x1, y1] in &app.text_select.selected_quads {
            let r = Rect::from_two_pos(to_scr(x0, y0), to_scr(x1, y1));
            painter.rect_filled(r, CornerRadius::same(2), acc.gamma_multiply(0.26));
            painter.rect_stroke(
                r,
                CornerRadius::same(2),
                EguiStroke::new(0.8_f32, acc.gamma_multiply(0.55)),
                egui::StrokeKind::Inside,
            );
        }
    }
}

pub fn handle_hyperlink_click_if_any(
    app: &mut NoteSysApp,
    tab_idx: usize,
    page_idx: usize,
    x_mm: f32,
    y_mm: f32,
) -> bool {
    let target = app
        .open_docs
        .get(tab_idx)
        .and_then(|d| d.notebook.pages.get(page_idx))
        .and_then(|p| {
            p.hyperlinks
                .iter()
                .find(|h| {
                    x_mm >= h.rect_mm[0]
                        && x_mm <= h.rect_mm[2]
                        && y_mm >= h.rect_mm[1]
                        && y_mm <= h.rect_mm[3]
                })
                .map(|h| h.target.clone())
        });
    match target {
        Some(HyperlinkTarget::Page(target_p)) => {
            if let Some(doc) = app.open_docs.get_mut(tab_idx) {
                let max_p = doc.notebook.pages.len().saturating_sub(1);
                doc.go_to_page(target_p.min(max_p));
            }
            true
        }
        Some(HyperlinkTarget::ExternalUrl(url)) => {
            // Mandatory external-link security confirmation prompt.
            app.pending_external_url = Some(url);
            true
        }
        None => false,
    }
}

pub fn handle_step2b_tool_input(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    tab_idx: usize,
    page_rects: &[(usize, Rect)],
    px_per_mm: f32,
    response: &egui::Response,
) {
    let tool = if app.translate_ui.pick_mode {
        ActiveTool::TextSelect
    } else {
        app.tools.active_tool
    };
    let to_mm = |p: Pos2| -> Option<(usize, f32, f32)> {
        page_rects
            .iter()
            .find(|(_, r)| r.contains(p))
            .map(|(i, r)| {
                (
                    *i,
                    (p.x - r.left()) / px_per_mm,
                    (p.y - r.top()) / px_per_mm,
                )
            })
    };

    match tool {
        ActiveTool::Eyedropper => {
            if response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
                && let Some((p_idx, x, y)) = to_mm(pos)
            {
                let sampled = {
                    let page = &app.open_docs[tab_idx].notebook.pages[p_idx];
                    page.shapes
                        .iter()
                        .rev()
                        .find(|s| s.aabb().contains_point(x, y))
                        .map(|s| s.stroke_color)
                        .or_else(|| {
                            page.strokes
                                .iter()
                                .rev()
                                .find(|s| s.aabb.contains_point(x, y))
                                .map(|s| s.color)
                        })
                        .or_else(|| {
                            page.text_markups
                                .iter()
                                .rev()
                                .find(|t| t.aabb().contains_point(x, y))
                                .map(|t| t.color)
                        })
                        .or_else(|| {
                            page.sticky_notes
                                .iter()
                                .rev()
                                .find(|n| n.aabb().contains_point(x, y))
                                .map(|n| n.color)
                        })
                        .unwrap_or_else(|| page.theme.bg_color())
                };
                let idx = app
                    .tools
                    .pen_color_idx
                    .min(app.tools.pen_colors.len().saturating_sub(1));
                app.tools.pen_colors[idx] = sampled;
                app.tools.hex_input = sampled.to_hex();
                app.notify(crate::i18n::fill("Sampled {}", &[&sampled.to_hex()]));
            }
        }
        ActiveTool::FormatPainter => {
            if response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
                && let Some((p_idx, x, y)) = to_mm(pos)
            {
                if let Some(style) = app.shape_style.format_painter {
                    let doc = &mut app.open_docs[tab_idx];
                    let page = &mut doc.notebook.pages[p_idx];
                    let mut changed = false;
                    if let Some(sh) = page
                        .shapes
                        .iter_mut()
                        .rev()
                        .find(|s| s.aabb().contains_point(x, y))
                    {
                        sh.stroke_color = style.0;
                        sh.fill_color = style.1;
                        sh.stroke_width_mm = style.2;
                        sh.dash = style.3;
                        sh.hatch = style.4;
                        sh.start_arrow = style.5;
                        sh.end_arrow = style.6;
                        sh.opacity = style.7;
                        changed = true;
                    } else if let Some(st) = page
                        .strokes
                        .iter_mut()
                        .rev()
                        .find(|s| s.aabb.contains_point(x, y))
                    {
                        st.color = style.0;
                        st.base_width_mm = style.2;
                        changed = true;
                    } else if let Some(tm) = page
                        .text_markups
                        .iter_mut()
                        .rev()
                        .find(|t| t.aabb().contains_point(x, y))
                    {
                        tm.color = style.0;
                        tm.opacity = style.7;
                        changed = true;
                    }
                    if changed {
                        page.bump_dirty();
                        doc.dirty = true;
                        app.notify("Applied copied formatting");
                    }
                } else {
                    let page = &app.open_docs[tab_idx].notebook.pages[p_idx];
                    if let Some(sh) = page
                        .shapes
                        .iter()
                        .rev()
                        .find(|s| s.aabb().contains_point(x, y))
                    {
                        app.shape_style.format_painter = Some((
                            sh.stroke_color,
                            sh.fill_color,
                            sh.stroke_width_mm,
                            sh.dash,
                            sh.hatch,
                            sh.start_arrow,
                            sh.end_arrow,
                            sh.opacity,
                        ));
                        app.notify("Copied shape style — click target to paste");
                    } else if let Some(st) = page
                        .strokes
                        .iter()
                        .rev()
                        .find(|s| s.aabb.contains_point(x, y))
                    {
                        app.shape_style.format_painter = Some((
                            st.color,
                            None,
                            st.base_width_mm,
                            app.shape_style.dash,
                            app.shape_style.hatch,
                            app.shape_style.start_arrow,
                            app.shape_style.end_arrow,
                            1.0,
                        ));
                        app.notify("Copied stroke style — click target to paste");
                    } else if let Some(tm) = page
                        .text_markups
                        .iter()
                        .rev()
                        .find(|t| t.aabb().contains_point(x, y))
                    {
                        app.shape_style.format_painter = Some((
                            tm.color,
                            None,
                            0.6,
                            app.shape_style.dash,
                            app.shape_style.hatch,
                            app.shape_style.start_arrow,
                            app.shape_style.end_arrow,
                            tm.opacity,
                        ));
                        app.notify("Copied markup style — click target to paste");
                    }
                }
            }
        }
        ActiveTool::TextSelect | ActiveTool::Snapshot | ActiveTool::Hyperlink => {
            let drag_started = response.drag_started();
            let dragged = response.dragged();
            let drag_stopped = response.drag_stopped();
            if drag_started
                // Where it was pressed, not where the movement was noticed.
                && let Some(pos) = ctx.input(|i| i.pointer.press_origin())
                && let Some((p_idx, x, y)) = to_mm(pos)
            {
                app.text_select.drag = Some((p_idx, (x, y), (x, y)));
                app.text_select.snip = None;
            }
            // In a slow frame all of it can happen at once.
            if (dragged || drag_stopped)
                && let Some(pos) = ctx.input(|i| i.pointer.latest_pos())
                && let Some((dp_idx, a, _)) = app.text_select.drag
                && let Some((_, r)) = page_rects.iter().find(|(idx, _)| *idx == dp_idx)
            {
                let x = ((pos.x - r.left()) / px_per_mm).max(0.0);
                let y = ((pos.y - r.top()) / px_per_mm).max(0.0);
                app.text_select.drag = Some((dp_idx, a, (x, y)));
            }
            if drag_stopped && let Some((p_idx, a, b)) = app.text_select.drag.take() {
                let rect_mm = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
                if (rect_mm[2] - rect_mm[0]) < 2.0 && (rect_mm[3] - rect_mm[1]) < 2.0 {
                    return;
                }
                match tool {
                    ActiveTool::Hyperlink => {
                        app.hyperlink_draft = Some((
                            p_idx,
                            rect_mm,
                            1,
                            "https://".to_string(),
                            crate::i18n::say("Link").to_string(),
                        ));
                    }
                    ActiveTool::TextSelect if app.translate_ui.pick_mode => {
                        app.translate_ui.pick_mode = false;
                        app.text_select.rect = None;
                        app.text_select.selected_quads.clear();
                        super::snip::translate(ctx, app, tab_idx, p_idx, rect_mm);
                    }
                    ActiveTool::TextSelect => {
                        let page = &app.open_docs[tab_idx].notebook.pages[p_idx];
                        let has_ocr = !page.ocr_spans.is_empty();
                        let (mut parts, mut quads) = super::snip::printed_text(page, rect_mm);
                        if parts.is_empty() && has_ocr {
                            for sp in &page.ocr_spans {
                                let (min_x, min_y, max_x, max_y) = (
                                    sp.bounds.min_x,
                                    sp.bounds.min_y,
                                    sp.bounds.max_x,
                                    sp.bounds.max_y,
                                );
                                if max_x >= rect_mm[0]
                                    && min_x <= rect_mm[2]
                                    && max_y >= rect_mm[1]
                                    && min_y <= rect_mm[3]
                                {
                                    let t = sp.text.trim();
                                    if !t.is_empty() {
                                        parts.push(t.to_string());
                                        quads.push([min_x, min_y, max_x, max_y]);
                                    }
                                }
                            }
                        }
                        if quads.is_empty() {
                            quads.push(rect_mm);
                        }
                        let joined = parts.join(" ");
                        app.text_select.selected_text = joined;
                        app.text_select.selected_quads = quads;
                        app.text_select.rect = Some((p_idx, rect_mm));
                    }
                    ActiveTool::Snapshot => {
                        super::snip::start(ctx, app, tab_idx, p_idx, rect_mm);
                    }
                    _ => {}
                }
            } else if tool == ActiveTool::Hyperlink
                && response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
                && let Some((p_idx, x, y)) = to_mm(pos)
            {
                handle_hyperlink_click_if_any(app, tab_idx, p_idx, x, y);
            } else if tool == ActiveTool::TextSelect
                && response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
                && let Some((p_idx, x, y)) = to_mm(pos)
                && let Some(ov) = app.open_docs[tab_idx].notebook.pages[p_idx]
                    .pdf_text_overrides
                    .iter()
                    .rev()
                    .find(|o| {
                        let [x0, y0, x1, y1] = o.rect_mm;
                        x >= x0.min(x1) && x <= x0.max(x1) && y >= y0.min(y1) && y <= y0.max(y1)
                    })
                    .cloned()
            {
                app.text_select.editing_override = Some(crate::ui::state::OverrideDraft {
                    page_index: p_idx,
                    existing_id: Some(ov.id),
                    rect_mm: ov.rect_mm,
                    original_text: ov.original_text,
                    replacement_text: ov.replacement_text,
                    font_size_pt: ov.font_size_pt,
                    bold: ov.bold,
                    italic: ov.italic,
                    color: ov.color,
                });
            }
        }
        _ => {}
    }
}

pub fn show_lasso_step2b_buttons(
    ui: &mut egui::Ui,
    app: &mut NoteSysApp,
    tab_idx: usize,
    p_idx: usize,
) {
    let has_strokes = !app.open_docs[tab_idx].lasso.stroke_ids.is_empty();
    if !has_strokes {
        return;
    }
    ui.separator();
    if ui
        .small_button(crate::i18n::say("Group"))
        .tip("Group selected strokes")
        .clicked()
    {
        let doc = &mut app.open_docs[tab_idx];
        doc.push_undo_snapshot(p_idx);
        if lasso::group_selected_strokes(&mut doc.notebook.pages[p_idx], &doc.lasso).is_some() {
            doc.dirty = true;
            app.notify("Grouped strokes");
        }
    }
    if ui.small_button(crate::i18n::say("Ungroup")).clicked() {
        let doc = &mut app.open_docs[tab_idx];
        doc.push_undo_snapshot(p_idx);
        if lasso::ungroup_selected_strokes(&mut doc.notebook.pages[p_idx], &doc.lasso) {
            doc.dirty = true;
            app.notify("Ungrouped strokes");
        }
    }
    if ui
        .small_button(crate::i18n::say("Simplify"))
        .tip("RDP vector point simplify")
        .clicked()
    {
        let doc = &mut app.open_docs[tab_idx];
        doc.push_undo_snapshot(p_idx);
        let ids = doc.lasso.stroke_ids.clone();
        for s in &mut doc.notebook.pages[p_idx].strokes {
            if ids.contains(&s.id) {
                let smp = smoothing_core::rdp_simplify(&s.samples, 0.35);
                s.samples = std::sync::Arc::new(smp);
                s.recompute_aabb();
            }
        }
        doc.invalidate_quadtree(p_idx);
        doc.notebook.pages[p_idx].bump_ink();
        doc.dirty = true;
    }
    if ui
        .small_button(crate::i18n::say("Smooth"))
        .tip("Chaikin stroke smooth")
        .clicked()
    {
        let doc = &mut app.open_docs[tab_idx];
        doc.push_undo_snapshot(p_idx);
        let ids = doc.lasso.stroke_ids.clone();
        for s in &mut doc.notebook.pages[p_idx].strokes {
            if ids.contains(&s.id) {
                let smp = smoothing_core::chaikin_smooth(&s.samples, 2);
                s.samples = std::sync::Arc::new(smp);
                s.recompute_aabb();
            }
        }
        doc.invalidate_quadtree(p_idx);
        doc.notebook.pages[p_idx].bump_ink();
        doc.dirty = true;
    }
    if ui
        .small_button(crate::i18n::say("Outline"))
        .tip("Convert stroke to filled Polygon outline")
        .clicked()
    {
        let doc = &mut app.open_docs[tab_idx];
        doc.push_undo_snapshot(p_idx);
        let ids = doc.lasso.stroke_ids.clone();
        let mut created = Vec::new();
        for s in &doc.notebook.pages[p_idx].strokes {
            if ids.contains(&s.id) {
                let poly = smoothing_core::stroke_to_outline_polygon(s);
                if poly.len() >= 3 {
                    created.push(VectorShape::simple(
                        ShapeKind::Polygon,
                        poly,
                        s.color,
                        Some(s.color),
                        0.3,
                    ));
                }
            }
        }
        let n = created.len();
        doc.notebook.pages[p_idx].shapes.extend(created);
        doc.notebook.pages[p_idx].bump_shape();
        doc.dirty = true;
        app.notify(crate::i18n::fill(
            "Outlined {n} stroke(s) to polygon",
            &[&n],
        ));
    }
}

pub fn show_step2b_modals(ctx: &egui::Context, app: &mut NoteSysApp) {
    super::snip::show(ctx, app);
    use crate::ui::icons::IconKind;
    use crate::ui::widgets::{
        action_button, action_button_colored, full_width_button, group, row_icon, section_label,
        segmented, settings_sheet,
    };

    // 1. Floating Text Select Action Bar (borderless Mica pill, zero Window chrome)
    if let Some((p_idx, rect_mm)) = app.text_select.rect {
        let mut close_sel = false;
        let mut add_markup: Option<TextMarkupKind> = None;
        let area = egui::Area::new(egui::Id::unique("step2b_text_select_bar"))
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(Pos2::new(
                ctx.content_rect().center().x,
                ctx.content_rect().bottom() - 72.0,
            ))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                crate::ui::surfaces::frame(
                    ui,
                    18,
                    crate::ui::surfaces::Elevation::Pill,
                    Margin::symmetric(12, 8),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if action_button(
                                ui,
                                Some(IconKind::Highlighter),
                                crate::i18n::say("Highlight"),
                                false,
                            )
                            .clicked()
                            {
                                add_markup = Some(TextMarkupKind::Highlight);
                            }
                            if action_button(ui, None, crate::i18n::say("Underline"), false)
                                .clicked()
                            {
                                add_markup = Some(TextMarkupKind::Underline);
                            }
                            if action_button(ui, None, crate::i18n::say("Strike"), false).clicked()
                            {
                                add_markup = Some(TextMarkupKind::Strikeout);
                            }
                            if action_button(ui, None, crate::i18n::say("Squiggly"), false)
                                .clicked()
                            {
                                add_markup = Some(TextMarkupKind::Squiggly);
                            }
                            ui.separator();
                            if action_button(
                                ui,
                                Some(IconKind::Copy),
                                crate::i18n::say("Copy"),
                                false,
                            )
                            .clicked()
                            {
                                ctx.copy_text(app.text_select.selected_text.clone());
                                app.notify("Copied text");
                            }
                            if action_button(
                                ui,
                                Some(IconKind::Copy),
                                crate::i18n::say("Clean"),
                                false,
                            )
                            .clicked()
                            {
                                let cleaned =
                                    richtext::clean_extracted_text(&app.text_select.selected_text);
                                ctx.copy_text(cleaned);
                                app.notify("Copied cleaned text");
                            }
                            if action_button(
                                ui,
                                Some(IconKind::Link),
                                crate::i18n::say("Link"),
                                false,
                            )
                            .tip("Copy a link to this passage")
                            .clicked()
                            {
                                let id = app.open_docs[app.active_tab].notebook.id;
                                let uri = crate::engine::win_shell::build_page_uri(id, p_idx + 1);
                                let text =
                                    app.text_select.selected_text.replace(['[', ']', '\n'], " ");
                                let name: String = text.trim().chars().take(60).collect();
                                ctx.copy_text(format!("[{name}]({uri}?y={:.0})", rect_mm[1]));
                                app.notify("Link copied. Paste it into a page of Knowledge");
                            }
                            if action_button(
                                ui,
                                Some(IconKind::Translate),
                                crate::i18n::say("Translate"),
                                true,
                            )
                            .clicked()
                            {
                                let tab = app.active_tab;
                                super::snip::translate(ctx, app, tab, p_idx, rect_mm);
                            }
                            if action_button(
                                ui,
                                Some(IconKind::TextBox),
                                crate::i18n::say("Edit"),
                                false,
                            )
                            .clicked()
                            {
                                let orig = app.text_select.selected_text.clone();
                                if !orig.trim().is_empty()
                                    && let Some(first) = app.text_select.selected_quads.first()
                                {
                                    let rect_mm = app.text_select.selected_quads.iter().fold(
                                        *first,
                                        |acc, q| {
                                            [
                                                acc[0].min(q[0]),
                                                acc[1].min(q[1]),
                                                acc[2].max(q[2]),
                                                acc[3].max(q[3]),
                                            ]
                                        },
                                    );
                                    let bg_dark =
                                        app.open_docs[app.active_tab].notebook.pages[p_idx].theme
                                            == crate::model::document::PaperTheme::Dark;
                                    let ink_col = if bg_dark {
                                        RgbaColor::rgb(235, 238, 245)
                                    } else {
                                        RgbaColor::rgb(20, 22, 26)
                                    };
                                    let est_pt = ((first[3] - first[1]).abs() * (72.0 / 25.4)
                                        / 1.28)
                                        .clamp(6.0, 72.0);
                                    app.text_select.editing_override =
                                        Some(crate::ui::state::OverrideDraft {
                                            page_index: p_idx,
                                            existing_id: None,
                                            rect_mm,
                                            original_text: orig.clone(),
                                            replacement_text: orig,
                                            font_size_pt: est_pt,
                                            bold: false,
                                            italic: false,
                                            color: ink_col,
                                        });
                                } else {
                                    app.notify("Select text in the PDF to edit.");
                                }
                            }
                            if action_button(
                                ui,
                                Some(IconKind::Bookmark),
                                crate::i18n::say("Define"),
                                false,
                            )
                            .clicked()
                            {
                                let first_word = app
                                    .text_select
                                    .selected_text
                                    .split_whitespace()
                                    .next()
                                    .unwrap_or("")
                                    .to_string();
                                app.drawer_tools.dict_lookup_query = first_word;
                                app.drawer_tools.dict_lookup_open = true;
                            }
                            if crate::ui::icons::dark_icon_button(
                                ui,
                                IconKind::Close,
                                false,
                                crate::i18n::say("Close"),
                                28.0,
                            )
                            .clicked()
                            {
                                close_sel = true;
                            }
                        });
                    },
                );
            });
        crate::ui::motion::pop_layer(
            ctx,
            area.response.layer_id,
            egui::Id::unique("text_sel_bar_pop"),
            Pos2::new(
                ctx.content_rect().center().x,
                ctx.content_rect().bottom() - 72.0,
            ),
            0.94,
        );
        if let Some(kind) = add_markup
            && let Some(doc) = app.open_docs.get_mut(app.active_tab)
        {
            doc.push_undo_snapshot(p_idx);
            let quads = if app.text_select.selected_quads.is_empty() {
                vec![rect_mm]
            } else {
                app.text_select.selected_quads.clone()
            };
            let color = match kind {
                TextMarkupKind::Highlight => RgbaColor::rgb(255, 224, 0),
                TextMarkupKind::Underline => RgbaColor::rgb(0, 122, 255),
                TextMarkupKind::Strikeout => RgbaColor::rgb(229, 69, 58),
                TextMarkupKind::Squiggly => RgbaColor::rgb(52, 199, 89),
            };
            doc.notebook.pages[p_idx].text_markups.push(TextMarkup {
                id: Uuid::new_v4(),
                kind,
                quads_mm: quads,
                color,
                opacity: 1.0,
                text_excerpt: app.text_select.selected_text.clone(),
                note: String::new(),
                author: String::new(),
                created_at: Utc::now(),
                replies: Vec::new(),
                layer_id: None,
                custom_fields: HashMap::new(),
            });
            doc.notebook.pages[p_idx].bump_dirty();
            doc.notebook.touch();
            doc.dirty = true;
            close_sel = true;
        }
        if close_sel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.text_select.rect = None;
            app.text_select.selected_quads.clear();
        }
    }

    // 2. Direct PDF Text Replacement Sheet
    if let Some(mut draft) = app.text_select.editing_override.clone() {
        let mut save = false;
        let mut remove_edit = false;
        let p_idx = draft.page_index;
        let out = settings_sheet(
            ctx,
            "edit_pdf_text_sheet",
            "Edit PDF Text",
            "Apply",
            480.0,
            460.0,
            |ui| {
                section_label(ui, "Replacement text");
                ui.label(crate::i18n::say("PDF export replaces editable text. The notebook keeps the original for undo; use redaction for sensitive content."));

                ui.add(
                    egui::TextEdit::multiline(&mut draft.replacement_text)
                        .desired_rows(4)
                        .desired_width(ui.available_width()),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::i18n::say("Size"));
                    ui.add(
                        egui::DragValue::new(&mut draft.font_size_pt)
                            .range(4.0..=144.0)
                            .speed(0.5)
                            .max_decimals(1)
                            .suffix(" pt"),
                    );
                    if crate::ui::widgets::tool_chip(ui, crate::i18n::say("Bold"), draft.bold)
                        .clicked()
                    {
                        draft.bold = !draft.bold;
                    }
                    if crate::ui::widgets::tool_chip(ui, crate::i18n::say("Italic"), draft.italic)
                        .clicked()
                    {
                        draft.italic = !draft.italic;
                    }
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::i18n::say("Ink color"));
                    let swatches = [
                        (RgbaColor::rgb(20, 22, 26), crate::i18n::say("Black")),
                        (RgbaColor::rgb(96, 102, 112), crate::i18n::say("Gray")),
                        (RgbaColor::rgb(24, 62, 148), crate::i18n::say("Navy")),
                        (RgbaColor::rgb(184, 34, 34), crate::i18n::say("Red")),
                        (RgbaColor::rgb(22, 122, 58), crate::i18n::say("Green")),
                    ];
                    for (col, label) in swatches {
                        let chosen = draft.color.r == col.r
                            && draft.color.g == col.g
                            && draft.color.b == col.b;
                        let (sr, resp) = ui.allocate_exact_size(
                            egui::Vec2::splat(crate::ui::grid::COMPACT),
                            egui::Sense::click(),
                        );
                        let center = sr.center();
                        ui.painter().circle_filled(center, 8.0, col.to_egui());
                        ui.painter().circle_stroke(
                            center,
                            if chosen { 11.0 } else { 8.0 },
                            EguiStroke::new(
                                if chosen { 2.0_f32 } else { 1.0_f32 },
                                if chosen {
                                    accent_color()
                                } else if resp.hovered() {
                                    crate::ui::theme::text_primary()
                                } else {
                                    border_subtle()
                                },
                            ),
                        );
                        if resp.tip(label).clicked() {
                            draft.color = col;
                        }
                    }
                });
                ui.add_space(8.0);
                if full_width_button(
                    ui,
                    Some(IconKind::Check),
                    crate::i18n::say("Apply Replacement"),
                    true,
                    false,
                )
                .clicked()
                {
                    save = true;
                }
                if draft.existing_id.is_some() {
                    ui.add_space(6.0);
                    if crate::ui::widgets::tool_chip(ui, crate::i18n::say("Remove edit"), false)
                        .clicked()
                    {
                        remove_edit = true;
                    }
                }
            },
        );
        if remove_edit
            && let Some(id) = draft.existing_id
            && let Some(doc) = app.open_docs.get_mut(app.active_tab)
        {
            doc.push_undo_snapshot(p_idx);
            doc.notebook.pages[p_idx]
                .pdf_text_overrides
                .retain(|old| old.id != id);
            doc.notebook.pages[p_idx].bump_dirty();
            doc.notebook.touch();
            doc.dirty = true;
            app.text_select.editing_override = None;
        } else if (out.done || save)
            && let Some(doc) = app.open_docs.get_mut(app.active_tab)
        {
            doc.push_undo_snapshot(p_idx);
            let bg = doc.notebook.pages[p_idx].theme.bg_color();
            let edits = &mut doc.notebook.pages[p_idx].pdf_text_overrides;
            if let Some(eid) = draft.existing_id {
                edits.retain(|old| old.id != eid);
            } else {
                edits.retain(|old| old.rect_mm != draft.rect_mm);
            }
            edits.push(PdfTextOverride {
                id: draft.existing_id.unwrap_or_else(Uuid::new_v4),
                rect_mm: draft.rect_mm,
                original_text: draft.original_text,
                replacement_text: draft.replacement_text,
                font_size_pt: draft.font_size_pt.clamp(3.0, 220.0),
                bold: draft.bold,
                italic: draft.italic,
                color: draft.color,
                bg_color: bg,
                layer_id: None,
            });
            doc.notebook.pages[p_idx].bump_dirty();
            doc.notebook.touch();
            doc.dirty = true;
            app.text_select.editing_override = None;
        } else if out.cancel {
            app.text_select.editing_override = None;
        } else {
            app.text_select.editing_override = Some(draft);
        }
    }

    // 3. Hyperlink Creator Sheet
    if let Some((p_idx, rect_mm, mut kind_idx, mut val, mut label)) = app.hyperlink_draft.clone() {
        let mut save = false;
        let out = settings_sheet(
            ctx,
            "insert_hyperlink_sheet",
            "Insert Hyperlink",
            "Done",
            480.0,
            380.0,
            |ui| {
                section_label(ui, "Link Target");
                group(ui, "", "", |ui| {
                    row_icon(ui, true, Some(IconKind::Bookmark), "Destination", |ui| {
                        segmented(
                            ui,
                            &mut kind_idx,
                            &[
                                (0u8, crate::i18n::say("Page Number")),
                                (1u8, crate::i18n::say("External URL")),
                            ],
                        );
                    });
                    row_icon(ui, false, Some(IconKind::TextBox), "Label", |ui| {
                        ui.add(crate::ui::theme::line_edit(&mut label).desired_width(220.0));
                    });
                    row_icon(
                        ui,
                        false,
                        Some(IconKind::Page),
                        if kind_idx == 0 {
                            crate::i18n::say("Page (1..N)")
                        } else {
                            "URL"
                        },
                        |ui| {
                            ui.add(crate::ui::theme::line_edit(&mut val).desired_width(220.0));
                        },
                    );
                });
                ui.add_space(10.0);
                if full_width_button(
                    ui,
                    Some(IconKind::Check),
                    crate::i18n::say("Create Link"),
                    true,
                    false,
                )
                .clicked()
                {
                    save = true;
                }
            },
        );
        if (out.done || save)
            && let Some(doc) = app.open_docs.get_mut(app.active_tab)
        {
            let target = if kind_idx == 0 {
                HyperlinkTarget::Page(val.trim().parse::<usize>().unwrap_or(1).saturating_sub(1))
            } else {
                HyperlinkTarget::ExternalUrl(val.trim().to_string())
            };
            doc.push_undo_snapshot(p_idx);
            doc.notebook.pages[p_idx].hyperlinks.push(PageHyperlink {
                id: Uuid::new_v4(),
                rect_mm,
                label,
                target,
                layer_id: None,
            });
            doc.notebook.pages[p_idx].bump_dirty();
            doc.notebook.touch();
            doc.dirty = true;
            app.hyperlink_draft = None;
        } else if out.cancel {
            app.hyperlink_draft = None;
        } else {
            app.hyperlink_draft = Some((p_idx, rect_mm, kind_idx, val, label));
        }
    }

    // 4. External Hyperlink Confirmation Sheet
    if let Some(url) = app.pending_external_url.clone() {
        let mut allow = false;
        let out = settings_sheet(
            ctx,
            "external_link_sheet",
            "External Link",
            "Cancel",
            480.0,
            300.0,
            |ui| {
                group(ui, "Destination", "Only open links you trust.", |ui| {
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(RichText::new(&url).monospace().color(accent_ink()))
                            .wrap(),
                    );
                    ui.add_space(8.0);
                });
                ui.add_space(10.0);
                if full_width_button(
                    ui,
                    Some(IconKind::Export),
                    crate::i18n::say("Open in Browser"),
                    true,
                    false,
                )
                .clicked()
                {
                    allow = true;
                }
            },
        );
        if allow {
            if !crate::ui::cloud_page::safe_open_url(ctx, &url) {
                app.notify("Blocked unsafe link scheme (only http/https/mailto/tel are allowed)");
            }
            app.pending_external_url = None;
        } else if out.done || out.cancel {
            app.pending_external_url = None;
        }
    }

    // 5. LaTeX Equation Editor Sheet
    if app.media_modals.latex_open {
        let mut insert_eq = false;
        let mut copy_page_tex = false;
        let out = settings_sheet(
            ctx,
            "latex_editor_sheet",
            "LaTeX Equation",
            "Done",
            540.0,
            440.0,
            |ui| {
                section_label(ui, "Expression");
                ui.add(
                    egui::TextEdit::multiline(&mut app.media_modals.latex_input)
                        .desired_rows(3)
                        .desired_width(ui.available_width()),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (lbl, snippet) in [
                        (crate::i18n::say("Frac"), r"\frac{a}{b}"),
                        (crate::i18n::say("Sqrt"), r"\sqrt{x^2 + y^2}"),
                        (crate::i18n::say("Sum"), r"\sum_{i=1}^{n} x_i"),
                        ("Int", r"\int_{a}^{b} f(x)\,dx"),
                        ("Matrix", r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}"),
                    ] {
                        if action_button(ui, None, lbl, false).clicked() {
                            app.media_modals.latex_input.push(' ');
                            app.media_modals.latex_input.push_str(snippet);
                        }
                    }
                });
                if let Some(err) = &app.media_modals.latex_error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).size(FONT_SUBTITLE).color(ACCENT_DANGER));
                }
                ui.add_space(10.0);
                if full_width_button(
                    ui,
                    Some(IconKind::Grid),
                    crate::i18n::say("Render & Insert Equation"),
                    true,
                    false,
                )
                .clicked()
                {
                    insert_eq = true;
                }
                ui.add_space(6.0);
                if full_width_button(
                    ui,
                    Some(IconKind::Page),
                    crate::i18n::say("Full Page notes2latex (.tex Review & Export)…"),
                    false,
                    false,
                )
                .clicked()
                {
                    copy_page_tex = true;
                }
            },
        );
        if copy_page_tex {
            app.media_modals.latex_open = false;
            open_notes2latex_sheet(ctx, app);
        }
        if insert_eq {
            let color = app.tools.active_pen_color();
            let repaired_res = latex_svg::repair_and_validate_latex(&app.media_modals.latex_input)
                .and_then(|clean| {
                    app.media_modals.latex_input = clean;
                    latex_svg::rasterize_latex_to_png(&app.media_modals.latex_input, color, 2.0)
                });
            match repaired_res {
                Ok((png, pw, ph)) => {
                    if let Some(doc) = app.open_docs.get_mut(app.active_tab) {
                        let p_idx = app
                            .media_modals
                            .editing_latex_image
                            .map(|x| x.0)
                            .unwrap_or(doc.active_page);
                        doc.push_undo_snapshot(p_idx);
                        let key = format!("latex_{}.png", Uuid::new_v4());
                        doc.assets.files.insert(key.clone(), png);
                        let w_mm = (pw as f32 / 6.0).clamp(18.0, 140.0);
                        let h_mm = (w_mm * (ph as f32 / pw.max(1) as f32)).max(8.0);
                        if let Some((_, img_id)) = app.media_modals.editing_latex_image.take()
                            && let Some(ex) = doc.notebook.pages[p_idx]
                                .images
                                .iter_mut()
                                .find(|i| i.id == img_id)
                        {
                            let old_name = std::mem::replace(&mut ex.asset_name, key);
                            ex.width = w_mm;
                            ex.height = h_mm;
                            ex.latex_source = Some(app.media_modals.latex_input.clone());
                            doc.forget_image(&old_name);
                        } else {
                            doc.notebook.pages[p_idx].images.push(PageImage {
                                id: Uuid::new_v4(),
                                asset_name: key,
                                x: 35.0,
                                y: 40.0,
                                width: w_mm,
                                height: h_mm,
                                latex_source: Some(app.media_modals.latex_input.clone()),
                                ..Default::default()
                            });
                        }
                        doc.notebook.pages[p_idx].bump_dirty();
                        doc.notebook.touch();
                        doc.dirty = true;
                    }
                    app.media_modals.latex_error = None;
                    app.media_modals.latex_open = false;
                }
                Err(e) => app.media_modals.latex_error = Some(crate::i18n::heard(&e).into_owned()),
            }
        } else if out.done || out.cancel {
            app.media_modals.latex_open = false;
            app.media_modals.editing_latex_image = None;
        }
    }

    // 6. Custom Signatures Library Sheet
    if app.signatures_ui.open {
        let mut stamp_idx: Option<usize> = None;
        let mut del_idx: Option<usize> = None;
        let out = settings_sheet(
            ctx,
            "signatures_sheet",
            "Custom Signatures",
            "Done",
            500.0,
            580.0,
            |ui| {
                segmented(
                    ui,
                    &mut app.signatures_ui.tab,
                    &[
                        (0u8, crate::i18n::say("Draw Pad")),
                        (1u8, crate::i18n::say("Type Font")),
                        (2u8, crate::i18n::say("Import Image")),
                    ],
                );
                ui.add_space(6.0);
                group(ui, "", "", |ui| {
                    row_icon(ui, true, Some(IconKind::FountainNib), "Preset Name", |ui| {
                        ui.add(
                            crate::ui::theme::line_edit(&mut app.signatures_ui.name)
                                .desired_width(220.0),
                        );
                    });
                });
                ui.add_space(8.0);
                match app.signatures_ui.tab {
                    0 => {
                        #[derive(Clone, Copy)]
                        struct SigSpring {
                            x: f32,
                            y: f32,
                            vx: f32,
                            vy: f32,
                            width: f32,
                            held: bool,
                        }
                        let sim_id = egui::Id::unique("notesys_sig_spring_sim");
                        let mut sim = ui
                            .ctx()
                            .data(|d| d.get_temp::<SigSpring>(sim_id))
                            .unwrap_or(SigSpring {
                                x: 0.0,
                                y: 0.0,
                                vx: 0.0,
                                vy: 0.0,
                                width: 0.85,
                                held: false,
                            });

                        let (pad, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 168.0),
                            Sense::click_and_drag(),
                        );
                        let pad_bg = if super::super::theme::is_dark() {
                            Color32::from_gray(18)
                        } else {
                            Color32::WHITE
                        };
                        ui.painter()
                            .rect_filled(pad, CornerRadius::same(12), pad_bg);
                        ui.painter().rect_stroke(
                            pad,
                            CornerRadius::same(12),
                            EguiStroke::new(1.0_f32, border_subtle()),
                            egui::StrokeKind::Inside,
                        );

                        let line_y = pad.bottom() - 36.0;
                        ui.painter().hline(
                            (pad.left() + 20.0)..=(pad.right() - 20.0),
                            line_y,
                            EguiStroke::new(1.0_f32, border_subtle()),
                        );
                        if app.signatures_ui.strokes.is_empty() && !sim.held {
                            ui.painter().text(
                                Pos2::new(pad.left() + 24.0, line_y - 8.0),
                                egui::Align2::LEFT_BOTTOM,
                                crate::i18n::say("×  Sign here"),
                                egui::FontId::proportional(13.0),
                                text_muted(),
                            );
                        }

                        if resp.hovered()
                            && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z))
                        {
                            app.signatures_ui.strokes.pop();
                        }

                        if resp.drag_started()
                            && let Some(pos) = resp.interact_pointer_pos()
                        {
                            let lx = pos.x - pad.left();
                            let ly = pos.y - pad.top();
                            sim = SigSpring {
                                x: lx,
                                y: ly,
                                vx: 0.0,
                                vy: 0.0,
                                width: 0.85,
                                held: true,
                            };
                            let sample = StrokeSample {
                                x: lx * 0.25,
                                y: ly * 0.25,
                                pressure: 0.85,
                                tilt_x: 0.0,
                                tilt_y: 0.0,
                                timestamp_ms: 0,
                                twist: 0.0,
                            };
                            app.signatures_ui
                                .strokes
                                .push(crate::model::ink::Stroke::new(
                                    PenTool::FountainPen,
                                    app.tools.active_pen_color(),
                                    0.85,
                                    vec![sample],
                                ));
                        } else if sim.held
                            && resp.dragged()
                            && let Some(pos) = resp.interact_pointer_pos()
                        {
                            let tx = pos.x - pad.left();
                            let ty = pos.y - pad.top();
                            let dt = ui.input(|i| i.stable_dt).clamp(0.001, 0.04);
                            const STEP: f32 = 1.0 / 240.0;
                            let mut rem = dt;
                            while rem > 0.0 {
                                let h = rem.min(STEP);
                                let ax = (tx - sim.x) * 2600.0 - sim.vx * 78.0;
                                let ay = (ty - sim.y) * 2600.0 - sim.vy * 78.0;
                                sim.vx += ax * h;
                                sim.vy += ay * h;
                                sim.x += sim.vx * h;
                                sim.y += sim.vy * h;
                                let speed = sim.vx.hypot(sim.vy);
                                let goal_p = (0.95 - 0.62 * (speed / 1800.0).clamp(0.0, 1.0))
                                    .clamp(0.28, 1.0);
                                sim.width += (goal_p - sim.width) * 0.08;
                                if let Some(last) = app.signatures_ui.strokes.last_mut() {
                                    let sx = sim.x * 0.25;
                                    let sy = sim.y * 0.25;
                                    let far = last
                                        .samples
                                        .last()
                                        .is_none_or(|p| (sx - p.x).hypot(sy - p.y) >= 0.18);
                                    if far {
                                        let mut pts = last.samples.to_vec();
                                        pts.push(StrokeSample {
                                            x: sx,
                                            y: sy,
                                            pressure: sim.width,
                                            tilt_x: 0.0,
                                            tilt_y: 0.0,
                                            timestamp_ms: 0,
                                            twist: 0.0,
                                        });
                                        last.samples = std::sync::Arc::new(pts);
                                        last.recompute_aabb();
                                    }
                                }
                                rem -= h;
                            }
                            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
                        }
                        if resp.drag_stopped() {
                            sim.held = false;
                        }
                        ui.ctx().data_mut(|d| d.insert_temp(sim_id, sim));

                        let ink_col = accent_color();
                        for (si, st) in app.signatures_ui.strokes.iter().enumerate() {
                            let open = sim.held && si + 1 == app.signatures_ui.strokes.len();
                            let n = st.samples.len();
                            for i in 0..n {
                                let s = st.samples[i];
                                let start_t = ((i + 1) as f32 / 7.0).min(1.0);
                                let end_t = if open {
                                    1.0
                                } else {
                                    ((n - i) as f32 / 7.0).min(1.0)
                                };
                                let w =
                                    (1.1 + 2.6 * s.pressure) * (0.35 + 0.65 * start_t.min(end_t));
                                let cp = Pos2::new(pad.left() + s.x * 4.0, pad.top() + s.y * 4.0);
                                if i > 0 {
                                    let prev = st.samples[i - 1];
                                    let pp = Pos2::new(
                                        pad.left() + prev.x * 4.0,
                                        pad.top() + prev.y * 4.0,
                                    );
                                    ui.painter()
                                        .line_segment([pp, cp], EguiStroke::new(w, ink_col));
                                }
                                ui.painter().circle_filled(cp, w * 0.5, ink_col);
                            }
                        }

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if action_button(
                                ui,
                                Some(IconKind::Undo),
                                crate::i18n::say("Undo"),
                                false,
                            )
                            .clicked()
                            {
                                app.signatures_ui.strokes.pop();
                            }
                            if action_button(
                                ui,
                                Some(IconKind::Trash),
                                crate::i18n::say("Clear"),
                                false,
                            )
                            .clicked()
                            {
                                app.signatures_ui.strokes.clear();
                            }
                            if action_button(
                                ui,
                                Some(IconKind::Check),
                                crate::i18n::say("Save Signature"),
                                true,
                            )
                            .clicked()
                                && !app.signatures_ui.strokes.is_empty()
                            {
                                let preset = SignaturePreset::from_strokes(
                                    app.signatures_ui.name.clone(),
                                    std::mem::take(&mut app.signatures_ui.strokes),
                                );
                                app.signature_library.items.push(preset);
                                let _ = app.signature_library.save();
                            }
                        });
                    }
                    1 => {
                        group(ui, "", "", |ui| {
                            row_icon(ui, true, Some(IconKind::TextBox), "Text", |ui| {
                                ui.add(
                                    crate::ui::theme::line_edit(&mut app.signatures_ui.text)
                                        .desired_width(220.0),
                                );
                            });
                        });
                        ui.add_space(8.0);
                        if full_width_button(
                            ui,
                            Some(IconKind::Check),
                            crate::i18n::say("Save Typed Signature"),
                            true,
                            false,
                        )
                        .clicked()
                            && !app.signatures_ui.text.trim().is_empty()
                        {
                            let preset = SignaturePreset::from_font(
                                app.signatures_ui.name.clone(),
                                app.signatures_ui.text.clone(),
                                app.signatures_ui.font.clone(),
                                app.tools.active_pen_color(),
                            );
                            app.signature_library.items.push(preset);
                            let _ = app.signature_library.save();
                        }
                    }
                    _ => {
                        if full_width_button(
                            ui,
                            Some(IconKind::Image),
                            crate::i18n::say("Choose PNG/JPG File\u{2026}"),
                            true,
                            false,
                        )
                        .clicked()
                            && let Some(p) = rfd::FileDialog::new()
                                .add_filter(crate::i18n::say("Image"), &["png", "jpg", "jpeg"])
                                .pick_file()
                            && let Ok(bytes) = std::fs::read(p)
                            && let Ok(img) = image::load_from_memory(&bytes)
                        {
                            let mut png = Vec::new();
                            let rgba = img.to_rgba8();
                            if image::codecs::png::PngEncoder::new(&mut png)
                                .write_image(
                                    &rgba,
                                    rgba.width(),
                                    rgba.height(),
                                    image::ExtendedColorType::Rgba8,
                                )
                                .is_ok()
                            {
                                let aspect = rgba.width() as f32 / rgba.height().max(1) as f32;
                                let preset = SignaturePreset::from_image_png(
                                    app.signatures_ui.name.clone(),
                                    png,
                                    aspect,
                                );
                                app.signature_library.items.push(preset);
                                let _ = app.signature_library.save();
                            }
                        }
                    }
                }
                section_label(
                    ui,
                    &crate::i18n::fill(
                        "Saved Signatures ({})",
                        &[&app.signature_library.items.len()],
                    ),
                );
                group(ui, "", "", |ui| {
                    for (i, item) in app.signature_library.items.iter().enumerate() {
                        row_icon(ui, i == 0, Some(IconKind::FountainNib), &item.name, |ui| {
                            if crate::ui::icons::icon_button_tinted(
                                ui,
                                IconKind::Trash,
                                "Delete",
                                28.0,
                                ACCENT_DANGER,
                            )
                            .clicked()
                            {
                                del_idx = Some(i);
                            }
                            ui.add_space(4.0);
                            if action_button(
                                ui,
                                Some(IconKind::Elements),
                                crate::i18n::say("Stamp"),
                                true,
                            )
                            .clicked()
                            {
                                stamp_idx = Some(i);
                            }
                        });
                    }
                });
            },
        );
        if let Some(i) = stamp_idx
            && let Some(preset) = app.signature_library.items.get(i).cloned()
            && let Some(doc) = app.open_docs.get_mut(app.active_tab)
        {
            let p_idx = doc.active_page;
            doc.push_undo_snapshot(p_idx);
            preset.stamp_onto_page(
                &mut doc.notebook.pages[p_idx],
                &mut doc.assets.files,
                45.0,
                65.0,
            );
            doc.dirty = true;
            app.notify(crate::i18n::fill("Stamped signature '{}'", &[&preset.name]));
            app.signatures_ui.open = false;
        }
        if let Some(i) = del_idx
            && i < app.signature_library.items.len()
        {
            app.signature_library.items.remove(i);
            let _ = app.signature_library.save();
        }
        if out.done || out.cancel {
            app.signatures_ui.open = false;
        }
    }

    // 7. Webcam Photo Capture Sheet
    if app.media_modals.webcam_open {
        let mut do_capture = false;
        let mut refresh_cams = false;
        if !app.media_modals.webcam_cameras_loaded {
            app.media_modals.webcam_cameras = webcam::list_cameras();
            app.media_modals.webcam_cameras_loaded = true;
        }
        let out = settings_sheet(
            ctx,
            "webcam_sheet",
            "Insert from Webcam",
            "Done",
            460.0,
            400.0,
            |ui| {
                section_label(ui, "Camera");
                if app.media_modals.webcam_cameras.is_empty() {
                    ui.label(RichText::new(crate::i18n::say("No active system camera driver listed — capture will still probe MediaCapture if available.")).size(FONT_SUBTITLE).color(text_secondary()));
                } else {
                    group(ui, "", "", |ui| {
                        for (i, cam) in app.media_modals.webcam_cameras.iter().enumerate() {
                            if crate::ui::widgets::check_row(
                                ui,
                                i == 0,
                                &cam.name,
                                app.media_modals.webcam_selected_idx == cam.index,
                            ) {
                                app.media_modals.webcam_selected_idx = cam.index;
                            }
                        }
                    });
                }
                if let Some(err) = &app.media_modals.webcam_error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).size(FONT_SUBTITLE).color(ACCENT_DANGER));
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if action_button(
                        ui,
                        Some(IconKind::Camera),
                        crate::i18n::say("Capture & Insert"),
                        true,
                    )
                    .clicked()
                    {
                        do_capture = true;
                    }
                    if action_button(
                        ui,
                        Some(IconKind::Rotate),
                        crate::i18n::say("Refresh"),
                        false,
                    )
                    .clicked()
                    {
                        refresh_cams = true;
                    }
                });
            },
        );
        if refresh_cams {
            app.media_modals.webcam_cameras = webcam::list_cameras();
        }
        if do_capture {
            match webcam::capture_still_png(app.media_modals.webcam_selected_idx) {
                Ok(frame) => {
                    if let Some(doc) = app.open_docs.get_mut(app.active_tab) {
                        let p_idx = doc.active_page;
                        doc.push_undo_snapshot(p_idx);
                        let key = format!("cam_{}.png", Uuid::new_v4());
                        doc.assets.files.insert(key.clone(), frame.png_bytes);
                        let w_mm = 90.0;
                        let h_mm = (w_mm * frame.height as f32 / frame.width.max(1) as f32)
                            .clamp(24.0, 140.0);
                        doc.notebook.pages[p_idx].images.push(PageImage {
                            id: Uuid::new_v4(),
                            asset_name: key,
                            x: 35.0,
                            y: 45.0,
                            width: w_mm,
                            height: h_mm,
                            ..Default::default()
                        });
                        doc.notebook.pages[p_idx].bump_dirty();
                        doc.notebook.touch();
                        doc.dirty = true;
                        app.notify(crate::i18n::fill(
                            "Captured photo from {}",
                            &[&frame.device_name],
                        ));
                    }
                    app.media_modals.webcam_error = None;
                    app.media_modals.webcam_open = false;
                    app.media_modals.webcam_cameras_loaded = false;
                }
                Err(e) => app.media_modals.webcam_error = Some(e.to_string()),
            }
        } else if out.done || out.cancel {
            app.media_modals.webcam_open = false;
            app.media_modals.webcam_cameras_loaded = false;
        }
    }

    // 8. Image Cropper Sheet
    if let Some((p_idx, img_id, mut uv)) = app.crop_image_target {
        let mut apply_uv = false;
        let mut apply_destructive = false;
        use crate::ui::cutout::What;
        let mut remove_background = false;
        let mut improve = false;
        let mut reset_uv = false;
        let [u0, v0, u1, v1] = uv;
        let out = settings_sheet(
            ctx,
            "crop_image_sheet",
            "Crop Image",
            "Done",
            460.0,
            420.0,
            |ui| {
                section_label(ui, "Edges");
                group(ui, "", "", |ui| {
                    row_icon(ui, true, Some(IconKind::Image), "Left", |ui| {
                        ui.add(crate::ui::widgets::LiquidSlider::new(
                            &mut uv[0],
                            0.0..=(u1 - 0.05).max(0.0),
                        ));
                    });
                    row_icon(ui, false, Some(IconKind::Image), "Right", |ui| {
                        ui.add(crate::ui::widgets::LiquidSlider::new(
                            &mut uv[2],
                            (u0 + 0.05).min(1.0)..=1.0,
                        ));
                    });
                    row_icon(ui, false, Some(IconKind::Image), "Top", |ui| {
                        ui.add(crate::ui::widgets::LiquidSlider::new(
                            &mut uv[1],
                            0.0..=(v1 - 0.05).max(0.0),
                        ));
                    });
                    row_icon(ui, false, Some(IconKind::Image), "Bottom", |ui| {
                        ui.add(crate::ui::widgets::LiquidSlider::new(
                            &mut uv[3],
                            (v0 + 0.05).min(1.0)..=1.0,
                        ));
                    });
                });
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if action_button(ui, Some(IconKind::Check), crate::i18n::say("Crop"), true)
                        .clicked()
                    {
                        apply_uv = true;
                    }
                    let idle = app.cutout_job.is_none() && !app.tools.read_only;
                    if ui
                        .add_enabled_ui(idle, |ui| {
                            action_button(ui, Some(IconKind::Eraser), crate::i18n::say("Remove Background"), false)
                        })
                        .inner
                        .tip("Remove a plain, edge-connected background locally")
                        .clicked()
                    {
                        remove_background = true;
                    }
                    let running = app.cutout_job.as_ref().filter(|j| j.what == What::Enhance);
                    let label = running.map_or_else(
                        || crate::i18n::say("Enhance").to_owned(),
                        |j| {
                            let n = j.watch.percent.load(std::sync::atomic::Ordering::Relaxed);
                            crate::i18n::fill("Stop enhancing ({n} %)", &[&n])
                        },
                    );
                    let free = running.is_some() || app.cutout_job.is_none();
                    if ui
                        .add_enabled_ui(free && !app.tools.read_only, |ui| {
                            action_button(ui, Some(IconKind::Sparkles), &label, false)
                        })
                        .inner
                        .tip("Four times as large, sharper and with less noise. Works without the internet.")
                        .clicked()
                    {
                        improve = true;
                    }
                    if action_button(ui, Some(IconKind::Cut), crate::i18n::say("Crop for Good"), false).clicked() {
                        apply_destructive = true;
                    }
                    if action_button_colored(ui, Some(IconKind::Undo), crate::i18n::say("Reset"), false, false)
                        .clicked()
                    {
                        reset_uv = true;
                    }
                });
            },
        );
        if remove_background {
            crate::ui::cutout::start(app, ctx, p_idx, img_id, What::RemoveBackground);
            app.crop_image_target = None;
        } else if improve {
            match app.cutout_job.as_ref().filter(|j| j.what == What::Enhance) {
                Some(job) => job
                    .watch
                    .stop
                    .store(true, std::sync::atomic::Ordering::Relaxed),
                None => crate::ui::cutout::start(app, ctx, p_idx, img_id, What::Enhance),
            }
            app.crop_image_target = None;
        } else if apply_uv && let Some(doc) = app.open_docs.get_mut(app.active_tab) {
            doc.push_undo_snapshot(p_idx);
            if let Some(im) = doc.notebook.pages[p_idx]
                .images
                .iter_mut()
                .find(|i| i.id == img_id)
            {
                im.crop_uv = Some(uv);
                doc.notebook.pages[p_idx].bump_dirty();
                doc.notebook.touch();
                doc.dirty = true;
            }
            app.crop_image_target = None;
        } else if apply_destructive && let Some(doc) = app.open_docs.get_mut(app.active_tab) {
            doc.push_undo_snapshot(p_idx);
            if let Some(im) = doc.notebook.pages[p_idx]
                .images
                .iter_mut()
                .find(|i| i.id == img_id)
                && let Some(raw) = doc.assets.files.get(&im.asset_name)
                && let Ok((cropped, _, _)) = webcam::crop_png_by_uv(raw, uv)
            {
                let name = im.asset_name.clone();
                im.crop_uv = None;
                doc.assets.files.insert(name.clone(), cropped);
                doc.forget_image(&name);
                doc.notebook.pages[p_idx].bump_dirty();
                doc.notebook.touch();
                doc.dirty = true;
            }
            app.crop_image_target = None;
        } else if reset_uv && let Some(doc) = app.open_docs.get_mut(app.active_tab) {
            doc.push_undo_snapshot(p_idx);
            if let Some(im) = doc.notebook.pages[p_idx]
                .images
                .iter_mut()
                .find(|i| i.id == img_id)
            {
                im.crop_uv = None;
                doc.notebook.pages[p_idx].bump_dirty();
                doc.notebook.touch();
                doc.dirty = true;
            }
            app.crop_image_target = None;
        } else if out.done || out.cancel {
            app.crop_image_target = None;
        } else {
            app.crop_image_target = Some((p_idx, img_id, uv));
        }
    }

    show_lasso_convert_modal(ctx, app);
    show_notes2latex_modal(ctx, app);
}

// =================================================================================================
// NOTABILITY-STYLE ASYNC NEURAL OCR LASSO CONVERSION PREVIEW & PURE-RUST `notes2latex` SHEET
// =================================================================================================

#[derive(Clone)]
struct LassoConvertModal {
    tab_idx: usize,
    page_idx: usize,
    stroke_ids: Vec<Uuid>,
    bounds: crate::model::ink::Aabb,
    dom_color: RgbaColor,
    preserve_color: bool,
    math_mode: bool,
    text: String,
    status: String,
    busy: bool,
    rx: Option<std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Receiver<Result<String, String>>>>>,
}

fn lasso_convert_id() -> egui::Id {
    egui::Id::unique("notability_lasso_convert_modal")
}

/// Start async Notability-style Lasso Conversion (high-DPI crop -> FusionCore -> editable preview).
pub fn start_lasso_convert(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    tab_idx: usize,
    p_idx: usize,
    math_mode: bool,
) {
    let Some(doc) = app.open_docs.get(tab_idx) else {
        return;
    };
    let Some(bounds) = doc.lasso.bounds else {
        return;
    };
    if doc.lasso.stroke_ids.is_empty() {
        app.notify("Select handwritten strokes with the Lasso first");
        return;
    }
    let Some(pg) = doc.notebook.pages.get(p_idx) else {
        return;
    };

    let mut sel_ids: Vec<Uuid> = doc.lasso.stroke_ids.clone();
    sel_ids.sort_unstable();
    let strokes: Vec<crate::model::ink::Stroke> = pg
        .strokes
        .iter()
        .filter(|s| sel_ids.binary_search(&s.id).is_ok())
        .cloned()
        .collect();
    let dom_color = strokes
        .first()
        .map(|s| s.color)
        .unwrap_or_else(|| app.tools.active_pen_color());

    // Instant cached/geometric seed so the user sees immediate output while neural OCR refines it off-thread
    let mut cached_parts = Vec::new();
    for rec in &pg.recognized_ink {
        if rec
            .stroke_ids
            .iter()
            .any(|id| sel_ids.binary_search(id).is_ok())
            && !rec.text.trim().is_empty()
        {
            cached_parts.push(rec.text.trim().to_owned());
        }
    }
    let initial_seed = if math_mode {
        crate::engine::mathink::recognize_multiline_latex(&strokes)
            .and_then(|r| latex_svg::repair_and_validate_latex(&r).ok())
            .or_else(|| (!cached_parts.is_empty()).then(|| cached_parts.join(" ")))
            .unwrap_or_default()
    } else if !cached_parts.is_empty() {
        cached_parts.join(" ")
    } else {
        crate::engine::mathink::recognize_line_text(&strokes).unwrap_or_default()
    };

    let mut shape_ids: Vec<Uuid> = doc.lasso.shape_ids.clone();
    shape_ids.sort_unstable();
    let sel_shapes: Vec<crate::model::ink::VectorShape> = pg
        .shapes
        .iter()
        .filter(|sh| shape_ids.binary_search(&sh.id).is_ok())
        .cloned()
        .collect();
    let strokes_for_math = strokes.clone();
    let sel_clone = doc.lasso.clone();
    let pg_clone = pg.clone();
    let assets_clone = doc.assets.clone();
    let lang = app.tools.recognition_language.clone();
    let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
    let wake_ctx = ctx.clone();

    crate::engine::job_pool::JobPool::global().spawn_background(move || {
        let direct_math = if math_mode {
            crate::ocr::recognize_handwritten_math_strokes(&strokes_for_math, &sel_shapes)
        } else {
            None
        };
        let res = match direct_math {
            Some(latex) => Ok(latex_svg::repair_and_validate_latex(&latex).unwrap_or(latex)),
            None => lasso::capture_png(&sel_clone, &pg_clone, &assets_clone)
                .and_then(|png| crate::ocr::recognize_selection_crop(&png, &lang, math_mode))
                .map(|raw| {
                    if math_mode {
                        latex_svg::repair_and_validate_latex(&raw).unwrap_or(raw)
                    } else {
                        raw
                    }
                }),
        };
        let _ = tx.send(res);
        wake_ctx.request_repaint();
    });

    ctx.data_mut(|d| {
        d.insert_temp(
            lasso_convert_id(),
            LassoConvertModal {
                tab_idx,
                page_idx: p_idx,
                stroke_ids: sel_ids,
                bounds,
                dom_color,
                preserve_color: true,
                math_mode,
                text: initial_seed,
                status: crate::i18n::say("Refining with local neural OCR…").to_owned(),
                busy: true,
                rx: Some(std::sync::Arc::new(std::sync::Mutex::new(rx))),
            },
        );
    });
}

fn show_lasso_convert_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(mut st) = ctx.data(|d| d.get_temp::<LassoConvertModal>(lasso_convert_id())) else {
        return;
    };

    if st.busy
        && let Some(ref rx_arc) = st.rx
        && let Ok(guard) = rx_arc.lock()
        && let Ok(res) = guard.try_recv()
    {
        st.busy = false;
        match res {
            Ok(recognized) if !recognized.trim().is_empty() => {
                st.text = recognized;
                st.status = crate::i18n::say("Recognized with local OCR — edit below if needed.")
                    .to_owned();
            }
            Ok(_) | Err(_) => {
                st.status = if st.text.trim().is_empty() {
                    crate::i18n::say("Type or refine your text/LaTeX below.").to_owned()
                } else {
                    crate::i18n::say("Ready — review or edit before replacing ink.").to_owned()
                };
            }
        }
    }
    if st.busy {
        crate::perf::request_repaint_tier(crate::perf::RepaintTier::ClockOrSpinner);
    } else {
        st.rx = None;
    }

    let mut apply = false;
    let mut cancel = false;
    let mut auto_repair = false;

    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "lasso_convert_preview_sheet",
        if st.math_mode {
            crate::i18n::say("Convert Handwriting to Math")
        } else {
            crate::i18n::say("Convert Handwriting to Text")
        },
        "Replace Ink",
        500.0,
        360.0,
        |ui| {
            ui.horizontal(|ui| {
                let _ = crate::ui::nsm::button_group(
                    ui,
                    "lcvt_mode_grp",
                    &mut st.math_mode,
                    &[
                        (false, crate::i18n::say("Text")),
                        (true, crate::i18n::say("Math (LaTeX)")),
                    ],
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let _ = crate::ui::nsm::checkbox(
                        ui,
                        "lcvt_keep_col",
                        &mut st.preserve_color,
                        crate::i18n::say("Keep ink color"),
                    );
                });
            });
            ui.add_space(8.0);
            ui.label(RichText::new(&st.status).size(11.5).color(if st.busy {
                accent_ink()
            } else {
                text_muted()
            }));
            ui.add_space(6.0);
            ui.add(
                egui::TextEdit::multiline(&mut st.text)
                    .desired_rows(4)
                    .desired_width(ui.available_width())
                    .hint_text(if st.math_mode {
                        r"rac{-b \pm \sqrt{b^2 - 4ac}}{2a}"
                    } else {
                        crate::i18n::say("Recognized handwritten text…")
                    }),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if st.math_mode
                    && crate::ui::widgets::action_button(
                        ui,
                        Some(crate::ui::icons::IconKind::Sparkles),
                        crate::i18n::say("Auto-Repair LaTeX"),
                        false,
                    )
                    .clicked()
                {
                    auto_repair = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::ui::widgets::action_button(
                        ui,
                        Some(crate::ui::icons::IconKind::Check),
                        crate::i18n::say("Replace Ink"),
                        true,
                    )
                    .clicked()
                    {
                        apply = true;
                    }
                    if crate::ui::widgets::action_button(
                        ui,
                        None,
                        crate::i18n::say("Cancel"),
                        false,
                    )
                    .clicked()
                    {
                        cancel = true;
                    }
                });
            });
        },
    );

    if auto_repair {
        match latex_svg::repair_and_validate_latex(&st.text) {
            Ok(clean) => {
                st.text = clean;
                st.status = crate::i18n::say("LaTeX repaired and validated cleanly.").to_owned();
            }
            Err(e) => {
                st.status = crate::i18n::fill("LaTeX check: {e}", &[&e]);
            }
        }
    }

    if apply || out.done {
        let col = if st.preserve_color {
            st.dom_color
        } else {
            app.tools.active_pen_color()
        };
        let mut sel_ids = st.stroke_ids.clone();
        sel_ids.sort_unstable();
        if st.math_mode {
            let rendered = latex_svg::repair_and_validate_latex(&st.text).and_then(|clean| {
                latex_svg::rasterize_latex_to_png(&clean, col, 2.5).map(|img| (clean, img))
            });
            match rendered {
                Ok((clean, (png, pw, ph))) => {
                    if let Some(doc) = app.open_docs.get_mut(st.tab_idx)
                        && st.page_idx < doc.notebook.pages.len()
                    {
                        doc.push_undo_snapshot(st.page_idx);
                        let key = format!("latex_{}.png", Uuid::new_v4());
                        doc.assets.files.insert(key.clone(), png);
                        let target_h = st.bounds.height().clamp(10.0, 72.0);
                        let aspect = pw as f32 / ph.max(1) as f32;
                        let w_mm = (target_h * aspect).clamp(16.0, 150.0);
                        let h_mm = (w_mm / aspect.max(0.1)).max(8.0);
                        let pg = &mut doc.notebook.pages[st.page_idx];
                        pg.strokes.retain(|s| sel_ids.binary_search(&s.id).is_err());
                        pg.images.push(PageImage {
                            id: Uuid::new_v4(),
                            asset_name: key,
                            x: st.bounds.min_x,
                            y: st.bounds.min_y,
                            width: w_mm,
                            height: h_mm,
                            latex_source: Some(clean),
                            ..Default::default()
                        });
                        pg.bump_dirty();
                        doc.lasso = Default::default();
                        doc.notebook.touch();
                        doc.dirty = true;
                        doc.invalidate_quadtree(st.page_idx);
                    }
                    app.notify(
                        "Replaced handwriting with color-matched LaTeX Math (double-click to edit)",
                    );
                    ctx.data_mut(|d| d.remove::<LassoConvertModal>(lasso_convert_id()));
                    return;
                }
                Err(e) => {
                    st.status = crate::i18n::fill("Cannot render LaTeX: {e}", &[&e]);
                }
            }
        } else if !st.text.trim().is_empty() {
            if let Some(doc) = app.open_docs.get_mut(st.tab_idx)
                && st.page_idx < doc.notebook.pages.len()
            {
                doc.push_undo_snapshot(st.page_idx);
                let pg = &mut doc.notebook.pages[st.page_idx];
                pg.strokes.retain(|s| sel_ids.binary_search(&s.id).is_err());
                let w_mm = (st.bounds.width() + 14.0)
                    .clamp(36.0, (pg.width_mm - st.bounds.min_x - 4.0).max(36.0));
                let h_mm = (st.bounds.height() + 8.0).clamp(14.0, 140.0);
                let pt = ((st.bounds.height() / 0.3528) * 0.72).clamp(10.0, 36.0);
                let tb_id = Uuid::new_v4();
                pg.text_boxes.push(crate::model::ink::TextBox {
                    id: tb_id,
                    x: st.bounds.min_x,
                    y: st.bounds.min_y,
                    width: w_mm,
                    height: h_mm,
                    text: st.text.trim().to_owned(),
                    font_size_pt: pt,
                    color: col,
                    ..Default::default()
                });
                pg.bump_dirty();
                doc.lasso = Default::default();
                doc.active_text_box_id = Some(tb_id);
                doc.notebook.touch();
                doc.dirty = true;
                doc.invalidate_quadtree(st.page_idx);
            }
            app.notify("Replaced handwriting with editable TextBox");
            ctx.data_mut(|d| d.remove::<LassoConvertModal>(lasso_convert_id()));
            return;
        } else {
            st.status = crate::i18n::say("Enter text before replacing ink.").to_owned();
        }
    } else if cancel || out.cancel {
        ctx.data_mut(|d| d.remove::<LassoConvertModal>(lasso_convert_id()));
        return;
    }

    ctx.data_mut(|d| d.insert_temp(lasso_convert_id(), st));
}

#[derive(Clone)]
struct Notes2LatexSheet {
    title: String,
    pkg_physics: bool,
    pkg_tikz: bool,
    tex_source: String,
    text_blocks: Vec<String>,
    equations: Vec<String>,
    status: String,
}

fn notes2latex_id() -> egui::Id {
    egui::Id::unique("notes2latex_side_by_side_sheet")
}

fn rebuild_notes2latex_source(st: &mut Notes2LatexSheet) {
    let mut doc = latex_svg::page_to_latex_document(&st.title, &st.text_blocks, &st.equations);
    let mut extra = String::new();
    if st.pkg_physics {
        extra.push_str("\\usepackage{physics}\n");
    }
    if st.pkg_tikz {
        extra.push_str("\\usepackage{tikz}\n");
    }
    if !extra.is_empty() {
        doc = doc.replace(
            "\\usepackage{amsmath, amssymb, amsthm}\n",
            &format!("\\usepackage{{amsmath, amssymb, amsthm}}\n{extra}"),
        );
    }
    st.tex_source = doc;
}

/// Open the pure-Rust `notes2latex` side-by-side review & `.tex` export sheet for the active page.
pub fn open_notes2latex_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(doc) = app.open_docs.get(app.active_tab) else {
        app.notify("Open a notebook first to convert a page to LaTeX");
        return;
    };
    let Some(pg) = doc.notebook.pages.get(doc.active_page) else {
        return;
    };
    let mut text_blocks = Vec::new();
    for tb in &pg.text_boxes {
        if !tb.text.trim().is_empty() {
            text_blocks.push(tb.text.trim().to_owned());
        }
    }
    for rec in &pg.recognized_ink {
        if !rec.text.trim().is_empty() {
            text_blocks.push(rec.text.trim().to_owned());
        }
    }
    let mut equations = Vec::new();
    for img in &pg.images {
        if let Some(ref src) = img.latex_source {
            equations.push(src.clone());
        }
    }
    if equations.is_empty()
        && !pg.strokes.is_empty()
        && let Some(det) = crate::engine::mathink::recognize_multiline_latex(&pg.strokes)
        && let Ok(repaired) = latex_svg::repair_and_validate_latex(&det)
    {
        equations.push(repaired);
    }
    let mut st = Notes2LatexSheet {
        title: crate::i18n::fill(
            "{} — Page {}",
            &[&doc.notebook.title, &(doc.active_page + 1)],
        ),
        pkg_physics: false,
        pkg_tikz: false,
        tex_source: String::new(),
        text_blocks,
        equations,
        status: crate::i18n::say(
            "Pure-Rust notes2latex ready — customize preamble or edit .tex live.",
        )
        .to_owned(),
    };
    rebuild_notes2latex_source(&mut st);
    ctx.data_mut(|d| d.insert_temp(notes2latex_id(), st));
}

fn show_notes2latex_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(mut st) = ctx.data(|d| d.get_temp::<Notes2LatexSheet>(notes2latex_id())) else {
        return;
    };
    let mut copy_tex = false;
    let mut save_tex = false;
    let mut regen = false;

    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "notes2latex_review_sheet",
        "Notes → LaTeX (notes2latex)",
        "Done",
        740.0,
        480.0,
        |ui| {
            ui.columns(2, |cols| {
                // Left pane: Page structure & customizable preamble
                cols[0].label(
                    RichText::new(crate::i18n::say("PREAMBLE & PAGE SUMMARY"))
                        .size(10.5)
                        .color(text_muted()),
                );
                cols[0].add_space(6.0);
                cols[0].label(
                    RichText::new(crate::i18n::say("Document title"))
                        .size(12.0)
                        .color(text_secondary()),
                );
                if cols[0]
                    .add(
                        crate::ui::theme::line_edit(&mut st.title)
                            .desired_width(cols[0].available_width()),
                    )
                    .changed()
                {
                    regen = true;
                }
                cols[0].add_space(8.0);
                if crate::ui::nsm::checkbox(
                    &mut cols[0],
                    "n2l_phys",
                    &mut st.pkg_physics,
                    crate::i18n::say("Include \\usepackage{physics}"),
                )
                .changed()
                {
                    regen = true;
                }
                if crate::ui::nsm::checkbox(
                    &mut cols[0],
                    "n2l_tikz",
                    &mut st.pkg_tikz,
                    crate::i18n::say("Include \\usepackage{tikz}"),
                )
                .changed()
                {
                    regen = true;
                }
                cols[0].add_space(10.0);
                cols[0].label(
                    RichText::new(crate::i18n::fill(
                        "Extracted {} text block(s) · {} equation(s)",
                        &[&st.text_blocks.len(), &st.equations.len()],
                    ))
                    .size(11.5)
                    .color(text_secondary()),
                );
                cols[0].add_space(6.0);
                cols[0].label(RichText::new(&st.status).size(11.0).color(text_muted()));
                cols[0].add_space(12.0);
                if crate::ui::widgets::full_width_button(
                    &mut cols[0],
                    Some(crate::ui::icons::IconKind::Copy),
                    crate::i18n::say("Copy .tex to Clipboard"),
                    true,
                    false,
                )
                .clicked()
                {
                    copy_tex = true;
                }
                cols[0].add_space(6.0);
                if crate::ui::widgets::full_width_button(
                    &mut cols[0],
                    Some(crate::ui::icons::IconKind::Export),
                    crate::i18n::say("Save .tex File…"),
                    false,
                    false,
                )
                .clicked()
                {
                    save_tex = true;
                }

                // Right pane: Live editable LaTeX (.tex) output
                cols[1].label(
                    RichText::new(crate::i18n::say("LIVE LATEX (.TEX) OUTPUT"))
                        .size(10.5)
                        .color(text_muted()),
                );
                cols[1].add_space(6.0);
                egui::ScrollArea::vertical()
                    .id_salt("n2l_tex_scroll")
                    .max_height(340.0)
                    .show(&mut cols[1], |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut st.tex_source)
                                .code_editor()
                                .desired_rows(18)
                                .desired_width(ui.available_width()),
                        );
                    });
            });
        },
    );

    if regen {
        rebuild_notes2latex_source(&mut st);
    }
    if copy_tex {
        ctx.copy_text(st.tex_source.clone());
        st.status = crate::i18n::say("Copied .tex document to clipboard.").to_owned();
        app.notify("Copied compilable LaTeX (.tex) document");
    }
    if save_tex
        && let Some(path) = rfd::FileDialog::new()
            .set_file_name("notes.tex")
            .add_filter(crate::i18n::say("LaTeX Document"), &["tex"])
            .save_file()
    {
        match std::fs::File::create(&path).and_then(|f| {
            use std::io::Write as _;
            let mut bw = std::io::BufWriter::with_capacity(64 * 1024, f);
            bw.write_all(st.tex_source.as_bytes())?;
            bw.flush()
        }) {
            Ok(()) => {
                st.status = crate::i18n::fill("Saved to {}", &[&path.display()]);
                app.notify("Saved .tex document");
            }
            Err(e) => {
                st.status = crate::i18n::fill("Save failed: {e}", &[&e]);
            }
        }
    }

    if out.done || out.cancel {
        ctx.data_mut(|d| d.remove::<Notes2LatexSheet>(notes2latex_id()));
    } else {
        ctx.data_mut(|d| d.insert_temp(notes2latex_id(), st));
    }
}
