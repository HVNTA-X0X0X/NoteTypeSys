//! Settings > Profile & about, and the account.

use crate::i18n::Said as _;
use egui::{Align2, Color32, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

use super::SettingsPage;
use crate::ui::icons::IconKind;
use crate::ui::state::NoteSysApp;
use crate::ui::theme::*;
use crate::ui::widgets::{action_button, group, nav_row, row, value};
use crate::ui::{help_faqs, kokonut_suite, motion, nsm, onboarding, svg_icons};

const EDITING: &str = "profile_sig_editing";
const REPLAY: &str = "profile_sig_replay_start";

/// The signature on the card is written again.
pub(super) fn sign_again(ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(REPLAY), now));
}

/// Nobody is signing any more.
pub(super) fn rest(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(EDITING), false));
}

pub(super) fn page(ui: &mut Ui, app: &mut NoteSysApp) {
    ui.add_space(16.0);
    if let Some(acct) = app.account_ui.account.clone() {
        // Flick Card — port of Kokonut UI "Flick Card" by @dorianbaffier (MIT, kokonutui.com).
        let handle = format!("@{}", acct.username);
        let joined = acct.joined.said("%d %b %Y");
        let notebooks = app.library.notebooks.len().to_string();
        let decks = app.library.flashcard_decks.len().to_string();
        let flights = app.study.flight.log.len().to_string();
        let streak = format!(
            "{}d",
            app.library
                .exam_stats
                .streak(chrono::Local::now().date_naive())
        );
        let avail = ui.available_size();
        let card_w = (avail.x - 64.0).clamp(320.0, 560.0);
        let card_h = (avail.y - 128.0).clamp(340.0, 480.0);
        let content = kokonut_suite::FlickPassContent {
            label: crate::i18n::say("Profile pass"),
            eyebrow: crate::i18n::say("NoteTypeSys profile"),
            badge: "LOCAL",
            kicker: &handle,
            title: &acct.name,
            avatar_tex: app.account_ui.avatar_tex.as_ref(),
            avatar_initial: acct.initial(),
            fields: [
                (crate::i18n::say("Joined"), &joined),
                (crate::i18n::say("Notebooks"), &notebooks),
                (crate::i18n::say("Workspace"), &app.library.active_workspace),
            ],
            holder: (
                crate::i18n::say("Storage"),
                crate::i18n::say("On this device"),
            ),
            number: kokonut_suite::flick_pass_number(&acct.username),
            back_eyebrow: crate::i18n::say("Profile code"),
            stats: [
                (crate::i18n::say("Notes"), &notebooks),
                (crate::i18n::say("Decks"), &decks),
                (crate::i18n::say("Flights"), &flights),
                (crate::i18n::say("Streak"), &streak),
            ],
            footer: crate::i18n::say(
                "Stored only on this device. Drag, click or press Enter to turn the card over.",
            ),
        };
        let card_id = egui::Id::unique("settings_overview_profile_card");
        let sig_edit_id = egui::Id::unique(EDITING);
        let sig_replay_id = egui::Id::unique(REPLAY);
        let sig_draw_t0_id = egui::Id::unique("profile_sig_draw_t0");
        let mut sig_editing = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(sig_edit_id))
            .unwrap_or(false);
        ui.ctx()
            .data_mut(|d| d.insert_temp(card_id.with("lock_flip"), sig_editing));

        let mut edit = false;
        let mut clear_sig = false;
        let mut replay_sig = false;
        let mut save_sig_to_disk = false;
        let mut new_strokes_out: Option<Vec<Vec<[i32; 3]>>> = None;
        let existing_strokes = acct.signature_strokes.clone();

        ui.vertical_centered(|ui| {
            let card_resp = kokonut_suite::flick_card_sized(
                ui,
                card_id,
                &content,
                notesys_design_system::kokonut_extra::FlickAxis::Y,
                card_w,
                card_h,
            );

            if !card_resp.flipped {
                let root = card_resp.response.rect;
                let pad = 20.0_f32;
                let av_diam = (card_h * 0.155).clamp(48.0, 68.0);
                let header_bottom = root.top() + pad + 20.5 + 22.0 + av_diam + 12.0;
                let fields_top =
                    root.bottom() - pad - 36.5 - 16.5 - 16.5 - 36.5 - 12.0 - 36.5 - 10.0;
                if fields_top - header_bottom >= 36.0 {
                    let sig_rect = Rect::from_min_max(
                        Pos2::new(root.left() + pad, header_bottom),
                        Pos2::new(root.right() - pad, fields_top),
                    );
                    let painter = ui.painter().with_clip_rect(sig_rect);
                    let dark = is_dark();
                    let accent = accent_color();
                    let ink_col = if dark {
                        Color32::from_gray(242)
                    } else {
                        Color32::from_gray(24)
                    };
                    let base_y = sig_rect.bottom() - 10.0;
                    if sig_editing {
                        painter.rect(
                            sig_rect,
                            egui::CornerRadius::same(8),
                            accent.gamma_multiply(if dark { 0.08 } else { 0.05 }),
                            Stroke::new(1.25_f32, accent.gamma_multiply(0.55)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    painter.line_segment(
                        [
                            Pos2::new(sig_rect.left() + 8.0, base_y),
                            Pos2::new(sig_rect.right() - 8.0, base_y),
                        ],
                        Stroke::new(
                            1.0_f32,
                            border_subtle().gamma_multiply(if sig_editing { 0.7 } else { 0.35 }),
                        ),
                    );

                    let mut strokes_live = existing_strokes;
                    if sig_editing {
                        let sig_resp =
                            ui.interact(sig_rect, card_id.with("sig_pad"), Sense::click_and_drag());
                        if sig_resp.hovered() || sig_resp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                        }
                        let now_s = ui.ctx().input(|i| i.time);
                        if sig_resp.drag_started() {
                            if let Some(pos) = sig_resp.interact_pointer_pos() {
                                let t0 = if strokes_live.is_empty() {
                                    ui.ctx().data_mut(|d| d.insert_temp(sig_draw_t0_id, now_s));
                                    now_s
                                } else {
                                    ui.ctx()
                                        .data(|d| d.get_temp::<f64>(sig_draw_t0_id))
                                        .unwrap_or_else(|| {
                                            let last_ms = strokes_live
                                                .iter()
                                                .flat_map(|s| s.iter().map(|p| p[2]))
                                                .max()
                                                .unwrap_or(0)
                                                as f64;
                                            let base = now_s - (last_ms + 160.0) / 1000.0;
                                            ui.ctx()
                                                .data_mut(|d| d.insert_temp(sig_draw_t0_id, base));
                                            base
                                        })
                                };
                                let t_ms = ((now_s - t0).max(0.0) * 1000.0) as i32;
                                let nx = (((pos.x - sig_rect.left()) / sig_rect.width().max(1.0))
                                    .clamp(0.0, 1.0)
                                    * 10000.0) as i32;
                                let ny = (((pos.y - sig_rect.top()) / sig_rect.height().max(1.0))
                                    .clamp(0.0, 1.0)
                                    * 10000.0) as i32;
                                strokes_live.push(vec![[nx, ny, t_ms]]);
                                new_strokes_out = Some(strokes_live.clone());
                            }
                        } else if sig_resp.dragged()
                            && let Some(pos) = sig_resp.interact_pointer_pos()
                        {
                            let t0 = ui
                                .ctx()
                                .data(|d| d.get_temp::<f64>(sig_draw_t0_id))
                                .unwrap_or(now_s);
                            let t_ms = ((now_s - t0).max(0.0) * 1000.0) as i32;
                            let nx = (((pos.x - sig_rect.left()) / sig_rect.width().max(1.0))
                                .clamp(0.0, 1.0)
                                * 10000.0) as i32;
                            let ny = (((pos.y - sig_rect.top()) / sig_rect.height().max(1.0))
                                .clamp(0.0, 1.0)
                                * 10000.0) as i32;
                            if let Some(cur) = strokes_live.last_mut() {
                                let append = cur
                                    .last()
                                    .is_none_or(|p| (p[0] - nx).abs() + (p[1] - ny).abs() > 35);
                                if append {
                                    cur.push([nx, ny, t_ms]);
                                    new_strokes_out = Some(strokes_live.clone());
                                }
                            }
                        }
                        if sig_resp.drag_stopped() {
                            save_sig_to_disk = true;
                        }
                    }

                    if strokes_live.is_empty() {
                        let hint = if sig_editing {
                            crate::i18n::say("Draw your signature here…")
                        } else {
                            crate::i18n::say("Your signature")
                        };
                        painter.text(
                            Pos2::new(sig_rect.center().x, base_y - 12.0),
                            Align2::CENTER_CENTER,
                            hint,
                            egui::FontId::proportional(11.0),
                            text_muted().gamma_multiply(if sig_editing { 0.85 } else { 0.55 }),
                        );
                    } else {
                        let now_s = ui.ctx().input(|i| i.time);
                        let replay_start = ui
                            .ctx()
                            .data(|d| d.get_temp::<f64>(sig_replay_id))
                            .unwrap_or(now_s - 10.0);
                        let reduced = motion::reduced(ui.ctx());
                        let max_t_ms = strokes_live
                            .iter()
                            .flat_map(|s| s.iter().map(|p| p[2]))
                            .max()
                            .unwrap_or(0)
                            .max(1) as f32;
                        let target_ms = max_t_ms.clamp(650.0, 2200.0);
                        let elapsed_ms = if sig_editing || reduced {
                            max_t_ms + 1.0
                        } else {
                            let raw = ((now_s - replay_start).max(0.0) * 1000.0) as f32;
                            (raw / target_ms) * max_t_ms
                        };
                        let animating = !sig_editing && !reduced && elapsed_ms < max_t_ms;
                        if animating {
                            crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
                        }

                        let to_pos = |pt: [i32; 3]| -> Pos2 {
                            Pos2::new(
                                sig_rect.left() + (pt[0] as f32 / 10000.0) * sig_rect.width(),
                                sig_rect.top() + (pt[1] as f32 / 10000.0) * sig_rect.height(),
                            )
                        };
                        let mut active_tip: Option<Pos2> = None;
                        for stroke in &strokes_live {
                            if stroke.is_empty() || (stroke[0][2] as f32) > elapsed_ms {
                                break;
                            }
                            if stroke.len() == 1 {
                                let p = to_pos(stroke[0]);
                                painter.circle_filled(p, 1.4, ink_col);
                                active_tip = Some(p);
                                continue;
                            }
                            let mut pts: Vec<Pos2> = Vec::with_capacity(stroke.len());
                            pts.push(to_pos(stroke[0]));
                            for w in stroke.windows(2) {
                                let t0 = w[0][2] as f32;
                                let t1 = w[1][2] as f32;
                                if t1 <= elapsed_ms {
                                    let p1 = to_pos(w[1]);
                                    pts.push(p1);
                                    active_tip = Some(p1);
                                } else if t0 < elapsed_ms {
                                    let frac =
                                        ((elapsed_ms - t0) / (t1 - t0).max(1.0)).clamp(0.0, 1.0);
                                    let p0 = to_pos(w[0]);
                                    let p1 = to_pos(w[1]);
                                    let interp = p0 + (p1 - p0) * frac;
                                    pts.push(interp);
                                    active_tip = Some(interp);
                                    break;
                                } else {
                                    break;
                                }
                            }
                            if pts.len() >= 3 {
                                // Single-pass Chaikin corner-cutting for silky fountain-pen curves
                                let mut smooth = Vec::with_capacity(pts.len() * 2);
                                smooth.push(pts[0]);
                                for pair in pts.windows(2) {
                                    smooth.push(pair[0].lerp(pair[1], 0.25));
                                    smooth.push(pair[0].lerp(pair[1], 0.75));
                                }
                                if let Some(&last) = pts.last() {
                                    smooth.push(last);
                                }
                                painter
                                    .add(egui::Shape::line(smooth, Stroke::new(2.2_f32, ink_col)));
                            } else if pts.len() == 2 {
                                painter.add(egui::Shape::line(pts, Stroke::new(2.2_f32, ink_col)));
                            }
                        }
                        if animating && let Some(tip) = active_tip {
                            painter.circle_filled(tip, 4.5, accent.gamma_multiply(0.32));
                            painter.circle_filled(tip, 2.2, accent);
                        }
                    }
                }
            }

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // As wide as it was the last time, so that it sits in the middle.
                let wide_id = card_id.with("buttons");
                let wide = ui.data(|d| d.get_temp(wide_id)).unwrap_or(204.0_f32);
                let left = ((ui.available_width() - wide) * 0.5).max(0.0);
                ui.add_space(left);
                let from = ui.available_width();
                let sign_lbl = if sig_editing {
                    crate::i18n::say("Done signing")
                } else if acct.signature_strokes.is_empty() {
                    crate::i18n::say("Sign card")
                } else {
                    crate::i18n::say("Edit signature")
                };
                let sign_var = if sig_editing {
                    nsm::ButtonVariant::Primary
                } else {
                    nsm::ButtonVariant::Secondary
                };
                if nsm::button(
                    ui,
                    "overview_sign_card",
                    Some(IconKind::Pen),
                    sign_lbl,
                    sign_var,
                    30.0,
                )
                .clicked()
                {
                    sig_editing = !sig_editing;
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(sig_edit_id, sig_editing));
                    if !sig_editing {
                        save_sig_to_disk = true;
                        replay_sig = true;
                    }
                }
                if !acct.signature_strokes.is_empty()
                    && nsm::button(
                        ui,
                        "overview_clear_sig",
                        Some(IconKind::Trash),
                        crate::i18n::say("Clear"),
                        nsm::ButtonVariant::Ghost,
                        30.0,
                    )
                    .clicked()
                {
                    clear_sig = true;
                }
                edit = nsm::button(
                    ui,
                    "overview_edit_profile",
                    None,
                    crate::i18n::say("Edit profile"),
                    nsm::ButtonVariant::Secondary,
                    30.0,
                )
                .clicked();
                let now = from - ui.available_width() - ui.spacing().item_spacing.x;
                ui.data_mut(|d| d.insert_temp(wide_id, now));
            });
        });

        if let Some(strokes) = new_strokes_out
            && let Some(acct_mut) = app.account_ui.account.as_mut()
        {
            acct_mut.signature_strokes = strokes;
        }
        if save_sig_to_disk && let Some(acct_mut) = app.account_ui.account.as_mut() {
            let _ = acct_mut.save();
        }
        if clear_sig {
            ui.ctx().data_mut(|d| d.remove::<f64>(sig_draw_t0_id));
            if let Some(acct_mut) = app.account_ui.account.as_mut() {
                acct_mut.signature_strokes.clear();
                let _ = acct_mut.save();
            }
        }
        if replay_sig {
            let now = ui.ctx().input(|i| i.time);
            ui.ctx().data_mut(|d| d.insert_temp(sig_replay_id, now));
        }
        if edit {
            app.overlays_ui.settings_page = SettingsPage::Account;
        }
    } else {
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(crate::i18n::say("Your name and picture"))
                    .size(16.0)
                    .family(semibold_family())
                    .color(text_primary()),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(crate::i18n::say(
                    "A profile puts them on your notes. It stays on this computer.",
                ))
                .size(13.0)
                .color(text_secondary()),
            );
            ui.add_space(16.0);
            let create = nsm::button(
                ui,
                "overview_create_acct",
                None,
                crate::i18n::say("Create profile"),
                nsm::ButtonVariant::Primary,
                36.0,
            );
            if create.clicked() {
                app.account_ui.welcome = Some(Default::default());
                app.overlays_ui.settings_open = false;
            }
        });
    }
    ui.add_space(24.0);
    group(ui, "About", "", |ui| {
        row(ui, true, crate::i18n::say("Version"), |ui| {
            value(ui, crate::brand::APP_VERSION);
        });
        if nav_row(ui, false, crate::i18n::say("Questions and answers"), "") {
            help_faqs::open();
            app.overlays_ui.settings_open = false;
        }
    });
}

