use crate::ui::spoken::Tip as _;
use egui::{
    Color32, CornerRadius, Frame, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2,
};
use uuid::Uuid;

use crate::model::document::{Notebook, OutlineItem, Page};

use super::icons::{IconKind, paint_icon};
use super::state::{InsertPosition, NoteSysApp, SidebarTab};
use super::theme::*;

/// Collapsible Left Sidebar in the Workspace:
/// - Page Thumbnails Grid (live mini-previews, reorder, rotate 90°, duplicate, insert, import, delete)
/// - Bookmarks Tab (starred/flagged pages)
/// - Table of Contents / Outline Tab (nested PDF bookmarks & user outline entries)
pub fn show_workspace_sidebar(ui: &mut egui::Ui, app: &mut NoteSysApp) {
    let ctx = ui.ctx().clone();
    let ctx = &ctx;
    if app.split_ui.presentation_mode || app.open_docs.is_empty() {
        return;
    }

    let open = app.split_ui.sidebar_open;
    // Left-handed mode (Appearance) puts the page panel on the other side.
    let is_left = !app.split_ui.sidebar_right ^ crate::appearance::get().left_handed;
    let mode_id = egui::Id::unique("page_panel_floating");
    let floating = ctx.data(|d| d.get_temp::<bool>(mode_id)).unwrap_or(false);
    let content = |ui: &mut Ui| {
        // Title row, then an icon tab strip (pages / outline / bookmarks), as in GoodNotes.
        let title = match app.split_ui.sidebar_tab {
            SidebarTab::Thumbnails => crate::i18n::say("Pages"),
            SidebarTab::Bookmarks => crate::i18n::say("Bookmarks"),
            SidebarTab::Outline => "Outlines",
            SidebarTab::Audio => crate::i18n::say("Audio"),
            SidebarTab::Markups => crate::i18n::say("Markups"),
            SidebarTab::Layers => crate::i18n::say("Layers"),
        };
        ui.horizontal(|ui| {
            ui.set_height(28.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(8.0);
            let title = RichText::new(title)
                .size(FONT_SECTION)
                .family(semibold_family());
            ui.label(title.color(text_primary()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                use super::icons::dark_icon_button;
                if dark_icon_button(
                    ui,
                    IconKind::Close,
                    false,
                    crate::i18n::say("Close panel"),
                    28.0,
                )
                .clicked()
                {
                    app.split_ui.sidebar_open = false;
                }
                let tip = if floating {
                    crate::i18n::say("Dock at the side")
                } else {
                    crate::i18n::say("Float above the page")
                };
                if dark_icon_button(ui, IconKind::FrontLayer, floating, tip, 28.0).clicked() {
                    ui.data_mut(|d| d.insert_temp(mode_id, !floating));
                }
            });
        });
        ui.add_space(6.0);
        let tabs = [
            (SidebarTab::Thumbnails, IconKind::Page),
            (SidebarTab::Outline, IconKind::List),
            (SidebarTab::Bookmarks, IconKind::Bookmark),
            (SidebarTab::Markups, IconKind::Highlighter),
            (SidebarTab::Layers, IconKind::Grid),
            (SidebarTab::Audio, IconKind::Mic),
        ];
        let (track, track_resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
        ui.painter().rect(
            track,
            16,
            seg_track(),
            Stroke::NONE,
            egui::StrokeKind::Inside,
        );
        let w = track.width() / tabs.len() as f32;
        let sel_idx = tabs
            .iter()
            .position(|(t, _)| *t == app.split_ui.sidebar_tab)
            .unwrap_or(0);
        let pill_dx = super::motion::spring_to(
            ui.ctx(),
            track_resp.id.with("sb_pill_x"),
            w * sel_idx as f32,
            0.22,
            1.0,
        );
        let pill_rect = Rect::from_min_size(
            Pos2::new(track.left() + pill_dx, track.top()),
            Vec2::new(w, track.height()),
        )
        .shrink(3.0);
        ui.painter().rect(
            pill_rect,
            13,
            seg_pill(),
            Stroke::NONE,
            egui::StrokeKind::Inside,
        );
        for (i, (t, ic)) in tabs.iter().enumerate() {
            let r = Rect::from_min_size(
                Pos2::new(track.left() + w * i as f32, track.top()),
                Vec2::new(w, track.height()),
            )
            .shrink(3.0);
            let resp = ui
                .interact(r, ui.scope_id().with(("sb_tab", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let is_sel = app.split_ui.sidebar_tab == *t;
            let h_t = crate::ui::motion::hover_fade(ui.ctx(), resp.id, resp.hovered() && !is_sel);
            if !is_sel && h_t > 0.01 {
                ui.painter()
                    .rect_filled(r, 13, toolbar_hover().gamma_multiply(h_t));
            }
            paint_icon(
                ui.painter(),
                Rect::from_center_size(r.center(), Vec2::splat(16.0)),
                *ic,
                if is_sel {
                    accent_ink()
                } else {
                    text_secondary()
                },
            );
            if resp
                .tip(match t {
                    SidebarTab::Thumbnails => crate::i18n::say("Pages"),
                    SidebarTab::Outline => crate::i18n::say("Outline"),
                    SidebarTab::Bookmarks => crate::i18n::say("Bookmarks"),
                    SidebarTab::Markups => crate::i18n::say("Markups"),
                    SidebarTab::Layers => crate::i18n::say("Layers"),
                    SidebarTab::Audio => crate::i18n::say("Audio"),
                })
                .clicked()
            {
                app.split_ui.sidebar_tab = *t;
            }
        }
        ui.add_space(8.0);

        match app.split_ui.sidebar_tab {
            SidebarTab::Thumbnails => show_thumbnails_tab(ui, app),
            SidebarTab::Bookmarks => show_bookmarks_tab(ui, app),
            SidebarTab::Outline => show_outline_tab(ui, app),
            SidebarTab::Markups => show_markups_tab(ui, app),
            SidebarTab::Layers => show_layers_tab(ui, app),
            SidebarTab::Audio => super::toolbar_view::show_audio_drawer(ui, app),
        }
    };
    if floating {
        if open {
            let area = ctx.content_rect();
            egui::Window::new(crate::i18n::say("Page navigator"))
                .id(egui::Id::unique("page_navigator_window"))
                .title_bar(false)
                .resizable(true)
                .frame(egui::Frame::NONE)
                .default_pos(area.min + Vec2::splat(12.0))
                .default_size(Vec2::new(244.0, 400.0))
                .constrain_to(area)
                .show(ctx, |ui| {
                    super::surfaces::frame(
                        ui,
                        16,
                        super::surfaces::Elevation::Sheet,
                        Margin::same(12),
                        content,
                    );
                });
        }
    } else {
        let mut panel_open = open;
        super::motion::animated_side_panel(
            ui,
            "workspace_left_sidebar",
            is_left,
            228.0,
            &mut panel_open,
            bg_library_sidebar(),
            Margin {
                left: 8,
                right: 8,
                top: 8,
                bottom: if super::floating::on() { 0 } else { 8 },
            },
            content,
        );
        app.split_ui.sidebar_open = panel_open;
    }
}

fn show_thumbnails_tab(ui: &mut Ui, app: &mut NoteSysApp) {
    let mut action: Option<PageAction> = None;

    ui.horizontal(|ui| {
        let lbl = match app.split_ui.sidebar_page_filter {
            1 => crate::i18n::say("Bookmarks"),
            2 => crate::i18n::say("Annotated"),
            _ => crate::i18n::say("All Pages"),
        };
        if super::icons::pill_button(
            ui,
            None,
            lbl,
            Some(IconKind::ChevronDown),
            accent_color().gamma_multiply(0.14),
            accent_color(),
        )
        .tip("Cycle page filter: All Pages / Bookmarks / Annotated")
        .clicked()
        {
            app.split_ui.sidebar_page_filter = (app.split_ui.sidebar_page_filter + 1) % 3;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if super::icons::dark_icon_button(
                ui,
                IconKind::Import,
                false,
                crate::i18n::say("Import pages\u{2026}"),
                28.0,
            )
            .clicked()
            {
                super::sheets::open_import(app, true);
            }
        });
    });
    ui.add_space(6.0);

    // Thumbnails show the page itself (PDF page, photo), not only the ink on it: borrow the tab's PDF
    // renderer for this frame. Photo backgrounds use small sidebar-size decodes of only the rows on
    // screen (requested after the list is drawn, below), never full-size textures.
    let tab_i = app.active_tab;
    let mut pv = crate::engine::pdf_view::PdfView::default();
    if let Some(d) = app.open_docs.get_mut(tab_i) {
        std::mem::swap(&mut pv, &mut d.pdf_view);
    }
    let mut visible_backgrounds: Vec<String> = Vec::new();
    let Some(doc) = app.open_docs.get(app.active_tab) else {
        return;
    };
    let active_page = doc.active_page;
    let total = doc.notebook.pages.len();
    let pages_snapshot = &doc.notebook.pages;

    let thumb_w = ((ui.available_width() - 8.0 - 2.0 * 10.0) / 2.0)
        .floor()
        .clamp(56.0, 120.0);
    let filter_mode = app.split_ui.sidebar_page_filter;
    let indices: Vec<usize> = (0..total)
        .filter(|&i| match filter_mode {
            1 => pages_snapshot[i].bookmarked,
            2 => {
                let p = &pages_snapshot[i];
                !p.strokes.is_empty()
                    || !p.shapes.is_empty()
                    || !p.text_boxes.is_empty()
                    || !p.sticky_notes.is_empty()
                    || !p.text_markups.is_empty()
            }
            _ => true,
        })
        .collect();
    let max_thumb_h = indices
        .iter()
        .map(|&idx| {
            let (w_mm, h_mm) = pages_snapshot[idx].effective_dimensions_mm();
            (thumb_w * (h_mm / w_mm.max(1.0)).clamp(0.5, 1.6)).clamp(64.0, 132.0)
        })
        .fold(64.0_f32, f32::max);
    let pair_rows = indices.len().div_ceil(2);
    let total_rows = pair_rows + 1;
    let slot_h = (max_thumb_h + 30.0).max(thumb_w * 1.3 + 4.0);
    let item_gap_y = ui.spacing().item_spacing.y;

    ScrollArea::vertical().show_rows(ui, slot_h, total_rows, |ui, row_range| {
        for row_idx in row_range {
            if row_idx == pair_rows {
                // Dashed "+" tile ends the grid, as in GoodNotes.
                let tile_w = thumb_w + 10.0;
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), (slot_h - item_gap_y).max(40.0)),
                    egui::Layout::left_to_right(egui::Align::TOP),
                    |ui| {
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(tile_w, (thumb_w * 1.3).min(slot_h - item_gap_y)),
                            Sense::click(),
                        );
                        let col = if resp.hovered() {
                            accent_color()
                        } else {
                            accent_color().gamma_multiply(0.6)
                        };
                        let corners = [
                            rect.left_top(),
                            rect.right_top(),
                            rect.right_bottom(),
                            rect.left_bottom(),
                            rect.left_top(),
                        ];
                        for w in corners.windows(2) {
                            ui.painter().extend(egui::Shape::dashed_line(
                                &[w[0], w[1]],
                                Stroke::new(1.2_f32, col),
                                5.0,
                                4.0,
                            ));
                        }
                        paint_icon(
                            ui.painter(),
                            Rect::from_center_size(rect.center(), Vec2::splat(20.0)),
                            IconKind::Plus,
                            col,
                        );
                        if resp.tip("Add page").clicked() {
                            action = Some(PageAction::InsertAfter(total.saturating_sub(1)));
                        }
                    },
                );
                continue;
            }
            let start = row_idx * 2;
            let end = (start + 2).min(indices.len());
            let pair = &indices[start..end];
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), (slot_h - item_gap_y).max(40.0)),
                egui::Layout::left_to_right(egui::Align::TOP),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for &idx in pair {
                        let page = &pages_snapshot[idx];
                        let is_active = idx == active_page;
                        let frame_bg = if is_active {
                            sidebar_active()
                        } else {
                            card_fill()
                        };

                        ui.allocate_ui_with_layout(
                            Vec2::new(thumb_w + 10.0, (slot_h - item_gap_y).max(40.0)),
                            egui::Layout::top_down(egui::Align::Center),
                            |ui| {
                                ui.set_max_width(thumb_w + 10.0);
                                Frame::new()
                                    .fill(frame_bg)
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::same(4))
                                    .show(ui, |ui| {
                                        ui.vertical_centered(|ui| {
                                            ui.set_width(thumb_w);
                                            let (w_mm, h_mm) = page.effective_dimensions_mm();
                                            let aspect = (h_mm / w_mm.max(1.0)).clamp(0.5, 1.6);
                                            let thumb_h = (thumb_w * aspect).min(132.0);

                                            let (rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(thumb_w, thumb_h),
                                                Sense::click_and_drag(),
                                            );
                                            resp.dnd_set_drag_payload((doc.notebook.id, idx));
                                            if let Some(payload) =
                                                resp.dnd_release_payload::<(Uuid, usize)>()
                                                && payload.0 == doc.notebook.id
                                                && payload.1 != idx
                                            {
                                                action = Some(PageAction::MoveTo(payload.1, idx));
                                            }
                                            if ui.is_rect_visible(rect) {
                                                let tex = if page.pdf_page_index.is_some() {
                                                    pv.texture(
                                                        ui.ctx(),
                                                        doc.notebook.id,
                                                        page,
                                                        &doc.assets,
                                                        thumb_w * ui.ctx().pixels_per_point(),
                                                    )
                                                    .map(|t| t.id())
                                                } else if let Some(k) =
                                                    page.background_asset.as_ref()
                                                {
                                                    visible_backgrounds.push(k.clone());
                                                    doc.thumb_images
                                                        .get(k)
                                                        .map(|(t, _)| t.id())
                                                        .or_else(|| {
                                                            doc.textures.get(k).map(|t| t.id())
                                                        })
                                                } else {
                                                    None
                                                };
                                                super::preview::set_preview_background(tex);
                                                paint_mini_page_preview(ui.painter(), rect, page);
                                                if is_active {
                                                    let line = Stroke::new(2.0_f32, accent_color());
                                                    let side = egui::StrokeKind::Outside;
                                                    ui.painter().rect_stroke(rect, 4, line, side);
                                                }
                                            }

                                            if resp.clicked() {
                                                action = Some(PageAction::Select(idx));
                                            }

                                            // Bookmark indicator in top-right corner of thumbnail
                                            let bm_rect = Rect::from_min_size(
                                                Pos2::new(rect.right() - 16.0, rect.top() + 3.0),
                                                Vec2::splat(13.0),
                                            );
                                            let bm_resp = ui.interact(
                                                bm_rect,
                                                ui.scope_id().with(("bm_thumb", page.id)),
                                                Sense::click(),
                                            );
                                            paint_icon(
                                                ui.painter(),
                                                bm_rect,
                                                if page.bookmarked {
                                                    IconKind::BookmarkFilled
                                                } else {
                                                    IconKind::Bookmark
                                                },
                                                if page.bookmarked {
                                                    ACCENT_DANGER
                                                } else {
                                                    Color32::from_rgba_unmultiplied(
                                                        120, 125, 138, 170,
                                                    )
                                                },
                                            );
                                            if bm_resp.clicked() {
                                                action = Some(PageAction::ToggleBookmark(idx));
                                            }

                                            crate::ui::widgets::clean_context_menu(
                                                &resp,
                                                ("sb_page_ctx", idx),
                                                |ui| {
                                                    if crate::ui::icons::row_for(
                                                        ui,
                                                        "Insert Page Before",
                                                    )
                                                    .clicked()
                                                    {
                                                        action =
                                                            Some(PageAction::InsertBefore(idx));
                                                        ui.close();
                                                    }
                                                    if crate::ui::icons::row_for(
                                                        ui,
                                                        "Insert Page After",
                                                    )
                                                    .clicked()
                                                    {
                                                        action = Some(PageAction::InsertAfter(idx));
                                                        ui.close();
                                                    }
                                                    if crate::ui::icons::row_for(
                                                        ui,
                                                        "Duplicate Page",
                                                    )
                                                    .clicked()
                                                    {
                                                        action = Some(PageAction::Duplicate(idx));
                                                        ui.close();
                                                    }
                                                    if crate::ui::icons::row_for(
                                                        ui,
                                                        "Rotate 90 deg",
                                                    )
                                                    .clicked()
                                                    {
                                                        action = Some(PageAction::Rotate(idx));
                                                        ui.close();
                                                    }
                                                    if crate::ui::icons::row_for(
                                                        ui,
                                                        "Recognize Text (OCR)",
                                                    )
                                                    .clicked()
                                                    {
                                                        action = Some(PageAction::Recognize(idx));
                                                        ui.close();
                                                    }
                                                    if idx > 0
                                                        && crate::ui::icons::row_for(ui, "Move Up")
                                                            .clicked()
                                                    {
                                                        action = Some(PageAction::MoveUp(idx));
                                                        ui.close();
                                                    }
                                                    if idx + 1 < total
                                                        && crate::ui::icons::row_for(
                                                            ui,
                                                            "Move Down",
                                                        )
                                                        .clicked()
                                                    {
                                                        action = Some(PageAction::MoveDown(idx));
                                                        ui.close();
                                                    }
                                                    if crate::ui::icons::row_for(ui, "Add Sub-page")
                                                        .clicked()
                                                    {
                                                        action = Some(PageAction::AddSubPage(idx));
                                                        ui.close();
                                                    }
                                                    if page.parent_page_id.is_some()
                                                        && crate::ui::icons::row_for(
                                                            ui,
                                                            "Promote Page",
                                                        )
                                                        .clicked()
                                                    {
                                                        action = Some(PageAction::Promote(idx));
                                                        ui.close();
                                                    }
                                                    ui.separator();
                                                    if total > 1
                                                        && crate::ui::icons::row_for(
                                                            ui,
                                                            "Delete Page",
                                                        )
                                                        .clicked()
                                                    {
                                                        action = Some(PageAction::Delete(idx));
                                                        ui.close();
                                                    }
                                                },
                                            );

                                            ui.add_space(2.0);
                                            let num_lbl = if page.parent_page_id.is_some() {
                                                format!("  ↳ {}", idx + 1)
                                            } else {
                                                format!("{}", idx + 1)
                                            };
                                            ui.label(RichText::new(num_lbl).size(11.0).color(
                                                if is_active {
                                                    accent_ink()
                                                } else {
                                                    text_secondary()
                                                },
                                            ));
                                        });
                                    });
                            },
                        );
                    }
                },
            );
        }
    });

    if let Some(d) = app.open_docs.get_mut(tab_i) {
        std::mem::swap(&mut pv, &mut d.pdf_view);
        for k in &visible_backgrounds {
            let _ = d.resolve_thumb_image(ui.ctx(), k);
        }
    }
    if let Some(act) = action {
        apply_page_action(app, act);
    }
}

