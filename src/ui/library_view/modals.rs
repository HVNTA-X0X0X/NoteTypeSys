//! Library modals, settings drawer, and destructive Recycling Bin confirmation.

use super::ops::delete_notebook_forever;
use super::ops::patch_notebook_archive_async;
use super::ops::set_notebook_cover;
use crate::engine::windows_hello;
use crate::model::archive::NotebookAssets;
use crate::model::archive::notebook_archive_path;
use crate::model::document::CoverStyle;
use crate::model::document::Notebook;
use crate::model::document::PaperSize;
use crate::ui::spoken::Tip as _;
use crate::ui::state::LockMode;
use crate::ui::state::NoteSysApp;
use crate::ui::theme::*;
use egui::Align;
use egui::Color32;
use egui::CornerRadius;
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
use uuid::Uuid;

/// A row of small colour dots for the cover presets (right-to-left layout aware), plus a custom colour.
pub(super) fn cover_dots(ui: &mut Ui, cover: &mut CoverStyle) {
    for style in CoverStyle::ALL.into_iter().rev() {
        let (c, _) = style.colors();
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
        ui.painter().circle_filled(r.center(), 10.0, c.to_egui());
        ui.painter().circle_stroke(
            r.center(),
            10.0,
            Stroke::new(1.0_f32, Color32::from_black_alpha(40)),
        );
        if *cover == style {
            ui.painter()
                .circle_stroke(r.center(), 13.0, Stroke::new(2.0_f32, accent_color()));
        }
        if resp.tip(crate::i18n::say(style.label())).clicked() {
            *cover = style;
        }
    }
}

/// The "Change Cover" sheet opened from a card's menu.
pub(crate) fn show_cover_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    let key = egui::Id::unique("cover_edit_target");
    let Some((id, mut cover)) = ctx.data(|d| d.get_temp::<(Uuid, CoverStyle)>(key)) else {
        return;
    };
    let mut apply = false;
    let out = crate::ui::widgets::sheet(
        ctx,
        "cover_sheet",
        "Notebook Color",
        "Done",
        520.0,
        420.0,
        |ui| {
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 190.0), Sense::hover());
            let (c, edge) = cover.colors();
            let body = Rect::from_center_size(rect.center(), Vec2::new(118.0, 160.0));
            ui.painter().rect_filled(
                body,
                CornerRadius {
                    nw: 6,
                    sw: 6,
                    ne: 4,
                    se: 4,
                },
                c.to_egui(),
            );
            ui.painter().rect_filled(
                Rect::from_min_size(
                    Pos2::new(body.right() - 19.0, body.top()),
                    Vec2::new(7.0, body.height()),
                ),
                0.0,
                edge.to_egui(),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                for style in CoverStyle::ALL {
                    let (c, _) = style.colors();
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
                    ui.painter().circle_filled(r.center(), 16.0, c.to_egui());
                    ui.painter().circle_stroke(
                        r.center(),
                        16.0,
                        Stroke::new(1.0_f32, Color32::from_black_alpha(40)),
                    );
                    if cover == style {
                        ui.painter().circle_stroke(
                            r.center(),
                            19.0,
                            Stroke::new(2.5_f32, accent_color()),
                        );
                    }
                    if resp.tip(crate::i18n::say(style.label())).clicked() {
                        cover = style;
                    }
                }
            });
            let (mut bg, mut accent) = cover.colors();
            if crate::ui::preview::color_pair(
                ui,
                crate::i18n::say("Background"),
                &mut bg,
                crate::i18n::say("Spine"),
                &mut accent,
            ) {
                cover = CoverStyle::Custom {
                    background: bg,
                    accent,
                };
            }
        },
    );
    apply |= out.done;
    ctx.data_mut(|d| d.insert_temp(key, (id, cover)));
    if apply {
        set_notebook_cover(app, id, cover);
    }
    if out.done || out.cancel {
        ctx.data_mut(|d| d.remove::<(Uuid, CoverStyle)>(key));
    }
}

#[derive(Clone, Debug)]
pub(super) enum TrashDeleteTarget {
    Notebook {
        id: Uuid,
        title: String,
        card_rect: Option<Rect>,
    },
    Folder {
        id: Uuid,
        title: String,
    },
}

pub(super) fn request_trash_delete(ctx: &egui::Context, target: TrashDeleteTarget) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("trash_confirm_delete_target"), target));
}