pub(super) fn account(ui: &mut Ui, app: &mut NoteSysApp) {
    use crate::model::account;
    let Some(acct) = app.account_ui.account.clone() else {
        if super::super::empty::show(
            ui,
            IconKind::Pen,
            crate::i18n::say("No profile yet"),
            crate::i18n::say(
                "A profile puts your name and picture on your notes. It stays on this computer.",
            ),
            Some(crate::i18n::say("Make one")),
        ) {
            app.overlays_ui.settings_open = false;
            app.account_ui.welcome = Some(Default::default());
        }
        return;
    };
    let err_id = egui::Id::unique("account_page_error");
    ui.add_space(16.0);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(112.0), egui::Sense::hover());
        onboarding::paint_avatar(
            ui.painter(),
            r.center(),
            56.0,
            app.account_ui.avatar_tex.as_ref(),
            acct.initial(),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let has = app.account_ui.avatar_tex.is_some();
            ui.add_space((ui.available_width() / 2.0 - if has { 100.0 } else { 52.0 }).max(0.0));
            let label = if has {
                crate::i18n::say("Change picture\u{2026}")
            } else {
                crate::i18n::say("Add picture\u{2026}")
            };
            if action_button(ui, None, label, false).clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter(crate::i18n::say("Pictures"), &["png", "jpg", "jpeg"])
                    .pick_file()
            {
                let result = std::fs::read(path)
                    .map_err(|e| e.to_string())
                    .and_then(|b| {
                        account::save_avatar_to(&account::profile_dir(), &b)
                            .map_err(|e| e.to_string())
                    });
                match result {
                    Ok(()) => {
                        app.account_ui.avatar_checked = false;
                        app.account_ui.avatar_tex = None;
                        ui.ctx().data_mut(|d| d.remove::<String>(err_id));
                    }
                    Err(e) => ui.ctx().data_mut(|d| {
                        d.insert_temp(err_id, e);
                    }),
                }
            }
            if app.account_ui.avatar_tex.is_some()
                && action_button(ui, None, crate::i18n::say("Remove"), false).clicked()
            {
                let _ = std::fs::remove_file(account::avatar_path(&account::profile_dir()));
                app.account_ui.avatar_tex = None;
                app.account_ui.avatar_checked = true;
            }
        });
    });
    group(
        ui,
        "Profile",
        "Your username and join date were fixed when the account was created and cannot be changed.",
        |ui| {
            row(ui, true, crate::i18n::say("Name"), |ui| {
                if app.account_ui.sheet_name.is_empty() {
                    app.account_ui.sheet_name = acct.name.clone();
                }
                let r = ui.add(
                    crate::ui::theme::line_edit(&mut app.account_ui.sheet_name)
                        .font(egui::FontId::proportional(FONT_ROW))
                        .align(crate::ui::dir::end())
                        .frame(egui::Frame::NONE)
                        .desired_width(300.0),
                );
                if r.lost_focus() && app.account_ui.sheet_name != acct.name {
                    let mut next = acct.clone();
                    match next
                        .rename(&app.account_ui.sheet_name)
                        .and_then(|_| next.save())
                    {
                        Ok(()) => {
                            app.account_ui.sheet_name = next.name.clone();
                            app.account_ui.account = Some(next);
                            ui.ctx().data_mut(|d| d.remove::<String>(err_id));
                        }
                        Err(e) => {
                            ui.ctx().data_mut(|d| d.insert_temp(err_id, e.to_string()));
                            app.account_ui.sheet_name = acct.name.clone();
                        }
                    }
                }
            });
            row(ui, false, crate::i18n::say("Username"), |ui| {
                let (lr, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                svg_icons::paint(ui.painter(), lr, "lock", text_muted());
                ui.label(
                    RichText::new(format!("@{}", acct.username))
                        .size(FONT_ROW)
                        .color(text_muted()),
                );
            });
            row(ui, false, crate::i18n::say("Member since"), |ui| {
                let (lr, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
                svg_icons::paint(ui.painter(), lr, "lock", text_muted());
                ui.label(
                    RichText::new(acct.joined.with_timezone(&chrono::Local).said("%-d %B %Y"))
                        .size(FONT_ROW)
                        .color(text_muted()),
                );
            });
        },
    );
    if let Some(e) = ui.ctx().data(|d| d.get_temp::<String>(err_id)) {
        ui.add_space(4.0);
        ui.label(RichText::new(e).size(13.5).color(ACCENT_DANGER));
    }
    let intact = acct.is_intact();
    group(ui, "On this computer", "Nothing is sent anywhere.", |ui| {
        row(ui, true, crate::i18n::say("Account file"), |ui| {
            ui.label(
                RichText::new(if intact {
                    crate::i18n::say("Verified")
                } else {
                    crate::i18n::say("Changed outside NoteTypeSys")
                })
                .size(FONT_ROW)
                .color(if intact {
                    ACCENT_SUCCESS
                } else {
                    ACCENT_DANGER
                }),
            );
        });
    });
    if !intact {
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::say("The username or join date in account.json does not match its seal, so they cannot be trusted.")).size(13.0).color(ACCENT_DANGER));
    }
    group(ui, "Introduction", "", |ui| {
        row(ui, true, crate::i18n::say("Take the tour again"), |ui| {
            if action_button(ui, None, crate::i18n::say("Start"), false).clicked() {
                app.overlays_ui.settings_open = false;
                app.overlays_ui.settings_page = SettingsPage::Main;
                onboarding::start_tour(ui.ctx(), app);
            }
        });
    });
}