fn show_bookmarks_tab(ui: &mut Ui, app: &mut NoteSysApp) {
    let Some(doc) = app.open_docs.get(app.active_tab) else {
        return;
    };
    let bookmarked_indices: Vec<usize> = doc
        .notebook
        .pages
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.bookmarked.then_some(i))
        .collect();

    if bookmarked_indices.is_empty() {
        let text = crate::i18n::say(
            "Pages you come back to often. The bookmark sign on a page's preview does the same.",
        );
        if super::empty::show(
            ui,
            IconKind::Bookmark,
            crate::i18n::say("No bookmarks yet"),
            text,
            Some(crate::i18n::say("Bookmark this page")),
        ) {
            let doc = &mut app.open_docs[app.active_tab];
            let page = doc.active_page;
            if let Some(page) = doc.notebook.pages.get_mut(page) {
                page.bookmarked = true;
                doc.dirty = true;
                doc.notebook.touch();
            }
        }
        return;
    }

    let mut jump_to = None;
    ScrollArea::vertical().show(ui, |ui| {
        for &idx in &bookmarked_indices {
            let page = &doc.notebook.pages[idx];
            Frame::new()
                .fill(card_fill())
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(150.0, 110.0), Sense::click());
                    paint_mini_page_preview(ui.painter(), rect, page);
                    if resp.clicked() {
                        jump_to = Some(idx);
                    }
                    ui.label(RichText::new(crate::i18n::fill("Page {}", &[&(idx + 1)])).strong());
                });
            ui.add_space(8.0);
        }
    });

    if let Some(idx) = jump_to
        && let Some(doc) = app.open_docs.get_mut(app.active_tab)
    {
        doc.go_to_page(idx);
    }
}

