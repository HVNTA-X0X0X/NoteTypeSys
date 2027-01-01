//! Workspace right inspector drawers and Add Page sheet.

use super::audio_search::show_audio_drawer;
use crate::engine::intelligence::MindMapNode;
use crate::engine::intelligence::build_mind_map;
use crate::engine::intelligence::generate_flashcards_from_notebook;
use crate::engine::intelligence::solve_math_local;
use crate::model::document::PaperSize;
use crate::model::document::PaperTemplate;
use crate::model::document::PaperTheme;
use crate::model::document::ScrollDirection;
use crate::model::ink::PenTool;
use crate::model::ink::RgbaColor;
use crate::model::ink::TextBox;
use crate::model::library::FlashcardDeck;
use crate::ui::icons::IconKind;
use crate::ui::state::ActiveTool;
use crate::ui::state::ExportRangeMode;
use crate::ui::state::InsertPosition;
use crate::ui::state::NoteSysApp;
use crate::ui::state::RightDrawer;
use crate::ui::theme::*;
use egui::Align;
use egui::Color32;
use egui::CornerRadius;
use egui::Frame;
use egui::Layout;
use egui::Margin;
use egui::Pos2;
use egui::RichText;
use egui::ScrollArea;
use egui::Sense;
use egui::Stroke;
use egui::Ui;
use egui::Vec2;
use uuid::Uuid;

/// Right Inspector Drawers matching Screenshots 13, 14, 15.
pub fn show_workspace_right_drawer(ctx: &egui::Context, app: &mut NoteSysApp) {
    if app.split_ui.presentation_mode || app.open_docs.is_empty() {
        return;
    }
    if app.split_ui.right_drawer == RightDrawer::AddPage {
        app.overlays_ui.add_page_open = true;
        app.split_ui.right_drawer = RightDrawer::None;
    }
    if app.split_ui.right_drawer != RightDrawer::None {
        app.split_ui.drawer_content = app.split_ui.right_drawer;
    }
    if app.split_ui.right_drawer == RightDrawer::None {
        return;
    }
    let screen = ctx.content_rect();
    let avail = ctx.content_rect();
    let target_w: f32 = if app.split_ui.right_drawer == RightDrawer::Knowledge {
        420.0
    } else {
        328.0
    };
    let w = target_w.min(screen.width() - 16.0);
    // Start below the 40pt tab bar so the window controls stay reachable.
    let top = avail.top() + 46.0;
    // Under its buttons, which are at the end of the toolbar.
    let left = if crate::i18n::is_rtl() {
        screen.left() + 8.0
    } else {
        screen.right() - w - 8.0
    };
    let max_h = (screen.bottom() - top - 12.0).max(200.0);
    let drawer_tag: u8 = match app.split_ui.right_drawer {
        RightDrawer::PageOptions => 1,
        RightDrawer::ShareExport => 2,
        RightDrawer::SmartTools => 3,
        RightDrawer::ElementsLibrary => 4,
        RightDrawer::Audio => 5,
        RightDrawer::Knowledge => 6,
        _ => 0,
    };
    let area = egui::Area::new(egui::Id::unique("workspace_popover"))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(left, top))
        .constrain_to(screen.shrink(8.0))
        .show(ctx, |ui| {
            crate::ui::surfaces::frame(
                ui,
                16,
                crate::ui::surfaces::Elevation::Popover,
                Margin::same(12),
                |ui| {
                    ui.set_width(w - 24.0);
                    ui.set_max_height(max_h - 24.0);
                    crate::ui::dir::mirror(ui);
                    let title = match app.split_ui.right_drawer {
                        RightDrawer::PageOptions => crate::i18n::say("More"),
                        RightDrawer::ShareExport => crate::i18n::say("Share and Export"),
                        RightDrawer::SmartTools => crate::i18n::say("Math & Smart Tools"),
                        RightDrawer::ElementsLibrary => crate::i18n::say("Elements"),
                        RightDrawer::Audio => crate::i18n::say("Audio"),
                        RightDrawer::Knowledge => crate::i18n::say("Knowledge"),
                        RightDrawer::AddPage | RightDrawer::None => "",
                    };
                    if !title.is_empty()
                        && !matches!(app.split_ui.right_drawer, RightDrawer::ElementsLibrary)
                    {
                        drawer_header(ui, title, &mut app.split_ui.right_drawer);
                    }
                    let body_max_h = (max_h - 68.0).max(120.0);
                    ScrollArea::vertical()
                        .id_salt(drawer_tag)
                        .max_height(body_max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| match app.split_ui.right_drawer {
                            RightDrawer::PageOptions => show_page_options_drawer(ui, app),
                            RightDrawer::ShareExport => show_share_export_drawer(ui, app),
                            RightDrawer::SmartTools => show_smart_tools_drawer(ui, app),
                            RightDrawer::ElementsLibrary => show_elements_drawer(ui, app),
                            RightDrawer::Audio => show_audio_drawer(ui, app),
                            RightDrawer::Knowledge => {
                                crate::ui::knowledge_standalone::show_launcher_drawer(ui, app)
                            }
                            RightDrawer::AddPage | RightDrawer::None => {}
                        });
                },
            );
        });
    crate::ui::motion::pop_layer(
        ctx,
        area.response.layer_id,
        egui::Id::unique(("workspace_popover_pop", drawer_tag)),
        Pos2::new(left + w * 0.5, top),
        0.94,
    );
    // A press anywhere outside dismisses it.
    let below_tabs = ctx
        .pointer_interact_pos()
        .is_some_and(|p| p.y > avail.top());
    if (ctx.input(|i| i.key_pressed(egui::Key::Escape))
        || (below_tabs && crate::ui::motion::pressed_outside(ctx, &area.response)))
        && app.split_ui.right_drawer != RightDrawer::None
    {
        app.split_ui.right_drawer = RightDrawer::None;
    }
}

