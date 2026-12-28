//! Modular Workspace Toolbar, Floating Tool Pill, Audio/Search, and Right Drawers.
//!
//! - [`pill_contents`]: per-tool dynamic property pill strips (pen, highlighter, eraser, shapes, etc.)
//! - [`audio_search`]: audio recording/transcript drawer, STT bar, accessories menu, and in-doc search
//! - [`drawers`]: right inspector drawers (page options, share/export, smart tools, elements, add-page sheet)

use crate::ui::spoken::Tip as _;
mod audio_search;
mod drawers;
mod pill_contents;

pub(crate) use audio_search::{show_audio_drawer, toggle_audio_recording};
pub use drawers::{show_add_page_sheet, show_workspace_right_drawer};
#[allow(unused_imports)]
pub(crate) use pill_contents::{insert_coordinate_system, insert_table};

use crate::engine::input::PressureCurve;
use crate::model::document::DocumentKind;
use crate::model::document::PaperTheme;
use crate::model::document::ScrollDirection;
use crate::model::ink::PenTool;
use crate::model::ink::RgbaColor;
use crate::ui::floating;
use crate::ui::icons::IconKind;
use crate::ui::icons::dark_icon_button;
use crate::ui::icons::paint_icon;
use crate::ui::icons::tab_bar_icon_button;
use crate::ui::icons::toolbar_icon_button;
use crate::ui::state::ActiveTool;
use crate::ui::state::AppScreen;
use crate::ui::state::NoteSysApp;
use crate::ui::state::RightDrawer;
use crate::ui::state::normalize_toolbar_order;
use crate::ui::theme::*;
use audio_search::show_audio_bar_if_active;
use audio_search::show_in_doc_search_bar;
use egui::Align;
use egui::Color32;
use egui::CornerRadius;
use egui::Frame;
use egui::Layout;
use egui::Margin;
use egui::Pos2;
use egui::Rect;
use egui::RichText;
use egui::Sense;
use egui::Stroke;
use egui::Ui;
use egui::Vec2;
use pill_contents::PEN_CHOICES;
use pill_contents::format_mm_ss_inline;
use pill_contents::procreate_group;
use pill_contents::show_eraser_pill_contents;
use pill_contents::show_eraser_pill_contents_vertical;
use pill_contents::show_highlighter_pill_contents;
use pill_contents::show_highlighter_pill_contents_vertical;
use pill_contents::show_laser_pill_contents;
use pill_contents::show_laser_pill_contents_vertical;
use pill_contents::show_measure_pill_contents;
use pill_contents::show_measure_pill_contents_vertical;
use pill_contents::show_pen_pill_contents;
use pill_contents::show_pen_pill_contents_vertical;
use pill_contents::show_shapes_pill_contents;
use pill_contents::show_shapes_pill_contents_vertical;
use pill_contents::show_sticky_pill_contents;
use pill_contents::show_tape_pill_contents;
use pill_contents::show_tape_pill_contents_vertical;
use pill_contents::show_textbox_pill_contents;
use uuid::Uuid;

/// How wide the bar with Undo and Redo is.
const UNDO_W: f32 = 2.0 * floating::BUTTON + 12.0;

/// True while Undo and Redo sit next to the other buttons at the top, not on the page.
pub fn undo_on_top(ctx: &egui::Context) -> bool {
    floating::on() && ctx.content_rect().width() >= 1040.0
}

pub fn undo_buttons(ui: &mut Ui, app: &mut NoteSysApp) {
    let can = app
        .active_doc()
        .map_or((false, false), |d| (d.undo.can_undo(), d.undo.can_redo()));
    ui.allocate_ui_with_layout(
        Vec2::new(UNDO_W - 8.0, floating::BUTTON),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (on, icon, tip, act) in [
                (
                    can.0,
                    IconKind::Undo,
                    crate::i18n::say("Undo (Ctrl+Z)"),
                    perform_undo as fn(&mut NoteSysApp),
                ),
                (
                    can.1,
                    IconKind::Redo,
                    crate::i18n::say("Redo (Ctrl+Y)"),
                    perform_redo,
                ),
            ] {
                let button = |ui: &mut Ui| dark_icon_button(ui, icon, false, tip, floating::BUTTON);
                if ui.add_enabled_ui(on, button).inner.clicked() {
                    act(app);
                    if icon == IconKind::Undo && !ui.input(|i| i.any_touches()) {
                        app.tips.count(super::tips::Tip::Undo);
                    }
                }
            }
        },
    );
}

/// How tall the bar with the documents is, and the one with the tools below it.
const TOOLBAR_H: f32 = 52.0;

/// What happened to a tab.
struct TabAct {
    open: bool,
    close: bool,
    menu: Option<egui::Response>,
}

/// A tab inside the capsule: its title in the middle, with the menu arrow right behind it, and the
/// close button as far from the end of the capsule as from its top and bottom.
fn glass_tab(
    ui: &mut egui::Ui,
    (id, cell): (egui::Id, Rect),
    title: &str,
    active: bool,
    hovered: bool,
) -> TabAct {
    const SIDE: f32 = 20.0;
    let button = |ui: &mut egui::Ui, x: f32, icon, tip| {
        let at = Rect::from_center_size(Pos2::new(x, cell.center().y), Vec2::splat(SIDE));
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt((id, tip)).max_rect(at));
        tab_bar_icon_button(&mut ui, icon, false, tip, SIDE)
    };
    let resp = ui
        .interact(cell, id.with("cell"), Sense::click())
        .tip(title);
    let ends = 0.5 * (cell.height() - SIDE) + SIDE + 4.0;
    let arrow = if active { SIDE } else { 0.0 };
    let color = if active {
        text_primary()
    } else {
        text_secondary()
    };
    let font = egui::FontId::proportional(13.0);
    let mut job = egui::text::LayoutJob::simple_singleline(title.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(cell.width() - 2.0 * ends - arrow);
    let text = ui.painter().layout_job(job);
    let left = (cell.center().x - 0.5 * (text.size().x + arrow)).round();
    let end = left + text.size().x;
    ui.painter().galley(
        Pos2::new(left, cell.center().y - 0.5 * text.size().y),
        text,
        color,
    );
    let menu = active.then(|| {
        button(
            ui,
            end + 0.5 * SIDE + 2.0,
            IconKind::ChevronDown,
            crate::i18n::say("Document menu"),
        )
    });
    // The others show theirs when pointed at.
    let close = (active || hovered)
        && button(
            ui,
            cell.right() - 0.5 * cell.height(),
            IconKind::Close,
            crate::i18n::say("Close tab"),
        )
        .clicked();
    TabAct {
        open: resp.clicked() && !close,
        close: close || resp.middle_clicked(),
        menu,
    }
}

