//! Modular Library Screen for NoteTypeSys.
//!
//! - [`cards`]: grid/list views, document & folder cards, thumbnails, and context menus
//! - [`ops`]: non-blocking archive metadata patches, duplication, conversion, and Recycling Bin ops
//! - [`modals`]: cover picker, destructive slide-to-delete confirm, lock, rename, move, and creation sheets

use crate::ui::spoken::Tip as _;
pub(crate) mod cards;
mod modals;
mod ops;

pub(crate) use cards::{friendly_date, friendly_date_on};
pub(in crate::ui) use ops::duplicate_notebook;
pub(crate) use ops::patch_notebook_archive_async;

use crate::model::archive::NotebookAssets;
use crate::model::document::CoverStyle;
use crate::model::document::Notebook;
use crate::model::document::PaperSize;
use crate::model::library::Folder;
use crate::model::library::NotebookMeta;
use crate::ui::icons::IconKind;
use crate::ui::icons::paint_icon;
use crate::ui::motion;
use crate::ui::state::AppScreen;
use crate::ui::state::LibraryFilter;
use crate::ui::state::LibrarySection;
use crate::ui::state::LibrarySort;
use crate::ui::state::NoteSysApp;
use crate::ui::study_view::show_study_decks_view;
use crate::ui::theme::*;
use crate::ui::widgets;
use cards::show_library_grid;
use cards::show_library_list;
use egui::Align;
use egui::Color32;
use egui::CornerRadius;
use egui::Frame;
use egui::Layout;
use egui::Margin;
use egui::Pos2;
use egui::Rect;
use egui::RichText;
use egui::ScrollArea;
use egui::Sense;
use egui::Stroke;
use egui::Ui;
use egui::Vec2;
use modals::show_cover_modal;
use modals::show_lock_modal;
use modals::show_move_modal;
use modals::show_new_folder_modal;
use modals::show_new_notebook_modal;
use modals::show_rename_modal;
use modals::show_trash_confirm_modal;
use ops::empty_trash;
#[cfg(debug_assertions)]
use ops::stress_fixture_cached;
use uuid::Uuid;

