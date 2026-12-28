//! Workspace canvas: viewport, tool input, zoom window, paper painters and floating overlays.

use crate::ui::spoken::Tip as _;
use std::time::Instant;

use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, RichText, Sense,
    Shape as EguiShape, Stroke as EguiStroke, Ui, Vec2,
};
use uuid::Uuid;

use crate::engine::gestures::{is_closed_loop, recognize_shape};
use crate::engine::input::{GestureFrame, InputConfig, map_pressure_with};
use crate::engine::lasso::{
    copy_selection, delete_selection, paste_clipboard, recolor_selection, scale_rotate_selection,
    select_in_polygon_filtered, selection_to_element, translate_selection,
};
use crate::engine::smoothing::{
    ema_smooth_point, finish_at_pen, paint_stroke, paint_stroke_uncached,
    prepare_highlighter_points, smooth_stroke_points, stroke_cache_begin_frame,
};
use crate::model::document::{DocumentKind, Page, PaperTemplate, ScrollDirection};
use crate::model::ink::{
    Aabb, CommentEntry, PenTool, RgbaColor, ShapeKind, StickyNote, Stroke, StrokeSample, TapeStrip,
    TextBox, VectorShape,
};

use crate::ui::icons::{IconKind, dark_icon_button};
use crate::ui::state::{ActiveStrokeCapture, ActiveTool, LaserMode, LaserPoint, NoteSysApp};
use crate::ui::text_editor::show_text_document_editor;
use crate::ui::theme::*;
use crate::ui::toolbar_view::{perform_redo, perform_undo, show_floating_tool_pill};

pub(crate) const BASE_PX_PER_MM: f32 = 3.2;
pub(crate) const PAGE_GAP_PX: f32 = 22.0;
/// Between two pages that lie side by side, as in an open book.
pub(crate) const SPINE_PX: f32 = 2.0;

mod box_handles;
pub mod clipboard;
pub(crate) mod document_tools;
mod editors;
mod ink_layer;
pub mod instruments;
mod math_inline;
mod measurement_tools;
mod overlays;
mod paper;
mod presenter;
mod reshape;
pub(crate) mod selection_tools;
mod shapes;
pub mod snip;
mod spline;
mod textbox;
pub(crate) use textbox::clear_caches as forget_kept_text;
pub mod flip;
mod tools;
pub(crate) mod viewport;
mod zoom_window;

pub use self::ink_layer::InkCache;
pub(crate) use self::ink_layer::InkStats as InkStatsPub;
pub use self::paper::{paint_page_template, paint_vector_shape};

/// Clear retained canvas paper, shape, and textbox caches on memory trim.
pub(crate) fn clear_canvas_caches() {
    self::paper::clear_caches();
    self::textbox::clear_caches();
}
use self::{
    box_handles::*, editors::*, math_inline::*, overlays::*, paper::*, reshape::*, shapes::*,
    textbox::*, tools::*, viewport::*, zoom_window::*,
};

/// Annotations can be hidden to read a page as it was printed. Whoever marks something then wants to
/// see it, so the first change brings them all back; until then a pill says that they are hidden.
fn never_mark_unseen(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = egui::Id::unique("annotations_hidden_since");
    let now = app
        .open_docs
        .get(app.active_tab)
        .map(|d| (d.notebook.id, d.notebook.revision));
    if app.tools.show_annotations {
        ctx.data_mut(|d| d.remove::<(Uuid, u64)>(id));
        return;
    }
    let Some((notebook, revision)) = now else {
        return;
    };
    let since = ctx.data(|d| d.get_temp::<(Uuid, u64)>(id));
    match since {
        Some((seen, at)) if seen == notebook => {
            if revision > at {
                app.tools.show_annotations = true;
                return;
            }
        }
        _ => {
            ctx.data_mut(|d| d.insert_temp(id, (notebook, revision)));
        }
    }
    egui::Area::new(egui::Id::unique("annotations_hidden_pill"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0))
        .show(ctx, |ui| {
            use crate::ui::surfaces;
            surfaces::frame(
                ui,
                18,
                surfaces::Elevation::Pill,
                egui::Margin::symmetric(16, 8),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::say("Annotations are hidden"));
                        if ui.link(crate::i18n::say("Show")).clicked() {
                            app.tools.show_annotations = true;
                        }
                    });
                },
            );
        });
}