pub fn show_document_tab_bar(ui: &mut egui::Ui, app: &mut NoteSysApp) {
    let ctx = ui.ctx().clone();
    let ctx = &ctx;
    if app.split_ui.presentation_mode || !super::chrome::fullscreen_chrome_revealed(ctx) {
        return;
    }

    let glass = floating::on();
    let tab_bar = if glass { floating::TOP } else { 48.0 };
    let text = app
        .active_doc()
        .is_some_and(|d| d.notebook.kind == DocumentKind::TextDocument);
    let bars = if text { tab_bar } else { tab_bar + TOOLBAR_H };
    let screen = ctx.content_rect();
    floating::scroll_edge(
        ui,
        "workspace",
        screen.x_range(),
        screen.top() + bars,
        bg_canvas_backdrop(),
    );
    let look = (tab_bar_bg(), Stroke::NONE);
    floating::top_bar(
        ui,
        "document_tab_bar",
        tab_bar,
        look,
        Margin {
            left: 10,
            right: 8,
            top: 0,
            bottom: 0,
        },
        |ui| {
            let mut close_idx = None;
            let mut switch_idx = None;
            super::chrome::drag_region(ui, ui.max_rect());

            ui.horizontal_centered(|ui| {
                // Library Home Return Button
                let home =
                    floating::capsule(ui, floating::TOP_CAPSULE, f32::from(floating::PAD), |ui| {
                        tab_bar_icon_button(
                            ui,
                            IconKind::Home,
                            false,
                            crate::i18n::say("Back to Library"),
                            28.0,
                        )
                    });
                if home.clicked() {
                    app.save_all_dirty_and_push_cloud(false);
                    app.screen = AppScreen::Library;
                    app.split_ui.right_drawer = RightDrawer::None;
                }

                ui.add_space(if glass { 8.0 } else { 4.0 });

                // Flush GoodNotes-style connected tabs + gliding switch spring physics + overflow scroll
                let doc_count = app.open_docs.len();
                let tabs_width = (ui.available_width() - 348.0).max(80.0);
                let strip_id = ui.make_persistent_id("document_folder_tabs_strip");
                let spec = super::folder_tabs::FolderTabSpec::default();
                // On glass the tabs share the capsule edge to edge, so that the pill of the
                // open one keeps the same distance from it on every side.
                let (indent, tab_gap, end) = if glass {
                    (0.0, 0.0, 0.0)
                } else {
                    (6.0, 2.0, 8.0)
                };
                let tab_w = if glass {
                    (tabs_width / doc_count.max(1) as f32)
                        .clamp(128.0, 192.0)
                        .floor()
                } else {
                    176.0_f32
                };
                let total_tabs_w = if doc_count == 0 {
                    0.0
                } else {
                    indent
                        + doc_count as f32 * tab_w
                        + (doc_count.saturating_sub(1)) as f32 * tab_gap
                        + end
                };

                let (strip_rect, _) =
                    ui.allocate_exact_size(Vec2::new(tabs_width, tab_bar), Sense::hover());
                let wheel_delta = if strip_rect
                    .contains(ui.input(|i| i.pointer.hover_pos().unwrap_or_default()))
                {
                    ui.input(|i| {
                        let d = i.smooth_scroll_delta;
                        if d.x.abs() > d.y.abs() { -d.x } else { -d.y }
                    })
                } else {
                    0.0
                };
                let mut scroll_delta_req = wheel_delta;
                let (mut scroll_x, scroll_target, max_scroll) =
                    super::folder_tabs::smooth_tab_scroll(
                        ui.ctx(),
                        strip_id,
                        total_tabs_w,
                        tabs_width,
                        0.0,
                    );
                let (show_left, show_right, _) =
                    super::folder_tabs::overflow_metrics(total_tabs_w, tabs_width, scroll_target);
                let left_btn_t = super::motion::tween(
                    ui.ctx(),
                    strip_id.with("lbtn"),
                    show_left as u8 as f32,
                    0.20,
                    super::motion::EASE_OUT,
                );
                let right_btn_t = super::motion::tween(
                    ui.ctx(),
                    strip_id.with("rbtn"),
                    show_right as u8 as f32,
                    0.20,
                    super::motion::EASE_OUT,
                );

                if glass && doc_count > 0 {
                    let width = total_tabs_w.min(tabs_width);
                    let all =
                        Rect::from_min_size(strip_rect.min, Vec2::new(width, strip_rect.height()));
                    ui.painter()
                        .add(floating::shape(ui, all.shrink2(Vec2::new(0.0, 8.0))));
                }
                let light_tabs = super::theme::tab_bar_is_light();
                let strip_bg = if glass {
                    Color32::TRANSPARENT
                } else {
                    tab_bar_bg()
                };
                let btn_fg = if light_tabs {
                    text_primary()
                } else {
                    tab_bar_icon_fg()
                };

                // Paint gliding GoodNotes connected active tab behind the active document
                // A single one needs no mark: the capsule around it is the tab.
                if doc_count > usize::from(glass) && app.active_tab < doc_count {
                    let act_x =
                        strip_rect.left() + indent + app.active_tab as f32 * (tab_w + tab_gap)
                            - scroll_x;
                    let target_rect = Rect::from_min_max(
                        Pos2::new(act_x, strip_rect.top() + 8.0),
                        Pos2::new(act_x + tab_w, strip_rect.bottom() + 1.0),
                    );
                    let active_slot = ui.new_child(egui::UiBuilder::new().max_rect(strip_rect));
                    super::folder_tabs::paint_gliding_connected_tab(
                        &active_slot,
                        strip_id,
                        strip_rect,
                        target_rect,
                        tab_active_bg(),
                    );
                }

                // Render individual tab contents clipped inside the strip
                let mut tabs_ui = ui.new_child(egui::UiBuilder::new().max_rect(strip_rect));
                tabs_ui.set_clip_rect(strip_rect);
                let pointer_pos = tabs_ui.input(|i| i.pointer.hover_pos());
                for idx in 0..doc_count {
                    let is_active = idx == app.active_tab;
                    let tx = strip_rect.left() + indent + idx as f32 * (tab_w + tab_gap) - scroll_x;
                    let tab_rect = Rect::from_min_max(
                        Pos2::new(tx, strip_rect.top() + 8.0),
                        Pos2::new(
                            tx + tab_w,
                            strip_rect.bottom() - if glass { 8.0 } else { 0.0 },
                        ),
                    );
                    if tab_rect.right() < strip_rect.left() - 24.0
                        || tab_rect.left() > strip_rect.right() + 24.0
                    {
                        continue;
                    }
                    let tab_id = strip_id.with(("tab_bg", idx));
                    let hovered = pointer_pos.is_some_and(|p| tab_rect.contains(p));
                    let hov_t =
                        super::motion::hover_fade(tabs_ui.ctx(), tab_id, hovered && !is_active);
                    if !is_active && hov_t > 0.01 {
                        let inactive_hover = if light_tabs {
                            Color32::from_black_alpha((14.0 * hov_t) as u8)
                        } else {
                            Color32::from_white_alpha((16.0 * hov_t) as u8)
                        };
                        let (rect, cr) = if glass {
                            let rect = tab_rect;
                            (
                                rect.shrink(f32::from(floating::PAD)),
                                CornerRadius::same(floating::TOP_RADIUS),
                            )
                        } else {
                            (
                                tab_rect,
                                CornerRadius {
                                    nw: 8,
                                    ne: 8,
                                    sw: 0,
                                    se: 0,
                                },
                            )
                        };
                        tabs_ui.painter().rect_filled(rect, cr, inactive_hover);
                    }

                    let mut open_doc_menu = false;
                    let mut chevron_resp: Option<egui::Response> = None;
                    let (doc_id, title_for_menu): (Uuid, String) = if glass {
                        let title = app.open_docs[idx].notebook.title.clone();
                        let did = app.open_docs[idx].notebook.id;
                        let act =
                            glass_tab(&mut tabs_ui, (tab_id, tab_rect), &title, is_active, hovered);
                        if act.open {
                            switch_idx = Some(idx);
                        }
                        if act.close {
                            // The last one takes the whole page with it, back into its card.
                            if app.open_docs.len() > 1 {
                                super::dust::scatter(
                                    tabs_ui.ctx(),
                                    egui::Id::unique(did),
                                    tab_rect,
                                );
                            }
                            close_idx = Some(idx);
                        }
                        open_doc_menu = act.menu.as_ref().is_some_and(egui::Response::clicked);
                        chevron_resp = act.menu;
                        (did, if is_active { title } else { String::new() })
                    } else {
                        let d = &app.open_docs[idx];
                        let title = d.notebook.title.as_str();
                        let did = d.notebook.id;
                        let btn_sz = 20.0_f32;
                        let gap = 4.0_f32;
                        let inner_rect = tab_rect.shrink2(Vec2::new(10.0, 2.0));
                        let controls_w = if is_active {
                            btn_sz * 2.0 + gap * 2.0
                        } else {
                            btn_sz + gap
                        };
                        let label_w = (inner_rect.width() - controls_w).max(36.0);

                        let mut item_ui = tabs_ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(inner_rect)
                                .layout(Layout::left_to_right(Align::Center)),
                        );
                        item_ui.spacing_mut().item_spacing.x = gap;
                        let text_col = if is_active {
                            if super::theme::is_dark() || light_tabs {
                                text_primary()
                            } else {
                                Color32::WHITE
                            }
                        } else if light_tabs {
                            text_secondary()
                        } else {
                            Color32::from_white_alpha(196)
                        };
                        let label =
                            egui::Label::new(RichText::new(title).size(12.5).color(text_col))
                                .truncate()
                                .sense(Sense::click());
                        let resp = item_ui.add_sized([label_w, 22.0], label).tip(title);
                        if resp.clicked() {
                            switch_idx = Some(idx);
                        }
                        if resp.middle_clicked() {
                            close_idx = Some(idx);
                        }
                        if is_active {
                            let chev = tab_bar_icon_button(
                                &mut item_ui,
                                super::icons::IconKind::ChevronDown,
                                false,
                                crate::i18n::say("Document menu"),
                                btn_sz,
                            );
                            if chev.clicked() {
                                open_doc_menu = true;
                            }
                            chevron_resp = Some(chev);
                        }
                        let close_btn = tab_bar_icon_button(
                            &mut item_ui,
                            super::icons::IconKind::Close,
                            false,
                            crate::i18n::say("Close tab"),
                            btn_sz,
                        );
                        if close_btn.clicked() {
                            // The last one takes the whole page with it, back into its card.
                            if app.open_docs.len() > 1 {
                                super::dust::scatter(
                                    item_ui.ctx(),
                                    egui::Id::unique(did),
                                    tab_rect,
                                );
                            }
                            close_idx = Some(idx);
                        }
                        (
                            did,
                            if is_active {
                                title.to_owned()
                            } else {
                                String::new()
                            },
                        )
                    };

                    if let Some(chevron) = chevron_resp {
                        let menu_id = egui::Id::unique(("doc_menu_popover", doc_id));
                        let mut menu_open = ui
                            .ctx()
                            .data(|d| d.get_temp::<bool>(menu_id))
                            .unwrap_or(false);
                        if open_doc_menu {
                            menu_open = !menu_open;
                            ui.ctx().data_mut(|d| d.insert_temp(menu_id, menu_open));
                        }
                        if menu_open {
                            let mut close_doc_menu = false;
                            let pop = egui::Area::new(menu_id.with("area"))
                                .order(egui::Order::Foreground)
                                .fixed_pos(chevron.rect.left_bottom() + Vec2::new(-18.0, 6.0))
                                .constrain_to(ui.ctx().content_rect().shrink(8.0))
                                .show(ui.ctx(), |ui| {
                                    super::surfaces::frame(
                                        ui,
                                        16,
                                        super::surfaces::Elevation::Popover,
                                        Margin::same(12),
                                        |ui| {
                                            ui.set_min_width(264.0);
                                            let meta = app
                                                .library
                                                .notebooks
                                                .iter()
                                                .find(|n| n.id == doc_id)
                                                .cloned();
                                            let folder_name = meta
                                                .as_ref()
                                                .and_then(|m| m.folder_id)
                                                .and_then(|fid| {
                                                    app.library
                                                        .folders
                                                        .iter()
                                                        .find(|f| f.id == fid)
                                                        .map(|f| f.name.clone())
                                                })
                                                .unwrap_or_else(|| {
                                                    crate::i18n::say("Documents").to_owned()
                                                });
                                            let pages = app
                                                .open_docs
                                                .get(idx)
                                                .map(|d| d.notebook.pages.len())
                                                .unwrap_or(0);
                                            let kind =
                                                app.open_docs.get(idx).map(|d| d.notebook.kind);
                                            super::widgets::menu_title(ui, &title_for_menu);
                                            super::widgets::group(ui, "", "", |ui| {
                                                super::widgets::row(
                                                    ui,
                                                    true,
                                                    crate::i18n::say("Location"),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(&folder_name)
                                                                .size(12.5)
                                                                .color(text_muted()),
                                                        );
                                                    },
                                                );
                                                super::widgets::row(
                                                    ui,
                                                    false,
                                                    crate::i18n::say("Last Edit"),
                                                    |ui| {
                                                        if let Some(m) = &meta {
                                                            ui.label(
                                                            RichText::new(
                                                                super::library_view::friendly_date(
                                                                    m.modified_at,
                                                                ),
                                                            )
                                                            .size(12.5)
                                                            .color(text_muted()),
                                                        );
                                                        }
                                                    },
                                                );
                                                super::widgets::row(
                                                    ui,
                                                    false,
                                                    crate::i18n::say("Pages"),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(pages.to_string())
                                                                .size(12.5)
                                                                .color(text_muted()),
                                                        );
                                                    },
                                                );
                                                super::widgets::row(
                                                    ui,
                                                    false,
                                                    crate::i18n::say("Scrolling"),
                                                    |ui| {
                                                        if let Some(doc) =
                                                            app.open_docs.get_mut(idx)
                                                        {
                                                            let mut h =
                                                                doc.notebook.scroll_direction
                                                                    == ScrollDirection::Horizontal;
                                                            if super::widgets::segmented(
                                                                ui,
                                                                &mut h,
                                                                &[
                                                                    (
                                                                        false,
                                                                        crate::i18n::say(
                                                                            "Continuous",
                                                                        ),
                                                                    ),
                                                                    (
                                                                        true,
                                                                        crate::i18n::say("By page"),
                                                                    ),
                                                                ],
                                                            ) {
                                                                let way = if h {
                                                                    ScrollDirection::Horizontal
                                                                } else {
                                                                    ScrollDirection::Vertical
                                                                };
                                                                doc.set_layout(
                                                                    doc.notebook.layout_mode,
                                                                    way,
                                                                );
                                                            }
                                                        }
                                                    },
                                                );
                                            });
                                            ui.add_space(6.0);
                                            if super::widgets::cmd_row(
                                                ui,
                                                super::icons::IconKind::TextBox,
                                                "Rename",
                                                false,
                                            )
                                            .clicked()
                                            {
                                                app.library_ui.rename_target =
                                                    Some((doc_id, false, title_for_menu.clone()));
                                                close_doc_menu = true;
                                            }
                                            if kind.is_some_and(|k| {
                                    k != crate::model::document::DocumentKind::TextDocument
                                }) {
                                    let to_board = kind
                                        == Some(crate::model::document::DocumentKind::Notebook);
                                    let lbl = if to_board {
                                        crate::i18n::say("Convert to Whiteboard")
                                    } else {
                                        crate::i18n::say("Convert to Notebook")
                                    };
                                    if super::widgets::cmd_row(
                                        ui,
                                        super::icons::IconKind::Swap,
                                        lbl,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        let target = if to_board {
                                            crate::model::document::DocumentKind::Whiteboard
                                        } else {
                                            crate::model::document::DocumentKind::Notebook
                                        };
                                        if let Some(doc) = app.open_docs.get_mut(idx) {
                                            doc.notebook.kind = target;
                                            doc.dirty = true;
                                        }
                                        if let Some(m) = app
                                            .library
                                            .notebooks
                                            .iter_mut()
                                            .find(|n| n.id == doc_id)
                                        {
                                            m.kind = target;
                                        }
                                        app.persist_library();
                                    }
                                }
                                            if super::widgets::cmd_row(
                                                ui,
                                                super::icons::IconKind::Folder,
                                                "Move to a Different Folder",
                                                false,
                                            )
                                            .clicked()
                                                && let Some(m) = &meta
                                            {
                                                app.library_ui.move_target =
                                                    Some((m.id, m.folder_id));
                                                close_doc_menu = true;
                                            }
                                            let pinned = app.library.pinned_tabs.contains(&doc_id);
                                            if super::widgets::cmd_row(
                                                ui,
                                                super::icons::IconKind::Bookmark,
                                                if pinned {
                                                    crate::i18n::say("Unpin tab")
                                                } else {
                                                    crate::i18n::say("Pin tab")
                                                },
                                                false,
                                            )
                                            .clicked()
                                            {
                                                app.pin_tab(idx);
                                                close_doc_menu = true;
                                            }
                                            if !app.closed_tabs.is_empty()
                                                && super::widgets::cmd_row(
                                                    ui,
                                                    super::icons::IconKind::Undo,
                                                    "Reopen closed tab",
                                                    false,
                                                )
                                                .clicked()
                                            {
                                                app.reopen_tab();
                                                close_doc_menu = true;
                                            }
                                            if super::widgets::cmd_row(
                                                ui,
                                                super::icons::IconKind::Export,
                                                "Save now",
                                                false,
                                            )
                                            .clicked()
                                            {
                                                app.save_open_doc(idx);
                                                app.notify("Saved .notesysnote archive");
                                                close_doc_menu = true;
                                            }
                                            if super::widgets::cmd_row(
                                                ui,
                                                super::icons::IconKind::Present,
                                                "Pop Out to Second Window",
                                                false,
                                            )
                                            .clicked()
                                            {
                                                app.split_ui.popout_tab = Some(idx);
                                                app.split_ui.popout_page = app
                                                    .open_docs
                                                    .get(idx)
                                                    .map_or(0, |d| d.active_page);
                                                app.split_ui.popout_zoom = 1.0;
                                                close_doc_menu = true;
                                            }
                                            if super::widgets::cmd_row(
                                                ui,
                                                super::icons::IconKind::SplitView,
                                                "Open in New Window",
                                                false,
                                            )
                                            .clicked()
                                            {
                                                app.save_open_doc(idx);
                                                if let Ok(exe) = std::env::current_exe() {
                                                    let _ = std::process::Command::new(exe)
                                                        .arg("--new-window")
                                                        .arg(doc_id.to_string())
                                                        .spawn();
                                                }
                                                close_doc_menu = true;
                                            }
                                        },
                                    );
                                });
                            if close_doc_menu
                                || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
                                || (pop.response.clicked_elsewhere() && !open_doc_menu)
                            {
                                ui.ctx().data_mut(|d| d.insert_temp(menu_id, false));
                            }
                        }
                    }
                }

                // Video 05/05: Smooth edge fade mask + growing `<` / `>` overflow scroll buttons
                if left_btn_t > 0.02 {
                    let fade_r = Rect::from_min_size(
                        Pos2::new(strip_rect.left() + 24.0, strip_rect.top()),
                        Vec2::new(18.0, strip_rect.height()),
                    );
                    super::folder_tabs::paint_edge_fade(tabs_ui.painter(), fade_r, strip_bg, true);
                    let l_rect = Rect::from_min_size(
                        Pos2::new(strip_rect.left() + 2.0, strip_rect.top() + 12.0),
                        Vec2::new(24.0, 24.0),
                    );
                    if super::folder_tabs::overflow_scroll_button(
                        ui,
                        strip_id.with("scroll_l"),
                        l_rect,
                        left_btn_t,
                        true,
                        spec,
                        strip_bg,
                        btn_fg,
                    ) {
                        scroll_delta_req -= tab_w * 1.5;
                    }
                }
                if right_btn_t > 0.02 {
                    let fade_r = Rect::from_min_size(
                        Pos2::new(strip_rect.right() - 44.0, strip_rect.top()),
                        Vec2::new(18.0, strip_rect.height()),
                    );
                    super::folder_tabs::paint_edge_fade(tabs_ui.painter(), fade_r, strip_bg, false);
                    let r_rect = Rect::from_min_size(
                        Pos2::new(strip_rect.right() - 26.0, strip_rect.top() + 12.0),
                        Vec2::new(24.0, 24.0),
                    );
                    if super::folder_tabs::overflow_scroll_button(
                        ui,
                        strip_id.with("scroll_r"),
                        r_rect,
                        right_btn_t,
                        false,
                        spec,
                        strip_bg,
                        btn_fg,
                    ) {
                        scroll_delta_req += tab_w * 1.5;
                    }
                }
                if let Some(next_idx) = switch_idx {
                    let target_x = indent + next_idx as f32 * (tab_w + tab_gap);
                    if target_x < scroll_x + 24.0 {
                        scroll_delta_req = (target_x - 24.0).max(0.0) - scroll_target;
                    } else if target_x + tab_w > scroll_x + tabs_width - 28.0 {
                        scroll_delta_req =
                            (target_x + tab_w - tabs_width + 28.0).min(max_scroll) - scroll_target;
                    }
                }
                if scroll_delta_req.abs() > 0.01 {
                    let (nx, _, _) = super::folder_tabs::smooth_tab_scroll(
                        ui.ctx(),
                        strip_id,
                        total_tabs_w,
                        tabs_width,
                        scroll_delta_req,
                    );
                    scroll_x = nx;
                    let _ = scroll_x;
                }

                // Right-side controls: Save Status pill, Command Morph, Offline status, Theme Morph, Split View & + New Quick Tab
                let light_tabs = super::theme::tab_bar_is_light();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if light_tabs {
                        super::chrome::window_controls(ui);
                    } else {
                        super::chrome::window_controls_on_dark(ui);
                    }
                    ui.add_space(8.0);
                    floating::capsule(ui, floating::TOP_CAPSULE, f32::from(floating::PAD), |ui| {
                        if let Some((status, dirty)) =
                            app.active_doc().map(|d| (d.save_status.clone(), d.dirty))
                        {
                            use super::state::SaveStatus;
                            use notesys_design_system::nsm::ControlStatus;
                            if let SaveStatus::Failed { ref error, .. } = status {
                                if super::nsm::button(
                                    ui,
                                    "top_save_retry",
                                    None,
                                    crate::i18n::say("Save failed · Retry"),
                                    super::nsm::ButtonVariant::Danger,
                                    24.0,
                                )
                                .tip(error)
                                .clicked()
                                {
                                    app.save_open_doc_async(app.active_tab);
                                }
                            } else if matches!(status, SaveStatus::Saving { .. }) {
                                super::nsm::status_badge(
                                    ui,
                                    ControlStatus::Loading,
                                    crate::i18n::say("Saving…"),
                                );
                            } else if dirty {
                                super::nsm::status_badge(
                                    ui,
                                    ControlStatus::Idle,
                                    crate::i18n::say("Unsaved"),
                                );
                            } else {
                                super::nsm::status_badge(
                                    ui,
                                    ControlStatus::Success,
                                    crate::i18n::say("Saved"),
                                );
                            }
                        }
                        if tab_bar_icon_button(
                            ui,
                            IconKind::Book,
                            app.school.reference,
                            crate::i18n::say("The periodic table and the formula booklet"),
                            28.0,
                        )
                        .clicked()
                        {
                            app.school.reference = !app.school.reference;
                        }
                        if tab_bar_icon_button(
                            ui,
                            IconKind::Plus,
                            false,
                            crate::i18n::say("New Quick Notebook Tab"),
                            28.0,
                        )
                        .clicked()
                        {
                            app.create_quick_scratchpad();
                        }
                        // Morphicons Sun <-> Moon Dark Mode quick-toggle
                        {
                            let dark_now = super::theme::is_dark();
                            if super::magic_ui::animated_theme_toggler(
                                ui,
                                egui::Id::unique("tab_bar_theme_morph"),
                                dark_now,
                                false,
                            ) {
                                app.notify(if dark_now {
                                    crate::i18n::say("Light mode enabled")
                                } else {
                                    crate::i18n::say("Dark mode enabled")
                                });
                            }
                        }
                        // Whether changes go to the cloud
                        {
                            let connected = app.cloud.any_connected();
                            let online = connected && !app.cloud.config.paused;
                            let tip = match (connected, online) {
                                (false, _) => crate::i18n::say(
                                    "Notes are saved on this computer. Click to add a cloud",
                                ),
                                (true, true) => crate::i18n::say(
                                    "Changes go to your cloud. Click to work offline",
                                ),
                                (true, false) => crate::i18n::say(
                                    "Working offline. Click to go online and send your changes",
                                ),
                            };
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                            let resp = resp
                                .tip(tip)
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let icon = if online { "cloud" } else { "cloud-off" };
                            let ink = if online {
                                tab_bar_icon_fg()
                            } else {
                                text_muted()
                            };
                            super::live_icons::paint(
                                ui,
                                egui::Id::unique("tab_bar_cloud_morph"),
                                r.shrink(4.0),
                                icon,
                                ink,
                            );
                            if resp.clicked() {
                                super::cloud_page::toggle_offline(app);
                            }
                        }
                        // Command Morph (Ctrl+K) quick trigger
                        if tab_bar_icon_button(
                            ui,
                            IconKind::Search,
                            false,
                            crate::i18n::say("Command Morph (Ctrl+K)"),
                            28.0,
                        )
                        .clicked()
                        {
                            super::command_palette::toggle(ui.ctx());
                        }

                        if !app.open_docs.is_empty()
                            && tab_bar_icon_button(
                                ui,
                                IconKind::Present,
                                app.split_ui.popout_tab.is_some(),
                                crate::i18n::say("Pop Out Active Notebook to Second Window"),
                                28.0,
                            )
                            .clicked()
                        {
                            if app.split_ui.popout_tab == Some(app.active_tab) {
                                app.split_ui.popout_tab = None;
                            } else {
                                app.split_ui.popout_tab = Some(app.active_tab);
                                app.split_ui.popout_page = app
                                    .open_docs
                                    .get(app.active_tab)
                                    .map_or(0, |d| d.active_page);
                                app.split_ui.popout_zoom = 1.0;
                            }
                        }

                        if !app.open_docs.is_empty() {
                            let can_split = app.open_docs.len() >= 2;
                            let tip = if can_split {
                                crate::i18n::say("Toggle Split Screen (Side-by-Side / Stacked)")
                            } else {
                                crate::i18n::say("Open another document to use Split View")
                            };
                            let split_resp = ui
                                .add_enabled_ui(can_split, |ui| {
                                    tab_bar_icon_button(
                                        ui,
                                        IconKind::SplitView,
                                        app.split_ui.split_view && can_split,
                                        tip,
                                        28.0,
                                    )
                                })
                                .inner;
                            if can_split && split_resp.clicked() {
                                app.split_ui.split_view = !app.split_ui.split_view;
                                app.split_ui.split_focus_secondary = false;
                                if app.split_ui.split_view {
                                    let other = (0..app.open_docs.len())
                                        .find(|&i| i != app.active_tab)
                                        .unwrap_or(app.active_tab);
                                    app.split_ui.split_tab = Some(other);
                                }
                            }
                            if !can_split {
                                app.split_ui.split_view = false;
                            }
                        }
                    });
                });
            });

            if let Some(i) = switch_idx {
                app.active_tab = i;
            }
            if let Some(i) = close_idx {
                app.close_tab_softly(i);
            }
        },
    );
}