/// Add Page modal sheet styled consistently with the Settings sheet.
pub fn show_add_page_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !app.overlays_ui.add_page_open || app.open_docs.is_empty() {
        return;
    }
    let mut should_close = false;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "add_page_sheet",
        "Add Page",
        "Done",
        480.0,
        720.0,
        |ui| {
            use crate::ui::widgets::{Trail, group, menu_item, section_label};
            section_label(ui, "Placement");
            crate::ui::widgets::segmented(
                ui,
                &mut app.drawer_tools.add_page_position,
                &[
                    (InsertPosition::Before, crate::i18n::say("Before")),
                    (InsertPosition::After, crate::i18n::say("After")),
                    (InsertPosition::LastPage, crate::i18n::say("Last Page")),
                ],
            );
            ui.add_space(10.0);

            let (cur_tmpl, cur_theme) = app
                .active_doc()
                .map(|d| (d.notebook.default_template, d.notebook.default_theme))
                .unwrap_or((PaperTemplate::RuledNarrow, PaperTheme::White));
            let page_landscape = app
                .active_doc()
                .and_then(|d| d.notebook.pages.get(d.active_page))
                .is_some_and(|p| p.is_landscape());
            let page_size = app
                .active_doc()
                .and_then(|d| d.notebook.pages.get(d.active_page))
                .map(|p| p.paper_size())
                .unwrap_or(PaperSize::A4);

            section_label(ui, "Recent templates");
            let mut quick = vec![cur_tmpl];
            for t in [
                PaperTemplate::Dotted,
                PaperTemplate::Grid,
                PaperTemplate::RuledNarrow,
                PaperTemplate::Blank,
            ] {
                if quick.len() < 3 && !quick.contains(&t) {
                    quick.push(t);
                }
            }
            let mut add: Option<PaperTemplate> = None;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let cw = ((ui.available_width() - 24.0) / 3.0).floor();
                for (i, t) in quick.iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.set_width(cw);
                        let ch = crate::ui::preview::card_height(page_size, cw, page_landscape)
                            .min(126.0);
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(cw, ch), Sense::click());
                        crate::ui::preview::paint_template_art(
                            ui.painter(),
                            rect,
                            *t,
                            cur_theme,
                            page_size,
                            page_landscape,
                        );
                        ui.painter().rect_stroke(
                            rect,
                            6.0,
                            Stroke::new(
                                1.0_f32,
                                if resp.hovered() {
                                    accent_color()
                                } else {
                                    Color32::TRANSPARENT
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        if resp.clicked() {
                            add = Some(*t);
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(if i == 0 {
                                crate::i18n::say("Current Template").to_owned()
                            } else {
                                crate::i18n::say(t.label()).to_owned()
                            })
                            .size(crate::ui::theme::FONT_SUBTITLE)
                            .color(text_secondary()),
                        );
                    });
                }
            });
            if let Some(t) = add {
                app.insert_blank_page(app.drawer_tools.add_page_position, t, cur_theme);
                app.notify(crate::i18n::fill(
                    "Added {} page",
                    &[&crate::i18n::say(t.label())],
                ));
                should_close = true;
            }

            ui.add_space(12.0);
            let more_id = egui::Id::unique("add_page_more_templates");
            let mut more: bool = ui.data(|d| d.get_temp(more_id)).unwrap_or(false);
            section_label(ui, "More options");
            group(ui, "", "", |ui| {
                if menu_item(
                    ui,
                    true,
                    Some(IconKind::Page),
                    "More from Templates\u{2026}",
                    None,
                    if more {
                        Trail::Check(true)
                    } else {
                        Trail::Chevron
                    },
                )
                .clicked()
                {
                    more = !more;
                }
                if menu_item(ui, false, Some(IconKind::Image), "Image", None, Trail::None).clicked()
                {
                    app.insert_image_page();
                    should_close = true;
                }
                if let Some(path) = app.copied_page.as_ref().map(|f| f.path().to_owned())
                    && menu_item(
                        ui,
                        false,
                        Some(IconKind::Duplicate),
                        "Paste copied page",
                        None,
                        Trail::None,
                    )
                    .clicked()
                {
                    app.import_pages_from_path(path, app.drawer_tools.add_page_position);
                    should_close = true;
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Import),
                    "Import\u{2026}",
                    None,
                    Trail::Chevron,
                )
                .clicked()
                {
                    crate::ui::sheets::open_import(app, true);
                    should_close = true;
                }
            });
            ui.data_mut(|d| d.insert_temp(more_id, more));
            if more {
                ui.add_space(10.0);
                let mut picked = cur_tmpl;
                if crate::ui::preview::template_gallery(
                    ui,
                    &mut picked,
                    cur_theme,
                    page_size,
                    page_landscape,
                ) {
                    app.insert_blank_page(app.drawer_tools.add_page_position, picked, cur_theme);
                    app.notify(crate::i18n::fill(
                        "Added {} page",
                        &[&crate::i18n::say(picked.label())],
                    ));
                    should_close = true;
                }
            }
        },
    );
    if out.done || out.cancel || should_close {
        app.overlays_ui.add_page_open = false;
    }
}