pub fn show_library_screen(ui: &mut egui::Ui, app: &mut NoteSysApp) {
    let ctx = ui.ctx().clone();
    let ctx = &ctx;
    if super::floating::on() {
        // One page under everything that floats.
        ui.painter()
            .rect_filled(ctx.content_rect(), 0.0, bg_library_main());
    }
    super::chrome::show_library_titlebar(ui);
    let section = app.library_ui.section;
    if section == LibrarySection::Knowledge {
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(bg_library_main())
                    .inner_margin(Margin::ZERO),
            )
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    let fade = super::nsm::motion::section_fade_alpha(
                        ui.ctx(),
                        egui::Id::unique("notesys_suite_nav"),
                        section as u64,
                    );
                    ui.multiply_opacity(fade);
                    if section == LibrarySection::Knowledge {
                        super::knowledge_standalone::show_standalone_knowledge(ui, app);
                    }
                })
            });
        return;
    }
    // Library Sidebar (mirrors to the right edge automatically in RTL locales like Arabic, Hebrew, Urdu, Persian)
    if app.library_ui.sidebar_open {
        let side_panel = if crate::i18n::is_rtl() {
            egui::Panel::right("library_sidebar")
        } else {
            egui::Panel::left("library_sidebar")
        };
        side_panel
            .exact_size(SIDEBAR_W)
            .resizable(false)
            .frame(if super::floating::on() {
                Frame::NONE
            } else {
                Frame::new().stroke(Stroke::new(1.0_f32, border_subtle()))
            })
            .show(ui, |ui| {
                let place = (ui.max_rect(), !crate::i18n::is_rtl());
                super::floating::sidebar(
                    ui,
                    "library_sidebar",
                    place,
                    bg_library_sidebar(),
                    SIDEBAR_MARGIN,
                    |ui| {
                        if sidebar_header(ui) {
                            app.library_ui.sidebar_open = false;
                        }
                        ui.add_space(12.0);
                        if super::nsm::search_trigger(
                            ui,
                            "lib_quick_search",
                            "Quick Search…",
                            &crate::model::keybindings::search_hint(),
                        )
                        .clicked()
                        {
                            super::command_palette::toggle(ctx);
                        }
                        ui.add_space(12.0);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let active_ws = &app.library.active_workspace;
                        let mut docs_count = 0usize;
                        let mut fav_count = 0usize;
                        let mut trash_count = 0usize;
                        for nb in &app.library.notebooks {
                            if nb.workspace != *active_ws {
                                continue;
                            }
                            if nb.trashed {
                                trash_count += 1;
                            } else {
                                docs_count += 1;
                                if nb.favorite {
                                    fav_count += 1;
                                }
                            }
                        }
                        sidebar_nav_item(
                            ui,
                            IconKind::Home,
                            crate::i18n::say("Home"),
                            false,
                            None,
                            |clicked| {
                                if clicked {
                                    app.library_ui.section = LibrarySection::Knowledge;
                                    app.knowledge_space.active_section =
                                    crate::engine::knowledge_standalone::KnowledgeSection::Today;
                                    app.knowledge_space.trash_open = false;
                                }
                            },
                        );
                        ui.add_space(4.0);
                        let place = sidebar_nav_item(
                            ui,
                            IconKind::Folder,
                            crate::i18n::t(crate::i18n::Key::Documents),
                            app.library_ui.section == LibrarySection::Documents
                                && app.organize.smart.is_none(),
                            Some(docs_count),
                            |clicked| {
                                if clicked {
                                    app.organize.smart = None;
                                    app.library_ui.section = LibrarySection::Documents;
                                }
                            },
                        );
                        super::library_pick::target(
                            app,
                            place,
                            super::library_pick::Target::Folder(None),
                        );
                        ui.add_space(4.0);
                        sidebar_nav_item(
                            ui,
                            IconKind::Connector,
                            crate::i18n::t(crate::i18n::Key::Knowledge),
                            app.library_ui.section == LibrarySection::Knowledge,
                            None,
                            |clicked| {
                                if clicked {
                                    app.library_ui.section = LibrarySection::Knowledge;
                                }
                            },
                        );
                        ui.add_space(4.0);
                        let waiting = super::study_view::due_count(app);
                        sidebar_nav_item(
                            ui,
                            IconKind::Flashcards,
                            crate::i18n::say("Study"),
                            app.library_ui.section == LibrarySection::StudyDecks,
                            (waiting > 0).then_some(waiting),
                            |clicked| {
                                if clicked {
                                    app.library_ui.section = LibrarySection::StudyDecks;
                                }
                            },
                        );
                        ui.add_space(4.0);
                        super::organize::sidebar(ui, app);
                        sidebar_rule(ui);
                        let place = sidebar_nav_item(
                            ui,
                            IconKind::Star,
                            crate::i18n::t(crate::i18n::Key::Favorites),
                            app.library_ui.section == LibrarySection::Favorites,
                            Some(fav_count),
                            |clicked| {
                                if clicked {
                                    app.library_ui.section = LibrarySection::Favorites;
                                }
                            },
                        );
                        super::library_pick::target(
                            app,
                            place,
                            super::library_pick::Target::Favorites,
                        );
                        ui.add_space(4.0);
                        sidebar_nav_item(
                            ui,
                            IconKind::People,
                            crate::i18n::t(crate::i18n::Key::Shared),
                            app.library_ui.section == LibrarySection::Shared,
                            None,
                            |clicked| {
                                if clicked {
                                    app.library_ui.section = LibrarySection::Shared;
                                }
                            },
                        );
                        ui.add_space(4.0);
                        let place = sidebar_nav_item(
                            ui,
                            IconKind::Trash,
                            crate::i18n::t(crate::i18n::Key::Trash),
                            app.library_ui.section == LibrarySection::Trash,
                            Some(trash_count),
                            |clicked| {
                                if clicked {
                                    app.library_ui.section = LibrarySection::Trash;
                                }
                            },
                        );
                        super::library_pick::target(app, place, super::library_pick::Target::Trash);

                        ui.with_layout(
                            Layout::bottom_up(Align::Min),
                            |ui| match SidebarFooter::new(app).show(ui) {
                                Some(SidebarAction::Settings) => {
                                    app.overlays_ui.settings_open = true
                                }
                                Some(SidebarAction::OpenDocuments) => {
                                    app.screen = AppScreen::Workspace;
                                    if let Some(id) = app.active_doc().map(|d| d.notebook.id) {
                                        let ctx = ui.ctx();
                                        crate::ui::zoom::open(
                                            ctx,
                                            crate::ui::zoom::notebook(id),
                                            ctx.content_rect(),
                                        );
                                    }
                                }
                                None => {}
                            },
                        );
                    },
                );
            });
    }

    // Optional Right Settings Drawer (spring-animated in and out)

    // Content insets are inside the library view so its background fills the available panel.
    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(bg_library_main())
                .inner_margin(Margin { left: 25, right: 24, top: if super::floating::on() { 0 } else { 26 }, bottom: 8 }),
        )
        .show(ui, |ui| {
            if app.library_ui.section == LibrarySection::Documents
                && !app.study.flight.is_panel_open()
            {
                let all = if super::floating::on() { ctx.content_rect() } else { ui.max_rect() };
                super::matrix_bg::paint_documents_matrix_bg(ui.ctx(), &ui.painter().with_clip_rect(all), all);
            }
            let panel_top = ui.max_rect().top() - 26.0;
            let page = bg_library_main();
            super::dir::mirror(ui);
            super::floating::header(ui, "library", page, |ui| {
            // Row 1: Top Utility Row (Sidebar Toggle + Rounded Capsule Search + View toggle + Settings)
            ui.horizontal(|ui| {
                ui.set_height(if super::floating::on() { super::floating::TOP } else { 48.0 });
                ui.spacing_mut().item_spacing.x = 8.0;
                let in_row = super::floating::on();
                let rtl = crate::i18n::is_rtl();
                let buttons = super::floating::window_buttons(ui, ui.max_rect().top());
                if rtl && !app.library_ui.sidebar_open {
                    ui.add_space((buttons - 24.0).max(0.0));
                }
                if in_row && !app.library_ui.sidebar_open {
                    let show = super::floating::capsule(ui, super::floating::TOP_CAPSULE, 4.0, |ui| {
                        crate::ui::icons::dark_icon_button(ui, IconKind::Sidebar, false, crate::i18n::say("Show the sidebar"), 28.0)
                    });
                    app.library_ui.sidebar_open |= show.clicked();
                    ui.add_space(4.0);
                }
                if !in_row {
                let (tg, tgr) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
                if !app.library_ui.sidebar_open {
                    let tgr = tgr.tip("Toggle Sidebar");
                    let tg_hov = motion::hover_fade(ctx, tgr.id.with("sb_open_hov"), tgr.hovered());
                    if tgr.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if tg_hov > 0.01 {
                        ui.painter().rect_filled(tg.shrink(4.0), CornerRadius::same(8), toolbar_hover().gamma_multiply(tg_hov));
                    }
                    paint_icon(ui.painter(), tg.shrink(1.0), IconKind::Sidebar, accent_ink());
                    if tgr.clicked() {
                        app.library_ui.sidebar_open = true;
                    }
                }
                }
                if in_row && app.library_ui.section != LibrarySection::StudyDecks {
                    section_title(ui, app, 22.0);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let glass = super::floating::on();
                    if !rtl {
                        ui.add_space((buttons - 24.0).max(0.0));
                    }
                    let side = if glass { super::floating::TOP_CAPSULE } else { 44.0 };
                    // Account avatar (green "N") opens the account menu, as in the GPUI build.
                    let (av, avr) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
                    let initial = app.account_ui.account.as_ref().map(|a| a.initial()).unwrap_or('N');
                    super::onboarding::paint_avatar(ui.painter(), av.center(), if glass { 18.0 } else { 19.0 }, app.account_ui.avatar_tex.as_ref(), initial);
                    let acct_id = egui::Id::unique("account_menu_open");
                    if avr.clicked() {
                        let open = ui.ctx().data(|d| d.get_temp::<bool>(acct_id)).unwrap_or(false);
                        ui.ctx().data_mut(|d| d.insert_temp(acct_id, !open));
                    }
                    if ui.ctx().data(|d| d.get_temp::<bool>(acct_id)).unwrap_or(false) {
                        // GPUI popover: 380 wide, 24 px from the right edge, 78 px below the window top.
                        let screen = ui.ctx().content_rect();
                        let menu_w = 316.0;
                        let pos = if rtl {
                            Pos2::new(av.left(), av.bottom() + 8.0)
                        } else if glass {
                            Pos2::new(av.right() - menu_w, av.bottom() + 8.0)
                        } else {
                            Pos2::new(screen.right() - 24.0 - menu_w, panel_top + 78.0)
                        };
                        let mut close = false;
                        let area = egui::Area::new(egui::Id::unique("account_menu_area")).order(egui::Order::Foreground).fixed_pos(pos).constrain_to(screen.shrink(8.0)).show(ui.ctx(), |ui| {
                            super::surfaces::frame(ui, 16, super::surfaces::Elevation::Popover, Margin::symmetric(8, 8), |ui| {
                                ui.set_width(menu_w - 16.0);
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let clip = ui.max_rect();
                                ui.set_clip_rect(clip.intersect(ui.clip_rect()));
                                if let Some(acct) = &app.account_ui.account {
                                    let (hr, hresp) = ui.allocate_exact_size(Vec2::new(menu_w - 16.0, 60.0), Sense::click());
                                    let hhov = super::motion::tween(ui.ctx(), hresp.id.with("ahov"), (hresp.hovered() && !super::motion::touch(ui.ctx())) as u8 as f32, 0.12, super::motion::EASE);
                                    if hhov > 0.01 {
                                        ui.painter().rect_filled(hr.shrink(2.0), 12.0, super::theme::toolbar_hover().gamma_multiply(hhov));
                                    }
                                    let c = Pos2::new(hr.left() + 14.0 + 20.0, hr.center().y);
                                    let row = super::dir::row(hr);
                                    super::onboarding::paint_avatar(ui.painter(), row.pos(c), 20.0, app.account_ui.avatar_tex.as_ref(), acct.initial());
                                    row.text(ui.painter(), Pos2::new(c.x + 32.0, hr.center().y - 9.0), egui::Align2::LEFT_CENTER, &acct.name, egui::FontId::new(15.0, super::theme::semibold_family()), super::theme::text_primary());
                                    row.text(ui.painter(), Pos2::new(c.x + 32.0, hr.center().y + 11.0), egui::Align2::LEFT_CENTER, format!("@{}", acct.username), egui::FontId::proportional(12.5), super::theme::text_muted());
                                    if hresp.clicked() {
                                        app.overlays_ui.settings_open = true;
                                        app.overlays_ui.settings_page = super::settings::SettingsPage::Account;
                                        close = true;
                                    }
                                    let (dv, _) = ui.allocate_exact_size(Vec2::new(menu_w - 16.0, 9.0), Sense::hover());
                                    ui.painter().hline((dv.left() + 8.0)..=(dv.right() - 8.0), dv.center().y, Stroke::new(1.0_f32, super::theme::border_subtle().gamma_multiply(0.85)));
                                }
                                if super::widgets::cmd_row_svg(ui, "gear", crate::i18n::t(crate::i18n::Key::Settings), false).clicked() {
                                    app.overlays_ui.settings_open = true;
                                    close = true;
                                }
                                if super::widgets::cmd_row_svg(ui, "template", "Manage Notebook Templates", false).clicked() {
                                    app.library_ui.section = LibrarySection::Marketplace;
                                    close = true;
                                }
                                if super::widgets::cmd_row_svg(ui, "grid", "Custom Paper Templates\u{2026}", false).clicked() {
                                    app.custom_tpl.open = true;
                                    close = true;
                                }
                                if app.library_ui.section == LibrarySection::Documents {
                                    let on = crate::appearance::show_matrix_bg();
                                    let label = if on { "Hide the Matrix trail" } else { "Show the Matrix trail" };
                                    if super::widgets::cmd_row_svg(ui, "eye", label, false).clicked() {
                                        crate::appearance::update(|a| a.show_matrix_bg = !on);
                                        close = true;
                                    }
                                }
                                if super::widgets::cmd_row_svg(ui, "cloud", "Cloud & Backup", false).clicked() {
                                    app.overlays_ui.settings_open = true;
                                    app.overlays_ui.settings_page = super::settings::SettingsPage::Backup;
                                    close = true;
                                }
                                if super::widgets::cmd_row_svg(ui, "trash", "Recycling Bin", false).clicked() {
                                    app.library_ui.section = LibrarySection::Trash;
                                    close = true;
                                }
                                let (dv, _) = ui.allocate_exact_size(Vec2::new(menu_w - 16.0, 9.0), Sense::hover());
                                ui.painter().hline((dv.left() + 8.0)..=(dv.right() - 8.0), dv.center().y, Stroke::new(1.0_f32, super::theme::border_subtle().gamma_multiply(0.85)));
                                if super::widgets::cmd_row_svg(ui, "book", "Questions & Answers", false).clicked() {
                                    super::help_faqs::open();
                                    close = true;
                                }
                                if super::widgets::cmd_row_svg(ui, "info", "About", false).clicked() {
                                    app.overlays_ui.settings_open = true;
                                    app.overlays_ui.settings_page = super::settings::SettingsPage::Main;
                                    close = true;
                                }
                            });
                        });
                        super::motion::pop_layer(ui.ctx(), area.response.layer_id, egui::Id::unique("account_menu_enter"), Pos2::new(if rtl { pos.x } else { pos.x + menu_w }, pos.y), 0.9);
                        let clicked_away = super::motion::pressed_outside(ui.ctx(), &area.response) && !avr.hovered();
                        if close || clicked_away || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                            ui.ctx().data_mut(|d| d.insert_temp(acct_id, false));
                        }
                    }
                    ui.add_space(8.0);
                    // Search is an icon that opens a field (also keyboard-accessible via Ctrl+F or `/`).
                    let sid = egui::Id::unique("library_search_open");
                    let mut open: bool = ui.data(|d| d.get_temp(sid)).unwrap_or(false);
                    let kb_focus_search = !ui.ctx().egui_wants_keyboard_input()
                        && ui.ctx().input(|i| {
                            (i.modifiers.command && i.key_pressed(egui::Key::F))
                                || (!i.modifiers.any() && i.key_pressed(egui::Key::Slash))
                        });
                    if kb_focus_search {
                        open = true;
                        ui.data_mut(|d| d.insert_temp(sid.with("focus"), true));
                    }
                    if open || !app.library_ui.search.is_empty() {
                        let frame = Frame::new()
                            .fill(fill_soft())
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(8, 4))
                            .stroke(Stroke::new(1.0_f32, border_subtle()));
                        frame.show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                                paint_icon(ui.painter(), r, IconKind::Search, accent_ink());
                                let te = ui.add(crate::ui::theme::line_edit(&mut app.library_ui.search).hint_text(crate::i18n::t(crate::i18n::Key::Search)).desired_width(220.0).frame(egui::Frame::NONE));
                                if ui.data_mut(|d| d.remove_temp::<bool>(sid.with("focus"))).unwrap_or(false) {
                                    te.request_focus();
                                }
                                if crate::ui::icons::dark_icon_button(ui, IconKind::Close, false, crate::i18n::say("Close search"), 24.0).clicked() {
                                    app.library_ui.search.clear();
                                    open = false;
                                }
                            });
                        });
                    } else {
                        let find = super::floating::capsule(ui, super::floating::TOP_CAPSULE, 4.0, |ui| {
                            let tip = crate::i18n::say("Search library (Ctrl+F or /)");
                            crate::ui::icons::dark_icon_button(ui, IconKind::Search, false, tip, if glass { 28.0 } else { super::floating::BUTTON })
                        });
                        if find.clicked() {
                            open = true;
                            ui.data_mut(|d| d.insert_temp(sid.with("focus"), true));
                        }
                    }
                    ui.data_mut(|d| d.insert_temp(sid, open));
                });
            });

            ui.add_space(if super::floating::on() { 0.0 } else { 12.0 });

            if app.library_ui.section == LibrarySection::StudyDecks {
                return;
            }

            // Row 2: the name of the section and where in it we are, unless they are in the first row.
            if !super::floating::on() {
                ui.horizontal_wrapped(|ui| section_title(ui, app, 38.0));
                ui.add_space(8.0);
            }

            if app.library_ui.section == LibrarySection::Marketplace {
                ui.label(RichText::new(crate::i18n::say("Notebook templates")).size(15.0).strong());
                ui.add_space(8.0);
                return;
            }
            // Row 3: GoodNotes Action Bar — Filter ("All v") on left; "+ New v" and Sort ("Date v") on right
            ui.horizontal(|ui| {
                ui.set_height(40.0);
                ui.spacing_mut().item_spacing.x = 8.0;

                // Left: Apple-style rounded Filter pill + elevated Popover with icons & checkmarks
                let glass = super::floating::on();
                if glass {
                    ui.add_space(4.0);
                }
                super::floating::capsule(ui, 36.0, 4.0, |ui| {
                let filter_id = egui::Id::unique("library_filter_popover_open");
                let filter_open = ui.ctx().data(|d| d.get_temp::<bool>(filter_id)).unwrap_or(false);
                let filter_resp = super::icons::pill_button(
                    ui,
                    Some(super::icons::IconKind::Filter),
                    crate::i18n::say(app.library_ui.filter.label()),
                    None,
                    if filter_open || app.library_ui.filter != LibraryFilter::All {
                        accent_color().gamma_multiply(0.14)
                    } else {
                        Color32::TRANSPARENT
                    },
                    // On glass only what is in use has colour.
                    if glass && app.library_ui.filter == LibraryFilter::All { text_primary() } else { accent_color() },
                );
                if filter_resp.clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(filter_id, !filter_open));
                }
                if filter_open {
                    let mut picked = false;
                    let area = egui::Area::new(filter_id.with("area")).order(egui::Order::Foreground);
                    let pop = super::dir::below(area, filter_resp.rect, 6.0)
                        .constrain_to(ui.ctx().content_rect().shrink(8.0))
                        .show(ui.ctx(), |ui| {
                            super::surfaces::frame(
                                ui,
                                14,
                                super::surfaces::Elevation::Popover,
                                Margin::same(8),
                                |ui| {
                                    super::widgets::fit_menu(ui);
                                    for (idx, (f, icon)) in [
                                        (LibraryFilter::All, IconKind::Grid),
                                        (LibraryFilter::Documents, IconKind::Page),
                                        (LibraryFilter::Folders, IconKind::Folder),
                                        (LibraryFilter::Pdfs, IconKind::Export),
                                        (LibraryFilter::Starred, IconKind::StarFilled),
                                    ]
                                    .into_iter()
                                    .enumerate()
                                    {
                                        if super::widgets::menu_item(
                                            ui,
                                            idx == 0,
                                            Some(icon),
                                            crate::i18n::say(f.label()),
                                            None,
                                            super::widgets::Trail::Check(app.library_ui.filter == f),
                                        )
                                        .clicked()
                                        {
                                            app.library_ui.filter = f;
                                            picked = true;
                                        }
                                    }
                                },
                            );
                        });
                    if picked
                        || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
                        || (pop.response.clicked_elsewhere() && !filter_resp.clicked())
                    {
                        ui.ctx().data_mut(|d| d.insert_temp(filter_id, false));
                    }
                }

                });
                if app.library_ui.section == LibrarySection::Documents {
                    if glass {
                        ui.add_space(8.0);
                    }
                    let finder_cols_id = egui::Id::unique("library_finder_columns_mode");
                    let mut finder_cols = ui.ctx().data(|d| d.get_temp::<bool>(finder_cols_id)).unwrap_or(false);
                    let mut mode: u8 = if finder_cols { 2 } else if app.library_ui.grid_view { 0 } else { 1 };
                    if super::floating::capsule(ui, 36.0, 2.0, |ui| super::widgets::segmented(ui, &mut mode, &[(0u8, crate::i18n::say("Icons")), (1u8, crate::i18n::say("List")), (2u8, "Columns")])) {
                        match mode {
                            0 => {
                                app.library_ui.grid_view = true;
                                finder_cols = false;
                            }
                            1 => {
                                app.library_ui.grid_view = false;
                                finder_cols = false;
                            }
                            _ => {
                                finder_cols = true;
                            }
                        }
                        ui.ctx().data_mut(|d| d.insert_temp(finder_cols_id, finder_cols));
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = if glass { 12.0 } else { 18.0 };
                    if glass {
                        ui.add_space(8.0);
                    }
                    super::floating::capsule(ui, 36.0, 8.0, |ui| {

                    // Far right: the (decorative) "not synced" cloud, as in the GPUI build.
                    // Zeigarnik effect: an unfinished set-up stays visible. The cloud is grey with a dot while a
                    // service chosen in Setup still waits for its sign-in, accent-coloured once saving there works.
                    let local = crate::model::storage::cache_dir();
                    let waiting = app.cloud.waiting_for_signin(&local);
                    let connected = crate::cloud::manager::Kind::ALL.iter().any(|k| app.cloud.is_connected(*k));
                    let (cr, cresp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                    super::svg_icons::paint(ui.painter(), cr, if connected { "cloud" } else { "cloud-off" }, if connected { accent_ink() } else { text_muted() });
                    if !waiting.is_empty() {
                        ui.painter().circle_filled(cr.right_top() + Vec2::new(-3.0, 4.0), 4.5, super::theme::status_warning());
                    }
                    let tip = if !waiting.is_empty() {
                        crate::i18n::fill("Waiting for you to sign in to {}", &[&(waiting.iter().map(|s| s.name()).collect::<Vec<_>>().join(", "))])
                    } else if connected {
                        crate::i18n::say("Notes are also saved to your cloud").to_string()
                    } else {
                        crate::i18n::say("Notes are saved on this computer. Add a cloud in Settings > Cloud & Sync").to_string()
                    };
                    cresp.tip(tip);
                    if !glass {
                        ui.add_space(10.0);
                        let (dv, _) = ui.allocate_exact_size(Vec2::new(1.0, 28.0), Sense::hover());
                        ui.painter().rect_filled(dv, 0.0, border_subtle());
                    }

                    let sort_resp = super::icons::pill_button(
                        ui,
                        None,
                        crate::i18n::say(app.library_ui.sort.label()),
                        Some(IconKind::ChevronDown),
                        Color32::TRANSPARENT,
                        if glass { text_primary() } else { accent_color() },
                    );
                    let sort_id = egui::Id::unique("sort_menu_open");
                    if sort_resp.clicked() {
                        let o = ui.ctx().data(|d| d.get_temp::<bool>(sort_id)).unwrap_or(false);
                        ui.ctx().data_mut(|d| d.insert_temp(sort_id, !o));
                    }
                    gpui_popover(ui, sort_id, "sort_menu_area", sort_resp.rect, |ui, close| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let row = |ui: &mut Ui, label: &str, checked: bool| {
                            super::widgets::menu_item(ui, true, None, label, None, super::widgets::Trail::Check(checked)).clicked()
                        };
                        for sort in [LibrarySort::Created, LibrarySort::Date, LibrarySort::Name, LibrarySort::Type] {
                            let label = match sort {
                                LibrarySort::Type => "Type",
                                other => crate::i18n::say(other.label()),
                            };
                            if row(ui, label, app.library_ui.sort == sort) {
                                app.library_ui.sort = sort;
                                *close = true;
                            }
                        }
                    });

                    });
                    if app.library_ui.section == LibrarySection::Trash {
                        let has_trashed = app.library.notebooks.iter().any(|n| n.trashed)
                            || app.library.folders.iter().any(|f| f.trashed);
                        let confirm_id = egui::Id::unique("confirm_empty_trash");
                        let mut just_opened_empty = false;
                        if ui
                            .add_enabled(
                                has_trashed,
                                egui::Button::new(RichText::new(crate::i18n::say("Empty")).color(if has_trashed { ACCENT_DANGER } else { text_muted() })).frame(false),
                            )
                            .clicked()
                        {
                            ui.data_mut(|d| d.insert_temp(confirm_id, true));
                            just_opened_empty = true;
                        }
                        if ui
                            .add_enabled(
                                has_trashed,
                                egui::Button::new(RichText::new(crate::i18n::say("Restore All")).color(if has_trashed { accent_ink() } else { text_muted() })).frame(false),
                            )
                            .clicked()
                        {
                            for n in app.library.notebooks.iter_mut() {
                                n.trashed = false;
                            }
                            for f in app.library.folders.iter_mut() {
                                f.trashed = false;
                            }
                            app.persist_library();
                        }
                        if ui.data(|d| d.get_temp::<bool>(confirm_id)).unwrap_or(false) {
                            let ctx = ui.ctx().clone();
                            let slider_id = egui::Id::unique("empty_trash_slide_confirm");
                            let mut confirmed = false;
                            let modal = super::surfaces::nsm_modal_raw(&ctx, egui::Id::unique("empty_trash_modal"), 88, 36, |ui| {
                                    super::surfaces::frame(ui, 16, super::surfaces::Elevation::Sheet, Margin::same(20), |ui| {
                                        ui.set_width(340.0);
                                        ui.vertical_centered(|ui| {
                                            ui.label(
                                                RichText::new(crate::i18n::say("Empty Recycling Bin?"))
                                                    .size(FONT_SHEET_TITLE)
                                                    .family(semibold_family())
                                                    .color(text_primary()),
                                            );
                                            ui.add_space(6.0);
                                            ui.label(
                                                RichText::new(crate::i18n::say("Everything in the Recycling Bin will be permanently deleted from this device. Click outside to cancel."))
                                                    .size(12.5)
                                                    .color(text_secondary()),
                                            );
                                            ui.add_space(16.0);
                                            if super::kokonut_suite::slide_to_confirm_destructive(
                                                ui,
                                                slider_id,
                                                crate::i18n::say("Slide to Empty Recycling Bin"),
                                            ) {
                                                confirmed = true;
                                            }
                                        });
                                    });
                                });
                            if confirmed {
                                empty_trash(app);
                                ctx.data_mut(|d| d.insert_temp(confirm_id, false));
                                super::kokonut_suite::reset_slide_to_confirm(&ctx, slider_id);
                            } else if !just_opened_empty && (modal.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
                                ctx.data_mut(|d| d.insert_temp(confirm_id, false));
                                super::kokonut_suite::reset_slide_to_confirm(&ctx, slider_id);
                            }
                        }
                    } else {
                        // Signature Bright Blue "+ New v" Capsule Pill
                        let new_btn_id = ui.make_persistent_id("new_menu_popup");
                        if glass {
                            ui.add_space(4.0);
                        }
                        let (kind, height) = (super::nsm::ButtonVariant::Primary, if glass { 36.0 } else { 28.0 });
                        let btn_resp = super::nsm::button(ui, "library_new", Some(IconKind::Plus), crate::i18n::say("New"), kind, height);
                        if btn_resp.double_clicked() {
                            app.create_quick_scratchpad();
                        }

                        let _ = new_btn_id;
                        let new_id = egui::Id::unique("new_menu_open");
                        if btn_resp.clicked() {
                            let o = ui.ctx().data(|d| d.get_temp::<bool>(new_id)).unwrap_or(false);
                            ui.ctx().data_mut(|d| d.insert_temp(new_id, !o));
                        }
                                        gpui_popover(ui, new_id, "new_menu_area", btn_resp.rect, |ui, close| {
                            ui.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);
                            for (svg, label, which) in [("notebook", crate::i18n::say("Notebook"), 0), ("whiteboard", "Whiteboard", 1), ("text-document", crate::i18n::say("Text Doc"), 2)] {
                                if super::widgets::cmd_row_svg(ui, svg, label, false).clicked() {
                                    *close = true;
                                    match which {
                                        0 => {
                                            app.overlays_ui.new_notebook_modal = Default::default();
                                            app.overlays_ui.new_notebook_modal.open = true;
                                        }
                                        1 => {
                                            let nb = Notebook::new_whiteboard(crate::i18n::say("Untitled Whiteboard"), app.library_ui.current_folder_id);
                                            app.create_and_open_notebook(nb, NotebookAssets::default());
                                        }
                                        _ => {
                                            let nb = Notebook::new_text_document(crate::i18n::say("Untitled Text Document"), app.library_ui.current_folder_id);
                                            app.create_and_open_notebook(nb, NotebookAssets::default());
                                        }
                                    }
                                }
                            }
                            if super::widgets::cmd_row_svg(ui, "pen", "Paste .inkside\u{2026}", false).clicked() {
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("inkside_paste_open"), true));
                                *close = true;
                            }
                            if super::widgets::cmd_row_svg(ui, "import", "Import", false).clicked() {
                                super::sheets::open_import(app, false);
                                *close = true;
                            }
                            if super::widgets::cmd_row_svg(ui, "print", "Scan", false).clicked() {
                                super::organize::scan(ui.ctx(), app);
                                *close = true;
                            }
                            if super::widgets::cmd_row_svg(ui, "export", "Convert a file", false).clicked() {
                                app.filee.open = true;
                                *close = true;
                            }
                            if super::widgets::cmd_row_svg(ui, "people", "Join a Shared Notebook\u{2026}", false).clicked() {
                                app.live.show();
                                *close = true;
                            }
                            // QuickNote: a blank notebook, open and ready to write in.
                            if super::widgets::cmd_row_svg(ui, "sticky-note", "QuickNote", false).clicked() {
                                let title = crate::i18n::fill("Quick Note {}", &[&(crate::i18n::when::kept(chrono::Local::now().naive_local(), "%-d %b, %H:%M"))]);
                                let mut nb = Notebook::new(title, app.library_ui.current_folder_id, CoverStyle::NoCover, PaperSize::A4, crate::model::document::PaperTemplate::Blank, crate::model::document::PaperTheme::White);
                                nb.workspace = app.library.active_workspace.clone();
                                app.create_and_open_notebook(nb, NotebookAssets::default());
                                *close = true;
                            }
                            if super::widgets::cmd_row_svg(ui, "star", "Study Set", false).clicked() {
                                app.library_ui.section = LibrarySection::StudyDecks;
                                *close = true;
                            }
                            // Image: a picture becomes a notebook page.
                            if super::widgets::cmd_row_svg(ui, "image", "Image", false).clicked() {
                                if let Some(path) = rfd::FileDialog::new().add_filter(crate::i18n::say("Pictures"), &["png", "jpg", "jpeg"]).pick_file() {
                                    app.import_file_from_path(path);
                                }
                                *close = true;
                            }
                            if super::widgets::cmd_row_svg(ui, "folder", "Folder", false).clicked() {
                                app.library_ui.new_folder_name.clear();
                                app.library_ui.new_folder_dialog_open = true;
                                *close = true;
                            }
                        });
                    }
                });
            });

            ui.add_space(14.0);
            });
            if app.library_ui.section == LibrarySection::StudyDecks {
                show_study_decks_view(ui, app);
                return;
            }
            if app.library_ui.section == LibrarySection::Marketplace {
                super::floating::scroll(ui, ScrollArea::vertical(), |ui| {
                    use crate::model::document::{PaperTemplate, PaperTheme};
                    let query = app.library_ui.search.trim().to_lowercase();
                    for category in crate::model::templates::TemplateCategory::ALL {
                        let choices: Vec<_> = PaperTemplate::ALL.into_iter().filter(|t| t.category() == category
                            && crate::ui::nsm::contains_ascii_ci(crate::i18n::say(t.label()), &query)).collect();
                        if choices.is_empty() { continue; }
                        widgets::section_label(ui, crate::i18n::say(category.label()));
                        let cols = ((ui.available_width() + 8.0) / 120.0).floor().max(1.0) as usize;
                        for row in choices.chunks(cols) {
                            ui.horizontal_top(|ui| {
                            for &template in row {
                                ui.allocate_ui_with_layout(Vec2::new(112.0, 152.0), Layout::top_down(Align::Min), |ui| {
                                    ui.set_width(112.0);
                                    let (rect, response) = ui.allocate_exact_size(Vec2::new(100.0, 124.0), Sense::click());
                                    super::preview::paint_template_art(ui.painter(), rect, template, PaperTheme::White, PaperSize::A4, false);
                                    let label = ui.add(egui::Label::new(crate::i18n::say(template.label())).sense(Sense::click()));
                                    if response.clicked() || label.clicked() {
                                        app.overlays_ui.new_notebook_modal = super::state::NewNotebookModal {
                                            open: true, title: crate::i18n::say(template.label()).to_owned(), template, ..Default::default()
                                        };
                                    }
                                });
                            }
                        });
                        }
                    }
                });
                return;
            }

            super::resume::on_documents(ui, app);
            app.poll_thumbs(ui.ctx());

    let ink_open_id = egui::Id::unique("inkside_paste_open");
    let ink_buf_id = egui::Id::unique("inkside_paste_buf");
    if ui.ctx().data(|d| d.get_temp::<bool>(ink_open_id)).unwrap_or(false) {
        let mut buf = ui.ctx().data(|d| d.get_temp::<String>(ink_buf_id)).unwrap_or_else(|| {
            "---\ninkside: 1\nlang: en\npaper: grid\naccent: blue\n---\n\n# Study Sheet {underline}\nPaste `.inkside` text here to generate ==editable== NoteTypeSys pen strokes.\n".into()
        });
        let mut close_modal = false;
        let modal = super::surfaces::nsm_modal_dialog(ui.ctx(), egui::Id::unique("inkside_paste_modal"), |ui| {
            ui.set_min_width(480.0);
            ui.heading(crate::i18n::say("Import .inkside as Editable Handwriting"));
            ui.weak(crate::i18n::say("Paste text in the `.inkside` format. It becomes pen strokes, highlights, tables and drawings that you can edit."));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                ui.add_sized([ui.available_width(), 280.0], egui::TextEdit::multiline(&mut buf).code_editor());
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::say("Cancel")).clicked() {
                    close_modal = true;
                }
                if ui.button(crate::i18n::say("Open .inkside file\u{2026}")).clicked()
                    && let Some(path) = rfd::FileDialog::new().add_filter(crate::i18n::say("Inkside"), &["inkside", "md", "txt"]).pick_file()
                    && let Ok(text) = std::fs::read_to_string(&path)
                {
                    buf = text;
                }
                if ui.add_enabled(!buf.trim().is_empty(), egui::Button::new(crate::i18n::say("Create Handwritten Notebook"))).clicked() {
                    let ws = app.library.active_workspace.clone();
                    let nb = crate::engine::inkside::parse_inkside_to_notebook(&buf, crate::i18n::say("Inkside Note"), app.library_ui.current_folder_id, &ws);
                    app.create_and_open_notebook(nb, NotebookAssets::default());
                    buf.clear();
                    close_modal = true;
                }
            });
        });
        if close_modal || modal.should_close() {
            ui.ctx().data_mut(|d| {
                d.insert_temp(ink_open_id, false);
                d.insert_temp(ink_buf_id, buf);
            });
        } else {
            ui.ctx().data_mut(|d| d.insert_temp(ink_buf_id, buf));
        }
    }

            // Filtered & sorted folders and documents (debounced 150 ms on typing; instant on clear/Enter).
            let raw_query = app.library_ui.search.trim();
            let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let deb_id = egui::Id::unique("notesys_library_search_debouncer");
            let query = ui.ctx().data_mut(|d| {
                let deb = d.get_temp_mut_or_default::<crate::perf::SearchDebouncer>(deb_id);
                let (eff, wait) = deb.poll(raw_query, std::time::Instant::now(), enter_pressed);
                if let Some(w) = wait {
                    crate::perf::request_repaint_after(w);
                }
                eff.to_lowercase()
            });
            let ws = app.library.active_workspace.clone();
            #[cfg(debug_assertions)]
            let use_stress = app.library_ui.stress;
            #[cfg(not(debug_assertions))]
            let use_stress = false;

            let (src_folders, src_nbs): (&[Folder], &[NotebookMeta]) = {
                #[cfg(debug_assertions)]
                if use_stress {
                    let s = stress_fixture_cached();
                    (&s.0, &s.1)
                } else {
                    (&app.library.folders, &app.library.notebooks)
                }
                #[cfg(not(debug_assertions))]
                {
                    (&app.library.folders, &app.library.notebooks)
                }
            };

            let lib_sig = {
                use std::hash::{Hash, Hasher};
                let mut h = rustc_hash::FxHasher::default();
                src_folders.len().hash(&mut h);
                src_nbs.len().hash(&mut h);
                app.library.shared_copies.len().hash(&mut h);
                for f in src_folders {
                    f.id.hash(&mut h);
                    f.name.hash(&mut h);
                    f.color.hash(&mut h);
                    f.trashed.hash(&mut h);
                    f.favorite.hash(&mut h);
                    f.parent_id.hash(&mut h);
                    f.created_at.timestamp_millis().hash(&mut h);
                }
                for n in src_nbs {
                    n.id.hash(&mut h);
                    n.title.hash(&mut h);
                    n.tags.hash(&mut h);
                    (n.kind as u8).hash(&mut h);
                    n.is_pdf_document.hash(&mut h);
                    n.trashed.hash(&mut h);
                    n.favorite.hash(&mut h);
                    n.folder_id.hash(&mut h);
                    n.bookmarked_pages.len().hash(&mut h);
                    n.modified_at.timestamp_millis().hash(&mut h);
                }
                h.finish()
            };
            let smart = app
                .organize
                .smart
                .filter(|_| app.library_ui.section == LibrarySection::Documents)
                .and_then(|id| app.library.smart_folders.iter().find(|f| f.id == id));
            let lib_sig = smart.map_or(lib_sig, |f| {
                use std::hash::{Hash, Hasher};
                let mut h = rustc_hash::FxHasher::default();
                (lib_sig, f.id, &f.words, &f.tags, f.sort as u8, f.days, f.starred).hash(&mut h);
                h.finish()
            });
            type LibCacheKey = (String, u8, u8, u8, Option<Uuid>, String, u64);
            type LibCacheVal = (LibCacheKey, std::sync::Arc<Vec<usize>>, std::sync::Arc<Vec<usize>>);
            let cache_id = egui::Id::unique("notesys_library_filtered_cache");
            let cache_key: LibCacheKey = (
                ws.clone(),
                app.library_ui.section as u8,
                app.library_ui.filter as u8,
                app.library_ui.sort as u8,
                app.library_ui.current_folder_id,
                query.clone(),
                lib_sig,
            );
            let (folder_idxs, nb_idxs): (std::sync::Arc<Vec<usize>>, std::sync::Arc<Vec<usize>>) = match ui.data(|d| d.get_temp::<LibCacheVal>(cache_id)) {
                Some((k, f_idx, n_idx)) if k == cache_key => (f_idx, n_idx),
                _ => {
                    let parsed_q = (!query.is_empty()).then(|| crate::engine::fuzzy::ParsedQuery::new(&query));
                    let mut f_idx: Vec<usize> = if matches!(app.library_ui.filter, LibraryFilter::Documents | LibraryFilter::Pdfs) {
                        Vec::new()
                    } else {
                        src_folders
                            .iter()
                            .enumerate()
                            .filter(|(_, f)| {
                                if f.workspace != ws {
                                    return false;
                                }
                                if app.library_ui.filter == LibraryFilter::Starred && !f.favorite {
                                    return false;
                                }
                                match app.library_ui.section {
                                    LibrarySection::Trash => f.trashed && crate::ui::nsm::contains_ascii_ci(&f.name, &query),
                                    LibrarySection::Favorites => !f.trashed && f.favorite && crate::ui::nsm::contains_ascii_ci(&f.name, &query),
                                    LibrarySection::Documents => {
                                        if f.trashed || smart.is_some() {
                                            return false;
                                        }
                                        if query.is_empty() {
                                            f.parent_id == app.library_ui.current_folder_id
                                        } else {
                                            parsed_q.as_ref().is_some_and(|pq| pq.match_text(&f.name).is_some())
                                        }
                                    }
                                    LibrarySection::Shared | LibrarySection::Marketplace | LibrarySection::StudyDecks | LibrarySection::Knowledge => false,
                                }
                            })
                            .map(|(i, _)| i)
                            .collect()
                    };

                    let mut n_idx: Vec<usize> = if app.library_ui.filter == LibraryFilter::Folders {
                        Vec::new()
                    } else {
                        src_nbs
                            .iter()
                            .enumerate()
                            .filter(|(_, n)| {
                                if n.workspace != ws {
                                    return false;
                                }
                                match app.library_ui.section {
                                    LibrarySection::Trash => n.trashed && crate::ui::nsm::contains_ascii_ci(&n.title, &query),
                                    LibrarySection::Favorites => {
                                        !n.trashed && (n.favorite || !n.bookmarked_pages.is_empty()) && crate::ui::nsm::contains_ascii_ci(&n.title, &query)
                                    }
                                    LibrarySection::Documents => {
                                        if n.trashed {
                                            return false;
                                        }
                                        if app.library_ui.filter == LibraryFilter::Pdfs && !n.is_pdf_document {
                                            return false;
                                        }
                                        if app.library_ui.filter == LibraryFilter::Starred && !n.favorite {
                                            return false;
                                        }
                                        if smart.is_some_and(|f| !f.holds(n, chrono::Utc::now())) {
                                            return false;
                                        }
                                        if query.is_empty() {
                                            if smart.is_some() || matches!(app.library_ui.filter, LibraryFilter::Pdfs | LibraryFilter::Starred) {
                                                true
                                            } else {
                                                n.folder_id == app.library_ui.current_folder_id
                                            }
                                        } else {
                                            // Privacy guarantee: locked notebooks never surface text/tags in global search.
                                            if n.locked {
                                                return false;
                                            }
                                            parsed_q.as_ref().is_some_and(|pq| {
                                                pq.best_match(
                                                    std::iter::once(n.title.as_str())
                                                        .chain(std::iter::once(n.search_corpus.as_str()))
                                                        .chain(n.tags.iter().map(|t| t.as_str())),
                                                )
                                                .is_some()
                                            })
                                        }
                                    }
                                    LibrarySection::Shared => !n.trashed && app.library.shared_copies.contains(&n.id) && crate::ui::nsm::contains_ascii_ci(&n.title, &query),
                                    LibrarySection::Marketplace | LibrarySection::StudyDecks | LibrarySection::Knowledge => false,
                                }
                            })
                            .map(|(i, _)| i)
                            .collect()
                    };

                    match app.library_ui.sort {
                        LibrarySort::Created => {
                            f_idx.sort_unstable_by(|&a, &b| src_folders[b].created_at.cmp(&src_folders[a].created_at));
                            n_idx.sort_unstable_by(|&a, &b| src_nbs[b].created_at.cmp(&src_nbs[a].created_at));
                        }
                        LibrarySort::Date => {
                            f_idx.sort_unstable_by(|&a, &b| src_folders[b].modified_at.cmp(&src_folders[a].modified_at));
                            n_idx.sort_unstable_by(|&a, &b| src_nbs[b].modified_at.cmp(&src_nbs[a].modified_at));
                        }
                        LibrarySort::Name => {
                            f_idx.sort_by_cached_key(|&a| src_folders[a].name.to_lowercase());
                            n_idx.sort_by_cached_key(|&a| src_nbs[a].title.to_lowercase());
                        }
                        LibrarySort::Type => {
                            f_idx.sort_unstable_by(|&a, &b| src_folders[a].name.cmp(&src_folders[b].name));
                            n_idx.sort_unstable_by_key(|&a| (src_nbs[a].is_pdf_document, src_nbs[a].kind as u8));
                        }
                    }
                    let f_arc = std::sync::Arc::new(f_idx);
                    let n_arc = std::sync::Arc::new(n_idx);
                    ui.data_mut(|d| d.insert_temp(cache_id, (cache_key, f_arc.clone(), n_arc.clone())));
                    (f_arc, n_arc)
                }
            };

            let bookmarked_entries: Vec<(Uuid, String, usize)> = if app.library_ui.section == LibrarySection::Favorites {
                let mut out = Vec::new();
                for &idx in nb_idxs.iter() {
                    let nb = &src_nbs[idx];
                    for &p in &nb.bookmarked_pages {
                        out.push((nb.id, nb.title.clone(), p));
                    }
                }
                out
            } else {
                Vec::new()
            };

            let finder_cols_id = egui::Id::unique("library_finder_columns_mode");
            let mut finder_cols = ui.ctx().data(|d| d.get_temp::<bool>(finder_cols_id)).unwrap_or(false);
            if app.library_ui.section != LibrarySection::Documents {
                finder_cols = false;
            }
            if let Some(cur_fid) = app.library_ui.current_folder_id
                && app.library_ui.section == LibrarySection::Documents
            {
                let parent = app.library.folders.iter().find(|f| f.id == cur_fid).and_then(|f| f.parent_id);
                let up = ui.small_button(crate::i18n::say("↑ Up One Folder")).tip("Go to the folder around this one. Drop things here to move them out.");
                super::library_pick::target(app, up.rect.expand(4.0), super::library_pick::Target::Folder(parent));
                if up.clicked() || (app.library_ui.pick.selected.is_empty() && super::gestures::back(ui.ctx())) {
                    app.library_ui.current_folder_id = parent;
                }
                ui.add_space(14.0);
            }

            let finder_has_any = finder_cols
                && query.is_empty()
                && (app.library.folders.iter().any(|f| !f.trashed && f.workspace == app.library.active_workspace)
                    || app.library.notebooks.iter().any(|n| !n.trashed && n.workspace == app.library.active_workspace));

            if !finder_has_any && folder_idxs.is_empty() && nb_idxs.is_empty() {
                use super::notesy::NotebroMood as Mood;
                let section = app.library_ui.section;
                let (mood, icon, head, sub, button) = if !query.is_empty() {
                    (Mood::Think, IconKind::Search, crate::i18n::say("No results"), crate::i18n::say("Try a different title, tag, or phrase."), Some(crate::i18n::say("Clear search")))
                } else if section == LibrarySection::Documents && app.library_ui.current_folder_id.is_some() {
                    (Mood::Idle, IconKind::Folder, crate::i18n::say("This folder is empty"), crate::i18n::say("Make a notebook here, or drop files and notebooks in."), Some(crate::i18n::say("New notebook")))
                } else {
                    match section {
                        LibrarySection::Shared => (Mood::Wave, IconKind::People, crate::i18n::say("Nothing shared yet"), crate::i18n::say("Notebooks that you share or that others share with you are kept here."), Some(crate::i18n::say("Go to Documents"))),
                        LibrarySection::Trash => (Mood::Nap, IconKind::Trash, crate::i18n::say("Trash is empty"), crate::i18n::say("What you delete waits here, so that you can take it back."), None),
                        LibrarySection::Favorites => (Mood::Love, IconKind::Star, crate::i18n::say("No favorites yet"), crate::i18n::say("Click the star on a notebook or a folder, and it is here at once."), Some(crate::i18n::say("Go to Documents"))),
                        _ => (Mood::Wave, IconKind::Page, crate::i18n::say("Your library starts here"), crate::i18n::say("Make a notebook, or drop a PDF, a picture or a whole folder into this window."), Some(crate::i18n::say("New notebook"))),
                    }
                };
                let path_bar_h = if section == LibrarySection::Documents { 36.0 } else { 0.0 };
                let area = ui.available_rect_before_wrap();
                super::library_pick::begin(app, area, Some(Vec::new()), 1);
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(area.width(), (area.height() - path_bar_h).max(200.0)),
                    Sense::hover(),
                );
                let picture = super::empty::Picture::Notebro(mood, icon);
                if super::empty::show_in(ui, rect, picture, head, sub, button) {
                    if !query.is_empty() {
                        app.library_ui.search.clear();
                    } else if section == LibrarySection::Documents {
                        app.overlays_ui.new_notebook_modal = Default::default();
                        app.overlays_ui.new_notebook_modal.open = true;
                    } else {
                        app.library_ui.section = LibrarySection::Documents;
                    }
                }
                if app.library_ui.section == LibrarySection::Documents {
                    super::library_finder::show_finder_path_bar(ui, app, 0, 0);
                }
                return;
            }

            let path_bar_reserve = if app.library_ui.section == LibrarySection::Documents { 32.0 } else { 0.0 };
            let scroll_max_h = if bookmarked_entries.is_empty() {
                if path_bar_reserve > 0.0 {
                    Some((ui.available_height() - path_bar_reserve).max(180.0))
                } else {
                    None
                }
            } else {
                Some((ui.available_height() - 120.0 - path_bar_reserve).max(180.0))
            };
            if finder_cols && query.is_empty() {
                super::library_finder::show_library_finder_columns(ui, app, scroll_max_h.unwrap_or((ui.available_height() - 32.0).max(220.0)));
            } else if app.library_ui.grid_view {
                show_library_grid(ui, app, &folder_idxs, &nb_idxs, use_stress, scroll_max_h);
            } else {
                show_library_list(ui, app, &folder_idxs, &nb_idxs, use_stress, scroll_max_h);
            }
            if app.library_ui.section == LibrarySection::Documents {
                super::library_finder::show_finder_path_bar(ui, app, folder_idxs.len(), nb_idxs.len());
            }
            if !bookmarked_entries.is_empty() {
                ui.add_space(16.0);
                ui.label(
                    RichText::new(crate::i18n::say("Bookmarked Pages"))
                        .size(16.0)
                        .strong()
                        .color(text_primary()),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for (nb_id, title, page_idx) in bookmarked_entries {
                        if ui
                            .button(crate::i18n::fill("{} — Page {}", &[&title, &(page_idx + 1)]))
                            .clicked()
                        {
                            app.open_notebook_by_id(nb_id, Some(page_idx));
                        }
                    }
                });
            }
        });

    // Modals: New Folder, Edit Folder (Name + Color), Rename, Move Notebook, Move Folder, New Notebook
    show_new_folder_modal(ctx, app);
    super::library_finder::show_edit_folder_modal(ctx, app);
    show_rename_modal(ctx, app);
    show_lock_modal(ctx, app);
    show_move_modal(ctx, app);
    super::library_finder::show_move_folder_modal(ctx, app);
    show_new_notebook_modal(ctx, app);
    show_cover_modal(ctx, app);
    show_trash_confirm_modal(ctx, app);
    super::library_pick::end(ctx, app);
    super::library_finder::poll_background_zip_export(ctx, app);
    super::library_finder::show_quick_look_peek(ctx, app);
}