/// Row 2: Signature Deep-Blue Primary Contextual Toolbar (Screenshots 5, 6, 7).
pub fn show_primary_toolbar(ui: &mut egui::Ui, app: &mut NoteSysApp) {
    let ctx = ui.ctx().clone();
    let ctx = &ctx;
    if app.split_ui.presentation_mode || app.open_docs.is_empty() {
        return;
    }
    if app
        .active_doc()
        .is_some_and(|d| d.notebook.kind == crate::model::document::DocumentKind::TextDocument)
    {
        return;
    }

    let glass = floating::on();
    let screen = ctx.content_rect();
    let look = (toolbar_bg(), Stroke::new(1.0_f32, border_subtle()));
    let bar = floating::top_bar(
        ui,
        "primary_toolbar",
        TOOLBAR_H,
        look,
        Margin {
            left: 12,
            right: 12,
            top: if glass { 0 } else { 4 },
            bottom: if glass { 8 } else { 4 },
        },
        |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // LEFT CLUSTER: Sidebar, Search, Math/AI Assist, Read-Only Mode
                floating::capsule(ui, floating::BAR, f32::from(floating::PAD), |ui| {
                    if toolbar_icon_button(
                        ui,
                        IconKind::Sidebar,
                        app.split_ui.sidebar_open,
                        crate::i18n::say("Toggle Sidebar (Thumbnails / Bookmarks / Outline)"),
                        floating::BUTTON,
                    )
                    .clicked()
                    {
                        app.split_ui.sidebar_open = !app.split_ui.sidebar_open;
                    }

                    let search_open = app.active_doc().map(|d| d.doc_search_open).unwrap_or(false);
                    if toolbar_icon_button(
                        ui,
                        IconKind::Search,
                        search_open,
                        crate::i18n::say("Search in Document (Ctrl+F)"),
                        floating::BUTTON,
                    )
                    .clicked()
                        && let Some(doc) = app.active_doc_mut()
                    {
                        doc.doc_search_open = !doc.doc_search_open;
                        ui.data_mut(|d| {
                            d.insert_temp(egui::Id::unique("focus_doc_search"), doc.doc_search_open)
                        });
                    }

                    // Third button: the page outline (the GPUI toolbar's "pages view").
                    if toolbar_icon_button(
                        ui,
                        IconKind::SplitView,
                        app.split_ui.sidebar_open
                            && app.split_ui.sidebar_tab == super::state::SidebarTab::Outline,
                        crate::i18n::say("Outline"),
                        floating::BUTTON,
                    )
                    .clicked()
                    {
                        app.split_ui.sidebar_open = true;
                        app.split_ui.sidebar_tab = super::state::SidebarTab::Outline;
                    }

                    if toolbar_icon_button(
                        ui,
                        IconKind::Translate,
                        app.translate_ui.open,
                        crate::i18n::say("Translate (Ctrl+Shift+T)"),
                        floating::BUTTON,
                    )
                    .clicked()
                    {
                        app.open_translate(None);
                    }
                });
                let undo_on_top = undo_on_top(ctx);
                if undo_on_top && !app.tools.undo_redo_right {
                    ui.add_space(12.0);
                    floating::capsule(ui, floating::BAR, f32::from(floating::PAD), |ui| {
                        undo_buttons(ui, app)
                    });
                }

                let is_text_doc = app.active_doc().is_some_and(|d| {
                    d.notebook.kind == crate::model::document::DocumentKind::TextDocument
                });

                // In Text Document mode, remove the redundant Pen/Highlighter/Shapes/Picture ink strip.
                if !is_text_doc && !glass {
                    ui.separator();
                }

                // CENTER CLUSTER: Primary Tools (Markup & Whiteboard only)
                let select_tool = |app: &mut NoteSysApp, tool: ActiveTool| {
                    app.tools.lasso_return = None;
                    if matches!(tool, ActiveTool::Pen | ActiveTool::Highlighter) {
                        app.tools.previous_pen_tool = tool;
                    }
                    app.tools.active_tool = tool;
                };

                if !is_text_doc {
                    let visible = normalize_toolbar_order(&app.tools.toolbar_order)
                        .iter()
                        .filter(|i| !app.tools.toolbar_hidden.contains(i))
                        .count() as f32;
                    let width = visible * floating::BUTTON + (visible - 1.0) * 4.0;
                    let target = screen.center().x - width * 0.5;
                    let gap = (target - ui.cursor().left()).max(8.0);
                    ui.add_space(gap);
                } else if let Some(doc) = app.active_doc() {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(&doc.notebook.title)
                            .size(13.0)
                            .strong()
                            .color(text_primary()),
                    );
                    ui.label(
                        RichText::new(crate::i18n::say("· Text Document"))
                            .size(11.5)
                            .color(text_muted()),
                    );
                }
                let toolbar_items_owned = if is_text_doc {
                    Vec::new()
                } else {
                    normalize_toolbar_order(&app.tools.toolbar_order)
                };
                let dock_bg = ui.painter().add(egui::Shape::Noop);
                let dock_highlight = ui.painter().add(egui::Shape::Noop);
                let mut dock_rect = egui::Rect::NOTHING;
                let mut hovered = None;
                let mut active_tool_rect: Option<egui::Rect> = None;
                let mut dock_button = |ui: &mut egui::Ui,
                                       icon,
                                       active,
                                       tooltip,
                                       size,
                                       label: &str,
                                       shortcut: &str| {
                    let response = super::icons::dock_icon_button(ui, icon, active, tooltip, size);
                    dock_rect = dock_rect.union(response.rect);
                    if active {
                        active_tool_rect = Some(response.rect);
                    }
                    if shortcut.is_empty() {
                        super::kit_widgets::track_tooltip(&response, label);
                    } else {
                        super::kit_widgets::track_tooltip(
                            &response,
                            &format!("{label}  {shortcut}"),
                        );
                    }
                    if response.hovered() && !super::motion::touch(ui.ctx()) {
                        hovered = Some(super::motion_components::DockHover {
                            rect: response.rect,
                        });
                    }
                    response
                };
                for item in toolbar_items_owned {
                    if app.tools.toolbar_hidden.contains(&item) {
                        continue;
                    }
                    match item {
                        0 => {
                            if dock_button(
                                ui,
                                IconKind::Pen,
                                app.tools.active_tool == ActiveTool::Pen,
                                crate::i18n::say("Pen (Fountain / Ballpoint / Brush / Pencil) [P]"),
                                floating::BUTTON,
                                crate::i18n::say("Pen"),
                                "P",
                            )
                            .clicked()
                            {
                                if app.tools.active_tool == ActiveTool::Pen {
                                    app.tools.show_pen_popover = !app.tools.show_pen_popover;
                                } else {
                                    select_tool(app, ActiveTool::Pen);
                                    app.tools.show_pen_popover = false;
                                }
                            }
                        }
                        1 => {
                            if dock_button(
                                ui,
                                IconKind::Eraser,
                                app.tools.active_tool == ActiveTool::Eraser,
                                crate::i18n::say("Vector Eraser (Precision / Whole-Stroke / Highlighter-Only) [E]"),
                                floating::BUTTON,
                                crate::i18n::say("Eraser"),
                                "E",
                            )
                            .clicked()
                            {
                                select_tool(app, ActiveTool::Eraser);
                            }
                        }
                        2 => {
                            if dock_button(
                                ui,
                                IconKind::Highlighter,
                                app.tools.active_tool == ActiveTool::Highlighter,
                                crate::i18n::say("Highlighter (Underlay Layer + Straight Line) [H]"),
                                floating::BUTTON,
                                crate::i18n::say("Highlighter"),
                                "H",
                            )
                            .clicked()
                            {
                                select_tool(app, ActiveTool::Highlighter);
                            }
                        }
                        3 => {
                            if dock_button(
                                ui,
                                IconKind::Shapes,
                                app.tools.active_tool == ActiveTool::Shapes,
                                crate::i18n::say("Geometric Shapes [S]"),
                                floating::BUTTON,
                                crate::i18n::say("Shapes"),
                                "S",
                            )
                            .clicked()
                            {
                                select_tool(app, ActiveTool::Shapes);
                            }
                        }
                        4 => {
                            if dock_button(
                                ui,
                                IconKind::Lasso,
                                matches!(
                                    app.tools.active_tool,
                                    ActiveTool::Lasso | ActiveTool::Snapshot
                                ),
                                crate::i18n::say("Select with a box or freehand [L], snip text [X]"),
                                floating::BUTTON,
                                crate::i18n::say("Lasso"),
                                "L",
                            )
                            .clicked()
                            {
                                if app.tools.active_tool == ActiveTool::Lasso {
                                    app.tools.show_pen_popover = !app.tools.show_pen_popover;
                                } else {
                                    select_tool(app, ActiveTool::Lasso);
                                }
                            }
                        }
                        5 => {
                            if dock_button(
                                ui,
                                IconKind::Elements,
                                app.tools.active_tool == ActiveTool::Elements
                                    || app.split_ui.right_drawer == RightDrawer::ElementsLibrary,
                                crate::i18n::say("Elements (Reusable Stickers & Stamps)"),
                                floating::BUTTON,
                                crate::i18n::say("Elements"),
                                "",
                            )
                            .clicked()
                            {
                                select_tool(app, ActiveTool::Elements);
                                app.split_ui.right_drawer =
                                    if app.split_ui.right_drawer == RightDrawer::ElementsLibrary {
                                        RightDrawer::None
                                    } else {
                                        RightDrawer::ElementsLibrary
                                    };
                            }
                        }
                        6 => {
                            if dock_button(
                                ui,
                                IconKind::Image,
                                app.tools.active_tool == ActiveTool::Image,
                                crate::i18n::say("Insert Image"),
                                floating::BUTTON,
                                crate::i18n::say("Image"),
                                "",
                            )
                            .clicked()
                            {
                                app.insert_image_into_active_page();
                            }
                        }
                        7 => {
                            if dock_button(
                                ui,
                                IconKind::TextBox,
                                app.tools.active_tool == ActiveTool::TextBox,
                                crate::i18n::say("Rich Text Box [T]"),
                                floating::BUTTON,
                                crate::i18n::say("Text box"),
                                "T",
                            )
                            .clicked()
                            {
                                select_tool(app, ActiveTool::TextBox);
                            }
                        }
                        8 => {
                            if dock_button(
                                ui,
                                IconKind::StickyNote,
                                app.tools.active_tool == ActiveTool::StickyNote,
                                crate::i18n::say("Sticky Note & Comments"),
                                floating::BUTTON,
                                crate::i18n::say("Comments"),
                                "",
                            )
                            .clicked()
                            {
                                select_tool(app, ActiveTool::StickyNote);
                            }
                        }
                        9 => {
                            if dock_button(
                                ui,
                                IconKind::Tape,
                                app.tools.active_tool == ActiveTool::Tape,
                                crate::i18n::say("Study Occlusion Tape (Tap to Reveal)"),
                                floating::BUTTON,
                                crate::i18n::say("Study tape"),
                                "",
                            )
                            .clicked()
                            {
                                select_tool(app, ActiveTool::Tape);
                            }
                        }
                        10 => {
                            if dock_button(
                                ui,
                                IconKind::Laser,
                                app.tools.active_tool == ActiveTool::LaserPointer,
                                crate::i18n::say("Laser Pointer (Dot / 1.5s Fading Ribbon)"),
                                floating::BUTTON,
                                "Laser",
                                "",
                            )
                            .clicked()
                            {
                                select_tool(app, ActiveTool::LaserPointer);
                            }
                        }
                        11 => {
                            let is_rec = app.audio.is_recording();
                            let acc_id = egui::Id::unique("accessories_menu_open");
                            let mic = dock_button(
                                ui,
                                IconKind::Accessories,
                                is_rec || app.ruler.visible || app.zoom_window.open,
                                if is_rec {
                                    crate::i18n::say("Stop recording")
                                } else {
                                    crate::i18n::say("Accessories: audio, ruler, zoom window")
                                },
                                floating::BUTTON,
                                crate::i18n::say("Accessories"),
                                "",
                            );
                            if mic.clicked() {
                                if is_rec {
                                    toggle_audio_recording(app);
                                } else {
                                    let open: bool =
                                        ui.data(|d| d.get_temp(acc_id)).unwrap_or(false);
                                    ui.data_mut(|d| d.insert_temp(acc_id, !open));
                                    ui.data_mut(|d| {
                                        d.insert_temp(
                                            egui::Id::unique("accessories_anchor"),
                                            mic.rect,
                                        )
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }

                if dock_rect.is_positive() {
                    super::motion_components::paint_morph_dock(
                        ui,
                        dock_rect.expand(f32::from(floating::PAD)),
                        dock_bg,
                        dock_highlight,
                        hovered,
                    );
                    if let Some(ar) = active_tool_rect.filter(|_| !glass) {
                        let pid = egui::Id::unique("toolbar_active_tool_slide");
                        let mut spring = ui
                            .ctx()
                            .data(|d| d.get_temp::<super::kit_widgets::Spring1D>(pid))
                            .unwrap_or_else(|| {
                                super::kit_widgets::Spring1D::new(ar.center().x, 360.0, 28.0)
                            });
                        let dt = ui.ctx().input(|i| i.stable_dt);
                        if super::motion::reduced(ui.ctx()) {
                            spring.value = ar.center().x;
                        } else if spring.step(ar.center().x, dt) {
                            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
                        }
                        ui.ctx().data_mut(|d| d.insert_temp(pid, spring));
                        let pill = egui::Rect::from_center_size(
                            egui::pos2(spring.value, ar.bottom() - 2.0),
                            egui::vec2(18.0, 2.5),
                        );
                        ui.painter()
                            .rect_filled(pill, CornerRadius::same(2), accent_color());
                    }
                }

                // RIGHT CLUSTER: Add Page, Share/Export, Presentation Mode, More Page Options
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    floating::capsule(ui, floating::BAR, f32::from(floating::PAD), |ui| {
                        if toolbar_icon_button(
                            ui,
                            IconKind::MoreDots,
                            app.split_ui.right_drawer == RightDrawer::PageOptions,
                            crate::i18n::say("Page Options (Bookmark, Rotate, Duplicate, Template, Clear)"),
                            floating::BUTTON,
                        )
                        .clicked()
                        {
                            app.split_ui.right_drawer =
                                if app.split_ui.right_drawer == RightDrawer::PageOptions {
                                    RightDrawer::None
                                } else {
                                    RightDrawer::PageOptions
                                };
                        }

                        if toolbar_icon_button(
                            ui,
                            IconKind::Export,
                            app.split_ui.right_drawer == RightDrawer::ShareExport,
                            crate::i18n::say("Share & Export (Vector PDF / .notes Archive)"),
                            floating::BUTTON,
                        )
                        .clicked()
                        {
                            app.split_ui.right_drawer =
                                if app.split_ui.right_drawer == RightDrawer::ShareExport {
                                    RightDrawer::None
                                } else {
                                    RightDrawer::ShareExport
                                };
                        }

                        if toolbar_icon_button(
                            ui,
                            IconKind::AddPage,
                            app.overlays_ui.add_page_open,
                            crate::i18n::say("Add Page (Before / After / Last Page)"),
                            floating::BUTTON,
                        )
                        .clicked()
                        {
                            app.overlays_ui.add_page_open = !app.overlays_ui.add_page_open;
                            if app.overlays_ui.add_page_open {
                                app.split_ui.right_drawer = RightDrawer::None;
                            }
                        }

                        // Docked Knowledge drawer (Blocks, Live Backlinks/Graph, Databases)
                        if toolbar_icon_button(
                            ui,
                            IconKind::Page,
                            app.split_ui.right_drawer == RightDrawer::Knowledge,
                            crate::i18n::say("Knowledge (Blocks, Links & Graph, Databases)"),
                            floating::BUTTON,
                        )
                        .clicked()
                        {
                            app.split_ui.right_drawer =
                                if app.split_ui.right_drawer == RightDrawer::Knowledge {
                                    RightDrawer::None
                                } else {
                                    RightDrawer::Knowledge
                                };
                        }

                        // Record audio, as in the GPUI toolbar's right cluster.
                        let recording = app.audio.is_recording();
                        if toolbar_icon_button(
                            ui,
                            IconKind::Mic,
                            recording,
                            if recording {
                                crate::i18n::say("Stop recording")
                            } else {
                                crate::i18n::say("Record audio")
                            },
                            floating::BUTTON,
                        )
                        .clicked()
                        {
                            toggle_audio_recording(app);
                        }

                        // Focus Flight (Pomo Flight) compact card & live map launcher.
                        let flight_on =
                            app.study.flight.is_panel_open() || app.study.flight.is_active();
                        let flight_button = toolbar_icon_button(
                            ui,
                            IconKind::Airplane,
                            flight_on,
                            crate::i18n::say("Focus Flight"),
                            floating::BUTTON,
                        );
                        app.study.flight.toolbar_anchor(flight_button.rect);
                        if let Some(seconds) = app.study.flight.countdown_seconds() {
                            let pill = egui::Rect::from_center_size(
                                flight_button.rect.center_bottom() - egui::vec2(0.0, 4.0),
                                egui::vec2(47.0, 14.0),
                            );
                            ui.painter().rect_filled(pill, 7, bg_popover());
                            let mut tbuf = [0u8; 8];
                            let tstr = format_mm_ss_inline(seconds, &mut tbuf);
                            ui.painter().text(
                                pill.center(),
                                egui::Align2::CENTER_CENTER,
                                tstr,
                                egui::FontId::monospace(10.0),
                                accent_ink(),
                            );
                        }
                        if flight_button.clicked() {
                            app.study.flight.toggle_panel();
                        }
                    });
                    if undo_on_top && app.tools.undo_redo_right {
                        ui.add_space(12.0);
                        floating::capsule(ui, floating::BAR, f32::from(floating::PAD), |ui| {
                            undo_buttons(ui, app)
                        });
                    }
                });
            });
        },
    );

    if !glass {
        bar_shadow(ctx, bar, "toolbar_shadow");
    }

    // Optional Audio-Synced Ink status / playback strip
    show_audio_bar_if_active(ui, app);

    // Optional In-Document Search strip
    show_in_doc_search_bar(ctx, app);
}