fn show_outline_tab(ui: &mut Ui, app: &mut NoteSysApp) {
    let mut jump_to = None;
    let mut add_title = None;
    ui.horizontal_wrapped(|ui| {
        if ui.button(crate::i18n::say("Knowledge…")).clicked() {
            app.screen = super::state::AppScreen::Library;
            app.library_ui.section = super::state::LibrarySection::Knowledge;
        }
    });

    ui.horizontal(|ui| {
        ui.add(
            crate::ui::theme::line_edit(&mut app.new_outline_title)
                .hint_text(crate::i18n::say("Add Page to Outline\u{2026}"))
                .desired_width(150.0),
        );
        if crate::ui::icons::dark_icon_button(
            ui,
            crate::ui::icons::IconKind::Plus,
            false,
            crate::i18n::say("Add"),
            crate::ui::grid::COMPACT,
        )
        .clicked()
        {
            let t = app.new_outline_title.trim().to_string();
            if !t.is_empty() {
                add_title = Some(t);
                app.new_outline_title.clear();
            }
        }
    });
    ui.add_space(8.0);

    if let Some(title) = add_title
        && let Some(doc) = app.open_docs.get_mut(app.active_tab)
    {
        let p = doc.active_page;
        doc.notebook.outline.push(OutlineItem {
            title,
            page_index: p,
            children: Vec::new(),
        });
        doc.notebook.touch();
        doc.dirty = true;
    }

    let Some(doc) = app.open_docs.get(app.active_tab) else {
        return;
    };
    let current = doc.active_page;
    let outline = doc.notebook.outline.clone();

    if outline.is_empty() {
        {
            let text = crate::i18n::say(
                "The chapters of this notebook. Add the page you are on above, or take the first line of every page.",
            );
            if super::empty::show(
                ui,
                IconKind::List,
                crate::i18n::say("No outline yet"),
                text,
                Some(crate::i18n::say("Make an outline")),
            ) {
                let doc = &mut app.open_docs[app.active_tab];
                doc.notebook.outline = doc
                    .notebook
                    .pages
                    .iter()
                    .enumerate()
                    .filter_map(|(page_index, page)| {
                        let text = page.searchable_text();
                        let heading = text.lines().map(str::trim).find(|s| !s.is_empty())?;
                        Some(OutlineItem {
                            title: heading.chars().take(80).collect(),
                            page_index,
                            children: Vec::new(),
                        })
                    })
                    .collect();
                if doc.notebook.outline.is_empty() {
                    app.notify("No page text found. Add an outline entry above.");
                } else {
                    doc.dirty = true;
                    doc.notebook.touch();
                }
            }
        }
        return;
    }

    fn sections_by_page<'a>(items: &'a [OutlineItem], sections: &mut Vec<(usize, &'a str)>) {
        for item in items {
            sections.push((item.page_index, &item.title));
            sections_by_page(&item.children, sections);
        }
    }

    let mut sections = Vec::new();
    sections_by_page(&outline, &mut sections);
    sections.sort_by_key(|(page, _)| *page);
    sections.dedup_by_key(|(page, _)| *page);
    if sections.len() > 1 {
        let active = sections
            .partition_point(|(page, _)| *page <= current)
            .saturating_sub(1);
        let last = sections.len() - 1;
        let mut position = active as f32 / last as f32;
        ui.horizontal(|ui| {
            let rail_id = ui.make_persistent_id(("document_outline_rail", doc.notebook.id));
            if super::nsm::scroll_index(ui, rail_id, &mut position, sections.len()) {
                let index = ((position * last as f32).round() as usize).min(last);
                jump_to = Some(sections[index].0);
            }
            let (_, title) = sections[((position * last as f32).round() as usize).min(last)];
            ui.label(RichText::new(title).size(12.0).color(text_secondary()));
        });
    }

    enum OutlineAction {
        Jump(usize),
        AddChild(Vec<usize>),
        Rename(Vec<usize>, String),
        Move(Vec<usize>, isize),
        Indent(Vec<usize>),
        Outdent(Vec<usize>),
        Remove(Vec<usize>),
    }
    let rename_id = ui.scope_id().with("outline_rename_state");
    let mut rename_state: Option<(Vec<usize>, String)> = ui.data(|d| d.get_temp(rename_id));
    let mut ol_act: Option<OutlineAction> = None;

    fn draw_editable_outline(
        ui: &mut Ui,
        items: &[OutlineItem],
        prefix: &mut Vec<usize>,
        active_page: usize,
        rename_state: &mut Option<(Vec<usize>, String)>,
        ol_act: &mut Option<OutlineAction>,
    ) {
        let len = items.len();
        for (i, item) in items.iter().enumerate() {
            prefix.push(i);
            let path = prefix.clone();
            let depth = path.len().saturating_sub(1);
            let collapse_id = ui.scope_id().with(("ol_collapse", &path));
            let mut collapsed: bool = ui.data(|d| d.get_temp(collapse_id)).unwrap_or(false);
            let editing = rename_state.as_ref().is_some_and(|(p, _)| *p == path);
            ui.horizontal(|ui| {
                ui.add_space(depth as f32 * 12.0);
                if !item.children.is_empty() {
                    let lbl = if collapsed { "\u{25b8}" } else { "\u{25be}" };
                    if ui.small_button(lbl).clicked() {
                        collapsed = !collapsed;
                        ui.data_mut(|d| d.insert_temp(collapse_id, collapsed));
                    }
                } else {
                    ui.add_space(16.0);
                }
                if editing {
                    if let Some((_, buf)) = rename_state.as_mut() {
                        let resp = ui.add(crate::ui::theme::line_edit(buf).desired_width(110.0));
                        let commit = ui.small_button("OK").clicked()
                            || (resp.lost_focus() && ui.input(|k| k.key_pressed(egui::Key::Enter)));
                        if commit {
                            *ol_act = Some(OutlineAction::Rename(path.clone(), buf.clone()));
                        }
                    }
                } else {
                    let resp = ui.selectable_label(
                        item.page_index == active_page,
                        format!("{} (p.{})", item.title, item.page_index + 1),
                    );
                    if resp.clicked() {
                        *ol_act = Some(OutlineAction::Jump(item.page_index));
                    }
                    let path_c = path.clone();
                    crate::ui::widgets::clean_context_menu(&resp, ("sb_ol_ctx", &path_c), |ui| {
                        if ui
                            .button(crate::i18n::say("Add Sub-bookmark Here"))
                            .clicked()
                        {
                            *ol_act = Some(OutlineAction::AddChild(path_c.clone()));
                            ui.close();
                        }
                        if ui.button(crate::i18n::say("Rename")).clicked() {
                            *rename_state = Some((path_c.clone(), item.title.clone()));
                            ui.close();
                        }
                        if i > 0 && ui.button(crate::i18n::say("Move Up")).clicked() {
                            *ol_act = Some(OutlineAction::Move(path_c.clone(), -1));
                            ui.close();
                        }
                        if i + 1 < len && ui.button(crate::i18n::say("Move Down")).clicked() {
                            *ol_act = Some(OutlineAction::Move(path_c.clone(), 1));
                            ui.close();
                        }
                        if i > 0 && ui.button(crate::i18n::say("Nest Under Above")).clicked() {
                            *ol_act = Some(OutlineAction::Indent(path_c.clone()));
                            ui.close();
                        }
                        if depth > 0 && ui.button(crate::i18n::say("Promote Level")).clicked() {
                            *ol_act = Some(OutlineAction::Outdent(path_c.clone()));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(crate::i18n::say("Delete")).clicked() {
                            *ol_act = Some(OutlineAction::Remove(path_c.clone()));
                            ui.close();
                        }
                    });
                }
            });
            if !collapsed && !item.children.is_empty() {
                draw_editable_outline(
                    ui,
                    &item.children,
                    prefix,
                    active_page,
                    rename_state,
                    ol_act,
                );
            }
            prefix.pop();
        }
    }

    let sort_id = ui.scope_id().with("outline_by_page");
    let mut by_page = ui.data(|d| d.get_temp::<bool>(sort_id)).unwrap_or(false);
    if super::widgets::toggle(ui, &mut by_page, crate::i18n::say("Sort by page number")).changed() {
        ui.data_mut(|d| d.insert_temp(sort_id, by_page));
    }
    if by_page {
        fn sort_tree(items: &mut [OutlineItem]) {
            items.sort_by_key(|item| item.page_index);
            for item in items {
                sort_tree(&mut item.children);
            }
        }
        let mut sorted = outline;
        sort_tree(&mut sorted);
        ScrollArea::vertical().show(ui, |ui| {
            for item in &sorted {
                draw_outline_tree(ui, item, 0, &mut jump_to);
            }
        });
    } else {
        ScrollArea::vertical().show(ui, |ui| {
            let mut prefix = Vec::new();
            draw_editable_outline(
                ui,
                &outline,
                &mut prefix,
                current,
                &mut rename_state,
                &mut ol_act,
            );
        });
    }
    ui.data_mut(|d| d.insert_temp(rename_id, rename_state));

    if let Some(act) = ol_act
        && let Some(doc) = app.open_docs.get_mut(app.active_tab)
    {
        use crate::model::document::*;
        let mut mutated = false;
        match act {
            OutlineAction::Jump(idx) => doc.go_to_page(idx),
            OutlineAction::AddChild(path) => {
                mutated = add_outline_child(
                    &mut doc.notebook.outline,
                    Some(&path),
                    crate::i18n::fill("Sub-section p.{}", &[&(current + 1)]),
                    current,
                );
            }
            OutlineAction::Rename(path, title) => {
                mutated = rename_outline_at(&mut doc.notebook.outline, &path, &title);
                ui.data_mut(|d| d.remove::<Option<(Vec<usize>, String)>>(rename_id));
            }
            OutlineAction::Move(path, delta) => {
                mutated = move_outline_at(&mut doc.notebook.outline, &path, delta);
            }
            OutlineAction::Indent(path) => {
                mutated = indent_outline_at(&mut doc.notebook.outline, &path);
            }
            OutlineAction::Outdent(path) => {
                mutated = outdent_outline_at(&mut doc.notebook.outline, &path);
            }
            OutlineAction::Remove(path) => {
                mutated = remove_outline_at(&mut doc.notebook.outline, &path).is_some();
            }
        }
        if mutated {
            doc.notebook.touch();
            doc.dirty = true;
        }
    } else if let Some(idx) = jump_to
        && let Some(doc) = app.open_docs.get_mut(app.active_tab)
    {
        doc.go_to_page(idx);
    }
}

fn draw_outline_tree(ui: &mut Ui, item: &OutlineItem, depth: usize, jump_to: &mut Option<usize>) {
    ui.horizontal(|ui| {
        ui.add_space(depth as f32 * 14.0);
        if ui
            .selectable_label(
                false,
                format!("{}  (p.{})", item.title, item.page_index + 1),
            )
            .clicked()
        {
            *jump_to = Some(item.page_index);
        }
    });
    for child in &item.children {
        draw_outline_tree(ui, child, depth + 1, jump_to);
    }
}

enum PageAction {
    Select(usize),
    ToggleBookmark(usize),
    InsertBefore(usize),
    InsertAfter(usize),
    Duplicate(usize),
    Rotate(usize),
    MoveTo(usize, usize),
    MoveUp(usize),
    MoveDown(usize),
    AddSubPage(usize),
    Promote(usize),
    Delete(usize),
    Recognize(usize),
}

fn apply_page_action(app: &mut NoteSysApp, act: PageAction) {
    match act {
        PageAction::Recognize(idx) => {
            app.start_ocr(idx);
            return;
        }
        PageAction::InsertBefore(idx) => {
            if let Some(doc) = app.open_docs.get_mut(app.active_tab) {
                doc.go_to_page(idx);
                let tmpl = doc.notebook.default_template;
                let theme = doc.notebook.default_theme;
                app.insert_blank_page(InsertPosition::Before, tmpl, theme);
            }
            return;
        }
        PageAction::InsertAfter(idx) => {
            if let Some(doc) = app.open_docs.get_mut(app.active_tab) {
                doc.go_to_page(idx);
                let tmpl = doc.notebook.default_template;
                let theme = doc.notebook.default_theme;
                app.insert_blank_page(InsertPosition::After, tmpl, theme);
            }
            return;
        }
        _ => {}
    }

    let Some(doc) = app.open_docs.get_mut(app.active_tab) else {
        return;
    };
    match act {
        PageAction::Select(i) => doc.go_to_page(i),
        PageAction::ToggleBookmark(i) => {
            if let Some(p) = doc.notebook.pages.get_mut(i) {
                p.bookmarked = !p.bookmarked;
                doc.notebook.touch();
                doc.dirty = true;
            }
        }
        PageAction::Duplicate(i) => {
            if let Some(mut copy) = doc.notebook.pages.get(i).cloned() {
                doc.notebook
                    .remap_destinations(|n| Some(if n > i { n + 1 } else { n }));
                copy.pdf_links = doc.notebook.pages[i].pdf_links.clone();
                copy.id = Uuid::new_v4();
                doc.notebook.pages.insert(i + 1, copy);
                doc.quadtrees.insert(i + 1, None);
                doc.go_to_page(i + 1);
                doc.notebook.touch();
                doc.dirty = true;
            }
        }
        PageAction::Rotate(i) => {
            if let Some(p) = doc.notebook.pages.get_mut(i) {
                p.rotate_90();
                doc.invalidate_quadtree(i);
                doc.notebook.touch();
                doc.dirty = true;
            }
        }
        PageAction::MoveTo(from, to)
            if from < doc.notebook.pages.len() && to < doc.notebook.pages.len() =>
        {
            doc.notebook.remap_destinations(|n| {
                Some(if n == from {
                    to
                } else if from < to && n > from && n <= to {
                    n - 1
                } else if to < from && n >= to && n < from {
                    n + 1
                } else {
                    n
                })
            });
            let page = doc.notebook.pages.remove(from);
            doc.notebook.pages.insert(to, page);
            if doc.quadtrees.len() < doc.notebook.pages.len() {
                doc.quadtrees.resize(doc.notebook.pages.len(), None);
            }
            if from < doc.quadtrees.len() {
                let tree = doc.quadtrees.remove(from);
                doc.quadtrees.insert(to.min(doc.quadtrees.len()), tree);
            }
            doc.go_to_page(to);
            doc.notebook.touch();
            doc.dirty = true;
        }
        PageAction::MoveUp(i) if i > 0 && i < doc.notebook.pages.len() => {
            doc.notebook.remap_destinations(|n| {
                Some(if n == i {
                    i - 1
                } else if n == i - 1 {
                    i
                } else {
                    n
                })
            });
            doc.notebook.pages.swap(i, i - 1);
            doc.quadtrees.swap(i, i - 1);
            doc.go_to_page(i - 1);
            doc.notebook.touch();
            doc.dirty = true;
        }
        PageAction::MoveDown(i) if i + 1 < doc.notebook.pages.len() => {
            doc.notebook.remap_destinations(|n| {
                Some(if n == i {
                    i + 1
                } else if n == i + 1 {
                    i
                } else {
                    n
                })
            });
            doc.notebook.pages.swap(i, i + 1);
            doc.quadtrees.swap(i, i + 1);
            doc.go_to_page(i + 1);
            doc.notebook.touch();
            doc.dirty = true;
        }
        PageAction::AddSubPage(i) => {
            if let Some(parent) = doc.notebook.pages.get(i) {
                let parent_id = parent.id;
                let size = parent.paper_size();
                let tmpl = doc.notebook.default_template;
                let theme = doc.notebook.default_theme;
                let mut child = Page::new(size, tmpl, theme);
                child.parent_page_id = Some(parent_id);
                doc.notebook
                    .remap_destinations(|n| Some(if n > i { n + 1 } else { n }));
                doc.notebook.pages.insert(i + 1, child);
                doc.quadtrees.insert(i + 1, None);
                doc.go_to_page(i + 1);
                doc.notebook.touch();
                doc.dirty = true;
            }
        }
        PageAction::Promote(i) => {
            if let Some(p) = doc.notebook.pages.get_mut(i) {
                p.parent_page_id = None;
                doc.notebook.touch();
                doc.dirty = true;
            }
        }
        PageAction::Delete(i) => doc.trash_page(i),
        _ => {}
    }
}

/// Live vector mini-preview of a page for the sidebar thumbnails grid.
pub fn paint_mini_page_preview(painter: &egui::Painter, rect: Rect, page: &Page) {
    crate::ui::preview::paint_page_preview(painter, rect, page);
}

const MAX_MARKUP_IMPORT_BYTES: u64 = 16 << 20;

enum MarkupImportResult {
    Imported {
        is_xfdf: bool,
        count: usize,
        pages: Vec<(
            Vec<crate::model::ink::TextMarkup>,
            Vec<crate::model::ink::VectorShape>,
            Vec<crate::model::ink::StickyNote>,
            Vec<crate::model::ink::TextBox>,
            Vec<crate::model::measurements::Measurement>,
        )>,
    },
    Failed(String),
}

thread_local! {
    static MARKUP_IMPORT_RX: std::cell::RefCell<
        Option<std::sync::mpsc::Receiver<MarkupImportResult>>
    > = const { std::cell::RefCell::new(None) };
    static SUMMARY_PDF_RX: std::cell::RefCell<
        Option<std::sync::mpsc::Receiver<Result<String, String>>>
    > = const { std::cell::RefCell::new(None) };
}

fn show_markups_tab(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::engine::markup_io::{
        MarkupGroupBy, MarkupSortField, add_reply_to_annotation, apply_annotation_to_pages,
        collect_markup_rows, compute_aggregations, export_comment_summary_pdf, export_markups_csv,
        export_notebook_xfdf, filter_and_sort_rows, group_rows, import_markups_csv,
        import_xfdf_into_notebook, set_markup_review_status, update_markup_note,
    };

    // Poll background CSV/XFDF import result without blocking the UI thread.
    let import_res = MARKUP_IMPORT_RX.with_borrow_mut(|slot| {
        let rx = slot.as_ref()?;
        match rx.try_recv() {
            Ok(res) => {
                *slot = None;
                Some(res)
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                *slot = None;
                Some(MarkupImportResult::Failed(
                    crate::i18n::say("Import stopped").to_owned(),
                ))
            }
        }
    });
    if let Some(res) = import_res {
        match res {
            MarkupImportResult::Imported {
                is_xfdf,
                count,
                pages,
            } => {
                if let Some(doc) = app.open_docs.get_mut(app.active_tab) {
                    for (idx, (tms, shs, sns, tbs, ms)) in pages.into_iter().enumerate() {
                        if let Some(page) = doc.notebook.pages.get_mut(idx) {
                            let changed = !tms.is_empty()
                                || !shs.is_empty()
                                || !sns.is_empty()
                                || !tbs.is_empty()
                                || !ms.is_empty();
                            page.text_markups.extend(tms);
                            page.shapes.extend(shs);
                            page.sticky_notes.extend(sns);
                            page.text_boxes.extend(tbs);
                            page.measurements.extend(ms);
                            if changed {
                                page.bump_dirty();
                            }
                        }
                    }
                    doc.notebook.touch();
                    doc.dirty = true;
                    let msg = if is_xfdf {
                        crate::i18n::fill("Imported {n} annotations from XFDF", &[&count])
                    } else {
                        crate::i18n::fill("Imported {n} markups from CSV", &[&count])
                    };
                    app.notify(msg);
                }
            }
            MarkupImportResult::Failed(e) => app.notify(e),
        }
    }

    // Poll background Comment Summary PDF export result.
    let summary_res = SUMMARY_PDF_RX.with_borrow_mut(|slot| {
        let rx = slot.as_ref()?;
        match rx.try_recv() {
            Ok(res) => {
                *slot = None;
                Some(res)
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                *slot = None;
                Some(Err(crate::i18n::say("Summary export stopped").to_owned()))
            }
        }
    });
    if let Some(res) = summary_res {
        match res {
            Ok(msg) | Err(msg) => app.notify(msg),
        }
    }

    let Some(doc) = app.open_docs.get_mut(app.active_tab) else {
        return;
    };
    if doc.markups_cache_rev != doc.notebook.revision {
        doc.markups_cache_rows = collect_markup_rows(&doc.notebook);
        doc.markups_cache_rev = doc.notebook.revision;
    }
    let page_count = doc.notebook.pages.len();
    let doubtful_spans = crate::engine::pdf_searchable::collect_doubtful_spans(&doc.notebook);
    let mut scan_jump: Option<usize> = None;
    let mut scan_confirm: Option<(usize, usize, String)> = None;
    if !doubtful_spans.is_empty() {
        let heading = crate::i18n::fill("Scan review ({})", &[&doubtful_spans.len()]);
        crate::ui::widgets::accordion(ui, "scan_review_section", &heading, false, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(crate::i18n::say("Highlight uncertain lines"))
                        .size(11.5)
                        .color(text_secondary()),
                );
                crate::ui::widgets::switch(ui, &mut app.markup_ui.show_scan_review);
            });
            ui.add_space(4.0);
            ScrollArea::vertical()
                .id_salt("scan_review_scroll")
                .max_height(180.0)
                .show(ui, |ui| {
                    for sp in &doubtful_spans {
                        let pct = (sp.confidence.clamp(0.0, 1.0) * 100.0).round() as u32;
                        let is_editing =
                            app.markup_ui.scan_edit_target == Some((sp.page_index, sp.span_index));
                        Frame::new()
                            .fill(card_fill())
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(8))
                            .stroke(Stroke::new(1.0_f32, border_subtle()))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if crate::ui::widgets::tool_chip(
                                        ui,
                                        &format!("P{}", sp.page_index + 1),
                                        is_editing,
                                    )
                                    .clicked()
                                    {
                                        scan_jump = Some(sp.page_index);
                                        app.markup_ui.scan_edit_target =
                                            Some((sp.page_index, sp.span_index));
                                        app.markup_ui.scan_edit_draft = sp.text.clone();
                                        app.markup_ui.show_scan_review = true;
                                    }
                                    ui.label(
                                        RichText::new(format!("{pct}%"))
                                            .size(10.5)
                                            .color(text_muted()),
                                    );
                                    if !is_editing
                                        && crate::ui::widgets::tool_chip(
                                            ui,
                                            crate::i18n::say("Edit"),
                                            false,
                                        )
                                        .clicked()
                                    {
                                        scan_jump = Some(sp.page_index);
                                        app.markup_ui.scan_edit_target =
                                            Some((sp.page_index, sp.span_index));
                                        app.markup_ui.scan_edit_draft = sp.text.clone();
                                    }
                                });
                                if is_editing {
                                    ui.add_space(2.0);
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            crate::ui::theme::line_edit(
                                                &mut app.markup_ui.scan_edit_draft,
                                            )
                                            .desired_width(120.0),
                                        );
                                        if crate::ui::widgets::tool_chip(
                                            ui,
                                            crate::i18n::say("Confirm"),
                                            true,
                                        )
                                        .clicked()
                                        {
                                            scan_confirm = Some((
                                                sp.page_index,
                                                sp.span_index,
                                                app.markup_ui.scan_edit_draft.clone(),
                                            ));
                                        }
                                    });
                                } else {
                                    ui.label(
                                        RichText::new(&sp.text).size(11.0).color(text_secondary()),
                                    );
                                }
                            });
                        ui.add_space(3.0);
                    }
                });
        });
        ui.add_space(6.0);
    }
    if let Some(p_idx) = scan_jump
        && let Some(doc) = app.open_docs.get_mut(app.active_tab)
    {
        doc.go_to_page(p_idx);
    }
    if let Some((p_idx, s_idx, text)) = scan_confirm
        && let Some(doc) = app.open_docs.get_mut(app.active_tab)
    {
        doc.push_undo_snapshot(p_idx);
        if crate::engine::pdf_searchable::update_ocr_span_text(
            &mut doc.notebook,
            p_idx,
            s_idx,
            text,
        ) {
            doc.notebook.touch();
            doc.dirty = true;
            app.markup_ui.scan_edit_target = None;
            app.markup_ui.scan_edit_draft.clear();
        }
    }

    // SwiftUI inset pill search field
    Frame::new()
        .fill(card_fill())
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 4))
        .stroke(Stroke::new(1.0_f32, border_subtle()))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (sr, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                crate::ui::icons::paint_icon(
                    ui.painter(),
                    sr,
                    crate::ui::icons::IconKind::Search,
                    text_muted(),
                );
                ui.add(
                    crate::ui::theme::line_edit(&mut app.markup_ui.query.search)
                        .frame(egui::Frame::NONE)
                        .hint_text(crate::i18n::say("Search markups\u{2026}"))
                        .desired_width(ui.available_width() - 22.0),
                );
                if !app.markup_ui.query.search.is_empty()
                    && crate::ui::icons::dark_icon_button(
                        ui,
                        crate::ui::icons::IconKind::Close,
                        false,
                        crate::i18n::say("Clear search"),
                        18.0,
                    )
                    .clicked()
                {
                    app.markup_ui.query.search.clear();
                }
            });
        });
    ui.add_space(6.0);

    // Unified 30px filter bar (Sort / Asc-Desc / Group)
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let sort_lbl = match app.markup_ui.query.sort_by {
            MarkupSortField::Page => crate::i18n::say("Page"),
            MarkupSortField::Kind => crate::i18n::say("Kind"),
            MarkupSortField::Author => crate::i18n::say("Author"),
            MarkupSortField::Color => crate::i18n::say("Color"),
            MarkupSortField::Subject => crate::i18n::say("Subject"),
            MarkupSortField::NumericValue => crate::i18n::say("Value"),
            MarkupSortField::Replies => crate::i18n::say("Replies"),
        };
        crate::ui::widgets::dropdown_sized(
            ui,
            "mk_sort",
            sort_lbl,
            &mut app.markup_ui.query.sort_by,
            &[
                (MarkupSortField::Page, crate::i18n::say("Page")),
                (MarkupSortField::Kind, crate::i18n::say("Kind")),
                (MarkupSortField::Author, crate::i18n::say("Author")),
                (MarkupSortField::Color, crate::i18n::say("Color")),
                (MarkupSortField::Subject, crate::i18n::say("Subject")),
                (MarkupSortField::NumericValue, crate::i18n::say("Value")),
                (MarkupSortField::Replies, crate::i18n::say("Replies")),
            ],
            92.0,
        );
        if crate::ui::widgets::tool_chip(
            ui,
            if app.markup_ui.query.descending {
                crate::i18n::say("Desc")
            } else {
                crate::i18n::say("Asc")
            },
            app.markup_ui.query.descending,
        )
        .tip("Toggle ascending / descending sort order")
        .clicked()
        {
            app.markup_ui.query.descending = !app.markup_ui.query.descending;
        }
        let group_lbl = match app.markup_ui.query.group_by {
            MarkupGroupBy::None => crate::i18n::say("Flat"),
            MarkupGroupBy::Page => crate::i18n::say("Page"),
            MarkupGroupBy::Kind => crate::i18n::say("Kind"),
            MarkupGroupBy::Author => crate::i18n::say("Author"),
            MarkupGroupBy::Color => crate::i18n::say("Color"),
        };
        crate::ui::widgets::dropdown_sized(
            ui,
            "mk_group",
            group_lbl,
            &mut app.markup_ui.query.group_by,
            &[
                (MarkupGroupBy::None, crate::i18n::say("Flat")),
                (MarkupGroupBy::Page, crate::i18n::say("Page")),
                (MarkupGroupBy::Kind, crate::i18n::say("Kind")),
                (MarkupGroupBy::Author, crate::i18n::say("Author")),
                (MarkupGroupBy::Color, crate::i18n::say("Color")),
            ],
            82.0,
        );
    });

    // Kind & Author filter dropdowns populated from existing rows
    let (kind_opts, author_opts) = {
        let mut kinds = std::collections::BTreeSet::new();
        let mut authors = std::collections::BTreeSet::new();
        for r in &app.open_docs[app.active_tab].markups_cache_rows {
            if !r.kind_label.trim().is_empty() {
                kinds.insert(r.kind_label.clone());
            }
            if !r.author.trim().is_empty() {
                authors.insert(r.author.clone());
            }
        }
        (
            kinds.into_iter().collect::<Vec<_>>(),
            authors.into_iter().collect::<Vec<_>>(),
        )
    };
    if !kind_opts.is_empty() || !author_opts.is_empty() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let mut kind_items: Vec<(Option<String>, &str)> =
                vec![(None, crate::i18n::say("All kinds"))];
            for k in &kind_opts {
                kind_items.push((Some(k.clone()), k.as_str()));
            }
            let cur_kind = app
                .markup_ui
                .query
                .kind_filter
                .as_deref()
                .unwrap_or_else(|| crate::i18n::say("All kinds"))
                .to_owned();
            crate::ui::widgets::dropdown_sized(
                ui,
                "mk_kind_filter",
                &cur_kind,
                &mut app.markup_ui.query.kind_filter,
                &kind_items,
                104.0,
            );

            let mut author_items: Vec<(Option<String>, &str)> =
                vec![(None, crate::i18n::say("All authors"))];
            for a in &author_opts {
                author_items.push((Some(a.clone()), a.as_str()));
            }
            let cur_author = app
                .markup_ui
                .query
                .author_filter
                .as_deref()
                .unwrap_or_else(|| crate::i18n::say("All authors"))
                .to_owned();
            crate::ui::widgets::dropdown_sized(
                ui,
                "mk_author_filter",
                &cur_author,
                &mut app.markup_ui.query.author_filter,
                &author_items,
                108.0,
            );
        });
    }

    let filtered = filter_and_sort_rows(
        &app.open_docs[app.active_tab].markups_cache_rows,
        &app.markup_ui.query,
    );
    let agg = compute_aggregations(&filtered, &app.markup_ui.custom_columns);
    let groups = group_rows(&filtered, app.markup_ui.query.group_by);

    ui.add_space(4.0);
    crate::ui::widgets::accordion(
        ui,
        "markups_cols_io",
        crate::i18n::say("Columns & Export"),
        false,
        |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    crate::ui::theme::line_edit(&mut app.markup_ui.new_custom_col_name)
                        .hint_text(crate::i18n::say("Custom col"))
                        .desired_width(120.0),
                );
                if crate::ui::widgets::tool_chip(ui, "+ Col", false).clicked() {
                    let c = app.markup_ui.new_custom_col_name.trim().to_string();
                    if !c.is_empty() && !app.markup_ui.custom_columns.contains(&c) {
                        app.markup_ui.custom_columns.push(c);
                        app.markup_ui.new_custom_col_name.clear();
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if crate::ui::widgets::tool_chip(ui, crate::i18n::say("Export CSV"), false)
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("markups.csv")
                        .save_file()
                {
                    let csv = export_markups_csv(&filtered, &app.markup_ui.custom_columns);
                    crate::engine::job_pool::JobPool::global().spawn_background(move || {
                        if let Err(e) =
                            crate::model::archive::write_file_atomically(&path, csv.as_bytes())
                        {
                            log_warn!(
                                "export",
                                "Markups CSV write failed for {}: {e}",
                                path.display()
                            );
                        } else {
                            log_info!("export", "Exported markups CSV to {}", path.display());
                        }
                    });
                    app.notify(crate::i18n::say("Exporting markups CSV\u{2026}"));
                }
                if crate::ui::widgets::tool_chip(ui, crate::i18n::say("Export XFDF"), false)
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("markups.xfdf")
                        .save_file()
                    && let Some(doc) = app.active_doc()
                {
                    let xfdf = export_notebook_xfdf(&doc.notebook, &doc.notebook.title);
                    crate::engine::job_pool::JobPool::global().spawn_background(move || {
                        if let Err(e) =
                            crate::model::archive::write_file_atomically(&path, xfdf.as_bytes())
                        {
                            log_warn!("export", "XFDF write failed for {}: {e}", path.display());
                        } else {
                            log_info!("export", "Exported XFDF annotations to {}", path.display());
                        }
                    });
                    app.notify(crate::i18n::say("Exporting XFDF annotations\u{2026}"));
                }
            });
            ui.horizontal(|ui| {
                let import_busy = MARKUP_IMPORT_RX.with_borrow(|s| s.is_some());
                if crate::ui::widgets::tool_chip(ui, crate::i18n::say("Import CSV"), !import_busy)
                    .clicked()
                    && !import_busy
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("CSV", &["csv"])
                        .pick_file()
                    && let Some(doc) = app.active_doc()
                {
                    let shell_sizes: Vec<(f32, f32)> = doc
                        .notebook
                        .pages
                        .iter()
                        .map(|p| (p.width_mm, p.height_mm))
                        .collect();
                    let (tx, rx) = std::sync::mpsc::channel();
                    MARKUP_IMPORT_RX.with_borrow_mut(|slot| *slot = Some(rx));
                    let bg_ctx = ui.ctx().clone();
                    crate::engine::job_pool::JobPool::global().spawn_background(move || {
                        let out = (|| {
                            let len = std::fs::metadata(&path)
                                .map_err(|e| format!("Failed to read CSV file: {e}"))?
                                .len();
                            if len > MAX_MARKUP_IMPORT_BYTES {
                                return Err("CSV file exceeds 16 MiB limit".to_owned());
                            }
                            let text = std::fs::read_to_string(&path)
                                .map_err(|e| format!("Failed to read CSV file: {e}"))?;
                            let mut shell = Notebook::new(
                                "Import",
                                None,
                                crate::model::document::CoverStyle::NoCover,
                                crate::model::document::PaperSize::Custom,
                                crate::model::document::PaperTemplate::Blank,
                                crate::model::document::PaperTheme::White,
                            );
                            shell.pages = shell_sizes
                                .into_iter()
                                .map(|(w, h)| {
                                    let mut p = Page::new(
                                        crate::model::document::PaperSize::Custom,
                                        crate::model::document::PaperTemplate::Blank,
                                        crate::model::document::PaperTheme::White,
                                    );
                                    p.width_mm = w;
                                    p.height_mm = h;
                                    p
                                })
                                .collect();
                            let count = import_markups_csv(&mut shell, &text)?;
                            let pages = shell
                                .pages
                                .into_iter()
                                .map(|p| {
                                    (
                                        p.text_markups,
                                        p.shapes,
                                        p.sticky_notes,
                                        p.text_boxes,
                                        p.measurements,
                                    )
                                })
                                .collect();
                            Ok(MarkupImportResult::Imported {
                                is_xfdf: false,
                                count,
                                pages,
                            })
                        })();
                        let _ = tx.send(out.unwrap_or_else(MarkupImportResult::Failed));
                        bg_ctx.request_repaint();
                    });
                    app.notify(crate::i18n::say("Importing CSV markups\u{2026}"));
                }
                if crate::ui::widgets::tool_chip(ui, crate::i18n::say("Import XFDF"), !import_busy)
                    .clicked()
                    && !import_busy
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("XFDF", &["xfdf", "xml"])
                        .pick_file()
                    && let Some(doc) = app.active_doc()
                {
                    let shell_sizes: Vec<(f32, f32)> = doc
                        .notebook
                        .pages
                        .iter()
                        .map(|p| (p.width_mm, p.height_mm))
                        .collect();
                    let (tx, rx) = std::sync::mpsc::channel();
                    MARKUP_IMPORT_RX.with_borrow_mut(|slot| *slot = Some(rx));
                    let bg_ctx = ui.ctx().clone();
                    crate::engine::job_pool::JobPool::global().spawn_background(move || {
                        let out = (|| {
                            let len = std::fs::metadata(&path)
                                .map_err(|e| format!("Failed to read XFDF file: {e}"))?
                                .len();
                            if len > MAX_MARKUP_IMPORT_BYTES {
                                return Err("XFDF file exceeds 16 MiB limit".to_owned());
                            }
                            let text = std::fs::read_to_string(&path)
                                .map_err(|e| format!("Failed to read XFDF file: {e}"))?;
                            let mut shell = Notebook::new(
                                "Import",
                                None,
                                crate::model::document::CoverStyle::NoCover,
                                crate::model::document::PaperSize::Custom,
                                crate::model::document::PaperTemplate::Blank,
                                crate::model::document::PaperTheme::White,
                            );
                            shell.pages = shell_sizes
                                .into_iter()
                                .map(|(w, h)| {
                                    let mut p = Page::new(
                                        crate::model::document::PaperSize::Custom,
                                        crate::model::document::PaperTemplate::Blank,
                                        crate::model::document::PaperTheme::White,
                                    );
                                    p.width_mm = w;
                                    p.height_mm = h;
                                    p
                                })
                                .collect();
                            let count = import_xfdf_into_notebook(&mut shell, &text)?;
                            let pages = shell
                                .pages
                                .into_iter()
                                .map(|p| {
                                    (
                                        p.text_markups,
                                        p.shapes,
                                        p.sticky_notes,
                                        p.text_boxes,
                                        p.measurements,
                                    )
                                })
                                .collect();
                            Ok(MarkupImportResult::Imported {
                                is_xfdf: true,
                                count,
                                pages,
                            })
                        })();
                        let _ = tx.send(out.unwrap_or_else(MarkupImportResult::Failed));
                        bg_ctx.request_repaint();
                    });
                    app.notify(crate::i18n::say("Importing XFDF annotations\u{2026}"));
                }
            });
            ui.add_space(4.0);
            let summary_busy = SUMMARY_PDF_RX.with_borrow(|s| s.is_some());
            if crate::ui::widgets::tool_chip(
                ui,
                crate::i18n::say("Summary PDF\u{2026}"),
                !summary_busy,
            )
            .clicked()
                && !summary_busy
                && let Some(doc) = app.active_doc()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("PDF", &["pdf"])
                    .set_file_name(format!("{}_comments.pdf", doc.notebook.title))
                    .save_file()
            {
                let mut lite = doc.notebook.clone();
                for page in &mut lite.pages {
                    page.strokes.clear();
                    page.images.clear();
                    page.pdf_text_spans = std::sync::Arc::default();
                }
                let title = lite.title.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                SUMMARY_PDF_RX.with_borrow_mut(|slot| *slot = Some(rx));
                let bg_ctx = ui.ctx().clone();
                crate::engine::job_pool::JobPool::global().spawn_background(move || {
                    let res = export_comment_summary_pdf(&lite, &title)
                        .and_then(|bytes| {
                            crate::model::archive::write_file_atomically(&path, &bytes)?;
                            Ok(crate::i18n::say("Saved comment summary PDF").to_owned())
                        })
                        .map_err(|e| crate::i18n::fill("Summary export failed: {e}", &[&e]));
                    let _ = tx.send(res);
                    bg_ctx.request_repaint();
                });
                app.notify(crate::i18n::say("Exporting comment summary PDF\u{2026}"));
            }
        },
    );

    ui.separator();
    let mut jump_to: Option<usize> = None;
    let mut reply_target: Option<(usize, Uuid)> = None;
    let mut apply_target: Option<(usize, Uuid)> = None;
    let mut status_change: Option<(usize, Uuid, String)> = None;
    let mut note_save: Option<(usize, Uuid, String)> = None;

    if groups.is_empty() || filtered.is_empty() {
        if groups.is_empty() {
            let text = crate::i18n::say(
                "Highlights, sticky notes and replies of this notebook are listed here.",
            );
            super::empty::show(
                ui,
                IconKind::Highlighter,
                crate::i18n::say("No markups yet"),
                text,
                None,
            );
        } else if super::empty::show(
            ui,
            IconKind::Search,
            crate::i18n::say("No markup fits"),
            "",
            Some(crate::i18n::say("Show all")),
        ) {
            app.markup_ui.query = Default::default();
        }
    } else {
        ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
            for (grp_lbl, items) in &groups {
                if app.markup_ui.query.group_by != MarkupGroupBy::None {
                    ui.label(
                        RichText::new(format!("{grp_lbl} ({})", items.len()))
                            .strong()
                            .size(11.5)
                            .color(accent_ink()),
                    );
                }
                for row in items {
                    let selected = app.markup_ui.selected_id == Some((row.page_index, row.id));
                    let review_status = row
                        .custom_fields
                        .get("ReviewStatus")
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty());
                    Frame::new()
                        .fill(if selected {
                            sidebar_active()
                        } else {
                            card_fill()
                        })
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(8))
                        .stroke(Stroke::new(
                            1.0_f32,
                            if selected {
                                accent_color()
                            } else {
                                border_subtle()
                            },
                        ))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if crate::ui::widgets::tool_chip(
                                    ui,
                                    &format!("P{}", row.page_number),
                                    selected,
                                )
                                .clicked()
                                {
                                    jump_to = Some(row.page_index);
                                    app.markup_ui.selected_id = Some((row.page_index, row.id));
                                    app.markup_ui.note_draft_for = None;
                                }
                                ui.label(
                                    RichText::new(&row.kind_label)
                                        .strong()
                                        .size(11.5)
                                        .color(text_primary()),
                                );
                                if let Some(st) = review_status {
                                    ui.label(
                                        RichText::new(format!("[{st}]"))
                                            .size(10.5)
                                            .color(accent_ink()),
                                    );
                                }
                                ui.label(
                                    RichText::new(crate::i18n::fill(
                                        "{} replies",
                                        &[&row.reply_count],
                                    ))
                                    .size(10.5)
                                    .color(text_muted()),
                                );
                            });
                            if !row.contents.is_empty() {
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(&row.contents)
                                        .size(11.5)
                                        .color(text_secondary()),
                                );
                            }
                            if selected {
                                // Pull full thread history and editable body from the active page.
                                let (is_markup, editable_body, replies_list) = app
                                    .open_docs
                                    .get(app.active_tab)
                                    .and_then(|d| d.notebook.pages.get(row.page_index))
                                    .map(|page| {
                                        if let Some(tm) =
                                            page.text_markups.iter().find(|t| t.id == row.id)
                                        {
                                            let rs = tm
                                                .replies
                                                .iter()
                                                .map(|r| {
                                                    (
                                                        r.author.clone(),
                                                        r.created_at
                                                            .format("%Y-%m-%d %H:%M")
                                                            .to_string(),
                                                        r.body.clone(),
                                                    )
                                                })
                                                .collect();
                                            (true, Some(tm.note.clone()), rs)
                                        } else if let Some(sn) =
                                            page.sticky_notes.iter().find(|s| s.id == row.id)
                                        {
                                            let rs = sn
                                                .comments
                                                .iter()
                                                .map(|c| {
                                                    (
                                                        c.author.clone(),
                                                        c.timestamp
                                                            .get(..16)
                                                            .unwrap_or(&c.timestamp)
                                                            .replace('T', " "),
                                                        c.body.clone(),
                                                    )
                                                })
                                                .collect();
                                            (false, Some(sn.text.clone()), rs)
                                        } else if let Some(sh) =
                                            page.shapes.iter().find(|s| s.id == row.id)
                                        {
                                            let rs = sh
                                                .replies
                                                .iter()
                                                .map(|r| {
                                                    (
                                                        r.author.clone(),
                                                        r.created_at
                                                            .format("%Y-%m-%d %H:%M")
                                                            .to_string(),
                                                        r.body.clone(),
                                                    )
                                                })
                                                .collect();
                                            (false, None, rs)
                                        } else if let Some(tb) =
                                            page.text_boxes.iter().find(|t| t.id == row.id)
                                        {
                                            let rs = tb
                                                .comments
                                                .iter()
                                                .map(|c| {
                                                    (
                                                        c.author.clone(),
                                                        c.timestamp
                                                            .get(..16)
                                                            .unwrap_or(&c.timestamp)
                                                            .replace('T', " "),
                                                        c.body.clone(),
                                                    )
                                                })
                                                .collect();
                                            (false, None, rs)
                                        } else if let Some(m) =
                                            page.measurements.iter().find(|x| x.id == row.id)
                                        {
                                            let rs = m
                                                .replies
                                                .iter()
                                                .map(|r| {
                                                    (
                                                        r.author.clone(),
                                                        r.created_at
                                                            .format("%Y-%m-%d %H:%M")
                                                            .to_string(),
                                                        r.body.clone(),
                                                    )
                                                })
                                                .collect();
                                            (false, None, rs)
                                        } else {
                                            (false, None, Vec::new())
                                        }
                                    })
                                    .unwrap_or((false, None, Vec::new()));

                                if is_markup {
                                    ui.add_space(4.0);
                                    let current_st = review_status.unwrap_or("").to_string();
                                    let mut chosen_st = current_st.clone();
                                    let st_lbl = if chosen_st.is_empty() {
                                        crate::i18n::say("No status")
                                    } else {
                                        current_st.as_str()
                                    };
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(crate::i18n::say("Status"))
                                                .size(11.0)
                                                .color(text_muted()),
                                        );
                                        crate::ui::widgets::dropdown_sized(
                                            ui,
                                            ("mk_status", row.id),
                                            st_lbl,
                                            &mut chosen_st,
                                            &[
                                                (String::new(), crate::i18n::say("No status")),
                                                (
                                                    "Accepted".to_string(),
                                                    crate::i18n::say("Accepted"),
                                                ),
                                                (
                                                    "Rejected".to_string(),
                                                    crate::i18n::say("Rejected"),
                                                ),
                                                (
                                                    "Completed".to_string(),
                                                    crate::i18n::say("Completed"),
                                                ),
                                                (
                                                    "Cancelled".to_string(),
                                                    crate::i18n::say("Cancelled"),
                                                ),
                                            ],
                                            116.0,
                                        );
                                    });
                                    if chosen_st != current_st {
                                        status_change = Some((row.page_index, row.id, chosen_st));
                                    }
                                }

                                if let Some(body) = editable_body {
                                    if app.markup_ui.note_draft_for
                                        != Some((row.page_index, row.id))
                                    {
                                        app.markup_ui.note_draft = body;
                                        app.markup_ui.note_draft_for =
                                            Some((row.page_index, row.id));
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            crate::ui::theme::line_edit(
                                                &mut app.markup_ui.note_draft,
                                            )
                                            .hint_text(crate::i18n::say("Edit note\u{2026}"))
                                            .desired_width(116.0),
                                        );
                                        if crate::ui::widgets::tool_chip(
                                            ui,
                                            crate::i18n::say("Save"),
                                            false,
                                        )
                                        .clicked()
                                        {
                                            note_save = Some((
                                                row.page_index,
                                                row.id,
                                                app.markup_ui.note_draft.clone(),
                                            ));
                                        }
                                    });
                                }

                                if !replies_list.is_empty() {
                                    ui.add_space(4.0);
                                    for (author, ts, body) in replies_list {
                                        Frame::new()
                                            .fill(card_fill())
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(8, 4))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(format!("{author} · {ts}"))
                                                        .size(10.0)
                                                        .color(text_muted()),
                                                );
                                                ui.label(
                                                    RichText::new(body)
                                                        .size(11.0)
                                                        .color(text_secondary()),
                                                );
                                            });
                                        ui.add_space(2.0);
                                    }
                                }

                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.add(
                                        crate::ui::theme::line_edit(&mut app.markup_ui.reply_draft)
                                            .hint_text(crate::i18n::say("Reply\u{2026}"))
                                            .desired_width(116.0),
                                    );
                                    if crate::ui::widgets::tool_chip(
                                        ui,
                                        crate::i18n::say("Post"),
                                        true,
                                    )
                                    .clicked()
                                    {
                                        reply_target = Some((row.page_index, row.id));
                                    }
                                });
                                if crate::ui::widgets::tool_chip(
                                    ui,
                                    crate::i18n::say("Apply All Pages"),
                                    false,
                                )
                                .clicked()
                                {
                                    apply_target = Some((row.page_index, row.id));
                                }
                            } else if crate::ui::widgets::tool_chip(
                                ui,
                                crate::i18n::say("Actions\u{2026}"),
                                false,
                            )
                            .clicked()
                            {
                                app.markup_ui.selected_id = Some((row.page_index, row.id));
                                app.markup_ui.note_draft_for = None;
                            }
                        });
                    ui.add_space(4.0);
                }
            }
        });
    }

    ui.add_space(6.0);
    Frame::new()
        .fill(card_fill())
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.label(
                RichText::new(crate::i18n::fill(
                    "{} markups  ·  {} replies  ·  Sum {}",
                    &[
                        &agg.count,
                        &agg.reply_total,
                        &format_args!("{:.1}", agg.numeric_sum),
                    ],
                ))
                .size(11.0)
                .color(text_secondary()),
            );
        });

    if let Some(p_idx) = jump_to
        && let Some(doc) = app.open_docs.get_mut(app.active_tab)
    {
        doc.go_to_page(p_idx);
    }
    if let Some((p_idx, id, st)) = status_change
        && let Some(doc) = app.open_docs.get_mut(app.active_tab)
    {
        doc.push_undo_snapshot(p_idx);
        if set_markup_review_status(&mut doc.notebook, p_idx, id, &st) {
            doc.notebook.touch();
            doc.dirty = true;
        }
    }
    if let Some((p_idx, id, text)) = note_save
        && let Some(doc) = app.open_docs.get_mut(app.active_tab)
    {
        doc.push_undo_snapshot(p_idx);
        if update_markup_note(&mut doc.notebook, p_idx, id, text) {
            doc.notebook.touch();
            doc.dirty = true;
            app.markup_ui.note_draft_for = None;
        }
    }
    if let Some((p_idx, id)) = reply_target {
        let body = std::mem::take(&mut app.markup_ui.reply_draft);
        if let Some(doc) = app.open_docs.get_mut(app.active_tab) {
            doc.push_undo_snapshot(p_idx);
            if add_reply_to_annotation(
                &mut doc.notebook.pages[p_idx],
                id,
                crate::i18n::say("User"),
                &body,
            ) {
                doc.notebook.touch();
                doc.dirty = true;
            }
        }
    }
    if let Some((p_idx, id)) = apply_target
        && let Some(doc) = app.open_docs.get_mut(app.active_tab)
    {
        let targets: Vec<usize> = (0..page_count).collect();
        let added = apply_annotation_to_pages(&mut doc.notebook, p_idx, id, &targets);
        doc.notebook.touch();
        doc.dirty = true;
        app.notify(crate::i18n::fill(
            "Applied annotation to {added} page(s)",
            &[&added],
        ));
    }
}