/// A GPUI-style popover: white card, 16 px corners, soft shadow, `pad` inside, its right edge 24 px
/// from the window's right edge. Opens and closes through the bool stored under `open_id`.
pub(super) fn gpui_popover(
    ui: &mut Ui,
    open_id: egui::Id,
    area_id: &str,
    opener: Rect,
    add: impl FnOnce(&mut Ui, &mut bool),
) {
    gpui_popover_ex(ui, open_id, area_id, (opener, false), add)
}

/// As [`gpui_popover`]; with `close_on_click` any click inside the card closes it (menus of plain rows).
pub(super) fn gpui_popover_ex(
    ui: &mut Ui,
    open_id: egui::Id,
    area_id: &str,
    opener_click: (Rect, bool),
    add: impl FnOnce(&mut Ui, &mut bool),
) {
    const PAD: f32 = 4.0;
    // How large it was a frame ago. It fades in, so nobody sees the first one.
    let area_key = egui::Id::unique(area_id);
    let size = ui.ctx().memory(|m| m.area_rect(area_key));
    let (width, est_h) = size.map_or((200.0, 400.0), |r| (r.width(), r.height()));
    let (opener, close_on_click) = opener_click;
    let is_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(open_id))
        .unwrap_or(false);
    let pop_t = super::motion::tween(
        ui.ctx(),
        open_id.with("pop_t"),
        is_open as u8 as f32,
        if is_open { 0.14 } else { 0.10 },
        super::motion::EASE_OUT,
    );
    if !is_open && pop_t <= 0.02 {
        return;
    }
    if is_open {
        super::widgets::note_open_menu(ui.ctx());
    }
    let screen = ui.ctx().content_rect();
    let anchored_right = area_id == "nbmenu_area";
    let pos = if anchored_right {
        const GAP: f32 = 6.0;
        const MARGIN: f32 = 12.0;
        let (after, before) = (opener.right() + GAP, opener.left() - GAP - width);
        let x = if crate::i18n::is_rtl() && before >= screen.left() + MARGIN {
            before
        } else if after + width > screen.right() - MARGIN {
            before.max(screen.left() + MARGIN)
        } else {
            after
        };
        let est_h = est_h.min((screen.height() - 48.0).max(160.0));
        let y = opener.top().clamp(
            screen.top() + 36.0,
            (screen.bottom() - est_h - MARGIN).max(screen.top() + 36.0),
        );
        Pos2::new(x, y)
    } else {
        let right = if crate::i18n::is_rtl() {
            opener.left() + width
        } else {
            opener.right()
        };
        let right = right.min(screen.right() - 12.0);
        Pos2::new(
            (right - width).max(screen.left() + 12.0),
            opener.bottom() + 8.0,
        )
    };
    let mut close = false;
    let area = egui::Area::new(area_key)
        .order(egui::Order::Foreground)
        .interactable(is_open)
        .fixed_pos(pos)
        .constrain_to(screen.shrink(8.0))
        .show(ui.ctx(), |ui| {
            ui.set_opacity(pop_t.clamp(0.0, 1.0));
            super::surfaces::frame(
                ui,
                12,
                super::surfaces::Elevation::Popover,
                Margin::same(PAD as i8),
                |ui| {
                    super::widgets::fit_menu(ui);
                    let top = if anchored_right { screen.top() } else { pos.y };
                    let room = (screen.bottom() - top - 2.0 * PAD - 24.0).max(160.0);
                    super::widgets::menu_body(ui, room, |ui| add(ui, &mut close));
                },
            );
        });
    let pivot = if anchored_right {
        pos
    } else {
        let far = if crate::i18n::is_rtl() { 0.0 } else { width };
        Pos2::new(pos.x + far, pos.y)
    };
    super::motion::pop_layer(
        ui.ctx(),
        area.response.layer_id,
        egui::Id::unique((area_id, "enter")),
        pivot,
        0.94,
    );
    let on_opener = ui
        .ctx()
        .pointer_interact_pos()
        .is_some_and(|p| opener.contains(p));
    let clicked_away = super::motion::pressed_outside(ui.ctx(), &area.response) && !on_opener;
    let inner_click = close_on_click
        && ui.ctx().input(|i| i.pointer.primary_clicked())
        && ui
            .ctx()
            .pointer_interact_pos()
            // The opener is excluded: on its first frame a popup's rect can cover the opener.
            .is_some_and(|p| area.response.rect.contains(p) && !opener.contains(p));
    if is_open
        && (close
            || inner_click
            || clicked_away
            || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)))
    {
        ui.ctx().data_mut(|d| d.insert_temp(open_id, false));
    }
}