pub(super) fn show_trash_confirm_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    let key = egui::Id::unique("trash_confirm_delete_target");
    let Some(target) = ctx.data(|d| d.get_temp::<TrashDeleteTarget>(key)) else {
        return;
    };
    let (title_text, kind_label) = match &target {
        TrashDeleteTarget::Notebook { title, .. } => (title.as_str(), "notebook"),
        TrashDeleteTarget::Folder { title, .. } => (title.as_str(), "folder"),
    };
    let mut close = false;
    let mut confirmed = false;

    let modal = crate::ui::surfaces::nsm_modal_raw(
        ctx,
        egui::Id::unique("trash_slide_delete_modal"),
        84,
        36,
        |ui| {
            crate::ui::surfaces::frame(
                ui,
                16,
                crate::ui::surfaces::Elevation::Sheet,
                Margin::same(20),
                |ui| {
                    ui.set_width(340.0);
                    ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(crate::i18n::say("Delete Permanently"))
                            .size(FONT_SHEET_TITLE)
                            .family(semibold_family())
                            .color(text_primary()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(crate::i18n::fill("This {kind_label} (“{title_text}”) will be permanently removed and cannot be recovered.", &[&kind_label, &title_text]))
                        .size(FONT_SUBTITLE)
                        .color(text_muted()),
                    );
                    ui.add_space(16.0);
                    let hold_id = egui::Id::unique("trash_permanent_hold_delete");
                    let danger = crate::ui::theme::ACCENT_DANGER;
                    confirmed = crate::ui::nsm::hold_button(ui, hold_id, crate::i18n::say("Hold to delete for good"), danger);
                });
                },
            );
        },
    );

    if modal.should_close() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }

    if confirmed {
        match target {
            TrashDeleteTarget::Notebook {
                id,
                title,
                card_rect,
            } => {
                if let Some(rect) = card_rect {
                    crate::ui::dust::scatter(ctx, egui::Id::unique(id), rect);
                }
                delete_notebook_forever(app, id);
                app.notify(crate::i18n::fill(
                    "Permanently deleted “{title}”",
                    &[&title],
                ));
            }
            TrashDeleteTarget::Folder { id, title } => {
                app.library.folders.retain(|x| x.id != id);
                app.persist_library();
                app.notify(crate::i18n::fill(
                    "Permanently deleted “{title}”",
                    &[&title],
                ));
            }
        }
        ctx.data_mut(|d| {
            d.remove::<TrashDeleteTarget>(key);
            d.remove::<notesys_design_system::kokonut::HoldButtonState>(egui::Id::unique(
                "trash_permanent_hold_delete",
            ));
        });
        crate::ui::kokonut_suite::reset_slide_to_confirm(
            ctx,
            egui::Id::unique("trash_permanent_delete_slider"),
        );
    } else if close {
        ctx.data_mut(|d| {
            d.remove::<TrashDeleteTarget>(key);
            d.remove::<notesys_design_system::kokonut::HoldButtonState>(egui::Id::unique(
                "trash_permanent_hold_delete",
            ));
        });
        crate::ui::kokonut_suite::reset_slide_to_confirm(
            ctx,
            egui::Id::unique("trash_permanent_delete_slider"),
        );
    }
}

pub(crate) fn show_new_folder_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !app.library_ui.new_folder_dialog_open {
        return;
    }
    // GoodNotes' folder palette: three rows of swatches.
    const FOLDER_COLORS: [[u8; 3]; 15] = [
        [56, 182, 230],
        [22, 125, 197],
        [52, 120, 246],
        [88, 86, 214],
        [175, 82, 222],
        [255, 45, 146],
        [235, 87, 87],
        [255, 149, 0],
        [255, 204, 0],
        [140, 198, 63],
        [52, 199, 89],
        [0, 199, 190],
        [142, 142, 147],
        [99, 99, 102],
        [28, 28, 30],
    ];
    let mut focus_field = false;
    let out = crate::ui::widgets::sheet(
        ctx,
        "new_folder_sheet",
        "New Folder",
        "Done",
        420.0,
        520.0,
        |ui| {
            ui.vertical_centered(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(110.0, 92.0), Sense::hover());
                crate::ui::icons::paint_folder_art(
                    ui.painter(),
                    rect,
                    app.library_ui.new_folder_color,
                );
                ui.add_space(8.0);
                let te = ui.add(
                    crate::ui::theme::line_edit(&mut app.library_ui.new_folder_name)
                        .hint_text(crate::i18n::say("Untitled"))
                        .desired_width(260.0)
                        .align(egui::Align2::CENTER_CENTER),
                );
                let focus_once_id = egui::Id::unique("new_folder_focused_once");
                if !ui
                    .ctx()
                    .data(|d| d.get_temp::<bool>(focus_once_id).unwrap_or(false))
                {
                    te.request_focus();
                    ui.ctx().data_mut(|d| d.insert_temp(focus_once_id, true));
                }
                focus_field = !te.has_focus();
            });
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(14.0, 12.0);
                ui.add_space(24.0);
                for c in FOLDER_COLORS {
                    let (r, sw) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                    ui.painter().circle_filled(
                        r.center(),
                        10.0,
                        crate::ui::folder_3d_peek::srgb_opaque(c),
                    );
                    if app.library_ui.new_folder_color == c {
                        ui.painter().circle_stroke(
                            r.center(),
                            13.0,
                            Stroke::new(2.0_f32, accent_color()),
                        );
                    }
                    if sw.clicked() {
                        app.library_ui.new_folder_color = c;
                    }
                }
            });
        },
    );
    let _ = focus_field;
    if out.done || ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
        let name = app.library_ui.new_folder_name.clone();
        app.create_folder(name);
        app.library_ui.new_folder_dialog_open = false;
        ctx.data_mut(|d| d.remove::<bool>(egui::Id::unique("new_folder_focused_once")));
    } else if out.cancel {
        app.library_ui.new_folder_dialog_open = false;
        ctx.data_mut(|d| d.remove::<bool>(egui::Id::unique("new_folder_focused_once")));
    }
}

