//! Pages opened beside or over another one, and what is known about a page.

use super::*;
use crate::i18n::Said as _;
use crate::ui::spoken::Tip as _;

pub(super) fn show_notion_side_peek_drawer(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    peek_id: Uuid,
    today: NaiveDate,
    dark: bool,
    width: f32,
) {
    let mut close_peek = false;
    let mut expand_full = false;

    Frame::new()
        .fill(bg_library_sidebar())
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width((width - 24.0).max(200.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(crate::i18n::say("Side Peek"))
                        .size(12.0)
                        .family(semibold_family())
                        .color(text_muted()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if super::super::nsm::close_button(
                        ui,
                        "sp_close",
                        crate::i18n::say("Close Side Peek"),
                    )
                    .clicked()
                    {
                        close_peek = true;
                    }
                    if nsm::button(
                        ui,
                        "sp_expand",
                        None,
                        crate::i18n::say("Expand ↗"),
                        ButtonVariant::Ghost,
                        24.0,
                    )
                    .tip("Open as full page")
                    .clicked()
                    {
                        expand_full = true;
                    }
                    if nsm::button(
                        ui,
                        "sp_center",
                        None,
                        crate::i18n::say("Center ▢"),
                        ButtonVariant::Ghost,
                        24.0,
                    )
                    .tip("Switch to Center Peek modal")
                    .clicked()
                    {
                        ks.peek_mode = PeekMode::Center;
                    }
                });
            });
        });
    ui.separator();

    let peek_body_h = ui.available_height().max(200.0);
    ui.allocate_ui_with_layout(
        vec2(width, peek_body_h),
        Layout::top_down(Align::Min),
        |ui| {
            ui.set_clip_rect(ui.max_rect());
            show_notion_page_canvas(ui, ks, today, dark, width, Some(peek_id));
        },
    );

    if expand_full {
        ks.active_note_id = Some(peek_id);
        ks.active_section = KnowledgeSection::Notes;
        ks.side_peek_note_id = None;
        ks.record_recent_note(peek_id);
    } else if close_peek {
        ks.side_peek_note_id = None;
    }
}

pub(super) fn show_notion_center_peek_modal(
    ctx: &egui::Context,
    ks: &mut KnowledgeSpace,
    peek_id: Uuid,
    today: NaiveDate,
    dark: bool,
) {
    let mut close_peek = ctx.input(|i| i.key_pressed(Key::Escape));
    let mut expand_full = false;
    let mut switch_side = false;
    let screen = ctx.content_rect();
    let modal_w = (screen.width() * 0.72).clamp(480.0, 860.0);
    let modal_h = (screen.height() * 0.78).clamp(380.0, 760.0);

    let modal = super::super::surfaces::nsm_modal_raw(
        ctx,
        Id::unique(("notion_center_peek_modal", peek_id)),
        100,
        36,
        |ui| {
            super::super::surfaces::frame(ui, 16, Elevation::Sheet, Margin::ZERO, |ui| {
                ui.set_width(modal_w);
                ui.set_height(modal_h);
                Frame::new()
                    .fill(bg_library_sidebar())
                    .inner_margin(Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.set_width((modal_w - 32.0).max(240.0));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(crate::i18n::say("Center Peek"))
                                    .size(12.0)
                                    .family(semibold_family())
                                    .color(text_muted()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if nsm::close_button(
                                    ui,
                                    "cp_close",
                                    crate::i18n::say("Close (Esc)"),
                                )
                                .clicked()
                                {
                                    close_peek = true;
                                }
                                if nsm::button(
                                    ui,
                                    "cp_expand",
                                    None,
                                    crate::i18n::say("Expand ↗"),
                                    ButtonVariant::Ghost,
                                    24.0,
                                )
                                .tip("Open as full page")
                                .clicked()
                                {
                                    expand_full = true;
                                }
                                if nsm::button(
                                    ui,
                                    "cp_side",
                                    None,
                                    crate::i18n::say("Side ◫"),
                                    ButtonVariant::Ghost,
                                    24.0,
                                )
                                .tip("Switch to Side Peek drawer")
                                .clicked()
                                {
                                    switch_side = true;
                                }
                            });
                        });
                    });
                ui.separator();
                let body_h = (modal_h - 44.0).max(240.0);
                ui.allocate_ui_with_layout(
                    vec2(modal_w, body_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_clip_rect(ui.max_rect());
                        show_notion_page_canvas(ui, ks, today, dark, modal_w, Some(peek_id));
                    },
                );
            });
        },
    );

    if switch_side {
        ks.peek_mode = PeekMode::Side;
    } else if expand_full {
        ks.active_note_id = Some(peek_id);
        ks.active_section = KnowledgeSection::Notes;
        ks.side_peek_note_id = None;
        ks.record_recent_note(peek_id);
    } else if modal.should_close() || close_peek {
        ks.side_peek_note_id = None;
    }
}