/// The name of the section and, inside folders, the way back up.
fn section_title(ui: &mut Ui, app: &mut NoteSysApp, size: f32) {
    use crate::i18n::{Key, t};
    let heading = match app.library_ui.section {
        LibrarySection::Marketplace => t(Key::Marketplace),
        LibrarySection::Shared => t(Key::Shared),
        LibrarySection::Documents => t(Key::Documents),
        LibrarySection::Knowledge => t(Key::Knowledge),
        LibrarySection::Favorites => t(Key::Favorites),
        LibrarySection::Trash => t(Key::Trash),
        LibrarySection::StudyDecks => t(Key::StudyDecks),
    };
    ui.label(
        RichText::new(heading)
            .size(size)
            .strong()
            .family(super::theme::display_family())
            .color(text_primary()),
    );

    // BoardUI Breadcrumb trail when inside nested folders
    if app.library_ui.section == LibrarySection::Documents
        && app.library_ui.current_folder_id.is_some()
    {
        let crumbs =
            build_folder_breadcrumbs(&app.library.folders, app.library_ui.current_folder_id);
        let mut segs: Vec<&str> = Vec::with_capacity(crumbs.len() + 1);
        segs.push("Documents");
        for (_, fname) in &crumbs {
            segs.push(fname.as_str());
        }
        ui.add_space(12.0);
        if let Some(clicked_idx) = super::nsm::breadcrumb(ui, &segs) {
            if clicked_idx == 0 {
                app.library_ui.current_folder_id = None;
            } else if let Some((fid, _)) = crumbs.get(clicked_idx - 1) {
                app.library_ui.current_folder_id = Some(*fid);
            }
        }
    }
}