pub(super) fn show_page_options_drawer(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::ui::widgets::{Trail, group, menu_item, section_label};
    let (page_num, total, is_bookmarked, mut tmpl, mut theme) = match app.active_doc() {
        Some(doc) => {
            let Some(p) = doc.notebook.pages.get(doc.active_page) else {
                return;
            };
            (
                doc.active_page + 1,
                doc.notebook.pages.len(),
                p.bookmarked,
                p.template,
                p.theme,
            )
        }
        None => return,
    };
    let sub_id = egui::Id::unique("more_sub_page");
    let mut sub: u8 = ui.data(|d| d.get_temp(sub_id)).unwrap_or(0);
    let back = |ui: &mut Ui, title: &str, sub: &mut u8| {
        ui.horizontal(|ui| {
            if crate::ui::icons::dark_icon_button(
                ui,
                IconKind::ChevronLeft,
                false,
                crate::i18n::say("Back"),
                28.0,
            )
            .clicked()
            {
                *sub = 0;
            }
            ui.with_layout(Layout::top_down(Align::Center), |ui| {
                ui.label(
                    RichText::new(title)
                        .strong()
                        .size(14.0)
                        .color(text_primary()),
                );
            });
        });
        ui.add_space(4.0);
    };
    macro_rules! page_op {
        ($doc:ident, $idx:ident, $body:block) => {
            if let Some($doc) = app.active_doc_mut() {
                let $idx = $doc.active_page;
                $body
            }
        };
    }
    match sub {
        1 => {
            back(ui, crate::i18n::say("Rotate Page"), &mut sub);
            group(ui, "", "", |ui| {
                for (i, (label, turns)) in [
                    (crate::i18n::say("Clockwise 90\u{b0}"), 1),
                    (crate::i18n::say("Counter Clockwise 90\u{b0}"), 3),
                    ("180\u{b0}", 2),
                ]
                .into_iter()
                .enumerate()
                {
                    if menu_item(ui, i == 0, Some(IconKind::Rotate), label, None, Trail::None)
                        .clicked()
                    {
                        page_op!(doc, idx, {
                            doc.push_undo_snapshot(idx);
                            for _ in 0..turns {
                                doc.notebook.pages[idx].rotate_90();
                            }
                            doc.invalidate_quadtree(idx);
                            doc.dirty = true;
                        });
                        app.notify(match turns {
                            1 => crate::i18n::say("Page turned 90\u{b0} clockwise \u{2713}"),
                            3 => {
                                crate::i18n::say("Page turned 90\u{b0} counter-clockwise \u{2713}")
                            }
                            _ => crate::i18n::say("Page turned 180\u{b0} \u{2713}"),
                        });
                    }
                }
            });
        }
        2 => {
            back(ui, crate::i18n::say("Delete Specific Items"), &mut sub);
            let sel_id = egui::Id::unique("more_delete_sel");
            let mut sel: [bool; 8] = ui.data(|d| d.get_temp(sel_id)).unwrap_or([false; 8]);
            section_label(ui, "Tool");
            let names = [
                crate::i18n::say("Pen"),
                crate::i18n::say("Pencil"),
                crate::i18n::say("Highlighter"),
                crate::i18n::say("Tape"),
                crate::i18n::say("Text"),
                crate::i18n::say("Images"),
                crate::i18n::say("Sticky Notes"),
                crate::i18n::say("Shapes"),
            ];
            group(ui, "", "", |ui| {
                for i in 0..names.len() {
                    crate::ui::widgets::row(ui, i == 0, names[i], |ui| {
                        crate::ui::widgets::switch(ui, &mut sel[i]);
                    });
                }
            });
            ui.data_mut(|d| d.insert_temp(sel_id, sel));
            ui.add_space(8.0);
            let count = app
                .active_doc()
                .and_then(|d| {
                    let p = d.notebook.pages.get(d.active_page)?;
                    let mut n = 0;
                    n += if sel[0] {
                        p.strokes
                            .iter()
                            .filter(|s| !matches!(s.tool, PenTool::Pencil | PenTool::Highlighter))
                            .count()
                    } else {
                        0
                    };
                    n += if sel[1] {
                        p.strokes
                            .iter()
                            .filter(|s| s.tool == PenTool::Pencil)
                            .count()
                    } else {
                        0
                    };
                    n += if sel[2] {
                        p.strokes
                            .iter()
                            .filter(|s| s.tool == PenTool::Highlighter)
                            .count()
                    } else {
                        0
                    };
                    n += if sel[3] { p.tape_strips.len() } else { 0 };
                    n += if sel[4] { p.text_boxes.len() } else { 0 };
                    n += if sel[5] { p.images.len() } else { 0 };
                    n += if sel[6] { p.sticky_notes.len() } else { 0 };
                    n += if sel[7] { p.shapes.len() } else { 0 };
                    Some(n)
                })
                .unwrap_or(0);
            let label = crate::i18n::fill("Delete Page Items ({count})", &[&count]);
            let btn = ui.add_enabled(
                count > 0,
                egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
                    .fill(ACCENT_DANGER)
                    .min_size(Vec2::new(ui.available_width(), 32.0)),
            );
            if btn.clicked() {
                let before = app.page_areas(page_num - 1);
                page_op!(doc, idx, {
                    doc.push_undo_snapshot(idx);
                    let p = &mut doc.notebook.pages[idx];
                    p.strokes.retain(|s| match s.tool {
                        PenTool::Pencil => !sel[1],
                        PenTool::Highlighter => !sel[2],
                        _ => !sel[0],
                    });
                    if sel[3] {
                        p.tape_strips.clear();
                    }
                    if sel[4] {
                        p.text_boxes.clear();
                    }
                    if sel[5] {
                        p.images.clear();
                    }
                    if sel[6] {
                        p.sticky_notes.clear();
                    }
                    if sel[7] {
                        p.shapes.clear();
                    }
                    p.recognized_ink.retain(|span| {
                        span.stroke_ids
                            .iter()
                            .all(|id| p.strokes.iter().any(|s| s.id == *id))
                    });
                    doc.invalidate_quadtree(idx);
                    doc.dirty = true;
                });
                app.dust_removed(ui.ctx(), page_num - 1, &before);
                app.notify_undoable("Items deleted", crate::ui::state::Undo::Edit);
            }
        }
        3 => {
            back(ui, crate::i18n::say("Change Template"), &mut sub);
            let mut tmpl_changed = false;
            let page_landscape = app
                .active_doc()
                .and_then(|d| d.notebook.pages.get(d.active_page))
                .is_some_and(|p| p.is_landscape());
            let page_size = app
                .active_doc()
                .and_then(|d| d.notebook.pages.get(d.active_page))
                .map(|p| p.paper_size())
                .unwrap_or(PaperSize::A4);
            if crate::ui::preview::theme_chips(ui, &mut theme) {
                tmpl_changed = true;
            }
            ui.add_space(8.0);
            if crate::ui::preview::template_gallery(ui, &mut tmpl, theme, page_size, page_landscape)
            {
                tmpl_changed = true;
            }
            ui.add_space(6.0);
            if menu_item(
                ui,
                true,
                Some(IconKind::Image),
                "Import stationery image\u{2026}",
                None,
                Trail::None,
            )
            .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter(crate::i18n::say("Stationery"), &["png", "jpg", "jpeg"])
                    .pick_file()
            {
                match std::fs::read(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| {
                        image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
                        Ok(bytes)
                    }) {
                    Ok(bytes) => page_op!(doc, i, {
                        doc.push_undo_snapshot(i);
                        let key = format!("paper_{}", Uuid::new_v4());
                        doc.assets.files.insert(key.clone(), bytes);
                        doc.dirty = true;
                        doc.notebook.pages[i].background_asset = Some(key);
                        doc.notebook.pages[i].template = PaperTemplate::Blank;
                    }),
                    Err(e) => {
                        app.notify(crate::i18n::fill("Could not import stationery: {e}", &[&e]))
                    }
                }
            }
            if tmpl_changed {
                page_op!(doc, idx, {
                    doc.push_undo_snapshot(idx);
                    doc.notebook.pages[idx].background_asset = None;
                    doc.notebook.pages[idx].set_template(tmpl);
                    doc.notebook.pages[idx].theme = theme;
                    doc.dirty = true;
                });
            }
        }
        4 => {
            back(ui, crate::i18n::say("Go to Page"), &mut sub);
            let page_picker = ui.make_persistent_id("document_page_picker");
            if let Some(page) = crate::ui::nsm::pagination(ui, page_picker, page_num, total) {
                page_op!(doc, _i, {
                    doc.go_to_page(page - 1);
                });
            }
            ui.horizontal(|ui| {
                ui.label(crate::i18n::fill("Page (1-{total})", &[&total]));
                let field = ui.add(
                    crate::ui::theme::line_edit(&mut app.drawer_tools.goto_page_text)
                        .desired_width(60.0),
                );
                if field.has_focus()
                    && let Ok(n) = app.drawer_tools.goto_page_text.trim().parse::<usize>()
                    && (1..=total).contains(&n)
                {
                    app.drawer_tools.goto_preview = Some(n - 1);
                }
                let go = ui.button(crate::i18n::say("Go")).clicked()
                    || (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                if go
                    && let Ok(n) = app.drawer_tools.goto_page_text.trim().parse::<usize>()
                    && (1..=total).contains(&n)
                {
                    page_op!(doc, _i, {
                        doc.go_to_page(n - 1);
                    });
                }
            });
        }
        _ => {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(crate::i18n::fill(
                        "Page {page_num} of {total}",
                        &[&page_num, &total],
                    ))
                    .strong()
                    .size(crate::ui::theme::FONT_ROW)
                    .color(text_primary()),
                );
            });
            ui.add_space(6.0);
            group(ui, "", "", |ui| {
                let fav_label = if is_bookmarked {
                    crate::i18n::say("Remove from Favorites")
                } else {
                    crate::i18n::say("Add to Favorites")
                };
                if menu_item(
                    ui,
                    true,
                    Some(IconKind::Bookmark),
                    fav_label,
                    None,
                    Trail::None,
                )
                .clicked()
                {
                    page_op!(doc, idx, {
                        doc.notebook.pages[idx].bookmarked = !is_bookmarked;
                        doc.dirty = true;
                    });
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Duplicate),
                    "Copy Page",
                    None,
                    Trail::None,
                )
                .clicked()
                {
                    app.copy_active_page();
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Rotate),
                    "Rotate Page",
                    None,
                    Trail::Chevron,
                )
                .clicked()
                {
                    sub = 1;
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Page),
                    "Change Template",
                    None,
                    Trail::Chevron,
                )
                .clicked()
                {
                    sub = 3;
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Search),
                    "Go to Page",
                    None,
                    Trail::Chevron,
                )
                .clicked()
                {
                    sub = 4;
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::List),
                    "Add page to outline",
                    None,
                    Trail::None,
                )
                .clicked()
                {
                    app.split_ui.sidebar_open = true;
                    app.split_ui.sidebar_tab = crate::ui::state::SidebarTab::Outline;
                    app.split_ui.right_drawer = RightDrawer::None;
                }
            });
            section_label(ui, "View");
            group(ui, "", "", |ui| {
                let cur_layout = app
                    .active_doc()
                    .map(|d| d.notebook.layout_mode)
                    .unwrap_or_default();
                crate::ui::widgets::row_icon(ui, true, Some(IconKind::Page), "Pages", |ui| {
                    use crate::model::document::PageLayoutMode;
                    let mut lm = cur_layout;
                    let lm_label = match lm {
                        PageLayoutMode::Single => crate::i18n::say("One page"),
                        PageLayoutMode::TwoPage => crate::i18n::say("Two pages"),
                        PageLayoutMode::CoverPage => crate::i18n::say("Book"),
                    };
                    if crate::ui::widgets::dropdown(
                        ui,
                        "more_layout_dd",
                        lm_label,
                        &mut lm,
                        &[
                            (PageLayoutMode::Single, crate::i18n::say("One page")),
                            (PageLayoutMode::TwoPage, crate::i18n::say("Two pages")),
                            (PageLayoutMode::CoverPage, crate::i18n::say("Book")),
                        ],
                    ) {
                        page_op!(doc, _i, {
                            doc.set_layout(lm, doc.notebook.scroll_direction);
                        });
                    }
                });
                let horiz = app
                    .active_doc()
                    .is_some_and(|d| d.notebook.scroll_direction == ScrollDirection::Horizontal);
                crate::ui::widgets::row_icon(
                    ui,
                    false,
                    Some(IconKind::SplitView),
                    "Scrolling",
                    |ui| {
                        let mut h = horiz;
                        if crate::ui::widgets::segmented(
                            ui,
                            &mut h,
                            &[
                                (false, crate::i18n::say("Continuous")),
                                (true, crate::i18n::say("By page")),
                            ],
                        ) {
                            page_op!(doc, _i, {
                                let way = if h {
                                    ScrollDirection::Horizontal
                                } else {
                                    ScrollDirection::Vertical
                                };
                                doc.set_layout(doc.notebook.layout_mode, way);
                            });
                        }
                    },
                );
            });
            section_label(ui, "Clear or trash page");
            group(ui, "", "", |ui| {
                if menu_item(
                    ui,
                    true,
                    Some(IconKind::Eraser),
                    "Delete Specific Items",
                    None,
                    Trail::Chevron,
                )
                .clicked()
                {
                    sub = 2;
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Close),
                    "Clear Page",
                    None,
                    Trail::None,
                )
                .clicked()
                {
                    let before = app.page_areas(page_num - 1);
                    page_op!(doc, idx, {
                        doc.push_undo_snapshot(idx);
                        doc.notebook.pages[idx].clear_annotations();
                        doc.invalidate_quadtree(idx);
                    });
                    app.dust_removed(ui.ctx(), page_num - 1, &before);
                    app.notify_undoable("Page annotations cleared", crate::ui::state::Undo::Edit);
                }
                if total > 1
                    && menu_item(
                        ui,
                        false,
                        Some(IconKind::Trash),
                        "Move Page to Trash",
                        None,
                        Trail::None,
                    )
                    .clicked()
                {
                    page_op!(doc, idx, {
                        doc.trash_page(idx);
                    });
                    app.notify("Page moved to trash");
                }
            });
            if let Some(doc) = app.active_doc_mut()
                && !doc.notebook.deleted_pages.is_empty()
            {
                ui.collapsing(
                    crate::i18n::fill("Deleted pages ({})", &[&doc.notebook.deleted_pages.len()]),
                    |ui| {
                        let mut recover = None;
                        for (i, item) in doc.notebook.deleted_pages.iter().enumerate().rev() {
                            if ui
                                .button(crate::i18n::fill("Restore page {}", &[&(item.index + 1)]))
                                .clicked()
                            {
                                recover = Some(i);
                            }
                        }
                        if let Some(i) = recover {
                            doc.recover_page(i);
                        }
                    },
                );
            }
            section_label(ui, "Object alignment");
            group(ui, "", "", |ui| {
                crate::ui::widgets::row_icon(
                    ui,
                    true,
                    Some(IconKind::Grid),
                    "Align Objects",
                    |ui| {
                        crate::ui::widgets::switch(ui, &mut app.tools.align_objects);
                    },
                );
            });
            section_label(ui, "Tools");
            group(ui, "", "", |ui| {
                if menu_item(
                    ui,
                    true,
                    Some(IconKind::Ruler),
                    "Math Assist",
                    None,
                    Trail::Chevron,
                )
                .clicked()
                {
                    app.split_ui.right_drawer = RightDrawer::SmartTools;
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Translate),
                    "Translate\u{2026}",
                    Some(crate::i18n::say("Ctrl+Shift+T")),
                    Trail::Chevron,
                )
                .clicked()
                {
                    app.open_translate(None);
                    app.split_ui.right_drawer = RightDrawer::None;
                }
                crate::ui::widgets::row_icon(
                    ui,
                    false,
                    Some(IconKind::ReadOnly),
                    "Read-Only Mode",
                    |ui| {
                        crate::ui::widgets::switch(ui, &mut app.tools.read_only);
                    },
                );
                crate::ui::widgets::row_icon(
                    ui,
                    false,
                    Some(IconKind::Elements),
                    "Show Annotations",
                    |ui| {
                        crate::ui::widgets::switch(ui, &mut app.tools.show_annotations);
                    },
                );
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Bookmark),
                    "Word Dictionary",
                    Some(crate::i18n::say("Ctrl+Shift+D")),
                    Trail::None,
                )
                .clicked()
                {
                    app.drawer_tools.dict_lookup_open = true;
                    app.split_ui.right_drawer = RightDrawer::None;
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Present),
                    "Presentation Mode",
                    None,
                    Trail::Chevron,
                )
                .clicked()
                {
                    app.split_ui.presentation_mode = true;
                    app.tools.active_tool = ActiveTool::LaserPointer;
                    app.split_ui.right_drawer = RightDrawer::None;
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                    app.notify("Presentation Mode (Fullscreen). Esc ends presentation.");
                }
            });
            section_label(ui, "Settings");
            group(ui, "", "", |ui| {
                crate::ui::widgets::row_icon(
                    ui,
                    true,
                    Some(IconKind::SplitView),
                    "Sidebar",
                    |ui| {
                        let mut right = app.split_ui.sidebar_right;
                        if crate::ui::widgets::segmented(
                            ui,
                            &mut right,
                            &[
                                (false, crate::i18n::say("Left")),
                                (true, crate::i18n::say("Right")),
                            ],
                        ) {
                            app.split_ui.sidebar_right = right;
                        }
                    },
                );
                crate::ui::widgets::row_icon(
                    ui,
                    false,
                    Some(IconKind::Palette),
                    "Page Color",
                    |ui| {
                        use crate::model::settings::PageColorMode;
                        let mut cm = app.tools.page_color_mode;
                        let cm_label = match cm {
                            PageColorMode::Normal => "Original",
                            PageColorMode::InvertDark => crate::i18n::say("Dark Paper"),
                            PageColorMode::Sepia => crate::i18n::say("Sepia"),
                            PageColorMode::HighContrast => crate::i18n::say("High Contrast"),
                            PageColorMode::CustomTint(_) => crate::i18n::say("Custom Tint"),
                        };
                        if crate::ui::widgets::dropdown(
                            ui,
                            "more_page_color_dd",
                            cm_label,
                            &mut cm,
                            &[
                                (PageColorMode::Normal, "Original"),
                                (PageColorMode::InvertDark, crate::i18n::say("Dark Paper")),
                                (PageColorMode::Sepia, crate::i18n::say("Sepia")),
                                (
                                    PageColorMode::HighContrast,
                                    crate::i18n::say("High Contrast"),
                                ),
                            ],
                        ) {
                            app.tools.page_color_mode = cm;
                        }
                    },
                );
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Pen),
                    "Stylus & palm",
                    None,
                    Trail::Chevron,
                )
                .clicked()
                {
                    app.overlays_ui.settings_open = true;
                    app.split_ui.right_drawer = RightDrawer::None;
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Gear),
                    "Pages & margins",
                    None,
                    Trail::Chevron,
                )
                .clicked()
                {
                    app.doc_builder.open = true;
                    app.split_ui.right_drawer = RightDrawer::None;
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::ReadOnly),
                    "PDF tools",
                    None,
                    Trail::Chevron,
                )
                .clicked()
                {
                    app.pdf_ops.open = true;
                    app.split_ui.right_drawer = RightDrawer::None;
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Grid),
                    "Paper templates\u{2026}",
                    None,
                    Trail::Chevron,
                )
                .clicked()
                {
                    app.custom_tpl.open = true;
                    app.split_ui.right_drawer = RightDrawer::None;
                }
            });
        }
    }
    ui.data_mut(|d| d.insert_temp(sub_id, sub));
}