pub(crate) fn show_lock_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some(mut st) = app.overlays_ui.lock_prompt.clone() else {
        return;
    };
    let title = app
        .library
        .notebooks
        .iter()
        .find(|m| m.id == st.id)
        .map(|m| m.title.clone())
        .unwrap_or_default();
    let master_set = app.master.is_set();
    // First lock ever: the same sheet creates the master password (Password, Repeat, Hint).
    let creating = matches!(st.mode, LockMode::Set) && !master_set;
    let changing = matches!(st.mode, LockMode::Change);
    let (heading, done_label) = match st.mode {
        LockMode::Unlock { .. } => (crate::i18n::say("Unlock Notebook"), "Unlock"),
        LockMode::Set if creating => (
            crate::i18n::say("Password Protection"),
            crate::i18n::say("Continue"),
        ),
        LockMode::Set => (crate::i18n::say("Add Lock"), "Lock"),
        LockMode::Remove => (crate::i18n::say("Remove Lock"), crate::i18n::say("Confirm")),
        LockMode::Change => (
            crate::i18n::say("Change Password"),
            crate::i18n::say("Change"),
        ),
    };
    let err_gen_id = egui::Id::unique("lock_err_gen");
    let prev_err_id = egui::Id::unique("lock_prev_err");
    let prev_err: String = ctx.data(|d| d.get_temp(prev_err_id)).unwrap_or_default();
    let mut err_gen: u64 = ctx.data(|d| d.get_temp(err_gen_id)).unwrap_or(0);
    if !st.error.is_empty() && st.error != prev_err {
        err_gen = err_gen.wrapping_add(1).max(1);
        ctx.data_mut(|d| {
            d.insert_temp(err_gen_id, err_gen);
            d.insert_temp(prev_err_id, st.error.clone());
        });
    } else if st.error.is_empty() && !prev_err.is_empty() {
        ctx.data_mut(|d| d.insert_temp(prev_err_id, String::new()));
    }
    let shake_dx = if !st.error.is_empty() {
        crate::ui::motion::shake_offset(ctx, egui::Id::unique("lock_sheet_shake"), err_gen)
    } else {
        0.0
    };
    let mut submit = false;
    let mut from_hello = false;
    let hello = matches!(st.mode, LockMode::Unlock { .. })
        && app.master.privacy().windows_hello
        && windows_hello::is_ready();
    // It asks by itself when the sheet opens, and again with the button.
    let asked = egui::Id::unique("lock_hello_for");
    let mut ask = hello && ctx.data(|d| d.get_temp(asked)) != Some(st.id);
    if hello {
        match windows_hello::answer() {
            Some(Ok(password)) => {
                st.pw = password;
                (submit, from_hello) = (true, true);
            }
            Some(Err(e)) => st.error = e,
            None => {}
        }
    }
    let out = crate::ui::widgets::sheet(
        ctx,
        "lock_sheet",
        heading,
        done_label,
        380.0,
        400.0,
        |ui| {
            // A wrong password shakes the form.
            let form = ui.available_rect_before_wrap();
            let form = form.translate(egui::vec2(shake_dx, 0.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(form), |ui| {
            ui.label(egui::RichText::new(&title).color(text_primary()).strong());
            ui.add_space(6.0);
            // Only until something has the focus, or nobody could get to the next field.
            let mut focus = ctx.memory(|m| m.focused().is_none());
            let show_pw_id = egui::Id::unique("lock_prompt_show_pw_inline");
            let mut show_pw = ctx
                .data(|d| d.get_temp::<bool>(show_pw_id))
                .unwrap_or(false);
            let new_password = if creating { crate::i18n::say("Password") } else { "New password" };
            let mut field = |ui: &mut Ui, label: &str, buf: &mut String, password: bool| {
                ui.label(label);
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - if password { 32.0 } else { 0.0 }).max(150.0);
                    let te = ui.add(
                        crate::ui::theme::line_edit(buf)
                            .password(password && !show_pw)
                            .desired_width(w),
                    );
                    if focus {
                        te.request_focus();
                        focus = false;
                    }
                    if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    if password {
                        // Tab goes from field to field, so this one takes no part in it.
                        let (btn_r, btn_resp) =
                            ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::CLICK);
                        crate::ui::live_icons::paint(
                            ui,
                            show_pw_id,
                            btn_r,
                            if show_pw { "read-only" } else { "eye" },
                            text_secondary(),
                        );
                        if btn_resp
                            .tip(if show_pw {
                                crate::i18n::say("Hide password")
                            } else {
                                crate::i18n::say("Show password")
                            })
                            .clicked()
                        {
                            show_pw = !show_pw;
                            ctx.data_mut(|d| d.insert_temp(show_pw_id, show_pw));
                        }
                    }
                });
                if label == new_password {
                    crate::ui::password::meter(ui, buf, ui.available_width());
                }
                ui.add_space(4.0);
            };
            if creating {
                ui.label(
                    egui::RichText::new(crate::i18n::say("Lock your documents"))
                        .size(15.0)
                        .strong(),
                );
                ui.label(egui::RichText::new(crate::i18n::say("This password protects every document you lock. If you forget it, locked documents cannot be recovered.")).size(11.5).color(text_secondary()));
                ui.add_space(6.0);
            }
            if changing {
                field(ui, crate::i18n::say("Current password"), &mut st.old, true);
                field(ui, crate::i18n::say("New password"), &mut st.pw, true);
                field(ui, crate::i18n::say("Repeat password"), &mut st.pw2, true);
                field(ui, crate::i18n::say("Password hint (optional)"), &mut st.hint, false);
            } else if creating {
                field(ui, crate::i18n::say("Password"), &mut st.pw, true);
                field(ui, crate::i18n::say("Repeat password"), &mut st.pw2, true);
                field(
                    ui,
                    crate::i18n::say("Password hint (shown after 3 failed attempts, optional)"),
                    &mut st.hint,
                    false,
                );
            } else {
                let label = if matches!(st.mode, LockMode::Unlock { .. }) {
                    crate::i18n::say("Enter your password")
                } else {
                    crate::i18n::say("Password")
                };
                field(ui, label, &mut st.pw, true);
                if hello && crate::ui::widgets::action_button(ui, None, crate::i18n::say("Use Windows Hello"), false).clicked() {
                    ask = true;
                }
                if let Some(h) = app.master.hint_if_due() {
                    ui.label(
                        egui::RichText::new(crate::i18n::fill("Hint: {h}", &[&h]))
                            .size(12.0)
                            .color(text_secondary()),
                    );
                }
            }
            if !st.error.is_empty() {
                ui.add_space(4.0);
                ui.colored_label(ACCENT_DANGER, &st.error);
                let slices = crate::ui::motion::glitch_slices(
                    ctx,
                    egui::Id::unique("lock_glitch"),
                    err_gen,
                    ui.min_rect(),
                );
                for (slice, dx) in slices {
                    let red = ACCENT_DANGER.gamma_multiply(0.14);
                    ui.painter().rect_filled(slice.translate(egui::vec2(dx, 0.0)), 0.0, red);
                }
            }
            });
        },
    );
    if ask && !out.cancel {
        ctx.data_mut(|d| d.insert_temp(asked, st.id));
        windows_hello::ask(ctx);
    }
    if out.cancel {
        ctx.data_mut(|d| d.remove::<uuid::Uuid>(asked));
        app.overlays_ui.lock_prompt = None;
        return;
    }
    if !(out.done || submit) {
        app.overlays_ui.lock_prompt = Some(st);
        return;
    }

    let path = notebook_archive_path(st.id);
    let result: Result<(), String> = match &st.mode {
        LockMode::Set if creating => app.master.create(&st.pw, &st.pw2, &st.hint).and_then(|_| {
            crate::model::archive::lock_notes_archive(&path, &st.pw).inspect_err(|_| {
                // Do not leave a master password behind if the first notebook could not be locked.
                let _ = app.master.delete(&st.pw);
            })
        }),
        LockMode::Set => {
            if app.master.verify(&st.pw) {
                crate::model::archive::lock_notes_archive(&path, &st.pw)
            } else {
                Err(crate::model::lock::ERR_BAD_PASSWORD.into())
            }
        }
        LockMode::Unlock { .. } => {
            if !app.master.is_set() || app.master.verify(&st.pw) {
                crate::model::archive::unlock_notes_archive(&path, &st.pw).map(|_| ())
            } else {
                Err(crate::model::lock::ERR_BAD_PASSWORD.into())
            }
        }
        LockMode::Remove => {
            if app.master.verify(&st.pw) {
                crate::model::archive::remove_notes_lock(&path, &st.pw)
            } else {
                Err(crate::model::lock::ERR_BAD_PASSWORD.into())
            }
        }
        LockMode::Change => {
            let paths = app.all_notebook_paths();
            crate::model::masterlock::change_password_everywhere(
                &mut app.master,
                &paths,
                &st.old,
                &st.pw,
                &st.pw2,
                &st.hint,
            )
            .and_then(|failed| {
                if failed.is_empty() {
                    Ok(())
                } else {
                    Err(crate::i18n::fill(
                        "{} notebook(s) could not be re-encrypted",
                        &[&failed.len()],
                    ))
                }
            })
        }
    };
    match result {
        Ok(()) => {
            app.overlays_ui.lock_prompt = None;
            app.refresh_lock_meta(st.id);
            ctx.data_mut(|d| d.remove::<uuid::Uuid>(asked));
            if matches!(st.mode, LockMode::Change) {
                windows_hello::forget();
            }
            if app.master.privacy().windows_hello
                && app.master.is_set()
                && !windows_hello::is_ready()
                && windows_hello::available()
            {
                windows_hello::remember(ctx, &st.pw);
            }
            match st.mode {
                LockMode::Unlock { jump } => {
                    app.auto_lock.touch(&path);
                    app.open_notebook_by_id(st.id, jump);
                }
                LockMode::Set => {
                    app.auto_lock.touch(&path);
                    app.notify(if creating {
                        crate::i18n::say("Password Created")
                    } else {
                        crate::i18n::say("Notebook locked")
                    });
                }
                LockMode::Remove => {
                    app.auto_lock.forget(&path);
                    app.notify("Lock Removed");
                }
                LockMode::Change => app.notify("Password changed"),
            }
        }
        Err(e) => {
            if from_hello {
                windows_hello::forget();
                // The password was changed somewhere else since.
                app.notify("Windows Hello knows an old password. Enter the new one.");
            }
            st.error = e;
            st.pw = Default::default();
            st.pw2 = Default::default();
            st.old = Default::default();
            app.overlays_ui.lock_prompt = Some(st);
        }
    }
}