/// Height of every control row in the floating tool pill.
pub(super) const PILL_ROW_H: f32 = floating::BUTTON;

/// A plain text label in the pill, centred in the row (a bare `ui.label` sits on the row's top edge
/// when it is the first thing in it).
pub(super) fn pill_label(ui: &mut Ui, text: RichText) {
    let galley = egui::WidgetText::from(text.clone()).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Body,
    );
    let w = galley.size().x + 2.0;
    ui.add_sized(
        Vec2::new(w, PILL_ROW_H),
        egui::Label::new(text)
            .selectable(false)
            .wrap_mode(egui::TextWrapMode::Extend),
    );
}

/// Floating Black Pill Dynamic Tool Properties Bar (matching Screenshots 5, 12, 13, 15).
pub fn show_floating_tool_pill(ctx: &egui::Context, app: &mut NoteSysApp, canvas_rect: Rect) {
    if app.split_ui.presentation_mode
        || app.open_docs.is_empty()
        || app
            .active_doc()
            .is_some_and(|d| d.notebook.kind == crate::model::document::DocumentKind::TextDocument)
        || app.overlays_ui.settings_open
        || app.overlays_ui.import_sheet.is_some()
        || app.overlays_ui.export_sheet.is_some()
        || app.overlays_ui.toolbar_customize_open
        || app.overlays_ui.add_page_open
        || app.translate_ui.open
    {
        return;
    }

    // GoodNotes-style 4-edge draggable capsule docking (0=Top, 1=Bottom, 2=Left, 3=Right)
    // Persisted in egui memory so your preferred dock side sticks across sessions.
    let edge_id = egui::Id::unique("floating_tool_pill_snap_edge");
    let drag_id = edge_id.with("drag_pos");
    let spring_pos_id = edge_id.with("spring_xy");
    let mut snap_edge: u8 = ctx
        .data_mut(|d| d.get_persisted::<u8>(edge_id))
        .unwrap_or(0);
    let drag_pos: Option<Pos2> = ctx.data(|d| d.get_temp::<Pos2>(drag_id));

    let nearest_edge = |p: Pos2| -> u8 {
        let w = canvas_rect.width().max(1.0);
        let h = canvas_rect.height().max(1.0);
        let dt = ((p.y - canvas_rect.top()).max(0.0)) / h;
        let db = ((canvas_rect.bottom() - p.y).max(0.0)) / h;
        let dl = ((p.x - canvas_rect.left()).max(0.0)) / w;
        let dr = ((canvas_rect.right() - p.x).max(0.0)) / w;
        let mut best = (dt, 0u8);
        for cand in [(db, 1u8), (dl, 2u8), (dr, 3u8)] {
            if cand.0 < best.0 {
                best = cand;
            }
        }
        best.1
    };

    let preview_edge = drag_pos.map(nearest_edge).unwrap_or(snap_edge);
    let is_vertical = matches!(preview_edge, 2 | 3);

    // Subtle translucent GoodNotes-style edge dock guide while dragging
    if drag_pos.is_some() {
        let guide = match preview_edge {
            1 => Rect::from_center_size(
                Pos2::new(canvas_rect.center().x, canvas_rect.bottom() - 28.0),
                Vec2::new(260.0, 36.0),
            ),
            2 => Rect::from_center_size(
                Pos2::new(canvas_rect.left() + 30.0, canvas_rect.center().y),
                Vec2::new(40.0, 260.0),
            ),
            3 => Rect::from_center_size(
                Pos2::new(canvas_rect.right() - 30.0, canvas_rect.center().y),
                Vec2::new(40.0, 260.0),
            ),
            _ => Rect::from_center_size(
                Pos2::new(canvas_rect.center().x, canvas_rect.top() + 28.0),
                Vec2::new(260.0, 36.0),
            ),
        };
        let gp = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            edge_id.with("guide"),
        ));
        gp.rect(
            guide,
            CornerRadius::same(20),
            accent_color().gamma_multiply(0.14),
            Stroke::new(1.5_f32, accent_color().gamma_multiply(0.65)),
            egui::StrokeKind::Inside,
        );
    }

    let (pivot, target_pos, max_pill_width) = if let Some(dp) = drag_pos {
        (
            egui::Align2::CENTER_CENTER,
            Pos2::new(
                dp.x.clamp(canvas_rect.left() + 24.0, canvas_rect.right() - 24.0),
                dp.y.clamp(canvas_rect.top() + 24.0, canvas_rect.bottom() - 24.0),
            ),
            (canvas_rect.width() - 48.0).max(180.0),
        )
    } else {
        match snap_edge {
            1 => (
                egui::Align2::CENTER_BOTTOM,
                Pos2::new(canvas_rect.center().x, canvas_rect.bottom() - 12.0),
                (canvas_rect.width() - 220.0).max(180.0),
            ),
            2 => (
                egui::Align2::LEFT_CENTER,
                Pos2::new(canvas_rect.left() + 12.0, canvas_rect.center().y),
                48.0,
            ),
            3 => (
                egui::Align2::RIGHT_CENTER,
                Pos2::new(canvas_rect.right() - 12.0, canvas_rect.center().y),
                48.0,
            ),
            _ => (
                egui::Align2::CENTER_TOP,
                Pos2::new(
                    canvas_rect.center().x,
                    canvas_rect.top() + floating::below_bars(),
                ),
                (canvas_rect.width() - 24.0).max(160.0),
            ),
        }
    };

    // In line with the tools above it, as far as the page panel and Undo leave it room.
    let area_id = egui::Id::unique("floating_tool_properties_pill");
    let mut target_pos = target_pos;
    if drag_pos.is_none()
        && snap_edge < 2
        && let Some(size) = ctx.memory(|m| m.area_rect(area_id)).map(|r| r.size())
    {
        let undo = if undo_on_top(ctx) { 0.0 } else { UNDO_W + 8.0 };
        let (mut left, mut right) = (canvas_rect.left() + 8.0, canvas_rect.right() - 8.0);
        if snap_edge == 0 {
            if app.tools.undo_redo_right {
                right -= undo
            } else {
                left += undo
            }
        }
        let half = size.x * 0.5;
        if right - left > size.x {
            target_pos.x = ctx
                .content_rect()
                .center()
                .x
                .clamp(left + half, right - half)
                .round();
        }
    }
    let anchor_pos = if drag_pos.is_some() || super::motion::reduced(ctx) {
        if drag_pos.is_some() {
            ctx.data_mut(|d| {
                d.insert_temp(
                    spring_pos_id,
                    (
                        super::kit_widgets::Spring1D::new(target_pos.x, 380.0, 28.0),
                        super::kit_widgets::Spring1D::new(target_pos.y, 380.0, 28.0),
                        preview_edge,
                    ),
                );
            });
        }
        target_pos
    } else {
        let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.033);
        let (mut sx, mut sy, prev_edge) = ctx
            .data(|d| {
                d.get_temp::<(
                    super::kit_widgets::Spring1D,
                    super::kit_widgets::Spring1D,
                    u8,
                )>(spring_pos_id)
            })
            .unwrap_or_else(|| {
                (
                    super::kit_widgets::Spring1D::new(target_pos.x, 380.0, 28.0),
                    super::kit_widgets::Spring1D::new(target_pos.y, 380.0, 28.0),
                    snap_edge,
                )
            });
        if prev_edge == snap_edge
            && (sx.value - target_pos.x).abs() < 2.0
            && (sy.value - target_pos.y).abs() < 2.0
            && sx.velocity.abs() < 1.0
            && sy.velocity.abs() < 1.0
        {
            sx.value = target_pos.x;
            sy.value = target_pos.y;
            sx.velocity = 0.0;
            sy.velocity = 0.0;
        } else {
            let moving = sx.step(target_pos.x, dt) | sy.step(target_pos.y, dt);
            if moving {
                crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
            }
        }
        ctx.data_mut(|d| d.insert_temp(spring_pos_id, (sx, sy, snap_edge)));
        Pos2::new(sx.value, sy.value)
    };

    let mut grip_dragged = false;
    let mut grip_stopped = false;
    let mut grip_clicked = false;

    let pill_area = egui::Area::new(area_id)
        .pivot(pivot)
        .fixed_pos(anchor_pos)
        // Below Foreground so side panels and menus cover it.
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            let (radius, pad) = if is_vertical {
                (24u8, Margin::symmetric(4, 8))
            } else {
                (20u8, Margin::same(floating::PAD))
            };
            super::surfaces::frame(ui, radius, super::surfaces::Elevation::Pill, pad, |ui| {
                if is_vertical {
                    ui.set_width(36.0);
                    ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
                    ui.vertical_centered(|ui| {
                        let (gr, gresp) = ui.allocate_exact_size(Vec2::new(32.0, 16.0), Sense::click_and_drag());
                        if gresp.hovered() || gresp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                        paint_icon(
                            ui.painter(),
                            Rect::from_center_size(gr.center(), Vec2::splat(13.0)),
                            IconKind::MoreDots,
                            if gresp.hovered() || gresp.dragged() { text_primary() } else { text_muted() },
                        );
                        if gresp.dragged() {
                            grip_dragged = true;
                        }
                        if gresp.drag_stopped() {
                            grip_stopped = true;
                        }
                        if gresp.tip("Drag to any edge (Top / Bottom / Left / Right) · Click to cycle").clicked() {
                            grip_clicked = true;
                        }

                        if app.tools.read_only {
                            if dark_icon_button(ui, IconKind::Pen, false, crate::i18n::say("Read-Only Mode — click to Edit"), 32.0).clicked() {
                                app.tools.read_only = false;
                            }
                            return;
                        }

                        match app.tools.active_tool {
                            ActiveTool::Pen => show_pen_pill_contents_vertical(ui, app),
                            ActiveTool::Highlighter => show_highlighter_pill_contents_vertical(ui, app),
                            ActiveTool::Eraser => show_eraser_pill_contents_vertical(ui, app),
                            ActiveTool::Tape => show_tape_pill_contents_vertical(ui, app),
                            ActiveTool::Shapes => show_shapes_pill_contents_vertical(ui, app),
                            ActiveTool::StickyNote => show_sticky_pill_contents(ui, app),
                            ActiveTool::TextBox => {
                                let (rows, cols): (usize, usize) = ui.data(|d| d.get_temp(egui::Id::unique("table_dims"))).unwrap_or((4, 3));
                                if dark_icon_button(ui, IconKind::Grid, false, crate::i18n::say("Insert a table on this page"), 32.0).clicked() {
                                    insert_table(app, rows, cols);
                                }
                                let _ = dark_icon_button(ui, IconKind::TextBox, true, crate::i18n::say("Tap anywhere on the page to add a text box"), 32.0);
                            }
                            ActiveTool::LaserPointer => show_laser_pill_contents_vertical(ui, app),
                            ActiveTool::Measure => show_measure_pill_contents_vertical(ui, app),
                            ActiveTool::Redact => {
                                if dark_icon_button(ui, IconKind::Gear, false, crate::i18n::say("Redaction options…"), 32.0).clicked() {
                                    app.pdf_ops.open = true;
                                }
                            }
                            ActiveTool::Lasso => {
                                if dark_icon_button(
                                    ui,
                                    if app.tools.lasso_rect { IconKind::Shapes } else { IconKind::Lasso },
                                    true,
                                    if app.tools.lasso_rect { crate::i18n::say("Rectangular Lasso (click for Freehand)") } else { crate::i18n::say("Freehand Lasso (click for Rectangular)") },
                                    32.0,
                                )
                                .clicked()
                                {
                                    app.tools.lasso_rect = !app.tools.lasso_rect;
                                }
                                if dark_icon_button(ui, IconKind::Gear, app.tools.show_pen_popover, crate::i18n::say("Lasso options"), 32.0).clicked() {
                                    app.tools.show_pen_popover = !app.tools.show_pen_popover;
                                }
                            }
                            ActiveTool::Elements => {
                                let _ = dark_icon_button(ui, IconKind::Elements, true, crate::i18n::say("Pick a sticker in the right panel, then click to stamp"), 32.0);
                            }
                            _ => {
                                let _ = dark_icon_button(ui, IconKind::Hand, true, crate::i18n::say("Pan / Hand Mode: Drag to pan, Ctrl+Wheel to zoom"), 32.0);
                            }
                        }
                    });
                } else {
                    ui.set_max_width(max_pill_width - 16.0);
                    ui.spacing_mut().interact_size.y = PILL_ROW_H;
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.horizontal_wrapped(|ui| {
                        let (gr, gresp) = ui.allocate_exact_size(Vec2::new(20.0, PILL_ROW_H), Sense::click_and_drag());
                        if gresp.hovered() || gresp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                        }
                        paint_icon(
                            ui.painter(),
                            Rect::from_center_size(gr.center(), Vec2::splat(13.0)),
                            IconKind::MoreDots,
                            if gresp.hovered() || gresp.dragged() { text_primary() } else { text_muted() },
                        );
                        if gresp.dragged() {
                            grip_dragged = true;
                        }
                        if gresp.drag_stopped() {
                            grip_stopped = true;
                        }
                        if gresp.tip("Drag to any edge (Top / Bottom / Left / Right) · Click to cycle").clicked() {
                            grip_clicked = true;
                        }

                        if app.tools.read_only {
                            ui.label(
                                RichText::new(crate::i18n::say("Read-Only Mode — Drag to scroll"))
                                    .size(12.0)
                                    .color(text_secondary()),
                            );
                            if ui.small_button(crate::i18n::say("Edit")).clicked() {
                                app.tools.read_only = false;
                            }
                            return;
                        }
                        match app.tools.active_tool {
                            ActiveTool::Pen => show_pen_pill_contents(ui, app, max_pill_width),
                            ActiveTool::Highlighter => show_highlighter_pill_contents(ui, app),
                            ActiveTool::Eraser => show_eraser_pill_contents(ui, app),
                            ActiveTool::Tape => show_tape_pill_contents(ui, app),
                            ActiveTool::Shapes => show_shapes_pill_contents(ui, app),
                            ActiveTool::StickyNote => show_sticky_pill_contents(ui, app),
                            ActiveTool::TextBox => show_textbox_pill_contents(ui, app),
                            ActiveTool::LaserPointer => show_laser_pill_contents(ui, app),
                            ActiveTool::Measure => show_measure_pill_contents(ui, app),
                            ActiveTool::Redact => {
                                ui.label(RichText::new(crate::i18n::say("Drag box to redact")).size(12.0).color(text_secondary()));
                                if ui.small_button(crate::i18n::say("Options\u{2026}")).clicked() {
                                    app.pdf_ops.open = true;
                                }
                            }
                            ActiveTool::Lasso | ActiveTool::Snapshot => {
                                let snip = app.tools.active_tool == ActiveTool::Snapshot;
                                let mut mode = if snip { 2 } else { u8::from(!app.tools.lasso_rect) };
                                if super::widgets::segmented(ui, &mut mode, &[(0, crate::i18n::say("Box")), (1, crate::i18n::say("Freehand")), (2, crate::i18n::say("Snip"))]) {
                                    app.tools.active_tool = if mode == 2 { ActiveTool::Snapshot } else { ActiveTool::Lasso };
                                    if mode < 2 {
                                        app.tools.lasso_rect = mode == 0;
                                    }
                                }
                                if snip {
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(crate::i18n::say("Drag over text, handwriting or a picture")).size(12.0).color(text_secondary()));
                                    return;
                                }
                                ui.add_space(4.0);
                                if dark_icon_button(ui, IconKind::Gear, app.tools.show_pen_popover, crate::i18n::say("Lasso options"), 28.0).clicked() {
                                    app.tools.show_pen_popover = !app.tools.show_pen_popover;
                                }
                            }
                            ActiveTool::Elements => {
                                ui.label(
                                    RichText::new(crate::i18n::say("Elements: Pick a sticker in right panel, then click page to stamp"))
                                        .size(12.0)
                                        .color(text_secondary()),
                                );
                            }
                            _ => {
                                ui.label(
                                    RichText::new(crate::i18n::say("Pan / Hand Mode: Drag to pan, Ctrl+Wheel to zoom"))
                                        .size(12.0)
                                        .color(text_secondary()),
                                );
                            }
                        }
                    });
                }
            });
        });

    if grip_dragged {
        if let Some(ptr) = ctx
            .pointer_interact_pos()
            .or_else(|| ctx.pointer_latest_pos())
        {
            ctx.data_mut(|d| d.insert_temp(drag_id, ptr));
            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
        }
    } else if grip_stopped {
        if let Some(dp) = drag_pos.or_else(|| ctx.pointer_latest_pos()) {
            snap_edge = nearest_edge(dp);
            ctx.data_mut(|d| d.insert_persisted(edge_id, snap_edge));
        }
        ctx.data_mut(|d| d.remove_temp::<Pos2>(drag_id));
    } else if grip_clicked {
        snap_edge = match snap_edge {
            0 => 3, // Top -> Right
            3 => 1, // Right -> Bottom
            1 => 2, // Bottom -> Left
            _ => 0, // Left -> Top
        };
        ctx.data_mut(|d| d.insert_persisted(edge_id, snap_edge));
    } else if drag_pos.is_some() && !ctx.input(|i| i.pointer.any_down()) {
        if let Some(dp) = drag_pos {
            snap_edge = nearest_edge(dp);
            ctx.data_mut(|d| d.insert_persisted(edge_id, snap_edge));
        }
        ctx.data_mut(|d| d.remove_temp::<Pos2>(drag_id));
    }

    let pill_r = pill_area.response.rect;
    let (popover_pivot, popover_anchor, slide_dir, avail_h) = match snap_edge {
        1 => {
            let cx = pill_r.center().x.clamp(
                canvas_rect.left() + 148.0,
                (canvas_rect.right() - 148.0).max(canvas_rect.left() + 148.0),
            );
            let py = (pill_r.top() - 8.0).max(canvas_rect.top() + 80.0);
            (
                egui::Align2::CENTER_BOTTOM,
                Pos2::new(cx, py),
                Vec2::new(0.0, 12.0),
                py - canvas_rect.top() - 16.0,
            )
        }
        2 => {
            let px = (pill_r.right() + 8.0)
                .min(canvas_rect.right() - 280.0)
                .max(canvas_rect.left() + 12.0);
            let py = canvas_rect.top() + 16.0;
            (
                egui::Align2::LEFT_TOP,
                Pos2::new(px, py),
                Vec2::new(-12.0, 0.0),
                canvas_rect.height() - 32.0,
            )
        }
        3 => {
            let px = (pill_r.left() - 8.0)
                .max(canvas_rect.left() + 280.0)
                .min(canvas_rect.right() - 12.0);
            let py = canvas_rect.top() + 16.0;
            (
                egui::Align2::RIGHT_TOP,
                Pos2::new(px, py),
                Vec2::new(12.0, 0.0),
                canvas_rect.height() - 32.0,
            )
        }
        _ => {
            let cx = pill_r.center().x.clamp(
                canvas_rect.left() + 148.0,
                (canvas_rect.right() - 148.0).max(canvas_rect.left() + 148.0),
            );
            let py = pill_r.bottom() + 8.0;
            (
                egui::Align2::CENTER_TOP,
                Pos2::new(cx, py),
                Vec2::new(0.0, -12.0),
                ctx.content_rect().height() - py - 24.0,
            )
        }
    };

    // Tool popover: live preview plus every setting that changes how the tool draws.
    if app.tools.show_pen_popover
        && matches!(
            app.tools.active_tool,
            ActiveTool::Pen | ActiveTool::Highlighter | ActiveTool::Eraser
        )
    {
        let pop =
            super::motion::popover_progress(ctx, egui::Id::unique("pen_settings_popover"), true);
        let slide = slide_dir * (1.0 - pop.min(1.0));
        let area = egui::Area::new(egui::Id::unique("pen_settings_popover"))
            .pivot(popover_pivot)
            .fixed_pos(popover_anchor + slide)
            .constrain_to(ctx.content_rect().shrink(8.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                let max_h = avail_h.max(120.0);
                super::surfaces::frame(
                    ui,
                    24,
                    super::surfaces::Elevation::Popover,
                    Margin::same(16),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .max_height((max_h - 32.0).max(80.0))
                            .auto_shrink([true, true])
                            .show(ui, |ui| {
                                // Room for the scroll bar beside the cards.
                                Frame::new()
                                    .inner_margin(Margin {
                                        right: 8,
                                        ..Margin::ZERO
                                    })
                                    .show(ui, |ui| show_tool_popover_contents(ui, app));
                            });
                    },
                );
            });
        let on_bar = ctx
            .pointer_interact_pos()
            .is_some_and(|p| pill_r.contains(p));
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            || (super::motion::pressed_outside(ctx, &area.response) && !on_bar)
        {
            app.tools.show_pen_popover = false;
        }
    }

    // Lasso Tool popover: selection type and which kinds of object the lasso picks up.
    if app.tools.show_pen_popover && app.tools.active_tool == ActiveTool::Lasso {
        let pop = super::motion::popover_progress(ctx, egui::Id::unique("lasso_popover"), true);
        let slide = slide_dir * (1.0 - pop.min(1.0));
        let area = egui::Area::new(egui::Id::unique("lasso_popover"))
            .pivot(popover_pivot)
            .fixed_pos(popover_anchor + slide)
            .constrain_to(ctx.content_rect().shrink(8.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                super::surfaces::frame(
                    ui,
                    16,
                    super::surfaces::Elevation::Popover,
                    Margin::same(12),
                    |ui| {
                        ui.set_width(260.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(crate::i18n::say("Lasso Tool"))
                                    .strong()
                                    .size(14.0)
                                    .color(text_primary()),
                            );
                        });
                        super::widgets::section_label(ui, "Lasso type");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let cw = (ui.available_width() - 8.0) / 2.0;
                            for (rect_mode, label, icon) in [
                                (true, crate::i18n::say("Rectangular"), IconKind::Shapes),
                                (false, crate::i18n::say("Freehand"), IconKind::Lasso),
                            ] {
                                let (r, resp) =
                                    ui.allocate_exact_size(Vec2::new(cw, 64.0), Sense::click());
                                let on = app.tools.lasso_rect == rect_mode;
                                ui.painter().rect_filled(
                                    r,
                                    10.0,
                                    if on { card_fill() } else { fill_soft() },
                                );
                                if on {
                                    ui.painter().rect_stroke(
                                        r,
                                        10.0,
                                        Stroke::new(1.5_f32, accent_color()),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                paint_icon(
                                    ui.painter(),
                                    Rect::from_center_size(
                                        Pos2::new(r.center().x, r.center().y - 9.0),
                                        Vec2::splat(20.0),
                                    ),
                                    icon,
                                    if on { accent_ink() } else { text_secondary() },
                                );
                                ui.painter().text(
                                    Pos2::new(r.center().x, r.bottom() - 12.0),
                                    egui::Align2::CENTER_CENTER,
                                    label,
                                    egui::FontId::proportional(11.0),
                                    text_primary(),
                                );
                                if resp.clicked() {
                                    app.tools.lasso_rect = rect_mode;
                                }
                            }
                        });
                        super::widgets::section_label(ui, "Cleanup");
                        ui.horizontal(|ui| {
                            let tab = app.active_tab;
                            if ui.button(crate::i18n::say("Align Baseline")).clicked()
                                && let Some(doc) = app.open_docs.get_mut(tab)
                            {
                                let p_idx = doc.lasso.page_index;
                                let sel = doc.lasso.clone();
                                if let Some(pg) = doc.notebook.pages.get_mut(p_idx)
                                    && crate::engine::lasso::align_strokes_to_baseline(
                                        pg, &sel, None,
                                    )
                                {
                                    doc.dirty = true;
                                }
                            }
                            if ui.button(crate::i18n::say("Even Spacing")).clicked()
                                && let Some(doc) = app.open_docs.get_mut(tab)
                            {
                                let p_idx = doc.lasso.page_index;
                                let sel = doc.lasso.clone();
                                if let Some(pg) = doc.notebook.pages.get_mut(p_idx)
                                    && crate::engine::lasso::normalize_stroke_spacing(pg, &sel)
                                {
                                    doc.dirty = true;
                                }
                            }
                        });
                        super::widgets::section_label(ui, "Included in selection");
                        super::widgets::group(ui, "", "", |ui| {
                            super::widgets::row(ui, true, crate::i18n::say("Handwriting"), |ui| {
                                super::widgets::switch(ui, &mut app.tools.lasso_filter.strokes);
                            });
                            super::widgets::row(ui, false, crate::i18n::say("Images"), |ui| {
                                super::widgets::switch(ui, &mut app.tools.lasso_filter.images);
                            });
                            super::widgets::row(ui, false, crate::i18n::say("Shapes"), |ui| {
                                super::widgets::switch(ui, &mut app.tools.lasso_filter.shapes);
                            });
                            super::widgets::row(ui, false, crate::i18n::say("Arrows"), |ui| {
                                super::widgets::switch(ui, &mut app.tools.lasso_filter.arrows);
                            });
                            super::widgets::row(ui, false, crate::i18n::say("Tape"), |ui| {
                                super::widgets::switch(ui, &mut app.tools.lasso_filter.tape);
                            });
                            super::widgets::row(ui, false, crate::i18n::say("Equations"), |ui| {
                                super::widgets::switch(ui, &mut app.tools.lasso_filter.equations);
                            });
                            super::widgets::row(ui, false, crate::i18n::say("Text Boxes"), |ui| {
                                super::widgets::switch(ui, &mut app.tools.lasso_filter.text_boxes);
                            });
                            super::widgets::row(
                                ui,
                                false,
                                crate::i18n::say("Sticky Notes"),
                                |ui| {
                                    super::widgets::switch(
                                        ui,
                                        &mut app.tools.lasso_filter.sticky_notes,
                                    );
                                },
                            );
                        });
                    },
                );
            });
        let on_bar = ctx
            .pointer_interact_pos()
            .is_some_and(|p| pill_r.contains(p));
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            || (super::motion::pressed_outside(ctx, &area.response) && !on_bar)
        {
            app.tools.show_pen_popover = false;
        }
    }

    // Custom Color Wheel & Hex Input Popover
    if app.tools.show_color_popover {
        let pop =
            super::motion::popover_progress(ctx, egui::Id::unique("color_wheel_popover"), true);
        let slide = slide_dir * (1.0 - pop.min(1.0));
        let area = egui::Area::new(egui::Id::unique("color_wheel_popover"))
            .pivot(popover_pivot)
            .fixed_pos(popover_anchor + slide)
            .constrain_to(ctx.content_rect().shrink(8.0))
            .order(egui::Order::Tooltip)
            .show(ctx, |ui| {
                super::surfaces::frame(
                    ui,
                    24,
                    super::surfaces::Elevation::Popover,
                    Margin::same(16),
                    |ui| {
                        ui.set_width(240.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(crate::i18n::say("Custom Color")).strong());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if crate::ui::icons::dark_icon_button(
                                    ui,
                                    crate::ui::icons::IconKind::Close,
                                    false,
                                    crate::i18n::say("Close"),
                                    32.0,
                                )
                                .clicked()
                                {
                                    app.tools.show_color_popover = false;
                                }
                            });
                        });
                        let active_slot = if app.tools.active_tool == ActiveTool::Highlighter {
                            &mut app.tools.hl_colors[app.tools.hl_color_idx]
                        } else {
                            &mut app.tools.pen_colors[app.tools.pen_color_idx]
                        };
                        let mut hsva = super::kit_widgets::Hsva::from_rgb(
                            active_slot.r,
                            active_slot.g,
                            active_slot.b,
                            active_slot.a,
                        );
                        if super::kit_widgets::color_picker(ui, &mut hsva) {
                            let c32 = hsva.to_color32();
                            let new_c = RgbaColor::from_egui(c32);
                            *active_slot = if app.tools.active_tool == ActiveTool::Highlighter {
                                new_c.with_alpha(92)
                            } else {
                                new_c
                            };
                            app.tools.hex_input = active_slot.to_hex();
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::say("Hex:"));
                            let resp = ui.add(
                                crate::ui::theme::line_edit(&mut app.tools.hex_input)
                                    .desired_width(90.0),
                            );
                            if (resp.changed()
                                || ui.small_button(crate::i18n::say("Apply")).clicked())
                                && let Some(parsed) = RgbaColor::from_hex(&app.tools.hex_input)
                            {
                                *active_slot = if app.tools.active_tool == ActiveTool::Highlighter {
                                    parsed.with_alpha(92)
                                } else {
                                    parsed
                                };
                            }
                        });
                    },
                );
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            || super::motion::pressed_outside(ctx, &area.response)
        {
            app.tools.show_color_popover = false;
        }
    }
}