/// Padding of the main sidebar, the same on every top-level screen.
pub const SIDEBAR_W: f32 = 248.0;
pub const SIDEBAR_MARGIN: Margin = Margin {
    left: 16,
    right: 16,
    top: 24,
    bottom: 12,
};

pub enum SidebarAction {
    Settings,
    OpenDocuments,
}

/// The app name with the sidebar button. Returns `true` when the button was clicked.
pub fn sidebar_header(ui: &mut Ui) -> bool {
    if super::floating::on() {
        return glass_sidebar_header(ui);
    }
    let tgr = ui
        .horizontal(|ui| {
            ui.add_space(4.0);
            let (tg, tgr) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
            let tgr = tgr.tip("Toggle Sidebar");
            let tg_hov = motion::hover_fade(ui.ctx(), tgr.id.with("sb_hov"), tgr.hovered());
            if tgr.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if tg_hov > 0.01 {
                ui.painter().rect_filled(
                    tg,
                    CornerRadius::same(8),
                    toolbar_hover().gamma_multiply(tg_hov),
                );
            }
            paint_icon(
                ui.painter(),
                tg.shrink(7.0),
                IconKind::Sidebar,
                accent_ink(),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(crate::i18n::say("NoteTypeSys"))
                    .size(22.0)
                    .family(semibold_family())
                    .color(text_primary()),
            );
            tgr
        })
        .inner;
    tgr.clicked()
}