pub(crate) fn show_rename_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some((id, is_folder, mut buf)) = app.library_ui.rename_target.clone() else {
        return;
    };
    let mut commit = false;
    let mut cancel = false;
    let out =
        crate::ui::widgets::sheet(ctx, "rename_sheet", "Rename", "Done", 380.0, 240.0, |ui| {
            let te =
                ui.add(crate::ui::theme::line_edit(&mut buf).desired_width(ui.available_width()));
            if !te.has_focus() {
                te.request_focus();
            }
            if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                commit = true;
            }
        });
    commit |= out.done;
    cancel |= out.cancel;

    if commit {
        let trimmed = buf.trim().to_string();
        if !trimmed.is_empty() {
            if is_folder {
                if let Some(f) = app.library.folders.iter_mut().find(|x| x.id == id) {
                    f.name = trimmed;
                }
            } else {
                if let Some(n) = app.library.notebooks.iter_mut().find(|x| x.id == id) {
                    n.title = trimmed.clone();
                }
                if let Some(doc) = app.open_docs.iter_mut().find(|d| d.notebook.id == id) {
                    doc.notebook.title = trimmed;
                    doc.dirty = true;
                }
            }
            app.persist_library();
        }
        app.library_ui.rename_target = None;
    } else if cancel {
        app.library_ui.rename_target = None;
    } else {
        app.library_ui.rename_target = Some((id, is_folder, buf));
    }
}