pub(super) fn show_share_export_drawer(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::ui::widgets::{Trail, group, menu_item, section_label};

    section_label(ui, "Collaboration");
    group(ui, "", "", |ui| {
        let others = app
            .active_doc()
            .and_then(|d| app.live.in_notebook(d.notebook.id));
        let about = match &others {
            None => crate::i18n::say("Live, in the same network").to_owned(),
            Some(names) if names.is_empty() => crate::i18n::say("Waiting for others").to_owned(),
            Some(names) => names.join(", "),
        };
        if menu_item(
            ui,
            true,
            Some(IconKind::People),
            "Edit Together\u{2026}",
            Some(&about),
            Trail::None,
        )
        .clicked()
        {
            app.live.show();
        }
        if menu_item(
            ui,
            false,
            Some(IconKind::People),
            "Share\u{2026}",
            Some(crate::i18n::say("Send a copy as a .notes file")),
            Trail::None,
        )
        .clicked()
        {
            app.export_active_notes_archive();
        }
    });

    section_label(ui, "Export");
    group(ui, "", "", |ui| {
        if menu_item(
            ui,
            true,
            Some(IconKind::Export),
            "Export This Page",
            None,
            Trail::None,
        )
        .clicked()
        {
            app.overlays_ui.export_sheet = Some(crate::ui::state::ExportSheet {
                range: 1,
                ..Default::default()
            });
            app.split_ui.right_drawer = RightDrawer::None;
        }
        if menu_item(
            ui,
            false,
            Some(IconKind::Import),
            "Export All\u{2026}",
            None,
            Trail::Chevron,
        )
        .clicked()
        {
            app.overlays_ui.export_sheet = Some(Default::default());
            app.split_ui.right_drawer = RightDrawer::None;
        }
        if menu_item(
            ui,
            false,
            Some(IconKind::Page),
            "Export as SVG",
            Some(crate::i18n::say(
                "Editable vector, opens in Figma or Inkscape",
            )),
            Trail::None,
        )
        .clicked()
        {
            app.export_active_svg();
        }
        if menu_item(
            ui,
            false,
            Some(IconKind::Folder),
            "Export NoteTypeSys note",
            Some(crate::i18n::say("One file with everything in it")),
            Trail::None,
        )
        .clicked()
        {
            app.export_active_notes_archive();
        }
        if menu_item(
            ui,
            false,
            Some(IconKind::TextBox),
            "Export Text Reviews (.md)",
            Some(crate::i18n::say(
                "Highlights, comments, replies & measurements",
            )),
            Trail::None,
        )
        .clicked()
        {
            app.export_text_reviews_file(true);
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(crate::i18n::say("Page range"))
                .size(11.5)
                .color(text_muted()),
        );
        ui.add(
            crate::ui::theme::line_edit(&mut app.drawer_tools.export_range_text)
                .hint_text("e.g. 1-3, 5")
                .desired_width(120.0),
        );
        if app.drawer_tools.export_range_text.trim().is_empty() {
            return;
        }
        if crate::ui::icons::compact_for(ui, "Export range").clicked() {
            app.drawer_tools.export_range_mode = ExportRangeMode::CustomRange;
            app.export_active_vector_pdf();
        }
    });

    ui.menu_button(crate::i18n::say("Print"), |ui| {
        if ui.button(crate::i18n::say("Print this page")).clicked() {
            ui.close();
            app.print_pages(false);
        }
        if ui.button(crate::i18n::say("Print all pages")).clicked() {
            ui.close();
            app.print_pages(true);
        }
        if ui.button(crate::i18n::say("Print options…")).clicked() {
            let ctx = ui.ctx().clone();
            ui.close();
            crate::ui::studios::core_overlays::open_print_dialog(&ctx, None);
        }
    });
    section_label(ui, "Presentation Mode");
    let styles = [
        (
            crate::i18n::say("Mirror Entire Screen"),
            crate::i18n::say("Audience sees what presenter sees"),
        ),
        (
            crate::i18n::say("Mirror Presenter Page"),
            crate::i18n::say("Audience doesn't see the interface"),
        ),
        (
            crate::i18n::say("Mirror Full Page"),
            crate::i18n::say("Audience doesn't see interface & zoom"),
        ),
    ];
    group(ui, "", "", |ui| {
        for (i, (t, sub)) in styles.iter().enumerate() {
            if menu_item(
                ui,
                i == 0,
                Some(IconKind::Mirror),
                t,
                Some(sub),
                Trail::Check(app.split_ui.presentation_style as usize == i),
            )
            .clicked()
            {
                app.split_ui.presentation_style = i as u8;
                app.split_ui.presentation_mode = true;
                app.split_ui.right_drawer = RightDrawer::None;
                app.tools.active_tool = ActiveTool::LaserPointer;
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                app.notify("Presentation Mode (Fullscreen). Esc ends presentation.");
            }
        }
    });
}