/// The app's sign and name in line with the icons and labels below, and the button at the end.
fn glass_sidebar_header(ui: &mut Ui) -> bool {
    let size = Vec2::new(ui.available_width(), 32.0);
    let row = ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        super::chrome::drag_top_row(ui);
        let button = crate::ui::icons::dark_icon_button(
            ui,
            IconKind::Sidebar,
            false,
            crate::i18n::say("Hide the sidebar"),
            28.0,
        );
        let sign = super::chrome::library_emblem_rect(ui.ctx().content_rect());
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::unique("titlebar_emblem_rect"), sign));
        crate::brand::paint_emblem(ui.painter(), sign, crate::ui::theme::accent_color());
        let side = if crate::i18n::is_rtl() { -20.0 } else { 20.0 };
        ui.painter().text(
            Pos2::new(sign.center().x + side, sign.center().y),
            super::dir::start(),
            crate::brand::APP_NAME,
            egui::FontId::new(16.0, semibold_family()),
            text_primary(),
        );
        button.clicked()
    });
    row.inner
}

pub fn sidebar_rule(ui: &mut Ui) {
    ui.add_space(8.0);
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(
        egui::Rangef::new(r.left() + 8.0, r.right() - 8.0),
        ui.cursor().top(),
        Stroke::new(1.0_f32, border_subtle()),
    );
    ui.add_space(8.0);
}

