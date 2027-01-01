//! Trash, templates and the launcher.

use super::*;

pub(super) fn show_notion_trash_view(ui: &mut Ui, ks: &mut KnowledgeSpace, width: f32) {
    let mut restore_id: Option<Uuid> = None;
    let mut purge_id: Option<Uuid> = None;
    let mut empty_all = false;

    Frame::new().inner_margin(SCREEN_MARGIN).show(ui, |ui| {
        ui.set_width((width - 48.0).max(320.0));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(crate::i18n::say("Trash"))
                    .size(SCREEN_TITLE)
                    .family(display_family())
                    .color(text_primary()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let any = ks.notes.iter().any(|n| n.trashed);
                if any
                    && super::super::widgets::action_button_colored(
                        ui,
                        None,
                        crate::i18n::say("Empty Trash"),
                        false,
                        true,
                    )
                    .clicked()
                {
                    empty_all = true;
                }
            });
        });
        ui.add_space(12.0);
        let trashed: Vec<(Uuid, String, String)> = ks
            .notes
            .iter()
            .filter(|n| n.trashed)
            .map(|n| (n.id, n.icon.clone(), n.title.clone()))
            .collect();
        if trashed.is_empty() {
            super::super::empty::show(
                ui,
                IconKind::Trash,
                crate::i18n::say("Trash is empty"),
                crate::i18n::say(
                    "Pages you delete wait here until you take them back or remove them for good.",
                ),
                None,
            );
        } else {
            for (tid, ticon, ttitle) in trashed {
                nsm::card(ui, None, None, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{ticon}  {ttitle}"))
                                .size(13.5)
                                .family(semibold_family())
                                .color(text_primary()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if nsm::button(
                                ui,
                                ("ntr_del", tid),
                                Some(IconKind::Trash),
                                crate::i18n::say("Delete"),
                                ButtonVariant::Danger,
                                28.0,
                            )
                            .clicked()
                            {
                                purge_id = Some(tid);
                            }
                            if nsm::button(
                                ui,
                                ("ntr_rst", tid),
                                None,
                                crate::i18n::say("Restore"),
                                ButtonVariant::Secondary,
                                28.0,
                            )
                            .clicked()
                            {
                                restore_id = Some(tid);
                            }
                        });
                    });
                });
                ui.add_space(6.0);
            }
        }
    });

    if let Some(rid) = restore_id {
        if let Some(n) = ks.notes.iter_mut().find(|n| n.id == rid) {
            n.trashed = false;
        }
        ks.active_note_id = Some(rid);
        ks.active_section = KnowledgeSection::Notes;
        ks.trash_open = false;
        ks.dirty = true;
    }
    if let Some(pid) = purge_id {
        ks.notes.retain(|n| n.id != pid);
        ks.dirty = true;
    }
    if empty_all {
        ks.notes.retain(|n| !n.trashed);
        ks.dirty = true;
    }
}

pub(super) fn show_notion_templates_modal(ctx: &egui::Context, ks: &mut KnowledgeSpace) {
    if !ks.templates_open {
        return;
    }
    let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
    let mut chosen: Option<NotionTemplate> = None;

    let modal = super::super::surfaces::nsm_modal_raw(
        ctx,
        Id::unique("notion_templates_modal"),
        100,
        36,
        |ui| {
            super::super::surfaces::frame(
                ui,
                16,
                super::super::surfaces::Elevation::Sheet,
                Margin::same(16),
                |ui| {
                    ui.set_width(584.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::say("Templates"))
                                .font(nsm::role_font(TypeRole::Headline))
                                .color(text_primary()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if nsm::close_button(ui, "ntpl_close", "Close").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                        for tpl in NotionTemplate::ALL {
                            let (r, resp) =
                                ui.allocate_exact_size(vec2(186.0, 136.0), Sense::click());
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let hov = super::super::motion::hover_fade(
                                ui.ctx(),
                                resp.id.with("tpl_h"),
                                resp.hovered(),
                            );
                            let bcol = if hov > 0.1 {
                                accent_color().gamma_multiply(0.4 + 0.5 * hov)
                            } else {
                                border_subtle()
                            };
                            ui.painter().rect(
                                r,
                                CornerRadius::same(12),
                                card_fill(),
                                Stroke::new(1.0_f32, bcol),
                                StrokeKind::Inside,
                            );
                            let cr = Rect::from_min_size(r.min, vec2(r.width(), 44.0));
                            if tpl.cover() != NotionCover::None {
                                paint_cover_banner(
                                    ui.painter(),
                                    cr,
                                    tpl.cover(),
                                    CornerRadius {
                                        nw: 12,
                                        ne: 12,
                                        sw: 0,
                                        se: 0,
                                    },
                                );
                            } else {
                                ui.painter().rect_filled(
                                    cr,
                                    CornerRadius {
                                        nw: 12,
                                        ne: 12,
                                        sw: 0,
                                        se: 0,
                                    },
                                    fill_soft(),
                                );
                            }
                            let title_clip = Rect::from_min_max(
                                pos2(r.left() + 12.0, cr.bottom() + 6.0),
                                pos2(r.right() - 12.0, cr.bottom() + 28.0),
                            );
                            ui.painter().with_clip_rect(title_clip).text(
                                pos2(r.left() + 12.0, cr.bottom() + 17.0),
                                Align2::LEFT_CENTER,
                                format!("{}  {}", tpl.icon(), crate::i18n::say(tpl.label())),
                                FontId::new(12.5, semibold_family()),
                                text_primary(),
                            );
                            let sub_r = Rect::from_min_max(
                                pos2(r.left() + 12.0, cr.bottom() + 30.0),
                                pos2(r.right() - 12.0, r.bottom() - 8.0),
                            );
                            let galley = ui.painter().fonts_mut(|f| {
                                f.layout(
                                    tpl.subtitle().to_owned(),
                                    FontId::proportional(11.0),
                                    text_muted(),
                                    sub_r.width().max(40.0),
                                )
                            });
                            ui.painter().with_clip_rect(sub_r).galley(
                                sub_r.left_top(),
                                galley,
                                text_muted(),
                            );
                            if resp.clicked() {
                                chosen = Some(tpl);
                            }
                        }
                    });
                },
            );
        },
    );

    if modal.should_close() || close {
        ks.templates_open = false;
    }
    if let Some(tpl) = chosen {
        let p = KnowledgeNote::from_notion_template(tpl);
        let id = p.id;
        ks.notes.push(p.into());
        ks.active_note_id = Some(id);
        ks.active_section = KnowledgeSection::Notes;
        ks.trash_open = false;
        ks.templates_open = false;
        ks.side_peek_note_id = None;
        ks.record_recent_note(id);
        ks.dirty = true;
    }
}