pub fn show_workspace_canvas(ui: &mut egui::Ui, app: &mut NoteSysApp) {
    let ctx = ui.ctx().clone();
    let ctx = &ctx;
    if app.open_docs.is_empty() {
        return;
    }

    // Check if active document is a Typed Text Document
    let is_text_doc = app
        .open_docs
        .get(app.active_tab)
        .map(|d| d.notebook.kind == DocumentKind::TextDocument)
        .unwrap_or(false);

    if app.split_ui.popout_tab.is_some() {
        presenter::popout_window(ctx, app);
    }

    if app.split_ui.split_view && app.open_docs.len() < 2 {
        app.split_ui.split_view = false;
    }
    if is_text_doc && !app.split_ui.split_view {
        egui::CentralPanel::default()
            .frame(Frame::new().fill(bg_canvas_backdrop()))
            .show(ui, |ui| {
                show_text_document_editor(ui, app, app.active_tab);
            });
        return;
    }

    if app.split_ui.presentation_mode {
        presenter::audience_window(ctx, app);
    }
    pump_input(ctx, app);
    never_mark_unseen(ctx, app);

    // Docked Zoom Window (Precision Writing Box) at bottom when enabled
    if app.zoom_window.open && !app.split_ui.presentation_mode {
        show_zoom_window_panel(ui, app);
    }

    if crate::ui::floating::on() {
        ui.painter()
            .rect_filled(ctx.content_rect(), 0.0, bg_canvas_backdrop());
    }

    // Main Central Canvas Area
    egui::CentralPanel::default()
        .frame(Frame::new().fill(bg_canvas_backdrop()))
        .show(ui, |ui| {
            let full_rect = ui.max_rect();

            if app.split_ui.split_view && app.open_docs.len() >= 2 {
                let secondary = app
                    .split_ui.split_tab
                    .filter(|&i| i < app.open_docs.len())
                    .unwrap_or_else(|| {
                        (0..app.open_docs.len())
                            .find(|&i| i != app.active_tab)
                            .unwrap_or(app.active_tab)
                    });
                app.split_ui.split_tab = Some(secondary);
                // Adaptive split axis & ratio: narrow/portrait containers default to stacked unless user explicitly overrides.
                let override_id = egui::Id::unique("split_axis_user_override");
                let ratio_target_id = egui::Id::unique("split_ratio_spring_target");
                let ratio_spring_id = egui::Id::unique("split_ratio_spring_state");
                if let Some(target_r) = ctx.data(|d| d.get_temp::<f32>(ratio_target_id)) {
                    if super::motion::reduced(ctx) {
                        app.split_ui.split_ratio = target_r.clamp(0.15, 0.85);
                        ctx.data_mut(|d| {
                            d.remove::<f32>(ratio_target_id);
                            d.remove::<super::kit_widgets::Spring1D>(ratio_spring_id);
                        });
                    } else {
                        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.033);
                        let mut sp = ctx
                            .data(|d| d.get_temp::<super::kit_widgets::Spring1D>(ratio_spring_id))
                            .unwrap_or_else(|| super::kit_widgets::Spring1D::new(app.split_ui.split_ratio, 360.0, 34.0));
                        let moving = sp.step(target_r, dt);
                        app.split_ui.split_ratio = sp.value.clamp(0.15, 0.85);
                        if moving {
                            ctx.data_mut(|d| d.insert_temp(ratio_spring_id, sp));
                            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
                        } else {
                            app.split_ui.split_ratio = target_r.clamp(0.15, 0.85);
                            ctx.data_mut(|d| {
                                d.remove::<f32>(ratio_target_id);
                                d.remove::<super::kit_widgets::Spring1D>(ratio_spring_id);
                            });
                        }
                    }
                }
                let user_override = ctx.data(|d| d.get_temp::<bool>(override_id)).unwrap_or(false);
                let auto_stacked = !user_override && !app.split_ui.split_vertical && full_rect.width() < 640.0 && full_rect.height() > full_rect.width() * 1.15;
                let effective_vertical = app.split_ui.split_vertical || auto_stacked;
                let ratio = app.split_ui.split_ratio.clamp(0.15, 0.85);
                let handle_thick = 6.0f32;
                let bar_h = 30.0f32;

                let (pane_a, handle_rect, pane_b) = if effective_vertical {
                    let split_y = full_rect.top() + (full_rect.height() - handle_thick) * ratio;
                    (
                        Rect::from_min_max(full_rect.min, Pos2::new(full_rect.right(), split_y)),
                        Rect::from_min_max(Pos2::new(full_rect.left(), split_y), Pos2::new(full_rect.right(), split_y + handle_thick)),
                        Rect::from_min_max(Pos2::new(full_rect.left(), split_y + handle_thick), full_rect.max),
                    )
                } else {
                    let split_x = full_rect.left() + (full_rect.width() - handle_thick) * ratio;
                    (
                        Rect::from_min_max(full_rect.min, Pos2::new(split_x, full_rect.bottom())),
                        Rect::from_min_max(Pos2::new(split_x, full_rect.top()), Pos2::new(split_x + handle_thick, full_rect.bottom())),
                        Rect::from_min_max(Pos2::new(split_x + handle_thick, full_rect.top()), full_rect.max),
                    )
                };

                if ctx.input(|i| i.pointer.any_pressed())
                    && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
                {
                    if pane_b.contains(pos) {
                        app.split_ui.split_focus_secondary = true;
                    } else if pane_a.contains(pos) {
                        app.split_ui.split_focus_secondary = false;
                    }
                }

                let render_pane = |ui: &mut Ui, app: &mut NoteSysApp, pane_rect: Rect, tab_idx: usize, is_secondary: bool| {
                    let focused = app.split_ui.split_focus_secondary == is_secondary;
                    let header_rect = Rect::from_min_max(pane_rect.min, Pos2::new(pane_rect.right(), (pane_rect.top() + bar_h).min(pane_rect.bottom())));
                    let body_rect = Rect::from_min_max(Pos2::new(pane_rect.left(), header_rect.bottom()), pane_rect.max);

                    ui.painter().rect_filled(header_rect, 0.0, if focused { sidebar_active() } else { card_fill() });
                    ui.painter().hline(
                        header_rect.left()..=header_rect.right(),
                        header_rect.bottom() - 0.5,
                        EguiStroke::new(1.0_f32, border_subtle()),
                    );
                    let mut h_ui = ui.new_child(egui::UiBuilder::new().max_rect(header_rect.shrink2(Vec2::new(6.0, 2.0))));
                    h_ui.horizontal_centered(|ui| {
                        let cur_title = app
                            .open_docs
                            .get(tab_idx)
                            .map(|d| d.notebook.title.as_str())
                            .unwrap_or(crate::i18n::say("Document"));
                        let pick_id = egui::Id::unique(("split_pane_picker_open", is_secondary));
                        let pick_open = ui.ctx().data(|d| d.get_temp::<bool>(pick_id)).unwrap_or(false);
                        let (pr, presp) = ui.allocate_exact_size(Vec2::new(156.0, 22.0), Sense::click());
                        if presp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        ui.painter().rect_filled(
                            pr,
                            CornerRadius::same(8),
                            if pick_open {
                                toolbar_active_pill()
                            } else if presp.hovered() {
                                fill_soft()
                            } else {
                                fill_control()
                            },
                        );
                        ui.painter().rect_stroke(
                            pr,
                            CornerRadius::same(8),
                            EguiStroke::new(1.0_f32, border_subtle()),
                            egui::StrokeKind::Inside,
                        );
                        let text_clip = Rect::from_min_max(
                            Pos2::new(pr.left() + 8.0, pr.top()),
                            Pos2::new((pr.right() - 20.0).max(pr.left() + 8.0), pr.bottom()),
                        );
                        ui.painter()
                            .with_clip_rect(text_clip)
                            .text(
                                Pos2::new(pr.left() + 8.0, pr.center().y),
                                Align2::LEFT_CENTER,
                                cur_title,
                                FontId::new(11.5, semibold_family()),
                                text_primary(),
                            );
                        crate::ui::live_icons::paint(ui, presp.id, Rect::from_center_size(Pos2::new(pr.right() - 10.0, pr.center().y), Vec2::splat(10.0)), if pick_open { "chevron-up" } else { "chevron-down" }, text_secondary(),
                        );
                        let presp_clicked = presp
                            .tip("Switch document in this split pane")
                            .clicked();
                        if presp_clicked {
                            ui.ctx().data_mut(|d| d.insert_temp(pick_id, !pick_open));
                        }
                        if pick_open {
                            let mut picked = None;
                            let pop = egui::Area::new(pick_id.with("area"))
                                .order(egui::Order::Foreground)
                                .fixed_pos(pr.left_bottom() + Vec2::new(0.0, 4.0))
                                .constrain_to(ui.ctx().content_rect().shrink(8.0))
                                .show(ui.ctx(), |ui| {
                                    crate::ui::surfaces::frame(
                                        ui,
                                        12,
                                        crate::ui::surfaces::Elevation::Popover,
                                        Margin::same(4),
                                        |ui| {
                                            crate::ui::widgets::fit_menu(ui);
                                            for (i, d) in app.open_docs.iter().enumerate() {
                                                if crate::ui::widgets::menu_item(
                                                    ui,
                                                    i == 0,
                                                    Some(IconKind::Page),
                                                    &d.notebook.title,
                                                    None,
                                                    crate::ui::widgets::Trail::Check(i == tab_idx),
                                                )
                                                .clicked()
                                                {
                                                    picked = Some(i);
                                                }
                                            }
                                        },
                                    );
                                });
                            if let Some(i) = picked {
                                if is_secondary {
                                    app.split_ui.split_tab = Some(i);
                                } else {
                                    app.active_tab = i;
                                }
                                ui.ctx().data_mut(|d| d.insert_temp(pick_id, false));
                            } else if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
                                || (pop.response.clicked_elsewhere() && !presp_clicked)
                            {
                                ui.ctx().data_mut(|d| d.insert_temp(pick_id, false));
                            }
                        }
                        if is_secondary {
                            let pct_a = (app.split_ui.split_ratio.clamp(0.15, 0.85) * 100.0).round() as i32;
                            let pct_b = 100 - pct_a;
                            ui.label(RichText::new(format!("{pct_a}/{pct_b}")).size(11.0).color(text_secondary()));
                            for (lbl, r_val) in [("25/75", 0.25_f32), ("50/50", 0.50_f32), ("75/25", 0.75_f32)] {
                                let active = (app.split_ui.split_ratio - r_val).abs() < 0.04;
                                if crate::ui::widgets::tool_chip(ui, lbl, active)
                                    .tip("Set split pane proportion")
                                    .clicked()
                                {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(ratio_target_id, r_val);
                                        d.insert_temp(ratio_spring_id, super::kit_widgets::Spring1D::new(app.split_ui.split_ratio, 360.0, 34.0));
                                    });
                                    crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
                                }
                            }
                            if dark_icon_button(
                                ui,
                                IconKind::SplitView,
                                effective_vertical,
                                if effective_vertical { crate::i18n::say("Switch to Side-by-Side") } else { crate::i18n::say("Switch to Top/Bottom") },
                                22.0,
                            )
                            .clicked()
                            {
                                app.split_ui.split_vertical = !effective_vertical;
                                ui.ctx().data_mut(|d| d.insert_temp(override_id, true));
                            }
                            if crate::ui::widgets::tool_chip(ui, "Sync Scroll", app.split_ui.split_sync_scroll)
                                .tip("Scroll both split panes in lockstep")
                                .clicked()
                            {
                                app.split_ui.split_sync_scroll = !app.split_ui.split_sync_scroll;
                            }
                            if dark_icon_button(ui, IconKind::Swap, false, crate::i18n::say("Swap split panes"), 22.0).clicked() {
                                let prev = app.active_tab;
                                app.active_tab = tab_idx;
                                app.split_ui.split_tab = Some(prev);
                            }
                            if app.active_tab != tab_idx
                                && crate::ui::widgets::tool_chip(ui, "Send Excerpt", false)
                                    .tip("Copy a source-linked excerpt from this page into the other pane")
                                    .clicked()
                            {
                                let excerpt_info = app.open_docs.get(tab_idx).and_then(|src| {
                                    let p = src.notebook.pages.get(src.active_page)?;
                                    let sample = p
                                        .text_boxes
                                        .first()
                                        .map(|tb| tb.text.clone())
                                        .or_else(|| p.recognized_ink.first().map(|r| r.text.clone()))
                                        .or_else(|| p.ocr_spans.first().map(|o| o.text.clone()))
                                        .unwrap_or_else(|| crate::i18n::fill("Excerpt from {} (p. {})", &[&src.notebook.title, &(src.active_page + 1)]));
                                    Some((src.notebook.title.clone(), src.active_page, sample))
                                });
                                if let Some((src_title, src_pg, text)) = excerpt_info
                                    && let Some(dst) = app.open_docs.get_mut(app.active_tab)
                                {
                                    let dp = dst.active_page;
                                    dst.push_undo_snapshot(dp);
                                    dst.notebook.pages[dp].text_boxes.push(TextBox {
                                        id: Uuid::new_v4(),
                                        x: 16.0,
                                        y: 16.0,
                                        width: 140.0,
                                        height: 36.0,
                                        text: crate::i18n::fill("{text}\n— Source: {src_title}, p. {}", &[&text, &src_title, &(src_pg + 1)]),
                                        font_size_pt: 11.0,
                                        color: RgbaColor::rgb(24, 28, 36),
                                        ..Default::default()
                                    });
                                    dst.dirty = true;
                                    dst.notebook.touch();
                                    app.notify(crate::i18n::fill("Sent source-linked excerpt from {src_title}", &[&src_title]));
                                }
                            }
                            if dark_icon_button(ui, IconKind::Close, false, crate::i18n::say("Close split screen"), 22.0).clicked() {
                                app.split_ui.split_view = false;
                                app.split_ui.split_focus_secondary = false;
                            }
                        } else if focused {
                            ui.weak(crate::i18n::say("Active"));
                        }
                    });

                    let pane_is_text = app
                        .open_docs
                        .get(tab_idx)
                        .is_some_and(|d| d.notebook.kind == DocumentKind::TextDocument);
                    let mut b_ui = ui.new_child(egui::UiBuilder::new().max_rect(body_rect));
                    b_ui.set_clip_rect(body_rect);
                    if pane_is_text {
                        show_text_document_editor(&mut b_ui, app, tab_idx);
                    } else {
                        render_document_viewport(&mut b_ui, ctx, app, tab_idx, body_rect, focused);
                    }
                    if focused {
                        ui.painter().rect_stroke(pane_rect, 0.0, EguiStroke::new(1.5_f32, accent_color()), egui::StrokeKind::Inside);
                    }
                };

                let pre_pan_a = app.open_docs.get(app.active_tab).map(|d| (d.pan_x, d.pan_y));
                let pre_pan_b = app.open_docs.get(secondary).map(|d| (d.pan_x, d.pan_y));
                render_pane(ui, app, pane_a, app.active_tab, false);
                render_pane(ui, app, pane_b, secondary, true);
                if app.split_ui.split_sync_scroll && app.active_tab != secondary {
                    let post_a = app.open_docs.get(app.active_tab).map(|d| (d.pan_x, d.pan_y));
                    let post_b = app.open_docs.get(secondary).map(|d| (d.pan_x, d.pan_y));
                    if let (Some(a0), Some(a1), Some(b0), Some(b1)) = (pre_pan_a, post_a, pre_pan_b, post_b) {
                        let da = (a1.0 - a0.0, a1.1 - a0.1);
                        let db = (b1.0 - b0.0, b1.1 - b0.1);
                        if (da.0.abs() + da.1.abs()) > 0.25 && (db.0.abs() + db.1.abs()) < 0.25 {
                            if let Some(d) = app.open_docs.get_mut(secondary) {
                                d.pan_x += da.0;
                                d.pan_y += da.1;
                            }
                        } else if (db.0.abs() + db.1.abs()) > 0.25 && (da.0.abs() + da.1.abs()) < 0.25
                            && let Some(d) = app.open_docs.get_mut(app.active_tab)
                        {
                            d.pan_x += db.0;
                            d.pan_y += db.1;
                        }
                    }
                }

                let span = if effective_vertical { full_rect.height() } else { full_rect.width() };
                let before_drag = app.split_ui.split_ratio;
                super::nsm::splitter(ui, egui::Id::unique("split_screen_divider"),
                    handle_rect, effective_vertical, span - handle_thick, &mut app.split_ui.split_ratio);
                if (app.split_ui.split_ratio - before_drag).abs() > 1e-4 {
                    ctx.data_mut(|d| {
                        d.remove::<f32>(ratio_target_id);
                        d.remove::<super::kit_widgets::Spring1D>(ratio_spring_id);
                    });
                }
            } else {
                // Under bars of glass the pages go on to the edge of the window.
                let seen = if crate::ui::floating::on() { ctx.content_rect() } else { full_rect };
                ui.scope(|ui| {
                    ui.set_clip_rect(seen);
                    render_document_viewport(ui, ctx, app, app.active_tab, full_rect, true);
                });
            }

            if app.tools.canvas_focus_mode && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                app.tools.canvas_focus_mode = false;
            }
            // Floating Dynamic Tool Properties Pill (top-center over canvas)
            if !app.tools.canvas_focus_mode {
                show_floating_tool_pill(ctx, app, full_rect);
            }

            // Floating Top-Left Undo / Redo Pill
            if !app.split_ui.presentation_mode {
                if !app.tools.canvas_focus_mode {
                    show_floating_undo_redo_pill(ctx, app, full_rect);
                    show_floating_page_and_zoom_pills(ctx, app, full_rect);
                }
                show_page_scrubber(ctx, app, full_rect);
                show_step2a_overlays(ctx, app, full_rect);
                selection_tools::show_step2b_modals(ctx, app);
                measurement_tools::show_scale_calibration_modal(ctx, app);
                document_tools::show_step2d_modals(ctx, app);
                crate::ui::studios::show_all_power_overlays(ctx, app, full_rect);
                show_pen_reticle(ctx, app, full_rect);
            } else {
                show_presentation_exit_pill(ctx, app, full_rect);
            }
        });

    // Save-as-Element modal when triggered from Lasso floating menu
    show_save_as_element_modal(ctx, app);
}