pub(super) fn show_smart_tools_drawer(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::ui::widgets::{Trail, full_width_button, group, menu_item};

    // 1. On-Device Math Assist & Symbolic Solver
    egui::CollapsingHeader::new(
        RichText::new(crate::i18n::say("Math Assist"))
            .size(crate::ui::theme::FONT_ROW)
            .color(text_primary()),
    )
    .id_salt("drawer_math")
    .default_open(false)
    .show(ui, |ui| {
        ui.add_space(4.0);
        crate::ui::widgets::card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(
                RichText::new(crate::i18n::say("Math Assist (100% On-Device)"))
                    .strong()
                    .size(crate::ui::theme::FONT_ROW)
                    .color(accent_ink()),
            );
            ui.label(
                RichText::new(crate::i18n::say(
                    "Try: 2x + 5 = 17, x^2 - 5x + 6 = 0, d/dx(sin(x)), integrate(x^2, 0, 3)",
                ))
                .size(crate::ui::theme::FONT_SUBTITLE)
                .color(text_muted()),
            );
            ui.add(
                crate::ui::theme::line_edit(&mut app.math_ui.input)
                    .hint_text(crate::i18n::say(
                        "Type an expression, equation, 18% of 250, or 5 km to mi",
                    ))
                    .desired_width(f32::INFINITY),
            );
            // Live instant preview (cached across frames by input + math settings + theme)
            if !app.math_ui.input.trim().is_empty() {
                let dark = crate::ui::theme::is_dark();
                let unit_id = crate::engine::math::angle_unit() as u8;
                let approx_id = crate::engine::math::approximation() as u8;
                let cache_key = (app.math_ui.input.clone(), unit_id, approx_id, dark);
                type LiveMathPreviewCache =
                    ((String, u8, u8, bool), String, Option<egui::TextureHandle>);
                let cached: Option<LiveMathPreviewCache> = ui
                    .ctx()
                    .data(|d| d.get_temp(egui::Id::unique("smart_math_live_preview")));
                let (live_ans, tex_opt) = if let Some((k, ans, tex)) = cached
                    && k == cache_key
                {
                    (ans, tex)
                } else {
                    let sol = solve_math_local(&app.math_ui.input);
                    let ans = if sol.answer.starts_with("Could not")
                        || sol.answer.starts_with("Enter an")
                    {
                        String::new()
                    } else {
                        sol.answer
                    };
                    let latex = crate::engine::math::to_latex(&app.math_ui.input);
                    let fg = if dark {
                        RgbaColor::rgb(235, 235, 240)
                    } else {
                        RgbaColor::rgb(28, 28, 30)
                    };
                    let tex = crate::engine::latex_svg::rasterize_latex_to_png(&latex, fg, 1.0)
                        .ok()
                        .and_then(|(png, _, _)| {
                            image::load_from_memory(&png).ok().and_then(|img| {
                                let rgba = img.to_rgba8();
                                let size = [rgba.width() as usize, rgba.height() as usize];
                                let ci = crate::engine::pdf_view::safe_color_image_rgba(
                                    size,
                                    rgba.as_raw(),
                                )?;
                                crate::engine::pdf_view::safe_load_texture(
                                    ui.ctx(),
                                    "smart_math_latex_preview",
                                    ci,
                                    egui::TextureOptions::LINEAR,
                                )
                            })
                        });
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            egui::Id::unique("smart_math_live_preview"),
                            (cache_key, ans.clone(), tex.clone()),
                        );
                    });
                    (ans, tex)
                };
                if let Some(tex) = &tex_opt {
                    let sz = tex.resolution_vec2();
                    let max_w = ui.available_width().max(60.0);
                    let scale = (max_w / sz.x.max(1.0)).min(28.0 / sz.y.max(1.0)).min(1.0);
                    ui.add_space(4.0);
                    ui.image((tex.id(), sz * scale));
                }
                if !live_ans.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("=").size(13.0).color(text_muted()));
                        ui.label(
                            RichText::new(&live_ans)
                                .size(13.5)
                                .strong()
                                .family(crate::ui::theme::mono_family())
                                .color(accent_ink()),
                        );
                    });
                }
            }
            // Angle unit + result format (from the Nebo math engine)
            ui.horizontal(|ui| {
                let mut unit = crate::engine::math::angle_unit();
                if crate::ui::widgets::segmented(
                    ui,
                    &mut unit,
                    &[
                        (crate::engine::math::MathAngleUnit::Radians, "Rad"),
                        (
                            crate::engine::math::MathAngleUnit::Degrees,
                            crate::i18n::say("Deg"),
                        ),
                    ],
                ) {
                    crate::engine::math::set_angle_unit(unit);
                }
                let mut ap = crate::engine::math::approximation();
                if crate::ui::widgets::segmented(
                    ui,
                    &mut ap,
                    &[
                        (crate::engine::math::MathApproximation::Decimal, "1.5"),
                        (crate::engine::math::MathApproximation::Fraction, "3/2"),
                    ],
                ) {
                    crate::engine::math::set_approximation(ap);
                }
            });
            ui.label(
                RichText::new(crate::i18n::say(
                    "Also: 5!, 2x, 3(4+1), 2pi, min(a,b), asin/acos/atan, cbrt, log2",
                ))
                .size(10.5)
                .color(text_muted()),
            );
            group(ui, "", "", |ui| {
                if menu_item(
                    ui,
                    true,
                    Some(IconKind::Duplicate),
                    "Copy LaTeX",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Ok(mut cb) = arboard::Clipboard::new()
                {
                    let _ = cb.set_text(crate::engine::math::to_latex(&app.math_ui.input));
                    app.notify("LaTeX copied");
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Duplicate),
                    "Copy MathML",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Ok(mut cb) = arboard::Clipboard::new()
                {
                    let _ = cb.set_text(crate::engine::math::to_mathml(&app.math_ui.input));
                    app.notify("MathML copied");
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Check),
                    "Show the steps",
                    None,
                    Trail::None,
                )
                .clicked()
                {
                    app.math_ui.result = Some(solve_math_local(&app.math_ui.input));
                }
                if let Some(res) = app.math_ui.result.clone()
                    && menu_item(
                        ui,
                        false,
                        Some(IconKind::Plus),
                        "Stamp on Page",
                        None,
                        Trail::None,
                    )
                    .clicked()
                    && let Some(doc) = app.active_doc_mut()
                {
                    let p = doc.active_page;
                    doc.push_undo_snapshot(p);
                    doc.notebook.pages[p].text_boxes.push(TextBox {
                        id: Uuid::new_v4(),
                        x: 24.0,
                        y: 32.0,
                        width: 140.0,
                        height: 40.0,
                        text: format!(
                            "{}  =>  {}\n{}",
                            res.input,
                            res.answer,
                            res.steps.join("\n")
                        ),
                        font_size_pt: 11.0,
                        color: RgbaColor::rgb(25, 65, 130),
                        background: Some(RgbaColor::new(235, 244, 255, 230)),
                        ..Default::default()
                    });
                }
            });

            if let Some(res) = &app.math_ui.result {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(crate::i18n::fill("Answer: {}", &[&res.answer]))
                        .size(14.5)
                        .strong()
                        .color(status_success_text()),
                );
                for step in &res.steps {
                    ui.label(RichText::new(step).size(11.5).color(text_primary()));
                }
                if !res.verification.is_empty() {
                    ui.separator();
                    ui.label(
                        RichText::new(crate::i18n::say("Verification:"))
                            .size(11.0)
                            .color(text_muted()),
                    );
                    let verify_col = status_success_text();
                    for v in &res.verification {
                        ui.label(RichText::new(v).size(11.0).color(verify_col));
                    }
                }
            }
        });
    });

    ui.add_space(8.0);

    // 2. OCR & Handwriting Recognition
    egui::CollapsingHeader::new(
        RichText::new(crate::i18n::say("OCR & Handwriting"))
            .size(crate::ui::theme::FONT_ROW)
            .color(text_primary()),
    )
    .id_salt("drawer_smartink")
    .default_open(false)
    .show(ui, |ui| {
        ui.add_space(4.0);
        crate::ui::widgets::card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(
                RichText::new(crate::i18n::say("Text recognition"))
                    .strong()
                    .size(crate::ui::theme::FONT_ROW)
                    .color(text_primary()),
            );
            ui.add_space(2.0);
            if app.ocr_ui.coordinator.is_busy() {
                if full_width_button(
                    ui,
                    Some(IconKind::Stop),
                    crate::i18n::say("Cancel OCR"),
                    false,
                    true,
                )
                .clicked()
                {
                    app.cancel_manual_ocr();
                }
            } else {
                if full_width_button(
                    ui,
                    Some(IconKind::Search),
                    crate::i18n::say("Run OCR on Current Page"),
                    true,
                    false,
                )
                .clicked()
                    && let Some(p) = app.active_doc().map(|d| d.active_page)
                {
                    app.start_ocr(p);
                }
                if full_width_button(
                    ui,
                    Some(IconKind::Page),
                    crate::i18n::say("Run OCR on All Pages"),
                    false,
                    false,
                )
                .clicked()
                {
                    app.start_manual_ocr_all_pages();
                }
            }
            ui.add_enabled_ui(app.recognition.is_none(), |ui| {
                if full_width_button(
                    ui,
                    Some(IconKind::Pen),
                    crate::i18n::say("Recognize Handwriting on This Device"),
                    false,
                    false,
                )
                .clicked()
                {
                    app.recognize_page(ui.ctx().clone());
                }
            });
            let md_for_page = app.active_doc().and_then(|d| {
                let pid = d.notebook.pages.get(d.active_page)?.id;
                app.ocr_ui
                    .last_markdown
                    .as_ref()
                    .filter(|(nid, pg_id, _)| *nid == d.notebook.id && *pg_id == pid)
                    .map(|(_, _, md)| md.clone())
            });
            group(ui, "", "", |ui| {
                let mut first = true;
                if let Some(md) = md_for_page {
                    if menu_item(
                        ui,
                        first,
                        Some(IconKind::Duplicate),
                        "Copy Recognized Markdown",
                        None,
                        Trail::None,
                    )
                    .clicked()
                        && let Ok(mut cb) = arboard::Clipboard::new()
                    {
                        let _ = cb.set_text(md.clone());
                        app.notify("Recognized Markdown copied");
                    }
                    first = false;
                    if menu_item(
                        ui,
                        first,
                        Some(IconKind::TextBox),
                        "Insert Markdown as Note Text",
                        None,
                        Trail::None,
                    )
                    .clicked()
                        && let Some(doc) = app.active_doc_mut()
                    {
                        let i = doc.active_page;
                        doc.push_undo_snapshot(i);
                        let id = Uuid::new_v4();
                        doc.notebook.pages[i].text_boxes.push(TextBox {
                            id,
                            x: 18.0,
                            y: 18.0,
                            width: 160.0,
                            height: 60.0,
                            text: md,
                            font_size_pt: 11.5,
                            color: RgbaColor::rgb(25, 25, 25),
                            ..Default::default()
                        });
                        doc.active_text_box_id = Some(id);
                        doc.dirty = true;
                    }
                }
                if menu_item(
                    ui,
                    first,
                    Some(IconKind::AlignGuides),
                    "Smart Ink: Straighten Handwriting Lines",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Some(doc) = app.active_doc_mut()
                    && !doc.notebook.pages.is_empty()
                {
                    let p = doc.active_page.min(doc.notebook.pages.len() - 1);
                    let lines =
                        crate::engine::smart_ink::detect_ink_lines(&doc.notebook.pages[p].strokes);
                    if !lines.is_empty() {
                        doc.push_undo_snapshot(p);
                        let mut fixed = 0usize;
                        for line in &lines {
                            if crate::engine::smart_ink::straighten_line_baseline(
                                &mut doc.notebook.pages[p].strokes,
                                &line.stroke_indices,
                            ) {
                                fixed += 1;
                            }
                        }
                        if fixed > 0 {
                            doc.notebook.pages[p].bump_ink();
                            doc.dirty = true;
                            app.notify(crate::i18n::fill(
                                "Straightened {fixed} handwritten line(s)",
                                &[&fixed],
                            ));
                        } else {
                            app.notify(crate::i18n::fill(
                                "Detected {} line(s); baselines already level",
                                &[&lines.len()],
                            ));
                        }
                    } else {
                        app.notify("No handwritten lines found on this page");
                    }
                }
                first = false;
                if menu_item(
                    ui,
                    first,
                    Some(IconKind::Sparkles),
                    "Smart Ink: Beautify Handwriting",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Some(doc) = app.active_doc_mut()
                    && !doc.notebook.pages.is_empty()
                {
                    let p = doc.active_page.min(doc.notebook.pages.len() - 1);
                    if !doc.notebook.pages[p].strokes.is_empty() {
                        doc.push_undo_snapshot(p);
                        let touched = crate::engine::smart_ink::beautify_strokes(
                            &mut doc.notebook.pages[p].strokes,
                            0.42,
                        );
                        if touched > 0 {
                            doc.notebook.pages[p].bump_ink();
                            doc.dirty = true;
                            app.notify(crate::i18n::fill(
                                "Beautified {touched} handwritten stroke(s)",
                                &[&touched],
                            ));
                        } else {
                            app.notify("No strokes needed beautification");
                        }
                    } else {
                        app.notify("No handwritten strokes on this page");
                    }
                }
                if menu_item(
                    ui,
                    first,
                    Some(IconKind::AddPage),
                    "Smart Ink: Insert Vertical Space (+15 mm)",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Some(doc) = app.active_doc_mut()
                    && !doc.notebook.pages.is_empty()
                {
                    let p = doc.active_page.min(doc.notebook.pages.len() - 1);
                    let split_y = doc.notebook.pages[p].height_mm * 0.5;
                    let layers = doc.notebook.layers.clone();
                    doc.push_undo_snapshot(p);
                    let moved = crate::engine::smart_ink::insert_vertical_space_filtered(
                        &mut doc.notebook.pages[p],
                        split_y,
                        15.0,
                        &layers,
                        None,
                    );
                    if moved > 0 {
                        doc.dirty = true;
                        app.notify(crate::i18n::fill(
                            "Shifted {moved} object(s) down by 15 mm",
                            &[&moved],
                        ));
                    } else {
                        app.notify("No unlocked objects below page midpoint");
                    }
                }
                if menu_item(
                    ui,
                    first,
                    Some(IconKind::Minus),
                    "Smart Ink: Remove Vertical Space (-15 mm)",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Some(doc) = app.active_doc_mut()
                    && !doc.notebook.pages.is_empty()
                {
                    let p = doc.active_page.min(doc.notebook.pages.len() - 1);
                    let split_y = doc.notebook.pages[p].height_mm * 0.5;
                    let layers = doc.notebook.layers.clone();
                    doc.push_undo_snapshot(p);
                    let moved = crate::engine::smart_ink::insert_vertical_space_filtered(
                        &mut doc.notebook.pages[p],
                        split_y,
                        -15.0,
                        &layers,
                        None,
                    );
                    if moved > 0 {
                        doc.dirty = true;
                        app.notify(crate::i18n::fill(
                            "Pulled {moved} object(s) up by 15 mm",
                            &[&moved],
                        ));
                    } else {
                        app.notify("No unlocked objects below page midpoint");
                    }
                }
                if menu_item(
                    ui,
                    first,
                    Some(IconKind::AlignLeft),
                    "Smart Ink: Reflow Selected Handwriting",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Some(doc) = app.active_doc_mut()
                    && doc.active_page < doc.notebook.pages.len()
                {
                    let p = doc.active_page;
                    let sel_ids = doc.lasso.stroke_ids.clone();
                    let indices: Vec<usize> = doc.notebook.pages[p]
                        .strokes
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| sel_ids.is_empty() || sel_ids.contains(&s.id))
                        .map(|(i, _)| i)
                        .collect();
                    if indices.len() >= 2 {
                        let target_w =
                            (doc.notebook.pages[p].effective_dimensions_mm().0 * 0.78).max(60.0);
                        doc.push_undo_snapshot(p);
                        let moved = crate::engine::smart_ink::reflow_handwriting_paragraph(
                            &mut doc.notebook.pages[p].strokes,
                            &indices,
                            target_w,
                            None,
                        );
                        if moved > 0 {
                            doc.notebook.pages[p].bump_ink();
                            doc.invalidate_quadtree(p);
                            doc.dirty = true;
                            app.notify(crate::i18n::fill(
                                "Reflowed {moved} stroke(s) cleanly into paragraph width",
                                &[&moved],
                            ));
                        } else {
                            app.notify("Handwriting already fits target paragraph width");
                        }
                    } else {
                        app.notify("Write or lasso-select at least 2 strokes to reflow");
                    }
                }
                if menu_item(
                    ui,
                    first,
                    Some(IconKind::Mirror),
                    "Smart Ink: Mirror Selected Strokes",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Some(doc) = app.active_doc_mut()
                {
                    let p = doc.active_page;
                    let sel_ids = doc.lasso.stroke_ids.clone();
                    let indices: Vec<usize> = doc.notebook.pages[p]
                        .strokes
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| sel_ids.contains(&s.id))
                        .map(|(i, _)| i)
                        .collect();
                    if !indices.is_empty() {
                        doc.push_undo_snapshot(p);
                        let axis_x = indices
                            .iter()
                            .map(|&i| doc.notebook.pages[p].strokes[i].aabb.center().0)
                            .sum::<f32>()
                            / indices.len() as f32;
                        crate::engine::smart_ink::mirror_strokes_x(
                            &mut doc.notebook.pages[p].strokes,
                            &indices,
                            axis_x,
                        );
                        doc.notebook.pages[p].bump_ink();
                        doc.dirty = true;
                        app.notify(crate::i18n::fill(
                            "Mirrored {} selected stroke(s)",
                            &[&indices.len()],
                        ));
                    } else {
                        app.notify("Select strokes with Lasso first");
                    }
                }
                if menu_item(
                    ui,
                    first,
                    Some(IconKind::Rotate),
                    "Smart Ink: Rotate Selected Strokes 90°",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Some(doc) = app.active_doc_mut()
                    && doc.active_page < doc.notebook.pages.len()
                {
                    let p = doc.active_page;
                    let sel_ids = doc.lasso.stroke_ids.clone();
                    let indices: Vec<usize> = doc.notebook.pages[p]
                        .strokes
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| sel_ids.contains(&s.id))
                        .map(|(i, _)| i)
                        .collect();
                    if !indices.is_empty() {
                        doc.push_undo_snapshot(p);
                        let cx = indices
                            .iter()
                            .map(|&i| doc.notebook.pages[p].strokes[i].aabb.center().0)
                            .sum::<f32>()
                            / indices.len() as f32;
                        let cy = indices
                            .iter()
                            .map(|&i| doc.notebook.pages[p].strokes[i].aabb.center().1)
                            .sum::<f32>()
                            / indices.len() as f32;
                        crate::engine::smart_ink::rotate_strokes_about(
                            &mut doc.notebook.pages[p].strokes,
                            &indices,
                            (cx, cy),
                            std::f32::consts::FRAC_PI_2,
                        );
                        doc.notebook.pages[p].bump_ink();
                        doc.dirty = true;
                        app.notify(crate::i18n::fill(
                            "Rotated {} selected stroke(s) 90°",
                            &[&indices.len()],
                        ));
                    } else {
                        app.notify("Select strokes with Lasso first");
                    }
                }
                if menu_item(
                    ui,
                    first,
                    Some(IconKind::TextBox),
                    "Insert Recognized Ink as Text Box",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Some(doc) = app.active_doc_mut()
                    && doc.active_page < doc.notebook.pages.len()
                {
                    let i = doc.active_page;
                    let text = doc.notebook.pages[i]
                        .recognized_ink
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !text.trim().is_empty() {
                        doc.push_undo_snapshot(i);
                        let id = Uuid::new_v4();
                        doc.notebook.pages[i].text_boxes.push(TextBox {
                            id,
                            x: 12.,
                            y: 12.,
                            width: 140.,
                            height: 35.,
                            text,
                            font_size_pt: 12.,
                            color: RgbaColor::rgb(25, 25, 25),
                            ..Default::default()
                        });
                        doc.active_text_box_id = Some(id);
                    }
                }
            });
            if let Some(doc) = app.active_doc_mut() {
                let p = doc.active_page;
                let spans = &mut doc.notebook.pages[p].recognized_ink;
                for span in spans.iter_mut() {
                    ui.horizontal(|ui| {
                        if ui.text_edit_singleline(&mut span.text).changed() {
                            doc.dirty = true;
                        }
                    });
                }
            }
        });
    });

    ui.add_space(8.0);

    // 3. Language Translation
    if full_width_button(
        ui,
        Some(IconKind::Translate),
        crate::i18n::say("Open Translate\u{2026} (Ctrl+Shift+T)"),
        false,
        false,
    )
    .clicked()
    {
        app.open_translate(None);
        app.split_ui.right_drawer = RightDrawer::None;
    }

    ui.add_space(8.0);

    // 4. Generate Study Deck & Mind Map
    egui::CollapsingHeader::new(
        RichText::new(crate::i18n::say("Study Tools"))
            .size(crate::ui::theme::FONT_ROW)
            .color(text_primary()),
    )
    .id_salt("drawer_study")
    .default_open(false)
    .show(ui, |ui| {
        ui.add_space(4.0);
        crate::ui::widgets::card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(
                RichText::new(crate::i18n::say("Study Generators"))
                    .strong()
                    .size(crate::ui::theme::FONT_ROW)
                    .color(text_primary()),
            );
            group(ui, "", "", |ui| {
                if menu_item(
                    ui,
                    true,
                    Some(IconKind::Flashcards),
                    "Auto Flashcards",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Some(doc) = app.active_doc()
                {
                    let cards = generate_flashcards_from_notebook(&doc.notebook);
                    let n = cards.len();
                    if n > 0 {
                        let mut deck = FlashcardDeck::new(crate::i18n::fill(
                            "{} — Cards",
                            &[&doc.notebook.title],
                        ));
                        deck.cards = cards;
                        app.library.flashcard_decks.push(deck);
                        app.persist_library();
                        let noun = if n == 1 {
                            crate::i18n::say("flashcard")
                        } else {
                            crate::i18n::say("flashcards")
                        };
                        app.notify(crate::i18n::fill(
                            "Generated {n} {noun} in Study & Decks!",
                            &[&n, &noun],
                        ));
                    } else {
                        app.notify("Add 'Term: Definition' notes to generate cards.");
                    }
                }
                if menu_item(
                    ui,
                    false,
                    Some(IconKind::Grid),
                    "Build Mind Map",
                    None,
                    Trail::None,
                )
                .clicked()
                    && let Some(doc) = app.active_doc()
                {
                    app.mind_map = Some(build_mind_map(&doc.notebook));
                }
            });

            if let Some(root) = &app.mind_map {
                ui.add_space(6.0);
                draw_mind_map_tree(ui, root, 0);
            }
        });
    });

    ui.add_space(8.0);

    // 5. Local Tasks & Dates (.ics + tasks.bin)
    egui::CollapsingHeader::new(
        RichText::new(crate::i18n::say("Tasks & Dates"))
            .size(crate::ui::theme::FONT_ROW)
            .color(text_primary()),
    )
    .id_salt("drawer_tasks")
    .default_open(false)
    .show(ui, |ui| {
        ui.add_space(4.0);
        show_local_tasks_card(ui, app);
    });
}

pub(super) fn show_local_tasks_card(ui: &mut Ui, app: &mut NoteSysApp) {
    crate::ui::widgets::card(ui, |ui| {
        ui.label(RichText::new(crate::i18n::say("Local Tasks & Dates")).strong());
        ui.horizontal_wrapped(|ui| {
            if crate::ui::icons::row_for(ui, "Scan Notebook").clicked()
                && let Some(doc) = app.active_doc()
            {
                let found =
                    crate::engine::intelligence::extract_local_tasks_and_dates(&doc.notebook, None);
                let added = app.task_store.merge_confirmed(found);
                let _ = app.task_store.save();
                app.notify(if added == 0 {
                    crate::i18n::say("No new tasks or dates found (use [ ] or TODO:)").to_string()
                } else {
                    crate::i18n::fill("Added {added} local task(s) from notebook", &[&added])
                });
            }
            if !app.task_store.items.is_empty()
                && crate::ui::icons::row_for(ui, "Export .ics").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("iCalendar", &["ics"])
                    .set_file_name("notesys-tasks.ics")
                    .save_file()
            {
                let ics = crate::model::tasks::serialize_items_to_ics(
                    &app.task_store.items,
                    chrono::Utc::now(),
                );
                crate::engine::job_pool::JobPool::global().spawn_background(move || {
                    if let Err(e) = std::fs::write(&path, ics) {
                        log_warn!(
                            "export",
                            "Drawer tasks ICS export failed for {}: {e}",
                            path.display()
                        );
                    } else {
                        log_info!("export", "Exported drawer tasks to {}", path.display());
                    }
                });
                app.notify("Exporting tasks & dates to .ics\u{2026}");
            }
        });
        let mut changed = false;
        let mut remove_id = None;
        for item in &mut app.task_store.items {
            ui.horizontal(|ui| {
                if ui.checkbox(&mut item.completed, &item.title).changed() {
                    changed = true;
                }
                if let Some(d) = &item.date {
                    ui.label(RichText::new(d).size(11.0).color(text_muted()));
                }
                if crate::ui::icons::dark_icon_button(
                    ui,
                    IconKind::Trash,
                    false,
                    crate::i18n::say("Remove task"),
                    24.0,
                )
                .clicked()
                {
                    remove_id = Some(item.id);
                }
            });
        }
        if let Some(id) = remove_id {
            app.task_store.items.retain(|t| t.id != id);
            changed = true;
        }
        if changed {
            let _ = app.task_store.save();
        }
    });
}

pub(super) fn draw_mind_map_tree(ui: &mut Ui, node: &MindMapNode, depth: usize) {
    ui.horizontal(|ui| {
        ui.add_space(depth as f32 * 12.0);
        let prefix = if depth == 0 { "◆" } else { "└─" };
        ui.label(
            RichText::new(format!("{prefix} {}", node.label))
                .size(if depth == 0 { 13.0 } else { 11.5 })
                .color(if depth == 0 {
                    accent_ink()
                } else {
                    text_primary()
                }),
        );
    });
    for child in &node.children {
        draw_mind_map_tree(ui, child, depth + 1);
    }
}

pub(super) fn show_elements_drawer(ui: &mut Ui, app: &mut NoteSysApp) {
    drawer_header(
        ui,
        crate::i18n::say("Elements & Stickers"),
        &mut app.split_ui.right_drawer,
    );
    ui.label(
        RichText::new(crate::i18n::say(
            "Select an element below, then click anywhere on the page to stamp it.",
        ))
        .size(11.5)
        .color(text_secondary()),
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(crate::i18n::say("Tag:"));
        ui.text_edit_singleline(&mut app.markup_ui.stamp_tag_filter);
    });
    ui.add_space(4.0);

    let filter = app.markup_ui.stamp_tag_filter.trim().to_lowercase();
    let mut delete_id = None;
    let mut arm_id = None;

    ScrollArea::vertical().show(ui, |ui| {
        for elem in &app.library.elements {
            if !filter.is_empty() {
                let tag_match = elem
                    .tags
                    .iter()
                    .any(|t| crate::ui::nsm::contains_ascii_ci(t, &filter))
                    || crate::ui::nsm::contains_ascii_ci(&elem.name, &filter)
                    || crate::ui::nsm::contains_ascii_ci(&elem.collection, &filter);
                if !tag_match {
                    continue;
                }
            }
            let selected = app.active_element_id == Some(elem.id);
            Frame::new()
                .fill(if selected {
                    sidebar_active()
                } else {
                    fill_soft()
                })
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(12))
                .stroke(Stroke::new(
                    1.0_f32,
                    if selected {
                        accent_color()
                    } else {
                        Color32::TRANSPARENT
                    },
                ))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (thumb, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                        crate::ui::preview::paint_element_thumbnail(
                            ui.painter(),
                            thumb,
                            elem,
                            PaperTheme::White,
                        );
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&elem.name).strong());
                            ui.label(
                                RichText::new(crate::i18n::fill(
                                    "{} · {}×{} mm",
                                    &[
                                        &elem.collection,
                                        &format_args!("{:.0}", elem.width_mm),
                                        &format_args!("{:.0}", elem.height_mm),
                                    ],
                                ))
                                .size(11.0)
                                .color(text_muted()),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if crate::ui::icons::dark_icon_button(
                                ui,
                                crate::ui::icons::IconKind::Trash,
                                false,
                                crate::i18n::say("Delete element"),
                                32.0,
                            )
                            .clicked()
                            {
                                delete_id = Some(elem.id);
                            }
                            if ui
                                .button(if selected {
                                    crate::i18n::say("Armed")
                                } else {
                                    crate::i18n::say("Stamp")
                                })
                                .clicked()
                            {
                                arm_id = Some(elem.id);
                            }
                        });
                    });
                });
            ui.add_space(8.0);
        }
    });

    if let Some(id) = arm_id {
        app.active_element_id = Some(id);
        app.tools.active_tool = ActiveTool::Elements;
    }
    if let Some(id) = delete_id {
        if app.active_element_id == Some(id) {
            app.active_element_id = None;
        }
        app.library.elements.retain(|e| e.id != id);
        app.persist_library();
    }
}

pub(super) fn drawer_header(ui: &mut Ui, title: &str, _drawer: &mut RightDrawer) {
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(title)
                .size(14.0)
                .strong()
                .color(text_primary()),
        );
    });
    ui.add_space(4.0);
}