/// What has to follow when undo or redo has changed page `p`.
fn page_went_back(doc: &mut crate::ui::state::OpenDocument, p: usize) {
    doc.invalidate_quadtree(p);
    if doc.lasso.page_index == p && !doc.lasso.is_empty() {
        // The frame goes where the selected things are now, or away with them.
        doc.lasso.recompute_bounds(&doc.notebook.pages[p]);
        if doc.lasso.bounds.is_none() {
            doc.lasso.clear();
        }
    }
    doc.notebook.touch();
    doc.dirty = true;
}

pub fn perform_undo(app: &mut NoteSysApp) {
    if let Some(doc) = app.active_doc_mut()
        && let Some(p) = doc.undo.undo(&mut doc.notebook.pages)
    {
        doc.active_page = p;
        page_went_back(doc, p);
    }
}

pub fn perform_redo(app: &mut NoteSysApp) {
    if let Some(doc) = app.active_doc_mut()
        && let Some(p) = doc.undo.redo(&mut doc.notebook.pages)
    {
        doc.active_page = p;
        page_went_back(doc, p);
    }
}

/// Page-local undo (C002/F245): reverts only the latest edit on the currently active page.
pub fn perform_page_local_undo(app: &mut NoteSysApp) {
    let undone = if let Some(doc) = app.active_doc_mut()
        && let Some(pid) = doc.notebook.pages.get(doc.active_page).map(|pg| pg.id)
        && let Some(p) = doc.undo.undo_for_page(&mut doc.notebook.pages, pid)
    {
        page_went_back(doc, p);
        true
    } else {
        false
    };
    app.notify(if undone {
        crate::i18n::say("Undid latest edit on this page only")
    } else {
        crate::i18n::say("No page-local undo entries for this page")
    });
}