fn show_layers_tab(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::model::layers::{
        LayerRole, apply_study_layer_preset, create_layer, delete_layer, duplicate_layer,
        move_layer, rename_layer, set_annotation_layer, set_answer_layers_visible,
    };

    let tab = app.active_tab;
    let Some(doc) = app.open_docs.get(tab) else {
        return;
    };
    let layers = doc.notebook.layers.clone();
    let active_id = doc.notebook.active_layer_id;
    let focus_id = doc.notebook.focus_layer_id;
    let selected_ids: Vec<uuid::Uuid> = {
        let mut ids = doc.lasso.shape_ids.clone();
        ids.extend(doc.lasso.stroke_ids.iter().copied());
        ids.extend(doc.lasso.text_ids.iter().copied());
        ids.extend(doc.lasso.image_ids.iter().copied());
        ids.extend(doc.lasso.sticky_ids.iter().copied());
        ids.extend(doc.lasso.tape_ids.iter().copied());
        ids
    };
    let lasso_page = doc.lasso.page_index;

    let avail_w = ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let input_w = (avail_w - 68.0).max(80.0);
        ui.add(
            crate::ui::theme::line_edit(&mut app.new_layer_name)
                .hint_text(crate::i18n::say("New layer name\u{2026}"))
                .desired_width(input_w),
        );
        if ui
            .add_sized(
                [62.0, 24.0],
                egui::Button::new(RichText::new(crate::i18n::say("+ Layer")).size(FONT_SUBTITLE)),
            )
            .clicked()
        {
            let name = app.new_layer_name.clone();
            app.new_layer_name.clear();
            if let Some(doc) = app.open_docs.get_mut(tab) {
                create_layer(&mut doc.notebook, name, true);
                doc.dirty = true;
            }
        }
    });
    ui.add_space(4.0);
    if let Some(act) = active_id {
        let mut mode_idx = usize::from(focus_id == Some(act));
        if super::motion_components::tab_pill_compact(
            ui,
            ("ocg_vis_pill", tab),
            &[
                crate::i18n::say("Show All"),
                crate::i18n::say("Focus Active"),
            ],
            &mut mode_idx,
        ) && let Some(doc) = app.open_docs.get_mut(tab)
        {
            doc.notebook.focus_layer_id = if mode_idx == 1 { Some(act) } else { None };
            doc.dirty = true;
        }
        ui.add_space(4.0);
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        let pill_btn = |ui: &mut Ui, lbl: &str, active: bool| -> egui::Response {
            let fill = if active {
                accent_color()
            } else {
                fill_control()
            };
            let fg = if active {
                crate::ui::theme::on_accent()
            } else {
                text_primary()
            };
            ui.add(
                egui::Button::new(RichText::new(lbl).size(FONT_SUBTITLE).color(fg))
                    .fill(fill)
                    .corner_radius(10)
                    .min_size(Vec2::new(0.0, 26.0)),
            )
        };
        if active_id.is_none()
            && pill_btn(ui, crate::i18n::say("Show All"), focus_id.is_none()).clicked()
            && let Some(doc) = app.open_docs.get_mut(tab)
        {
            doc.notebook.focus_layer_id = None;
            doc.dirty = true;
        }
        if let Some(act) = active_id
            && !selected_ids.is_empty()
            && pill_btn(
                ui,
                &crate::i18n::fill("Assign ({})", &[&selected_ids.len()]),
                false,
            )
            .clicked()
            && let Some(doc) = app.open_docs.get_mut(tab)
            && let Some(page) = doc.notebook.pages.get_mut(lasso_page)
        {
            for id in &selected_ids {
                set_annotation_layer(page, *id, Some(act));
            }
            doc.notebook.touch();
            doc.dirty = true;
            app.notify("Moved selection to active layer");
        }
        if pill_btn(ui, crate::i18n::say("Study Q/A"), false)
            .tip("Create Questions, Answers, Explanation & Personal Notes layers")
            .clicked()
            && let Some(doc) = app.open_docs.get_mut(tab)
        {
            apply_study_layer_preset(&mut doc.notebook);
            doc.notebook.touch();
            doc.dirty = true;
            app.notify("Applied Study Layers preset");
        }
        let has_answers = layers
            .iter()
            .any(|l| matches!(l.role, LayerRole::Answers | LayerRole::Explanation));
        if has_answers {
            let answers_shown = layers.iter().any(|l| {
                matches!(l.role, LayerRole::Answers | LayerRole::Explanation) && l.visible
            });
            let lbl = if answers_shown {
                crate::i18n::say("Hide Answers")
            } else {
                crate::i18n::say("Reveal Answers")
            };
            if pill_btn(ui, lbl, !answers_shown).clicked()
                && let Some(doc) = app.open_docs.get_mut(tab)
            {
                set_answer_layers_visible(&mut doc.notebook, !answers_shown);
                doc.notebook.touch();
                doc.dirty = true;
            }
        }
        let exam_lbl = if app.study.exam_mode {
            crate::i18n::say("Exit Exam")
        } else {
            crate::i18n::say("Exam Mode")
        };
        if pill_btn(ui, exam_lbl, app.study.exam_mode)
            .tip("Conceal answer layers & re-cover study tape for independent exam practice")
            .clicked()
        {
            app.toggle_exam_mode();
        }
    });
    ui.separator();

    if layers.is_empty() {
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new(crate::i18n::say("No OCG layers yet. Enter a name and click '+ Layer' to organize markups into toggleable PDF layers."))
                    .size(FONT_SUBTITLE)
                    .color(text_muted()),
            )
            .wrap(),
        );
        return;
    }

    let mut toggle_vis: Option<uuid::Uuid> = None;
    let mut toggle_lock: Option<uuid::Uuid> = None;
    let mut set_active: Option<uuid::Uuid> = None;
    let mut set_focus: Option<uuid::Uuid> = None;
    let mut move_dir: Option<(uuid::Uuid, isize)> = None;
    let mut remove_id: Option<uuid::Uuid> = None;
    let mut commit_rename: Option<(uuid::Uuid, String)> = None;
    let mut dup_id: Option<uuid::Uuid> = None;
    let mut set_opacity: Option<(uuid::Uuid, u8)> = None;

    ScrollArea::vertical().show(ui, |ui| {
        for layer in &layers {
            let is_act = active_id == Some(layer.id);
            let is_foc = focus_id == Some(layer.id);
            Frame::new()
                .fill(if is_act {
                    sidebar_active()
                } else {
                    card_fill()
                })
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(8))
                .stroke(if is_foc {
                    Stroke::new(1.0_f32, accent_color())
                } else {
                    Stroke::NONE
                })
                .show(ui, |ui| {
                    ui.set_width((ui.available_width()).max(120.0));
                    ui.horizontal(|ui| {
                        let eye = if layer.visible {
                            crate::i18n::say("Show")
                        } else {
                            crate::i18n::say("Hide")
                        };
                        if ui
                            .small_button(RichText::new(eye).size(FONT_SUBTITLE))
                            .tip("Toggle visibility")
                            .clicked()
                        {
                            toggle_vis = Some(layer.id);
                        }
                        if ui
                            .selectable_label(is_act, RichText::new(&layer.name).size(FONT_ROW))
                            .tip("Set active layer")
                            .clicked()
                        {
                            set_active = Some(layer.id);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button(RichText::new("X").size(FONT_SUBTITLE))
                                .tip("Delete layer")
                                .clicked()
                            {
                                remove_id = Some(layer.id);
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        if ui
                            .selectable_label(
                                is_foc,
                                RichText::new(crate::i18n::say("Focus")).size(FONT_SUBTITLE),
                            )
                            .clicked()
                        {
                            set_focus = Some(layer.id);
                        }
                        if ui
                            .selectable_label(
                                layer.locked,
                                RichText::new(if layer.locked {
                                    crate::i18n::say("Locked")
                                } else {
                                    "Unlock"
                                })
                                .size(FONT_SUBTITLE),
                            )
                            .clicked()
                        {
                            toggle_lock = Some(layer.id);
                        }
                        if ui
                            .small_button(RichText::new(crate::i18n::say("Up")).size(FONT_SUBTITLE))
                            .clicked()
                        {
                            move_dir = Some((layer.id, -1));
                        }
                        if ui
                            .small_button(RichText::new(crate::i18n::say("Dn")).size(FONT_SUBTITLE))
                            .clicked()
                        {
                            move_dir = Some((layer.id, 1));
                        }
                        if ui
                            .small_button(
                                RichText::new(crate::i18n::say("Dup")).size(FONT_SUBTITLE),
                            )
                            .tip("Duplicate layer")
                            .clicked()
                        {
                            dup_id = Some(layer.id);
                        }
                        if ui
                            .small_button(
                                RichText::new(crate::i18n::say("Rename")).size(FONT_SUBTITLE),
                            )
                            .clicked()
                        {
                            app.layer_rename_target = Some((layer.id, layer.name.clone()));
                        }
                    });
                    ui.horizontal(|ui| {
                        let mut op = layer.opacity_pct;
                        ui.weak(crate::i18n::say("Opacity"));
                        if ui
                            .add(egui::DragValue::new(&mut op).range(10..=100).suffix("%"))
                            .changed()
                        {
                            set_opacity = Some((layer.id, op));
                        }
                    });
                    if let Some((tid, ref mut buf)) = app.layer_rename_target
                        && tid == layer.id
                    {
                        ui.horizontal(|ui| {
                            let enter = ui.text_edit_singleline(buf).lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if ui.small_button(crate::i18n::say("Save")).clicked() || enter {
                                commit_rename = Some((tid, buf.clone()));
                            }
                        });
                    }
                });
            ui.add_space(4.0);
        }
    });

    if let Some(doc) = app.open_docs.get_mut(tab) {
        if let Some(id) = toggle_vis
            && let Some(l) = doc.notebook.layers.iter_mut().find(|l| l.id == id)
        {
            l.visible = !l.visible;
            doc.notebook.touch();
            doc.dirty = true;
        }
        if let Some(id) = toggle_lock
            && let Some(l) = doc.notebook.layers.iter_mut().find(|l| l.id == id)
        {
            l.locked = !l.locked;
            doc.notebook.touch();
            doc.dirty = true;
        }
        if let Some(id) = set_active {
            doc.notebook.active_layer_id = Some(id);
            doc.dirty = true;
        }
        if let Some(id) = set_focus {
            doc.notebook.focus_layer_id = if doc.notebook.focus_layer_id == Some(id) {
                None
            } else {
                Some(id)
            };
            doc.dirty = true;
        }
        if let Some((id, d)) = move_dir {
            move_layer(&mut doc.notebook, id, d);
            doc.dirty = true;
        }
        if let Some(id) = remove_id {
            delete_layer(&mut doc.notebook, id, None);
            doc.dirty = true;
        }
        if let Some((id, name)) = commit_rename {
            rename_layer(&mut doc.notebook, id, name);
            app.layer_rename_target = None;
            doc.dirty = true;
        }
        if let Some(id) = dup_id {
            duplicate_layer(&mut doc.notebook, id);
            doc.notebook.touch();
            doc.dirty = true;
        }
        if let Some((id, op)) = set_opacity
            && let Some(l) = doc.notebook.layers.iter_mut().find(|l| l.id == id)
        {
            l.opacity_pct = op.clamp(10, 100);
            doc.notebook.touch();
            doc.dirty = true;
        }
    }
}