pub(super) fn show_notion_page_meta_drawer(ui: &mut Ui, ks: &mut KnowledgeSpace, width: f32) {
    let Some(aid) = ks.active_note_id else {
        return;
    };
    let mut dirty = false;
    let mut close_drawer = false;
    let drawer_mode = ks.page_drawer_mode;

    Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width((width - 24.0).max(180.0));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if drawer_mode == 1 { crate::i18n::say("Comments") } else { crate::i18n::say("Version History") })
                    .size(14.0)
                    .family(semibold_family())
                    .color(text_primary()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if super::super::nsm::close_button(ui, "pmd_close", "Close").clicked() {
                    close_drawer = true;
                }
            });
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        let comment_draft = &mut ks.comment_draft;
        if let Some(note) = ks.notes.iter_mut().find(|n| n.id == aid) {
            let drawer_in_w = (width - 24.0).max(180.0);
            if drawer_mode == 1 {
                ui.horizontal(|ui| {
                    let te = nsm::input_group(
                        ui,
                        ("ncmt_in", aid),
                        IconKind::StickyNote,
                        comment_draft,
                        crate::i18n::say("Add a comment…"),
                        (drawer_in_w - 64.0).max(110.0),
                    );
                    if (te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                        || nsm::button(ui, "ncmt_post", None, crate::i18n::say("Post"), ButtonVariant::Primary, 28.0).clicked()
                    {
                        let txt = std::mem::take(comment_draft).trim().to_owned();
                        if !txt.is_empty() {
                            note.comments.insert(
                                0,
                                PageComment {
                                    id: Uuid::new_v4(),
                                    author: crate::i18n::say("You").into(),
                                    text: txt,
                                    resolved: false,
                                    created_at: Utc::now(),
                                },
                            );
                            dirty = true;
                        }
                    }
                });
                ui.add_space(10.0);
                ScrollArea::vertical().id_salt(("notion_cmt_scroll", aid)).auto_shrink([false, false]).show(ui, |ui| {
                    if note.comments.is_empty() {
                        super::super::empty::show(ui, IconKind::StickyNote, crate::i18n::say("No comments yet"), crate::i18n::say("Write one above: a question, a reminder, or what is still to do."), None);
                    } else {
                        for c in &mut note.comments {
                            Frame::new()
                                .fill(card_fill())
                                .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.set_width((drawer_in_w - 26.0).max(140.0));
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&c.author).size(11.5).family(semibold_family()).color(text_primary()));
                                        ui.label(RichText::new(c.created_at.said("%b %d %H:%M")).size(10.0).family(mono_family()).color(text_muted()));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if soft_button(ui, if c.resolved { crate::i18n::say("Reopen") } else { crate::i18n::say("Resolve ✓") }).clicked() {
                                                c.resolved = !c.resolved;
                                                dirty = true;
                                            }
                                        });
                                    });
                                    ui.add_space(4.0);
                                    let rt = if c.resolved {
                                        RichText::new(&c.text).size(12.0).strikethrough().color(text_muted())
                                    } else {
                                        RichText::new(&c.text).size(12.5).color(text_secondary())
                                    };
                                    ui.add(egui::Label::new(rt).wrap());
                                });
                            ui.add_space(6.0);
                        }
                    }
                });
            } else {
                // VERSION HISTORY RESTORE
                if super::super::nsm::button(ui, "nvh_snap", Some(IconKind::Plus), crate::i18n::say("Save Snapshot Now"), super::super::nsm::ButtonVariant::Secondary, 28.0).clicked() {
                    note.sync_body_from_blocks();
                    note.push_snapshot();
                    dirty = true;
                }
                ui.add_space(10.0);
                let mut restore_idx = None;
                ScrollArea::vertical().id_salt(("notion_hist_scroll", aid)).show(ui, |ui| {
                    if note.history.is_empty() {
                        super::super::empty::show(ui, IconKind::Clock, crate::i18n::say("No versions yet"), crate::i18n::say("A version keeps the page as it is now, so that you can go back to it."), None);
                    } else {
                        for (idx, snap) in note.history.iter().enumerate().rev() {
                            Frame::new()
                                .fill(card_fill())
                                .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_width((width - 44.0).max(140.0));
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(snap.saved_at.format("%Y-%m-%d %H:%M").to_string()).size(11.0).family(mono_family()).color(text_muted()));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if soft_button(ui, crate::i18n::say("Restore")).clicked() {
                                                restore_idx = Some(idx);
                                            }
                                        });
                                    });
                                    ui.label(RichText::new(&snap.title).size(12.5).family(semibold_family()).color(text_primary()));
                                });
                            ui.add_space(6.0);
                        }
                    }
                });
                if let Some(ri) = restore_idx {
                    let snap = note.history[ri].clone();
                    note.title = snap.title;
                    note.body = snap.body;
                    note.blocks.clear();
                    note.ensure_blocks();
                    note.updated_at = Utc::now();
                    dirty = true;
                }
            }
        }
    });

    if close_drawer {
        ks.page_drawer_mode = 0;
    }
    if dirty {
        ks.dirty = true;
    }
}

// =================================================================================================
// 7. FULL-PAGE & INLINE 8-VIEW NOTION DATABASES (Table | Board | Timeline | Calendar | Gallery | List | Chart | Form)
// =================================================================================================