/// Page-local redo (C002/F245): reapplies the latest undone edit on the currently active page.
pub fn perform_page_local_redo(app: &mut NoteSysApp) {
    let redone = if let Some(doc) = app.active_doc_mut()
        && let Some(pid) = doc.notebook.pages.get(doc.active_page).map(|pg| pg.id)
        && let Some(p) = doc.undo.redo_for_page(&mut doc.notebook.pages, pid)
    {
        page_went_back(doc, p);
        true
    } else {
        false
    };
    app.notify(if redone {
        crate::i18n::say("Redid edit on this page")
    } else {
        crate::i18n::say("No page-local redo entries for this page")
    });
}

/// Contents of the pen / highlighter / eraser popover (GoodNotes-style clean grouped cards).
pub(super) fn show_tool_popover_contents(ui: &mut Ui, app: &mut NoteSysApp) {
    use super::icons::IconKind;
    use super::preview::{PenPreview, paint_eraser_preview, paint_pen_preview_animated};
    use super::widgets::{group, segmented, toggle};

    let width = 340.0_f32;
    ui.set_width(width);
    ui.spacing_mut().slider_width = width - 28.0;
    ui.spacing_mut().item_spacing.y = 8.0;

    let tool = app.tools.active_tool;
    let title = match tool {
        ActiveTool::Highlighter => crate::i18n::say("Highlighter"),
        ActiveTool::Eraser => crate::i18n::say("Eraser"),
        _ => match app.tools.pen_profile {
            PenTool::Pencil if app.tools.procreate_pen => crate::i18n::say("Imported Brush"),
            PenTool::Pencil => {
                let crate::ui::state::BrushChoice::Builtin(g) = app.tools.brush_choice;
                crate::i18n::say(g.label())
            }
            _ => crate::i18n::say(app.tools.pen_profile.label()),
        },
    };

    // Centered header title with compact close button on the right
    let header_rect = ui.allocate_space(Vec2::new(width, 28.0)).1;
    ui.painter().text(
        header_rect.center(),
        egui::Align2::CENTER_CENTER,
        title,
        egui::FontId::proportional(15.0),
        text_primary(),
    );
    let close_rect = Rect::from_center_size(
        Pos2::new(header_rect.right() - 14.0, header_rect.center().y),
        Vec2::splat(24.0),
    );
    let close_resp = ui.interact(
        close_rect,
        ui.scope_id().with("popover_close"),
        Sense::click(),
    );
    if close_resp.hovered() {
        ui.painter()
            .rect_filled(close_rect, 4.0, ui.visuals().widgets.hovered.bg_fill);
    }
    paint_icon(
        ui.painter(),
        close_rect.shrink(4.0),
        IconKind::Close,
        text_secondary(),
    );
    if close_resp.clicked() {
        app.tools.show_pen_popover = false;
    }

    // Preview on the paper the user is actually writing on.
    let theme = app
        .active_doc()
        .and_then(|d| d.notebook.pages.get(d.active_page))
        .map(|p| p.theme)
        .unwrap_or(PaperTheme::White);
    let (prev, _) = ui.allocate_exact_size(Vec2::new(width, 80.0), Sense::hover());

    let slider_hdr = |ui: &mut Ui, label: &str, val: String| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(11.0).color(text_muted()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(val).size(11.0).color(text_secondary()));
            });
        });
    };

    match tool {
        ActiveTool::Eraser => {
            paint_eraser_preview(
                ui.painter(),
                prev,
                app.tools.active_eraser_radius(),
                app.tools.eraser_mode,
                theme,
            );
            group(ui, "ERASER SIZE", "", |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.add_space(4.0);
                let idx = app.tools.eraser_size_idx.min(2);
                slider_hdr(
                    ui,
                    "RADIUS",
                    crate::i18n::fill(
                        "{} mm",
                        &[&format_args!("{:.1}", app.tools.eraser_sizes_mm[idx])],
                    ),
                );
                ui.add(
                    super::widgets::LiquidSlider::new(
                        &mut app.tools.eraser_sizes_mm[idx],
                        1.0..=30.0,
                    )
                    .show_value(false),
                );
                ui.separator();
                ui.label(
                    RichText::new(crate::i18n::say("MODE"))
                        .size(11.0)
                        .color(text_muted()),
                );
                let mut mode = app.tools.eraser_mode;
                let modes: Vec<(crate::engine::eraser::EraserMode, &str)> =
                    crate::engine::eraser::EraserMode::ALL
                        .iter()
                        .map(|m| (*m, crate::i18n::say(m.label())))
                        .collect();
                if segmented(ui, &mut mode, &modes) {
                    app.tools.eraser_mode = mode;
                }
                ui.add_space(4.0);
            });
            group(ui, "SETTINGS", "", |ui| {
                toggle(
                    ui,
                    &mut app.tools.eraser_auto_deselect,
                    crate::i18n::say("Auto-deselect after erasing"),
                );
            });
        }
        ActiveTool::Highlighter => {
            let idx = app.tools.hl_color_idx.min(4);
            let width_mm = app.tools.hl_widths_mm[app.tools.hl_width_idx.min(2)];
            let color = app.tools.hl_colors[idx];
            let preview = PenPreview {
                tool: PenTool::Highlighter,
                color: color.with_alpha(255),
                width_mm,
                curve: app.tools.pressure_curve,
                pressure_enabled: false,
                tilt_deg: 0.0,
                opacity: color.a as f32 / 255.0,
                pencil_grade: crate::engine::graphite::PencilGrade::Hb,
                brush: None,
            };
            paint_pen_preview_animated(ui, prev, &preview, theme);
            group(ui, "PROPERTIES", "", |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.add_space(4.0);
                let wi = app.tools.hl_width_idx.min(2);
                slider_hdr(
                    ui,
                    "THICKNESS",
                    crate::i18n::fill(
                        "{} mm",
                        &[&format_args!("{:.1}", app.tools.hl_widths_mm[wi])],
                    ),
                );
                ui.add(
                    super::widgets::LiquidSlider::new(&mut app.tools.hl_widths_mm[wi], 2.0..=16.0)
                        .show_value(false),
                );
                ui.separator();
                let mut pct = color.a as f32 / 255.0 * 100.0;
                slider_hdr(ui, "OPACITY", format!("{:.0}%", pct));
                if ui
                    .add(
                        super::widgets::LiquidSlider::new(&mut pct, 15.0..=100.0).show_value(false),
                    )
                    .changed()
                {
                    app.tools.hl_colors[idx] =
                        color.with_alpha((pct / 100.0 * 255.0).round() as u8);
                }
                ui.separator();
                slider_hdr(
                    ui,
                    "FREEHAND STABILIZATION",
                    format!(
                        "{:.0}%",
                        (app.tools.hl_stabilization / 0.95).clamp(0.0, 1.0) * 100.0
                    ),
                );
                ui.add(
                    super::widgets::LiquidSlider::new(&mut app.tools.hl_stabilization, 0.0..=0.95)
                        .show_value(false),
                );
                ui.add_space(4.0);
            });
            group(ui, "SETTINGS", "", |ui| {
                toggle(
                    ui,
                    &mut app.tools.hl_straight_line,
                    crate::i18n::say("Draw in straight line"),
                );
            });
        }
        _ => {
            let idx = app.tools.pen_color_idx.min(4);
            let color = app.tools.pen_colors[idx];
            let crate::ui::state::BrushChoice::Builtin(active_grade) = app.tools.brush_choice;
            let preview = PenPreview {
                tool: app.tools.pen_profile,
                color: color.with_alpha(255),
                width_mm: app.tools.active_pen_width(),
                curve: app.tools.pressure_curve,
                pressure_enabled: app.tools.pressure_enabled
                    && app.tools.pen_profile != PenTool::Fineliner,
                tilt_deg: 40.0 * app.tools.tilt_sensitivity,
                opacity: color.a as f32 / 255.0,
                pencil_grade: active_grade,
                brush: if app.tools.procreate_pen && app.tools.pen_profile == PenTool::Pencil {
                    app.tools.procreate_brush
                } else {
                    None
                },
            };
            paint_pen_preview_animated(ui, prev, &preview, theme);

            group(ui, "PEN STYLE", "", |ui| {
                ui.add_space(4.0);
                let active_index = PEN_CHOICES
                    .iter()
                    .position(|&(profile, icon, _, _)| {
                        app.tools.pen_profile == profile
                            && (profile != PenTool::Pencil
                                || app.tools.procreate_pen == (icon == IconKind::ProcreateNib))
                    })
                    .unwrap_or(0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    for (index, &(profile, icon, label, description)) in
                        PEN_CHOICES.iter().enumerate()
                    {
                        if dark_icon_button(
                            ui,
                            icon,
                            index == active_index,
                            &format!("{label} — {description}"),
                            36.0,
                        )
                        .clicked()
                        {
                            app.tools.pen_profile = profile;
                            app.tools.procreate_pen = icon == IconKind::ProcreateNib;
                            if app.tools.procreate_pen && app.tools.procreate_brush.is_none() {
                                app.tools.procreate_brush =
                                    crate::model::brushes::list().first().map(|(id, _)| *id);
                            }
                        }
                    }
                });
                ui.add_space(2.0);
            });

            if app.tools.pen_profile == PenTool::Pencil && app.tools.procreate_pen {
                procreate_group(ui, app);
            } else if app.tools.pen_profile == PenTool::Pencil {
                group(ui, "MEDIUM", "", |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.add_space(4.0);
                    let mut grade = active_grade;
                    let grades: [(crate::engine::graphite::PencilGrade, &str); 5] = [
                        (crate::engine::graphite::PencilGrade::Hb, "HB"),
                        (crate::engine::graphite::PencilGrade::SixB, "6B"),
                        (
                            crate::engine::graphite::PencilGrade::Coloured,
                            crate::i18n::say("Colour"),
                        ),
                        (
                            crate::engine::graphite::PencilGrade::Crayon,
                            crate::i18n::say("Crayon"),
                        ),
                        (
                            crate::engine::graphite::PencilGrade::Watercolour,
                            crate::i18n::say("Wash"),
                        ),
                    ];
                    if segmented(ui, &mut grade, &grades) {
                        app.tools.brush_choice = crate::ui::state::BrushChoice::Builtin(grade);
                    }
                    ui.label(
                        RichText::new(crate::i18n::say(grade.description()))
                            .size(11.0)
                            .color(text_muted()),
                    );
                    ui.add_space(2.0);
                });
            }

            group(ui, "PROPERTIES", "", |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.add_space(4.0);
                let wi = app.tools.pen_width_idx.min(2);
                slider_hdr(
                    ui,
                    "THICKNESS",
                    crate::i18n::fill(
                        "{} mm",
                        &[&format_args!("{:.2}", app.tools.pen_widths_mm[wi])],
                    ),
                );
                ui.add(
                    super::widgets::LiquidSlider::new(&mut app.tools.pen_widths_mm[wi], 0.15..=6.0)
                        .logarithmic(true)
                        .show_value(false),
                );
                ui.separator();

                let mut pct = color.a as f32 / 255.0 * 100.0;
                slider_hdr(ui, "OPACITY", format!("{:.0}%", pct));
                if ui
                    .add(
                        super::widgets::LiquidSlider::new(&mut pct, 20.0..=100.0).show_value(false),
                    )
                    .changed()
                {
                    app.tools.pen_colors[idx] =
                        color.with_alpha((pct / 100.0 * 255.0).round() as u8);
                }
                ui.separator();

                if app.tools.pen_profile != PenTool::Fineliner {
                    let pressure_label = if app.tools.pressure_enabled {
                        match app.tools.pressure_curve {
                            PressureCurve::Soft => crate::i18n::say("Soft"),
                            PressureCurve::Linear => "Linear",
                            PressureCurve::Firm => crate::i18n::say("Firm"),
                            PressureCurve::Exponential => crate::i18n::say("Exponential"),
                            PressureCurve::Custom => crate::i18n::say("Custom"),
                        }
                    } else {
                        crate::i18n::say("Off")
                    };
                    slider_hdr(ui, "PRESSURE SENSITIVITY", pressure_label.to_owned());
                    ui.horizontal(|ui| {
                        toggle(
                            ui,
                            &mut app.tools.pressure_enabled,
                            crate::i18n::say("Enable"),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_enabled_ui(app.tools.pressure_enabled, |ui| {
                                let curves = [
                                    (PressureCurve::Soft, crate::i18n::say("Soft")),
                                    (PressureCurve::Linear, "Linear"),
                                    (PressureCurve::Firm, crate::i18n::say("Firm")),
                                ];
                                let mut c = app.tools.pressure_curve;
                                if segmented(ui, &mut c, &curves) {
                                    app.tools.pressure_curve = c;
                                }
                            });
                        });
                    });
                    ui.separator();
                }

                if matches!(
                    app.tools.pen_profile,
                    PenTool::FountainPen | PenTool::BrushPen | PenTool::Pencil
                ) {
                    slider_hdr(
                        ui,
                        "TILT SHADING",
                        format!("{:.0}%", app.tools.tilt_sensitivity * 100.0),
                    );
                    ui.add(
                        super::widgets::LiquidSlider::new(
                            &mut app.tools.tilt_sensitivity,
                            0.0..=1.0,
                        )
                        .show_value(false),
                    );
                    ui.separator();
                }

                if app.tools.pen_profile == PenTool::Calligraphy {
                    slider_hdr(
                        ui,
                        "NIB ANGLE",
                        format!("{:.0}\u{00b0}", app.tools.calligraphy_angle_deg),
                    );
                    if ui
                        .add(
                            super::widgets::LiquidSlider::new(
                                &mut app.tools.calligraphy_angle_deg,
                                0.0..=90.0,
                            )
                            .show_value(false),
                        )
                        .changed()
                    {
                        crate::engine::smoothing_core::set_calligraphy_angle_deg(
                            app.tools.calligraphy_angle_deg,
                        );
                    }
                    ui.separator();
                }

                if app.tools.pen_fill {
                    let mut level = f32::from(app.tools.pen_fill_alpha) / 255.0;
                    slider_hdr(ui, "FILL OPACITY", format!("{:.0}%", level * 100.0));
                    if ui
                        .add(
                            super::widgets::LiquidSlider::new(&mut level, 0.05..=1.0)
                                .show_value(false),
                        )
                        .changed()
                    {
                        app.tools.pen_fill_alpha = (level * 255.0).round() as u8;
                    }
                    ui.separator();
                }
                slider_hdr(
                    ui,
                    "STROKE STABILIZATION",
                    format!(
                        "{:.0}%",
                        (app.tools.pen_stabilization / 0.95).clamp(0.0, 1.0) * 100.0
                    ),
                );
                ui.add(
                    super::widgets::LiquidSlider::new(&mut app.tools.pen_stabilization, 0.0..=0.95)
                        .show_value(false),
                );
                ui.add_space(4.0);
            });

            group(ui, "SETTINGS", "", |ui| {
                toggle(
                    ui,
                    &mut app.tools.draw_and_hold,
                    crate::i18n::say("Draw and Hold (snap shapes)"),
                );
                ui.separator();
                toggle(
                    ui,
                    &mut app.tools.circle_to_lasso,
                    crate::i18n::say("Circle to lasso"),
                );
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(crate::i18n::say("Hover cursor"))
                            .size(12.5)
                            .color(text_primary()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        use super::state::PenCursorStyle as C;
                        let styles = [
                            (C::Circle, crate::i18n::say("Circle")),
                            (C::Dot, crate::i18n::say("Dot")),
                            (C::Crosshair, crate::i18n::say("Cross")),
                            (C::System, "OS"),
                        ];
                        segmented(ui, &mut app.tools.pen_cursor_style, &styles);
                    });
                });
            });
        }
    }
}