pub(crate) fn show_move_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    let Some((nb_id, mut selected_folder)) = app.library_ui.move_target else {
        return;
    };
    let ws = app.library.active_workspace.clone();
    let mut folders: Vec<(Uuid, String)> = app
        .library
        .folders
        .iter()
        .filter(|f| f.workspace == ws && !f.trashed)
        .map(|f| {
            (
                f.id,
                crate::ui::library_finder::folder_display_path(&app.library.folders, f.id),
            )
        })
        .collect();
    folders.sort_by_cached_key(|a| a.1.to_lowercase());

    let out = crate::ui::widgets::sheet(
        ctx,
        "move_notebook_sheet",
        "Select a Location",
        "Move Here",
        340.0,
        420.0,
        |ui| {
            ui.selectable_value(
                &mut selected_folder,
                None,
                crate::i18n::say("Documents (Root)"),
            );
            for (fid, fname) in &folders {
                ui.selectable_value(&mut selected_folder, Some(*fid), fname);
            }
        },
    );
    let commit = out.done;
    let cancel = out.cancel;

    if commit {
        if let Some(nb) = app.library.notebooks.iter_mut().find(|x| x.id == nb_id) {
            nb.folder_id = selected_folder;
        }
        let mut is_open = false;
        if let Some(doc) = app.open_docs.iter_mut().find(|d| d.notebook.id == nb_id) {
            doc.notebook.folder_id = selected_folder;
            doc.dirty = true;
            is_open = true;
        }
        if !is_open {
            patch_notebook_archive_async(nb_id, move |nb| {
                nb.folder_id = selected_folder;
            });
        }
        app.persist_library();
        app.library_ui.move_target = None;
    } else if cancel {
        app.library_ui.move_target = None;
    } else {
        app.library_ui.move_target = Some((nb_id, selected_folder));
    }
}