/// Track recent text input events so background layout/connector work yields while typing.
pub(crate) fn track_typing(ctx: &egui::Context) -> bool {
    const TYPING_HOT_WINDOW: std::time::Duration = std::time::Duration::from_millis(150);
    let id = Id::unique("notesys_last_typing");
    let (now, typed) = ctx.input(|input| {
        let typed = input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Text(_)
                    | egui::Event::Paste(_)
                    | egui::Event::Ime(_)
                    | egui::Event::Key {
                        key: Key::Backspace | Key::Delete | Key::Enter,
                        pressed: true,
                        ..
                    }
            )
        });
        (input.time, typed)
    });
    if typed {
        ctx.data_mut(|data| data.insert_temp(id, now));
        ctx.request_repaint_after(TYPING_HOT_WINDOW);
    }
    ctx.data(|data| data.get_temp::<f64>(id))
        .is_some_and(|last| now - last < TYPING_HOT_WINDOW.as_secs_f64())
}

pub(crate) fn show_launcher_drawer(ui: &mut Ui, app: &mut NoteSysApp) {
    ui.label(
        RichText::new(crate::i18n::say("Knowledge"))
            .size(15.0)
            .family(semibold_family())
            .color(text_primary()),
    );
    ui.label(
        RichText::new(crate::i18n::say(
            "Pages, linked notes, databases, calendar, comments and history in one workspace.",
        ))
        .size(12.0)
        .color(text_muted()),
    );
    ui.add_space(10.0);
    for (sec, icon, label) in [
        (
            KnowledgeSection::Notes,
            IconKind::Page,
            crate::i18n::say("Open pages"),
        ),
        (
            KnowledgeSection::Today,
            IconKind::Home,
            crate::i18n::say("Open home"),
        ),
        (
            KnowledgeSection::Bases,
            IconKind::DatabaseGrid,
            crate::i18n::say("Open databases"),
        ),
        (
            KnowledgeSection::Calendar,
            IconKind::Calendar,
            crate::i18n::say("Open calendar"),
        ),
        (
            KnowledgeSection::Tiles,
            IconKind::Grid,
            crate::i18n::say("Open boards"),
        ),
        (
            KnowledgeSection::Canvas,
            IconKind::InfiniteCanvas,
            crate::i18n::say("Open canvas"),
        ),
        (
            KnowledgeSection::Graph,
            IconKind::Connector,
            crate::i18n::say("Open graph"),
        ),
    ] {
        if super::super::nsm::button(
            ui,
            ("ks_drawer", label),
            Some(icon),
            label,
            super::super::nsm::ButtonVariant::Secondary,
            32.0,
        )
        .clicked()
        {
            app.knowledge_space.active_section = sec;
            app.knowledge_space.trash_open = false;
            app.screen = super::super::state::AppScreen::Library;
            app.library_ui.section = super::super::state::LibrarySection::Knowledge;
            app.split_ui.right_drawer = super::super::state::RightDrawer::None;
        }
        ui.add_space(4.0);
    }
}