/// What the shared sidebar footer needs from the app. Knowledge draws it without reading documents.
#[derive(Clone, Copy)]
pub struct SidebarFooter {
    open_docs: usize,
}

impl SidebarFooter {
    pub fn new(app: &NoteSysApp) -> Self {
        Self {
            open_docs: app.open_docs.len(),
        }
    }

    pub fn height(self) -> f32 {
        (if super::floating::on() { 50.0 } else { 114.0 })
            + if self.open_docs > 0 { 48.0 } else { 0.0 }
    }

    pub fn show(self, ui: &mut Ui) -> Option<SidebarAction> {
        if super::floating::on() {
            super::theme::on_bar(ui, |ui| sidebar_footer(ui, self.open_docs))
        } else {
            sidebar_footer(ui, self.open_docs)
        }
    }
}

/// Theme, help and settings buttons, laid out bottom-up above Notesy's corner.
fn sidebar_footer(ui: &mut Ui, open_docs: usize) -> Option<SidebarAction> {
    let mut action = None;
    // Interactive animated Notesy docks in the bottom-left screen corner (ui::notesy).
    ui.add_space(if super::floating::on() { 0.0 } else { 72.0 });
    // Centered bottom utility bar inside the sidebar
    let row = Vec2::new(ui.available_width(), 30.0);
    ui.allocate_ui_with_layout(row, Layout::top_down(Align::Center), |ui| {
        let bar_w = 188.0_f32.min(ui.available_width());
        ui.allocate_ui_with_layout(
            Vec2::new(bar_w, 30.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let dark_now = super::theme::is_dark();
                let _ = super::magic_ui::animated_theme_toggler(
                    ui,
                    egui::Id::unique("library_sidebar_theme_switch"),
                    dark_now,
                    false,
                );
                // In a language with long words for them, a question mark does.
                let font = egui::FontId::proportional(12.5);
                let wide = |t: &str| {
                    let text = crate::i18n::say(t).to_owned();
                    let painter = ui.painter();
                    painter
                        .layout_no_wrap(text, font.clone(), Color32::BLACK)
                        .size()
                        .x
                        + 25.0
                };
                let fits = wide("FAQs") + wide("Keys") + 84.0 <= bar_w;
                if super::nsm::button(
                    ui,
                    "lib_faqs",
                    None,
                    if fits { crate::i18n::say("FAQs") } else { "?" },
                    super::nsm::ButtonVariant::Ghost,
                    28.0,
                )
                .tip("Searchable FAQs & Help")
                .clicked()
                {
                    super::help_faqs::open();
                }
                if super::nsm::button(
                    ui,
                    "lib_keys",
                    None,
                    crate::i18n::say("Keys"),
                    super::nsm::ButtonVariant::Ghost,
                    28.0,
                )
                .tip("Keyboard shortcuts (Ctrl+/)")
                .clicked()
                {
                    super::shortcuts::open(ui.ctx());
                }
                if super::nsm::button(
                    ui,
                    "lib_settings",
                    Some(IconKind::Gear),
                    "",
                    super::nsm::ButtonVariant::Secondary,
                    28.0,
                )
                .tip("Open Settings")
                .clicked()
                {
                    action = Some(SidebarAction::Settings);
                }
            },
        );
    });
    ui.add_space(8.0);
    if open_docs > 0 {
        if super::widgets::full_width_button(
            ui,
            Some(IconKind::Page),
            &crate::i18n::fmt_open_tabs(open_docs),
            true,
            false,
        )
        .clicked()
        {
            action = Some(SidebarAction::OpenDocuments);
        }
        ui.add_space(8.0);
    }
    action
}

fn sidebar_nav_item(
    ui: &mut Ui,
    icon: IconKind,
    label: &str,
    active: bool,
    badge_count: Option<usize>,
    on_click: impl FnOnce(bool),
) -> Rect {
    let resp = super::nsm::nav_item(ui, ("lib_nav", label), icon, label, active, badge_count);
    on_click(resp.clicked());
    resp.rect
}

pub(super) fn build_folder_breadcrumbs(
    folders: &[Folder],
    current: Option<Uuid>,
) -> Vec<(Uuid, String)> {
    let mut chain = Vec::new();
    let mut cursor = current;
    let mut guard = 0;
    while let Some(id) = cursor {
        guard += 1;
        if guard > 32 {
            break;
        }
        if let Some(f) = folders.iter().find(|x| x.id == id) {
            chain.push((f.id, f.name.clone()));
            cursor = f.parent_id;
        } else {
            break;
        }
    }
    chain.reverse();
    chain
}