pub(crate) fn show_new_notebook_modal(ctx: &egui::Context, app: &mut NoteSysApp) {
    if !app.overlays_ui.new_notebook_modal.open {
        return;
    }
    let mut create_clicked = false;
    let mut close_clicked = false;

    let screen = ctx.content_rect();
    let width = 760.0f32.min(screen.width() - 32.0);
    let max_h = (screen.height() - 64.0).max(320.0);
    let modal = crate::ui::surfaces::nsm_modal_raw(
        ctx,
        egui::Id::unique("new_notebook_sheet"),
        80,
        32,
        |ui| {
            crate::ui::surfaces::frame(
                ui,
                16,
                crate::ui::surfaces::Elevation::Sheet,
                Margin::symmetric(16, 12),
                |ui| {
                    ui.set_width(width - 32.0);
                    ui.horizontal(|ui| {
                        ui.set_height(34.0);
                        let header = ui.max_rect();
                        close_clicked = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(crate::i18n::say("Cancel"))
                                        .size(17.0)
                                        .color(accent_ink()),
                                )
                                .frame(false),
                            )
                            .clicked();
                        ui.painter().text(
                            header.center(),
                            egui::Align2::CENTER_CENTER,
                            crate::i18n::say("New Notebook"),
                            egui::FontId::new(17.0, semibold_family()),
                            text_primary(),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            create_clicked = ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(crate::i18n::say("Create"))
                                            .size(17.0)
                                            .color(Color32::WHITE),
                                    )
                                    .fill(accent_color())
                                    .corner_radius(CornerRadius::same(16))
                                    .min_size(Vec2::new(88.0, 32.0)),
                                )
                                .clicked();
                        });
                    });
                    ui.add_space(8.0);
                    ScrollArea::vertical()
                        .max_height(max_h.min(780.0) - 72.0)
                        .min_scrolled_height(max_h.min(780.0) - 72.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            // Room for the scroll bar.
                            ui.set_max_width(ui.available_width() - 14.0);
                            ui.horizontal_top(|ui| {
                                // Two previews that double as the Cover / Paper tabs (GPUI layout).
                                let tab_id = egui::Id::unique("nb_tab");
                                let mut tab: u8 = ui.data(|d| d.get_temp(tab_id)).unwrap_or(1);
                                if !app.overlays_ui.new_notebook_modal.include_cover {
                                    tab = 1;
                                }
                                for (idx, label) in
                                    [(0u8, crate::i18n::say("Cover")), (1u8, "Paper")]
                                {
                                    if idx == 0 && !app.overlays_ui.new_notebook_modal.include_cover
                                    {
                                        continue;
                                    }
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(124.0, 200.0),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            let (rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(124.0, 160.0),
                                                Sense::click(),
                                            );
                                            let m = &app.overlays_ui.new_notebook_modal;
                                            if idx == 0 {
                                                let (c, edge) = m.cover.colors();
                                                let body = Rect::from_min_size(
                                                    rect.min,
                                                    Vec2::new(118.0, 160.0),
                                                );
                                                ui.painter().rect_filled(
                                                    body,
                                                    CornerRadius {
                                                        nw: 6,
                                                        sw: 6,
                                                        ne: 4,
                                                        se: 4,
                                                    },
                                                    c.to_egui(),
                                                );
                                                ui.painter().rect_filled(
                                                    Rect::from_min_size(
                                                        Pos2::new(body.right() - 19.0, body.top()),
                                                        Vec2::new(7.0, body.height()),
                                                    ),
                                                    0.0,
                                                    edge.to_egui(),
                                                );
                                            } else {
                                                crate::ui::preview::paint_template_art(
                                                    ui.painter(),
                                                    rect,
                                                    m.template,
                                                    m.theme,
                                                    m.size,
                                                    m.landscape,
                                                );
                                            }
                                            if resp.clicked() {
                                                tab = idx;
                                            }
                                            ui.add_space(6.0);
                                            ui.vertical_centered(|ui| {
                                                ui.label(
                                                    RichText::new(label)
                                                        .size(13.0)
                                                        .color(text_primary()),
                                                );
                                            });
                                            if tab == idx {
                                                let y = ui.cursor().top() + 2.0;
                                                ui.painter().rect_filled(
                                                    Rect::from_center_size(
                                                        Pos2::new(rect.center().x, y),
                                                        Vec2::new(50.0, 2.0),
                                                    ),
                                                    1,
                                                    accent_color(),
                                                );
                                            }
                                        },
                                    );
                                    ui.add_space(24.0);
                                }
                                ui.data_mut(|d| d.insert_temp(tab_id, tab));
                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    ui.set_width(ui.available_width().max(360.0));
                                    crate::ui::widgets::group(ui, "", "", |ui| {
                                        crate::ui::widgets::row(
                                            ui,
                                            true,
                                            crate::i18n::say("Name"),
                                            |ui| {
                                                ui.add(
                                                    crate::ui::theme::line_edit(
                                                        &mut app
                                                            .overlays_ui
                                                            .new_notebook_modal
                                                            .title,
                                                    )
                                                    .hint_text(crate::i18n::say(
                                                        "Untitled Notebook",
                                                    ))
                                                    .desired_width(240.0),
                                                );
                                            },
                                        );
                                        crate::ui::widgets::row(
                                            ui,
                                            false,
                                            crate::i18n::say("Cover"),
                                            |ui| {
                                                crate::ui::widgets::switch(
                                                    ui,
                                                    &mut app
                                                        .overlays_ui
                                                        .new_notebook_modal
                                                        .include_cover,
                                                );
                                            },
                                        );
                                        if app.overlays_ui.new_notebook_modal.include_cover {
                                            crate::ui::widgets::row(
                                                ui,
                                                false,
                                                crate::i18n::say("Color"),
                                                |ui| {
                                                    cover_dots(
                                                        ui,
                                                        &mut app
                                                            .overlays_ui
                                                            .new_notebook_modal
                                                            .cover,
                                                    );
                                                },
                                            );
                                        }
                                        crate::ui::widgets::row(
                                            ui,
                                            false,
                                            crate::i18n::say("Size"),
                                            |ui| {
                                                let mut size_items: Vec<(PaperSize, &str)> =
                                                    PaperSize::ALL
                                                        .iter()
                                                        .map(|&sz| {
                                                            (sz, crate::i18n::say(sz.label()))
                                                        })
                                                        .collect();
                                                size_items.push((
                                                    PaperSize::Custom,
                                                    crate::i18n::say(PaperSize::Custom.label()),
                                                ));
                                                crate::ui::widgets::dropdown_sized(
                                                    ui,
                                                    "new_nb_size",
                                                    crate::i18n::say(
                                                        app.overlays_ui
                                                            .new_notebook_modal
                                                            .size
                                                            .label(),
                                                    ),
                                                    &mut app.overlays_ui.new_notebook_modal.size,
                                                    &size_items,
                                                    176.0,
                                                );
                                            },
                                        );
                                        crate::ui::widgets::row(
                                            ui,
                                            false,
                                            crate::i18n::say("Orientation"),
                                            |ui| {
                                                crate::ui::preview::orientation_toggle(
                                                    ui,
                                                    &mut app
                                                        .overlays_ui
                                                        .new_notebook_modal
                                                        .landscape,
                                                );
                                            },
                                        );
                                        if app.overlays_ui.new_notebook_modal.size
                                            == PaperSize::Custom
                                        {
                                            crate::ui::widgets::row(
                                                ui,
                                                false,
                                                crate::i18n::say("Width \u{d7} Height (mm)"),
                                                |ui| {
                                                    ui.add(
                                                        egui::DragValue::new(
                                                            &mut app
                                                                .overlays_ui
                                                                .new_notebook_modal
                                                                .custom_width_mm,
                                                        )
                                                        .range(50.0..=600.0)
                                                        .speed(1.0),
                                                    );
                                                    ui.label("\u{d7}");
                                                    ui.add(
                                                        egui::DragValue::new(
                                                            &mut app
                                                                .overlays_ui
                                                                .new_notebook_modal
                                                                .custom_height_mm,
                                                        )
                                                        .range(50.0..=600.0)
                                                        .speed(1.0),
                                                    );
                                                },
                                            );
                                        }
                                    });
                                });
                            });
                            ui.add_space(12.0);
                            let tab: u8 = if app.overlays_ui.new_notebook_modal.include_cover {
                                ui.data(|d| d.get_temp(egui::Id::unique("nb_tab")))
                                    .unwrap_or(1)
                            } else {
                                1
                            };
                            ui.label(
                                RichText::new(if tab == 0 {
                                    crate::i18n::say("Cover colour")
                                } else {
                                    "Paper"
                                })
                                .size(20.0)
                                .strong()
                                .color(text_primary()),
                            );
                            ui.add_space(8.0);
                            if tab == 0 {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                                    for cover in CoverStyle::ALL {
                                        let (c, _) = cover.colors();
                                        let selected =
                                            app.overlays_ui.new_notebook_modal.cover == cover;
                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(56.0, 72.0),
                                            Sense::click(),
                                        );
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(8),
                                            c.to_egui(),
                                        );
                                        if selected {
                                            ui.painter().rect_stroke(
                                                rect.expand(2.0),
                                                CornerRadius::same(8),
                                                Stroke::new(2.0_f32, accent_color()),
                                                egui::StrokeKind::Outside,
                                            );
                                        }
                                        if resp.tip(crate::i18n::say(cover.label())).clicked() {
                                            app.overlays_ui.new_notebook_modal.cover = cover;
                                        }
                                    }
                                });
                                let (mut bg, mut accent) =
                                    app.overlays_ui.new_notebook_modal.cover.colors();
                                if crate::ui::preview::color_pair(
                                    ui,
                                    crate::i18n::say("Background"),
                                    &mut bg,
                                    crate::i18n::say("Accent"),
                                    &mut accent,
                                ) {
                                    app.overlays_ui.new_notebook_modal.cover = CoverStyle::Custom {
                                        background: bg,
                                        accent,
                                    };
                                }
                            } else {
                                crate::ui::preview::theme_chips(
                                    ui,
                                    &mut app.overlays_ui.new_notebook_modal.theme,
                                );
                                ui.add_space(8.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(crate::i18n::say("My papers"))
                                            .size(12.5)
                                            .color(text_secondary()),
                                    );
                                    for tpl in app.custom_tpl.store.templates.clone() {
                                        if crate::ui::widgets::tool_chip(ui, &tpl.name, false)
                                            .clicked()
                                        {
                                            app.overlays_ui.new_notebook_modal.size =
                                                PaperSize::Custom;
                                            app.overlays_ui.new_notebook_modal.custom_width_mm =
                                                tpl.width_mm;
                                            app.overlays_ui.new_notebook_modal.custom_height_mm =
                                                tpl.height_mm;
                                            app.overlays_ui.new_notebook_modal.template =
                                                tpl.base_template;
                                            app.overlays_ui.new_notebook_modal.theme =
                                                crate::model::document::PaperTheme::Custom {
                                                    background: tpl.bg_color,
                                                    foreground: tpl.line_color,
                                                };
                                        }
                                    }
                                    if crate::ui::widgets::tool_chip(ui, "Edit\u{2026}", false)
                                        .clicked()
                                    {
                                        app.custom_tpl.open = true;
                                    }
                                });
                                ui.add_space(8.0);
                                let (tmpl_size, tmpl_theme, land) = (
                                    app.overlays_ui.new_notebook_modal.size,
                                    app.overlays_ui.new_notebook_modal.theme,
                                    app.overlays_ui.new_notebook_modal.landscape,
                                );
                                crate::ui::preview::template_gallery(
                                    ui,
                                    &mut app.overlays_ui.new_notebook_modal.template,
                                    tmpl_theme,
                                    tmpl_size,
                                    land,
                                );
                            }
                        });
                },
            );
        },
    );

    close_clicked |= modal.should_close();
    if create_clicked {
        let m = app.overlays_ui.new_notebook_modal.clone();
        let title = if m.title.trim().is_empty() {
            crate::i18n::say("Untitled Notebook").to_string()
        } else {
            m.title.trim().to_string()
        };
        let mut nb = Notebook::new(
            title,
            app.library_ui.current_folder_id,
            if m.include_cover {
                m.cover
            } else {
                CoverStyle::NoCover
            },
            m.size,
            m.template,
            m.theme,
        );
        if app.tools.default_scroll_horizontal {
            nb.scroll_direction = crate::model::document::ScrollDirection::Horizontal;
        }
        for page in &mut nb.pages {
            if m.size == PaperSize::Custom {
                page.width_mm = m.custom_width_mm.clamp(50.0, 600.0);
                page.height_mm = m.custom_height_mm.clamp(50.0, 600.0);
            }
            page.set_landscape(m.landscape);
        }
        let mut assets = NotebookAssets::default();
        if m.include_cover && m.cover != CoverStyle::NoCover {
            let (bg, edge) = m.cover.colors();
            let mut cover = nb.pages[0].clone();
            cover.id = Uuid::new_v4();
            cover.template = crate::model::document::PaperTemplate::Blank;
            let pixels = image::RgbImage::from_fn(256, 4, |x, _| {
                let c = if (217..230).contains(&x) { edge } else { bg };
                image::Rgb([c.r, c.g, c.b])
            });
            let mut bytes = std::io::Cursor::new(Vec::new());
            if let Err(err) = pixels.write_to(&mut bytes, image::ImageFormat::Png) {
                app.notify(crate::i18n::fill("Could not create cover: {err}", &[&err]));
                return;
            }
            cover.background_asset = Some("cover.png".to_owned());
            assets
                .files
                .insert("cover.png".to_owned(), bytes.into_inner());
            nb.pages.insert(0, cover);
        }
        app.overlays_ui.new_notebook_modal.open = false;
        let covered = nb.pages.len() > 1;
        app.create_and_open_notebook(nb, assets);
        // Start on the paper, not on the cover.
        if covered && let Some(doc) = app.active_doc_mut() {
            doc.go_to_page(1);
        }
    } else if close_clicked {
        app.overlays_ui.new_notebook_modal.open = false;
    }
}
