//! Modular Library Screen for NoteTypeSys.
//!
//! - [`cards`]: grid/list views, document & folder cards, thumbnails, and context menus
//! - [`ops`]: non-blocking archive metadata patches, duplication, conversion, and Recycling Bin ops
//! - [`modals`]: cover picker, destructive slide-to-delete confirm, lock, rename, move, and creation sheets

mod cards;
mod modals;
mod ops;

pub(crate) use cards::{friendly_date, friendly_date_on};
pub(crate) use ops::patch_notebook_archive_async;

use crate::model::archive::NotebookAssets;
use crate::model::document::CoverStyle;
use crate::model::document::Notebook;
use crate::model::document::PaperSize;
use crate::model::library::Folder;
use crate::model::library::NotebookMeta;
use crate::ui::icons::IconKind;
use crate::ui::icons::dark_icon_button;
use crate::ui::icons::paint_icon;
use crate::ui::motion;
use crate::ui::state::AppScreen;
use crate::ui::state::LibraryFilter;
use crate::ui::state::LibrarySection;
use crate::ui::state::LibrarySort;
use crate::ui::state::NoteSysApp;
use crate::ui::state::RightDrawer;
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
use modals::show_library_settings_drawer;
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

pub fn show_library_screen(ctx: &egui::Context, app: &mut NoteSysApp) {
    super::chrome::show_library_titlebar(ctx);
    let section = app.library_ui.section;
    if section == LibrarySection::Knowledge {
        egui::TopBottomPanel::top("suite_navigation")
            .frame(
                Frame::new()
                    .fill(bg_library_sidebar())
                    .inner_margin(Margin::symmetric(16, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    widgets::segmented(
                        ui,
                        &mut app.library_ui.section,
                        &[
                            (LibrarySection::Documents, "Library"),
                            (LibrarySection::Knowledge, "Knowledge"),
                        ],
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let dark_now = super::theme::is_dark();
                        let _ = super::magic_ui::animated_theme_toggler(
                            ui,
                            egui::Id::new("knowledge_topbar_theme_switch"),
                            dark_now,
                            true,
                        );
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(bg_library_main())
                    .inner_margin(Margin::ZERO),
            )
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    let fade = super::nsm::motion::section_fade_alpha(
                        ui.ctx(),
                        egui::Id::new("notesys_suite_nav"),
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
            egui::SidePanel::right("library_sidebar")
        } else {
            egui::SidePanel::left("library_sidebar")
        };
        side_panel
            .exact_width(248.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(bg_library_sidebar())
                    .stroke(Stroke::new(1.0_f32, border_subtle()))
                    .inner_margin(Margin {
                        left: 16,
                        right: 16,
                        top: 24,
                        bottom: 12,
                    }),
            )
            .show(ctx, |ui| {
                ui.add_space(0.0);
                let tgr = ui
                    .horizontal(|ui| {
                        ui.add_space(4.0);
                        let (tg, tgr) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                        let tgr = tgr.on_hover_text("Toggle Sidebar");
                        let tg_hov = motion::hover_fade(ctx, tgr.id.with("sb_hov"), tgr.hovered());
                        if tgr.hovered() {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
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
                            accent_color(),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("NoteTypeSys")
                                .size(22.0)
                                .family(semibold_family())
                                .color(text_primary()),
                        );
                        tgr
                    })
                    .inner;
                if tgr.clicked() {
                    app.library_ui.sidebar_open = false;
                }
                ui.add_space(12.0);
                if super::nsm::search_trigger(ui, "lib_quick_search", "Quick Search…", "Ctrl+K")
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
                    IconKind::Folder,
                    crate::i18n::t(crate::i18n::Key::Documents),
                    app.library_ui.section == LibrarySection::Documents,
                    Some(docs_count),
                    |clicked| {
                        if clicked {
                            app.library_ui.section = LibrarySection::Documents;
                        }
                    },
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
                ui.add_space(8.0);
                let div_rect = ui.available_rect_before_wrap();
                ui.painter().hline(
                    egui::Rangef::new(div_rect.left() + 8.0, div_rect.right() - 8.0),
                    ui.cursor().top(),
                    Stroke::new(1.0_f32, border_subtle()),
                );
                ui.add_space(8.0);
                sidebar_nav_item(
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
                sidebar_nav_item(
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

                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    // Interactive animated Notesy docks in the bottom-left screen corner (ui::notesy).
                    ui.add_space(72.0);
                    // Centered bottom utility bar inside the sidebar
                    ui.vertical_centered(|ui| {
                        let bar_w = 188.0_f32.min(ui.available_width());
                        ui.allocate_ui_with_layout(
                            Vec2::new(bar_w, 30.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let dark_now = super::theme::is_dark();
                                let _ = super::magic_ui::animated_theme_toggler(
                                    ui,
                                    egui::Id::new("library_sidebar_theme_switch"),
                                    dark_now,
                                    false,
                                );
                                if super::nsm::button(
                                    ui,
                                    "lib_faqs",
                                    None,
                                    "FAQs",
                                    super::nsm::ButtonVariant::Ghost,
                                    28.0,
                                )
                                .on_hover_text("Searchable FAQs & Help")
                                .clicked()
                                {
                                    super::help_faqs::open();
                                }
                                if super::nsm::button(
                                    ui,
                                    "lib_keys",
                                    None,
                                    "Keys",
                                    super::nsm::ButtonVariant::Ghost,
                                    28.0,
                                )
                                .on_hover_text("Keyboard shortcuts (Ctrl+/)")
                                .clicked()
                                {
                                    super::advanced_modals::open_keybindings();
                                }
                                if super::nsm::button(
                                    ui,
                                    "lib_settings",
                                    Some(IconKind::Gear),
                                    "",
                                    super::nsm::ButtonVariant::Secondary,
                                    28.0,
                                )
                                .on_hover_text("Open Settings")
                                .clicked()
                                {
                                    app.overlays_ui.settings_open = true;
                                }
                            },
                        );
                    });
                    ui.add_space(8.0);
                    if !app.open_docs.is_empty() {
                        if super::widgets::full_width_button(
                            ui,
                            Some(IconKind::Page),
                            &crate::i18n::fmt_open_tabs(app.open_docs.len()),
                            true,
                            false,
                        )
                        .clicked()
                        {
                            app.screen = AppScreen::Workspace;
                        }
                        ui.add_space(8.0);
                    }
                });
            });
    }

    // Optional Right Settings Drawer (matching Screenshot 4)
    if app.split_ui.right_drawer == RightDrawer::Settings {
        show_library_settings_drawer(ctx, app);
    }

    // Content insets are inside the library view so its background fills the available panel.
    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(bg_library_main())
                .inner_margin(Margin { left: 25, right: 24, top: 26, bottom: 8 }),
        )
        .show(ctx, |ui| {
            if app.library_ui.section == LibrarySection::Documents {
                super::matrix_bg::paint_documents_matrix_bg(ui.ctx(), ui.painter(), ui.max_rect());
            }
            let panel_top = ui.max_rect().top() - 26.0;
            // Row 1: Top Utility Row (Sidebar Toggle + Rounded Capsule Search + View toggle + Settings)
            ui.horizontal(|ui| {
                ui.set_height(48.0);
                ui.spacing_mut().item_spacing.x = 8.0;
                let (tg, tgr) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
                if !app.library_ui.sidebar_open {
                    let tgr = tgr.on_hover_text("Toggle Sidebar");
                    let tg_hov = motion::hover_fade(ctx, tgr.id.with("sb_open_hov"), tgr.hovered());
                    if tgr.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if tg_hov > 0.01 {
                        ui.painter().rect_filled(tg.shrink(4.0), CornerRadius::same(8), toolbar_hover().gamma_multiply(tg_hov));
                    }
                    paint_icon(ui.painter(), tg.shrink(1.0), IconKind::Sidebar, accent_color());
                    if tgr.clicked() {
                        app.library_ui.sidebar_open = true;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Account avatar (green "N") opens the account menu, as in the GPUI build.
                    let (av, avr) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
                    let initial = app.account_ui.account.as_ref().map(|a| a.initial()).unwrap_or('N');
                    super::onboarding::paint_avatar(ui.painter(), av.center(), 19.0, app.account_ui.avatar_tex.as_ref(), initial);
                    let acct_id = egui::Id::new("account_menu_open");
                    if avr.clicked() {
                        let open = ui.ctx().data(|d| d.get_temp::<bool>(acct_id)).unwrap_or(false);
                        ui.ctx().data_mut(|d| d.insert_temp(acct_id, !open));
                    }
                    if ui.ctx().data(|d| d.get_temp::<bool>(acct_id)).unwrap_or(false) {
                        // GPUI popover: 380 wide, 24 px from the right edge, 78 px below the window top.
                        let screen = ui.ctx().screen_rect();
                        let menu_w = 316.0;
                        let pos = Pos2::new(screen.right() - 24.0 - menu_w, panel_top + 78.0);
                        let mut close = false;
                        let area = egui::Area::new(egui::Id::new("account_menu_area")).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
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
                                    super::onboarding::paint_avatar(ui.painter(), c, 20.0, app.account_ui.avatar_tex.as_ref(), acct.initial());
                                    ui.painter().text(Pos2::new(c.x + 32.0, hr.center().y - 9.0), egui::Align2::LEFT_CENTER, &acct.name, egui::FontId::new(15.0, super::theme::semibold_family()), super::theme::text_primary());
                                    ui.painter().text(Pos2::new(c.x + 32.0, hr.center().y + 11.0), egui::Align2::LEFT_CENTER, format!("@{}", acct.username), egui::FontId::proportional(12.5), super::theme::text_muted());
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
                                if super::widgets::cmd_row_svg(ui, "book", "User Guide", false).clicked() {
                                    app.overlays_ui.settings_open = true;
                                    close = true;
                                }
                                if super::widgets::cmd_row_svg(ui, "info", "About", false).clicked() {
                                    app.overlays_ui.settings_open = true;
                                    close = true;
                                }
                            });
                        });
                        super::motion::pop_layer(ui.ctx(), area.response.layer_id, egui::Id::new("account_menu_enter"), Pos2::new(pos.x + menu_w, pos.y), 0.9);
                        let clicked_away = ui.ctx().input(|i| i.pointer.any_pressed()) && !avr.hovered() && ui.ctx().pointer_interact_pos().is_some_and(|p| !area.response.rect.contains(p));
                        if close || clicked_away || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                            ui.ctx().data_mut(|d| d.insert_temp(acct_id, false));
                        }
                    }
                    ui.add_space(23.0);
                    // Search is an icon that opens a field (also keyboard-accessible via Ctrl+F or `/`).
                    let sid = egui::Id::new("library_search_open");
                    let mut open: bool = ui.data(|d| d.get_temp(sid)).unwrap_or(false);
                    let kb_focus_search = !ui.ctx().wants_keyboard_input()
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
                                paint_icon(ui.painter(), r, IconKind::Search, accent_color());
                                let te = ui.add(egui::TextEdit::singleline(&mut app.library_ui.search).hint_text(crate::i18n::t(crate::i18n::Key::Search)).desired_width(220.0).frame(false));
                                if ui.data_mut(|d| d.remove_temp::<bool>(sid.with("focus"))).unwrap_or(false) {
                                    te.request_focus();
                                }
                                if crate::ui::icons::dark_icon_button(ui, IconKind::Close, false, "Close search", 24.0).clicked() {
                                    app.library_ui.search.clear();
                                    open = false;
                                }
                            });
                        });
                    } else {
                        let (sr, srr) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                        paint_icon(ui.painter(), sr, IconKind::Search, accent_color());
                        if srr.on_hover_text("Search").clicked() {
                            open = true;
                            ui.data_mut(|d| d.insert_temp(sid.with("focus"), true));
                        }
                    }
                    ui.data_mut(|d| d.insert_temp(sid, open));
                });
            });

            ui.add_space(12.0);

            if app.library_ui.section == LibrarySection::StudyDecks {
                show_study_decks_view(ui, app);
                return;
            }

            // Row 2: Bold GoodNotes Section Heading & Breadcrumbs
            ui.horizontal_wrapped(|ui| {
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
                ui.add_space(0.0);
                ui.label(
                    RichText::new(heading)
                        .size(38.0)
                        .strong()
                        .family(super::theme::display_family())
                        .color(text_primary()),
                );

                // BoardUI Breadcrumb trail when inside nested folders
                if app.library_ui.section == LibrarySection::Documents && app.library_ui.current_folder_id.is_some() {
                    let crumbs = build_folder_breadcrumbs(&app.library.folders, app.library_ui.current_folder_id);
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
            });

            ui.add_space(8.0);

            if app.library_ui.section == LibrarySection::Marketplace {
                ui.label(RichText::new("Notebook templates").size(15.0).strong());
                ui.add_space(8.0);
                ScrollArea::vertical().show(ui, |ui| {
                    use crate::model::document::{PaperTemplate, PaperTheme};
                    let query = app.library_ui.search.trim().to_lowercase();
                    for category in crate::model::templates::TemplateCategory::ALL {
                        let choices: Vec<_> = PaperTemplate::ALL.into_iter().filter(|t| t.category() == category
                            && t.label().to_lowercase().contains(&query)).collect();
                        if choices.is_empty() { continue; }
                        widgets::section_label(ui, category.label());
                        let cols = ((ui.available_width() + 8.0) / 120.0).floor().max(1.0) as usize;
                        for row in choices.chunks(cols) {
                            ui.horizontal_top(|ui| {
                            for &template in row {
                                ui.allocate_ui_with_layout(Vec2::new(112.0, 152.0), Layout::top_down(Align::Min), |ui| {
                                    ui.set_width(112.0);
                                    let (rect, response) = ui.allocate_exact_size(Vec2::new(100.0, 124.0), Sense::click());
                                    super::preview::paint_template_art(ui.painter(), rect, template, PaperTheme::White, PaperSize::A4, false);
                                    let label = ui.add(egui::Label::new(template.label()).sense(Sense::click()));
                                    if response.clicked() || label.clicked() {
                                        app.overlays_ui.new_notebook_modal = super::state::NewNotebookModal {
                                            open: true, title: template.label().to_owned(), template, ..Default::default()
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
            // BoardUI Import Dropzone: highlights during OS file drag-over or when Documents is empty.
            let is_dragging_files = !app.import_ui.drop_hover.is_empty();
            let active_ws_empty = app.library_ui.section == LibrarySection::Documents
                && app.library_ui.current_folder_id.is_none()
                && !app.library.notebooks.iter().any(|n| !n.trashed && n.workspace == app.library.active_workspace);
            if is_dragging_files || active_ws_empty {
                let drop_headline = if is_dragging_files {
                    "Drop files to import into NoteTypeSys"
                } else {
                    "Drag and drop PDFs or notebooks here, or click to import"
                };
                let drop_hint = if is_dragging_files {
                    "Supports .notes, .notesysnote, PDF, Markdown, DOCX, and images"
                } else {
                    "100% local-first — files stay in Documents\\NoteTypeSys"
                };
                if super::nsm::dropzone(ui, "lib_import_dropzone", drop_headline, drop_hint, is_dragging_files).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Documents & Media", &["pdf", "notes", "notesysnote", "md", "docx", "png", "jpg", "jpeg"])
                        .pick_file()
                {
                    app.import_file_from_path(path);
                }
                ui.add_space(8.0);
            }

            // Quick-start workflow strip on Documents home: Open PDF, New Note, Recent files, optional Profile/Tour.
            if app.library_ui.section == LibrarySection::Documents && app.library_ui.current_folder_id.is_none() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if super::icons::pill_button(ui, Some(IconKind::Import), "Open PDF", None, accent_color(), Color32::WHITE)
                        .on_hover_text("Open a local PDF directly for offline markup")
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("PDF & Documents", &["pdf", "notes", "notesysnote", "png", "jpg", "jpeg"])
                            .pick_file()
                    {
                        app.import_file_from_path(path);
                    }
                    if super::icons::pill_button(ui, Some(IconKind::Plus), "New Note", None, fill_soft(), text_primary())
                        .on_hover_text("Create and open a blank notebook immediately")
                        .clicked()
                    {
                        app.create_quick_scratchpad();
                    }
                    let recents: Vec<(Uuid, String)> = app
                        .library
                        .notebooks
                        .iter()
                        .filter(|n| !n.trashed && n.workspace == app.library.active_workspace)
                        .take(3)
                        .map(|n| (n.id, n.title.clone()))
                        .collect();
                    if !recents.is_empty() {
                        ui.menu_button("Recent ▾", |ui| {
                            for (rid, rtitle) in &recents {
                                if ui.button(rtitle).clicked() {
                                    app.open_notebook_by_id(*rid, None);
                                    ui.close_menu();
                                }
                            }
                        });
                    }
                    if app.account_ui.account.is_none() {
                        let dismissed_id = egui::Id::new("profile_hint_dismissed");
                        let dismissed = ui.data(|d| d.get_temp::<bool>(dismissed_id)).unwrap_or(false);
                        if !dismissed {
                            if ui.small_button("Set up profile / Tour").clicked() {
                                app.account_ui.onboarding = super::onboarding::Onboarding { done: false, ..Default::default() };
                            }
                            if ui.small_button("×").on_hover_text("Hide setup hint").clicked() {
                                ui.data_mut(|d| d.insert_temp(dismissed_id, true));
                            }
                        }
                    }
                });
                ui.add_space(6.0);
            }

            // Row 3: GoodNotes Action Bar — Filter ("All v") on left; "+ New v" and Sort ("Date v") on right
            ui.horizontal(|ui| {
                ui.set_height(40.0);
                ui.spacing_mut().item_spacing.x = 8.0;

                // Left: Filter pill (All / Documents / Folders)
                let filter_popup_id = ui.make_persistent_id("library_filter_popup");
                let filter_resp = super::icons::pill_button(
                    ui,
                    Some(super::icons::IconKind::Filter),
                    app.library_ui.filter.label(),
                    None,
                    Color32::TRANSPARENT,
                    accent_color(),
                );
                if filter_resp.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(filter_popup_id));
                }
                egui::popup_below_widget(
                    ui,
                    filter_popup_id,
                    &filter_resp,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        ui.set_min_width(136.0);
                        for f in [LibraryFilter::All, LibraryFilter::Documents, LibraryFilter::Folders] {
                            if ui.selectable_label(app.library_ui.filter == f, f.label()).clicked() {
                                app.library_ui.filter = f;
                            }
                        }
                    },
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;

                    // Far right: the (decorative) "not synced" cloud, as in the GPUI build.
                    // Zeigarnik effect: an unfinished set-up stays visible. The cloud is grey with a dot while a
                    // service chosen in Setup still waits for its sign-in, accent-coloured once saving there works.
                    let local = dirs::data_local_dir().unwrap_or_default().join("NoteTypeSys");
                    let waiting = app.cloud.waiting_for_signin(&local);
                    let connected = crate::cloud::manager::Kind::ALL.iter().any(|k| app.cloud.is_connected(*k));
                    let (cr, cresp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                    super::svg_icons::paint_named(ui.painter(), cr, if connected { "cloud" } else { "cloud_off" }, if connected { accent_color() } else { text_muted() });
                    if !waiting.is_empty() {
                        ui.painter().circle_filled(cr.right_top() + Vec2::new(-3.0, 4.0), 4.5, super::theme::status_warning());
                    }
                    let tip = if !waiting.is_empty() {
                        format!("Waiting for you to sign in to {}", waiting.iter().map(|s| s.name()).collect::<Vec<_>>().join(", "))
                    } else if connected {
                        "Notes are also saved to your cloud".to_string()
                    } else {
                        "Notes are saved on this computer. Add a cloud in Settings > Cloud & Sync".to_string()
                    };
                    cresp.on_hover_text(tip);
                    ui.add_space(10.0);
                    let (dv, _) = ui.allocate_exact_size(Vec2::new(1.0, 28.0), Sense::hover());
                    ui.painter().rect_filled(dv, 0.0, border_subtle());
                    // Rightmost: view and sort menu (Grid / List, then sort order), as in GoodNotes.
                    let sort_popup_id = ui.make_persistent_id("library_sort_popup");
                    let sort_resp = dark_icon_button(
                        ui,
                        if app.library_ui.grid_view { IconKind::Grid } else { IconKind::List },
                        false,
                        "View and sort",
                        44.0,
                    );
                    let _ = sort_popup_id;
                    let sort_id = egui::Id::new("sort_menu_open");
                    if sort_resp.clicked() {
                        let o = ui.ctx().data(|d| d.get_temp::<bool>(sort_id)).unwrap_or(false);
                        ui.ctx().data_mut(|d| d.insert_temp(sort_id, !o));
                    }
                    // GPUI popover: 280 wide, 196 px below the window top.
                    gpui_popover(ui, sort_id, "sort_menu_area", (280.0, panel_top + 196.0, 0.0), sort_resp.rect, |ui, close| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let gap = |ui: &mut Ui| {
                            let (dv, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 9.0), Sense::hover());
                            ui.painter().hline(
                                (dv.left() + 14.0)..=(dv.right() - 14.0),
                                dv.center().y,
                                Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.85)),
                            );
                        };
                        // (label, left check, trailing svg)
                        let row = |ui: &mut Ui, label: &str, checked: bool, trailing: Option<(&'static str, f32)>| -> bool {
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 49.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(r, 0.0, if super::theme::is_dark() { Color32::from_white_alpha(14) } else { Color32::from_black_alpha(10) });
                            }
                            let col = text_primary();
                            if checked {
                                super::svg_icons::paint_named(ui.painter(), Rect::from_center_size(Pos2::new(r.left() + 25.0, r.center().y), Vec2::splat(18.0)), "check", col);
                            }
                            ui.painter().text(Pos2::new(r.left() + 50.0, r.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(17.0), text_primary());
                            if let Some((name, size)) = trailing {
                                super::svg_icons::paint_named(ui.painter(), Rect::from_center_size(Pos2::new(r.right() - 27.0, r.center().y), Vec2::splat(size)), name, col);
                            }
                            resp.clicked()
                        };
                        let finder_cols_id = egui::Id::new("library_finder_columns_mode");
                        let finder_cols = ui.ctx().data(|d| d.get_temp::<bool>(finder_cols_id)).unwrap_or(true);
                        if row(ui, "Icons (Grid)", app.library_ui.grid_view && !finder_cols, Some(("grid", 22.0))) {
                            app.library_ui.grid_view = true;
                            ui.ctx().data_mut(|d| d.insert_temp(finder_cols_id, false));
                            *close = true;
                        }
                        if row(ui, "List", !app.library_ui.grid_view && !finder_cols, Some(("list", 22.0))) {
                            app.library_ui.grid_view = false;
                            ui.ctx().data_mut(|d| d.insert_temp(finder_cols_id, false));
                            *close = true;
                        }
                        if row(ui, "Columns (Finder)", finder_cols, Some(("sidebar", 20.0))) {
                            ui.ctx().data_mut(|d| d.insert_temp(finder_cols_id, true));
                            *close = true;
                        }
                        gap(ui);
                        for sort in [LibrarySort::Created, LibrarySort::Date, LibrarySort::Name, LibrarySort::Type] {
                            let label = match sort {
                                LibrarySort::Type => "Type",
                                other => other.label(),
                            };
                            let trailing = if sort == LibrarySort::Date && app.library_ui.sort == sort { Some(("chevron_down", 18.0)) } else { None };
                            if row(ui, label, app.library_ui.sort == sort, trailing) {
                                app.library_ui.sort = sort;
                                *close = true;
                            }
                        }
                    });

                    if app.library_ui.section == LibrarySection::Trash {
                        let has_trashed = app.library.notebooks.iter().any(|n| n.trashed)
                            || app.library.folders.iter().any(|f| f.trashed);
                        let confirm_id = egui::Id::new("confirm_empty_trash");
                        let mut just_opened_empty = false;
                        if ui
                            .add_enabled(
                                has_trashed,
                                egui::Button::new(RichText::new("Empty").color(if has_trashed { ACCENT_DANGER } else { text_muted() })).frame(false),
                            )
                            .clicked()
                        {
                            ui.data_mut(|d| d.insert_temp(confirm_id, true));
                            just_opened_empty = true;
                        }
                        if ui
                            .add_enabled(
                                has_trashed,
                                egui::Button::new(RichText::new("Restore All").color(if has_trashed { accent_color() } else { text_muted() })).frame(false),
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
                            let slider_id = egui::Id::new("empty_trash_slide_confirm");
                            let mut confirmed = false;
                            let modal = super::surfaces::nsm_modal_raw(&ctx, egui::Id::new("empty_trash_modal"), 88, 36, |ui| {
                                    super::surfaces::frame(ui, 16, super::surfaces::Elevation::Sheet, Margin::same(20), |ui| {
                                        ui.set_width(340.0);
                                        ui.vertical_centered(|ui| {
                                            ui.label(
                                                RichText::new("Empty Recycling Bin?")
                                                    .size(FONT_SHEET_TITLE)
                                                    .family(semibold_family())
                                                    .color(text_primary()),
                                            );
                                            ui.add_space(6.0);
                                            ui.label(
                                                RichText::new("Everything in the Recycling Bin will be permanently deleted from this device. Click outside to cancel.")
                                                    .size(12.5)
                                                    .color(text_secondary()),
                                            );
                                            ui.add_space(16.0);
                                            if super::kokonut_suite::slide_to_confirm_destructive(
                                                ui,
                                                slider_id,
                                                "Slide to Empty Recycling Bin",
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
                        let btn_resp = super::icons::pill_button(
                            ui,
                            Some(super::icons::IconKind::Plus),
                            "New",
                            None,
                            accent_color(),
                            Color32::WHITE,
                        );
                        if btn_resp.double_clicked() {
                            app.create_quick_scratchpad();
                        }

                        let _ = new_btn_id;
                        let new_id = egui::Id::new("new_menu_open");
                        if btn_resp.clicked() {
                            let o = ui.ctx().data(|d| d.get_temp::<bool>(new_id)).unwrap_or(false);
                            ui.ctx().data_mut(|d| d.insert_temp(new_id, !o));
                        }
                        // GPUI popover: 360 wide, 196 px below the window top, 24 px from the right.
                        gpui_popover(ui, new_id, "new_menu_area", (300.0, panel_top + 196.0, 0.0), btn_resp.rect, |ui, close| {
                            ui.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);
                            for (svg, label, which) in [("notebook", "Notebook", 0), ("whiteboard", "Whiteboard", 1), ("text_doc", "Text Doc", 2)] {
                                if super::widgets::cmd_row_svg(ui, svg, label, false).clicked() {
                                    *close = true;
                                    match which {
                                        0 => {
                                            app.overlays_ui.new_notebook_modal = Default::default();
                                            app.overlays_ui.new_notebook_modal.open = true;
                                        }
                                        1 => {
                                            let nb = Notebook::new_whiteboard("Untitled Whiteboard", app.library_ui.current_folder_id);
                                            app.create_and_open_notebook(nb, NotebookAssets::default());
                                        }
                                        _ => {
                                            let nb = Notebook::new_text_document("Untitled Text Document", app.library_ui.current_folder_id);
                                            app.create_and_open_notebook(nb, NotebookAssets::default());
                                        }
                                    }
                                }
                            }
                            if super::widgets::cmd_row_svg(ui, "pen", "Paste .inkside\u{2026}", false).clicked() {
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("inkside_paste_open"), true));
                                *close = true;
                            }
                            if super::widgets::cmd_row_svg(ui, "import", "Import", false).clicked() {
                                super::sheets::open_import(app, false);
                                *close = true;
                            }
                            if super::widgets::cmd_row_svg(ui, "export", "Convert a file", false).clicked() {
                                app.filee.open = true;
                                *close = true;
                            }
                            if super::widgets::cmd_row_svg(ui, "book", "Knowledge", false).clicked() {
                                app.library_ui.section = LibrarySection::Knowledge;
                                *close = true;
                            }
                            // QuickNote: a blank notebook, open and ready to write in.
                            if super::widgets::cmd_row_svg(ui, "sticky", "QuickNote", false).clicked() {
                                let title = format!("Quick Note {}", chrono::Local::now().format("%-d %b, %H:%M"));
                                let mut nb = Notebook::new(title, app.library_ui.current_folder_id, CoverStyle::NoCover, PaperSize::A4, crate::model::document::PaperTemplate::Blank, crate::model::document::PaperTheme::White);
                                nb.workspace = app.library.active_workspace.clone();
                                app.create_and_open_notebook(nb, NotebookAssets::default());
                                *close = true;
                            }
                            if super::widgets::cmd_row_svg(ui, "star_outline", "Study Set", false).clicked() {
                                app.library_ui.section = LibrarySection::StudyDecks;
                                *close = true;
                            }
                            // Image: a picture becomes a notebook page.
                            if super::widgets::cmd_row_svg(ui, "image", "Image", false).clicked() {
                                if let Some(path) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg"]).pick_file() {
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

            app.poll_thumbs(ui.ctx());

    let ink_open_id = egui::Id::new("inkside_paste_open");
    let ink_buf_id = egui::Id::new("inkside_paste_buf");
    if ui.ctx().data(|d| d.get_temp::<bool>(ink_open_id)).unwrap_or(false) {
        let mut buf = ui.ctx().data(|d| d.get_temp::<String>(ink_buf_id)).unwrap_or_else(|| {
            "---\ninkside: 1\nlang: en\npaper: grid\naccent: blue\n---\n\n# Study Sheet {underline}\nPaste `.inkside` text here to generate ==editable== NoteTypeSys pen strokes.\n".into()
        });
        let mut close_modal = false;
        let modal = super::surfaces::nsm_modal_dialog(ui.ctx(), egui::Id::new("inkside_paste_modal"), |ui| {
            ui.set_min_width(480.0);
            ui.heading("Import .inkside as Editable Handwriting");
            ui.weak("Paste `.inkside` markup (from ChatGPT, Claude, or a local file) to generate editable pen strokes, highlights, tables, and drawings.");
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                ui.add_sized([ui.available_width(), 280.0], egui::TextEdit::multiline(&mut buf).code_editor());
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    close_modal = true;
                }
                if ui.button("Open .inkside file\u{2026}").clicked()
                    && let Some(path) = rfd::FileDialog::new().add_filter("Inkside", &["inkside", "md", "txt"]).pick_file()
                    && let Ok(text) = std::fs::read_to_string(&path)
                {
                    buf = text;
                }
                if ui.add_enabled(!buf.trim().is_empty(), egui::Button::new("Create Handwritten Notebook")).clicked() {
                    let ws = app.library.active_workspace.clone();
                    let nb = crate::engine::inkside::parse_inkside_to_notebook(&buf, "Inkside Note", app.library_ui.current_folder_id, &ws);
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
            let deb_id = egui::Id::new("notesys_library_search_debouncer");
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
            type LibCacheKey = (String, u8, u8, u8, Option<Uuid>, String, u64);
            type LibCacheVal = (LibCacheKey, std::sync::Arc<Vec<usize>>, std::sync::Arc<Vec<usize>>);
            let cache_id = egui::Id::new("notesys_library_filtered_cache");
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
                    let mut f_idx: Vec<usize> = if app.library_ui.filter == LibraryFilter::Documents {
                        Vec::new()
                    } else {
                        src_folders
                            .iter()
                            .enumerate()
                            .filter(|(_, f)| {
                                if f.workspace != ws {
                                    return false;
                                }
                                match app.library_ui.section {
                                    LibrarySection::Trash => f.trashed && f.name.to_lowercase().contains(&query),
                                    LibrarySection::Favorites => !f.trashed && f.favorite && f.name.to_lowercase().contains(&query),
                                    LibrarySection::Documents => {
                                        if f.trashed {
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
                                    LibrarySection::Trash => n.trashed && n.title.to_lowercase().contains(&query),
                                    LibrarySection::Favorites => {
                                        !n.trashed && (n.favorite || !n.bookmarked_pages.is_empty()) && n.title.to_lowercase().contains(&query)
                                    }
                                    LibrarySection::Documents => {
                                        if n.trashed {
                                            return false;
                                        }
                                        if query.is_empty() {
                                            n.folder_id == app.library_ui.current_folder_id
                                        } else {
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
                                    LibrarySection::Shared => !n.trashed && app.library.shared_copies.contains(&n.id) && n.title.to_lowercase().contains(&query),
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

            let finder_cols_id = egui::Id::new("library_finder_columns_mode");
            let mut finder_cols = ui.ctx().data(|d| d.get_temp::<bool>(finder_cols_id)).unwrap_or(false);
            if app.library_ui.section == LibrarySection::Documents {
                ui.horizontal(|ui| {
                    let mut mode: u8 = if finder_cols { 2 } else if app.library_ui.grid_view { 0 } else { 1 };
                    if super::widgets::segmented(ui, &mut mode, &[(0u8, "Icons"), (1u8, "List"), (2u8, "Columns")]) {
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
                    if let Some(cur_fid) = app.library_ui.current_folder_id {
                        ui.add_space(8.0);
                        if ui.small_button("↑ Up One Folder").on_hover_text("Go to parent folder").clicked() {
                            let parent = app.library.folders.iter().find(|f| f.id == cur_fid).and_then(|f| f.parent_id);
                            app.library_ui.current_folder_id = parent;
                        }
                    }
                });
                ui.add_space(6.0);
            } else {
                finder_cols = false;
            }

            let finder_has_any = finder_cols
                && query.is_empty()
                && (app.library.folders.iter().any(|f| !f.trashed && f.workspace == app.library.active_workspace)
                    || app.library.notebooks.iter().any(|n| !n.trashed && n.workspace == app.library.active_workspace));

            if !finder_has_any && folder_idxs.is_empty() && nb_idxs.is_empty() {
                let (head, sub) = if !query.is_empty() {
                    ("No results", "Try a different title, tag, or phrase.")
                } else if app.library_ui.section == LibrarySection::Documents && app.library_ui.current_folder_id.is_some() {
                    ("This folder is empty", "Add a notebook, subfolder, or move documents here.")
                } else {
                    match app.library_ui.section {
                        LibrarySection::Shared => ("Want to share a document?", "Export a notebook to send it to someone."),
                        LibrarySection::Trash => ("Recycling Bin is Empty", ""),
                        LibrarySection::Favorites => ("Find things quicker with Favorites", "Simply tap the star on a document to add it here."),
                        _ => ("Ready to fill your library with life?", "Add a notebook, import a document, or create a folder to get started."),
                    }
                };
                let path_bar_h = if app.library_ui.section == LibrarySection::Documents { 36.0 } else { 0.0 };
                let area = ui.available_rect_before_wrap();
                let (rect, _) = ui.allocate_exact_size(
                    Vec2::new(area.width(), (area.height() - path_bar_h).max(200.0)),
                    Sense::hover(),
                );
                let cy = rect.top() + (rect.height() - 120.0) * 0.5;
                let top = cy - 125.0;
                let cx = rect.center().x;
                super::svg_icons::paint_named(ui.painter(), Rect::from_center_size(Pos2::new(cx, top + 75.0), Vec2::splat(150.0)), "notebook", text_muted());
                ui.painter().text(Pos2::new(cx, top + 233.0), egui::Align2::CENTER_CENTER, head, egui::FontId::new(17.0, super::theme::semibold_family()), text_primary());
                if !sub.is_empty() {
                    ui.painter().text(Pos2::new(cx, top + 275.0), egui::Align2::CENTER_CENTER, sub, egui::FontId::proportional(17.0), text_secondary());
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
                    RichText::new("Bookmarked Pages")
                        .size(16.0)
                        .strong()
                        .color(text_primary()),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for (nb_id, title, page_idx) in bookmarked_entries {
                        if ui
                            .button(format!("{} \u{2014} Page {}", title, page_idx + 1))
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
    super::library_finder::poll_background_zip_export(ctx, app);
    super::library_finder::show_quick_look_peek(ctx, app);
}

/// A GPUI-style popover: white card, 16 px corners, soft shadow, `pad` inside, its right edge 24 px
/// from the window's right edge. Opens and closes through the bool stored under `open_id`.
pub(super) fn gpui_popover(
    ui: &mut Ui,
    open_id: egui::Id,
    area_id: &str,
    geom: (f32, f32, f32),
    opener: Rect,
    add: impl FnOnce(&mut Ui, &mut bool),
) {
    gpui_popover_ex(ui, open_id, area_id, geom, (opener, false), add)
}

/// As [`gpui_popover`]; with `close_on_click` any click inside the card closes it (menus of plain rows).
pub(super) fn gpui_popover_ex(
    ui: &mut Ui,
    open_id: egui::Id,
    area_id: &str,
    geom: (f32, f32, f32),
    opener_click: (Rect, bool),
    add: impl FnOnce(&mut Ui, &mut bool),
) {
    let (width, top, pad) = geom;
    let (opener, close_on_click) = opener_click;
    if !ui
        .ctx()
        .data(|d| d.get_temp::<bool>(open_id))
        .unwrap_or(false)
    {
        return;
    }
    let screen = ui.ctx().screen_rect();
    let anchored_right = area_id == "nbmenu_area";
    let pos = if anchored_right {
        const GAP: f32 = 6.0;
        const MARGIN: f32 = 12.0;
        let mut x = opener.right() + GAP;
        if x + width > screen.right() - MARGIN {
            x = (opener.left() - GAP - width).max(screen.left() + MARGIN);
        }
        let est_h = 480.0_f32.min((screen.height() - 48.0).max(160.0));
        let y = opener.top().clamp(
            screen.top() + 36.0,
            (screen.bottom() - est_h - MARGIN).max(screen.top() + 36.0),
        );
        Pos2::new(x, y)
    } else {
        Pos2::new(screen.right() - 24.0 - width, top)
    };
    let mut close = false;
    let area = egui::Area::new(egui::Id::new(area_id))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .constrain_to(screen.shrink(8.0))
        .show(ui.ctx(), |ui| {
            super::surfaces::frame(
                ui,
                16,
                super::surfaces::Elevation::Popover,
                Margin::same(pad as i8),
                |ui| {
                    ui.set_width(width - 2.0 * pad);
                    if anchored_right {
                        let max_height = (screen.height() - 2.0 * pad - 24.0).max(160.0);
                        ScrollArea::vertical()
                            .id_salt(area_id)
                            .max_height(max_height)
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                            )
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                add(ui, &mut close);
                            });
                    } else {
                        let max_height = (screen.bottom() - pos.y - 2.0 * pad - 12.0).max(160.0);
                        ScrollArea::vertical()
                            .id_salt(area_id)
                            .max_height(max_height)
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                            )
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                add(ui, &mut close);
                            });
                    }
                },
            );
        });
    let pivot = if anchored_right {
        pos
    } else {
        Pos2::new(pos.x + width, pos.y)
    };
    super::motion::pop_layer(
        ui.ctx(),
        area.response.layer_id,
        egui::Id::new((area_id, "enter")),
        pivot,
        0.94,
    );
    let clicked_away = ui.ctx().input(|i| i.pointer.any_pressed())
        && ui
            .ctx()
            .pointer_interact_pos()
            .is_some_and(|p| !area.response.rect.contains(p) && !opener.contains(p));
    let inner_click = close_on_click
        && ui.ctx().input(|i| i.pointer.primary_clicked())
        && ui
            .ctx()
            .pointer_interact_pos()
            .is_some_and(|p| area.response.rect.contains(p));
    if close || inner_click || clicked_away || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
    {
        ui.ctx().data_mut(|d| d.insert_temp(open_id, false));
    }
}

fn sidebar_nav_item(
    ui: &mut Ui,
    icon: IconKind,
    label: &str,
    active: bool,
    badge_count: Option<usize>,
    on_click: impl FnOnce(bool),
) {
    let resp = super::nsm::nav_item(ui, ("lib_nav", label), icon, label, active, badge_count);
    super::kit_widgets::track_tooltip(&resp, label);
    on_click(resp.clicked());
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
