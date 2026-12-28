//! The row above a page: where it is, its history and its menu.

use super::*;
use crate::ui::spoken::Tip as _;

pub(super) fn show_notion_topbar(ui: &mut Ui, ks: &mut KnowledgeSpace, width: f32) {
    let mut jump_page: Option<Uuid> = None;
    let mut duplicate_active = false;
    let mut trash_active = false;
    let mut dirty = false;
    let mut toggle_drawer: Option<u8> = None;
    let mut export_vault = false;
    let (mut study_page, mut video_page, mut clip_page) = (false, false, false);
    let mut as_database = false;
    let has_children = ks.active_note_id.is_some_and(|id| {
        let mut live = ks.notes.iter().filter(|n| !n.trashed);
        live.any(|n| n.parent_id == Some(id))
    });

    let active_crumbs = if !ks.trash_open && ks.active_section == KnowledgeSection::Notes {
        ks.active_note_id
            .map(|id| ks.note_breadcrumbs(id))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let active_icon = ks
        .active_note_id
        .and_then(|id| ks.notes.iter().find(|n| n.id == id))
        .map(|n| n.icon.clone())
        .unwrap_or_else(|| "◇".into());
    let cur_drawer_mode = ks.page_drawer_mode;

    let show_page_actions = !ks.trash_open
        && ks.active_section == KnowledgeSection::Notes
        && ks.active_note_id.is_some();
    let show_edited_ts = width >= 820.0;
    let show_text_drawers = width >= 600.0;
    let right_reserve = if !show_page_actions {
        0.0
    } else if show_edited_ts {
        440.0
    } else if show_text_drawers {
        356.0
    } else {
        148.0
    };
    let inner_tb_w = (width - 32.0).max(200.0);
    let left_budget = (inner_tb_w - right_reserve - 8.0).max(116.0);

    Frame::new()
        .fill(if super::super::floating::on() {
            Color32::TRANSPARENT
        } else {
            bg_library_main()
        })
        .inner_margin(Margin::symmetric(16, 8))
        .show(ui, |ui| {
            ui.set_width(inner_tb_w);
            ui.set_height(28.0);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.allocate_ui_with_layout(
                    vec2(left_budget, 28.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_clip_rect(ui.max_rect());
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if !ks.sidebar_open
                            && nsm::icon_button(
                                ui,
                                "ntb_open_sb",
                                IconKind::Sidebar,
                                false,
                                ButtonSize::Sm,
                                crate::i18n::say("Open sidebar (Ctrl+\\)"),
                            )
                            .clicked()
                        {
                            ks.sidebar_open = true;
                        }

                        if ks.trash_open {
                            ui.label(
                                RichText::new(crate::i18n::say("Trash"))
                                    .size(13.0)
                                    .family(semibold_family())
                                    .color(text_primary()),
                            );
                        } else {
                            match ks.active_section {
                                KnowledgeSection::Today | KnowledgeSection::Tasks => {
                                    ui.label(
                                        RichText::new(crate::i18n::say("Home"))
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Calendar => {
                                    ui.label(
                                        RichText::new(crate::i18n::say("Calendar"))
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Journal => {
                                    ui.label(
                                        RichText::new(crate::i18n::say("Journal"))
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Tiles => {
                                    ui.label(
                                        RichText::new(crate::i18n::say("Boards"))
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Canvas => {
                                    ui.label(
                                        RichText::new(crate::i18n::say("Canvas"))
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Graph => {
                                    ui.label(
                                        RichText::new(crate::i18n::say("Knowledge Graph"))
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Bases => {
                                    let db_name = ks
                                        .active_base_id
                                        .and_then(|id| ks.bases.iter().find(|b| b.id == id))
                                        .or_else(|| ks.bases.first())
                                        .map(|b| b.name.clone())
                                        .unwrap_or_else(|| crate::i18n::say("Database").into());
                                    ui.label(
                                        RichText::new(crate::i18n::say("Databases"))
                                            .size(12.5)
                                            .color(text_muted()),
                                    );
                                    ui.label(RichText::new("/").size(12.0).color(text_muted()));
                                    ui.label(
                                        RichText::new(db_name)
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Notes => {
                                    let owned_segs: Vec<String> = active_crumbs
                                        .iter()
                                        .enumerate()
                                        .map(|(idx, (_, ctitle))| {
                                            let lbl = if ctitle.trim().is_empty() {
                                                crate::i18n::say("Untitled")
                                            } else {
                                                ctitle.as_str()
                                            };
                                            if idx + 1 == active_crumbs.len() {
                                                format!("{active_icon} {lbl}")
                                            } else {
                                                lbl.to_owned()
                                            }
                                        })
                                        .collect();
                                    let refs: Vec<&str> =
                                        owned_segs.iter().map(|s| s.as_str()).collect();
                                    if let Some(clicked_idx) = nsm::breadcrumb(ui, &refs)
                                        && let Some((cid, _)) = active_crumbs.get(clicked_idx)
                                    {
                                        jump_page = Some(*cid);
                                    }
                                }
                            }
                        }
                    },
                );

                // Right-aligned Notion Page Actions
                if !ks.trash_open
                    && ks.active_section == KnowledgeSection::Notes
                    && let Some(aid) = ks.active_note_id
                    && let Some(note) = ks.notes.iter_mut().find(|n| n.id == aid)
                {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        super::super::floating::capsule(ui, 36.0, 4.0, |ui| {
                            ui.spacing_mut().item_spacing.x = if super::super::floating::on() {
                                4.0
                            } else {
                                6.0
                            };

                            // Notion `···` Page Settings Menu
                            let more = nsm::icon_button(
                                ui,
                                ("ntb_more", note.id),
                                IconKind::MoreDots,
                                false,
                                ButtonSize::Sm,
                                crate::i18n::say("Page options"),
                            );
                            egui::Popup::menu(&more).show(|ui| {
                                ui.set_width(300.0);
                                nsm::divider(ui, Some(crate::i18n::say("Style")));
                                ui.add_space(4.0);
                                if nsm::button_group(
                                    ui,
                                    ("npg_font_grp", note.id),
                                    &mut note.font,
                                    &[
                                        (NotionPageFont::Sans, crate::i18n::say("Default")),
                                        (NotionPageFont::Serif, crate::i18n::say("Serif")),
                                        (NotionPageFont::Mono, crate::i18n::say("Mono")),
                                    ],
                                ) {
                                    dirty = true;
                                }
                                ui.add_space(6.0);
                                nsm::divider(ui, Some(crate::i18n::say("Page options")));
                                ui.add_space(4.0);
                                if nsm::checkbox(
                                    ui,
                                    ("npg_sm", note.id),
                                    &mut note.small_text,
                                    crate::i18n::say("Small text"),
                                )
                                .changed()
                                {
                                    dirty = true;
                                }
                                if nsm::checkbox(
                                    ui,
                                    ("npg_fw", note.id),
                                    &mut note.full_width,
                                    crate::i18n::say("Full width"),
                                )
                                .changed()
                                {
                                    dirty = true;
                                }
                                if nsm::checkbox(
                                    ui,
                                    ("npg_lk", note.id),
                                    &mut note.locked,
                                    crate::i18n::say("Lock page"),
                                )
                                .changed()
                                {
                                    dirty = true;
                                }
                                let mut is_ver = note.verified_at.is_some();
                                if nsm::checkbox(
                                    ui,
                                    ("npg_vf", note.id),
                                    &mut is_ver,
                                    crate::i18n::say("Verify wiki page"),
                                )
                                .changed()
                                {
                                    note.verified_at = if is_ver { Some(Utc::now()) } else { None };
                                    dirty = true;
                                }
                                ui.add_space(4.0);
                                nsm::divider(ui, Some(crate::i18n::say("Actions")));
                                ui.add_space(4.0);
                                if ui
                                    .button(crate::i18n::say("Save version snapshot"))
                                    .clicked()
                                {
                                    note.sync_body_from_blocks();
                                    note.push_snapshot();
                                    dirty = true;
                                    ui.close();
                                }
                                if ui
                                    .button(crate::i18n::say("Study this page\u{2026}"))
                                    .tip("Summary, quiz, cards and questions")
                                    .clicked()
                                {
                                    note.sync_body_from_blocks();
                                    study_page = true;
                                    ui.close();
                                }
                                if ui
                                    .button(crate::i18n::say("New page from a video\u{2026}"))
                                    .clicked()
                                {
                                    video_page = true;
                                    ui.close();
                                }
                                if ui
                                    .button(crate::i18n::say("New page from the web\u{2026}"))
                                    .clicked()
                                {
                                    clip_page = true;
                                    ui.close();
                                }
                                if has_children
                                    && ui
                                        .button(crate::i18n::say("Show its pages as a database"))
                                        .clicked()
                                {
                                    as_database = true;
                                    ui.close();
                                }
                                ui.separator();
                                if ui
                                    .button(crate::i18n::say("Copy link to this page"))
                                    .clicked()
                                {
                                    crate::ui::web_clip::copy_link(ui.ctx(), note.id, None);
                                    ui.close();
                                }
                                if crate::ui::web_clip::source_menu(ui, note) {
                                    ui.close();
                                }
                                if ui
                                    .button(crate::i18n::say("Export Markdown (.md)"))
                                    .clicked()
                                {
                                    note.sync_body_from_blocks();
                                    let md = note.to_plain_markdown();
                                    let fname =
                                        format!("{}.md", note.title.replace(['/', '\\', ':'], "_"));
                                    if let Some(dest) = rfd::FileDialog::new()
                                        .set_file_name(fname)
                                        .add_filter(crate::i18n::say("Markdown"), &["md"])
                                        .save_file()
                                    {
                                        crate::engine::job_pool::JobPool::global()
                                            .spawn_background(move || {
                                                let _ = std::fs::write(&dest, md);
                                            });
                                    }
                                    ui.close();
                                }
                                if ui
                                    .button(crate::i18n::say(
                                        "Export all pages as a Markdown vault…",
                                    ))
                                    .tip("A folder that Obsidian and other Markdown apps can open")
                                    .clicked()
                                {
                                    export_vault = true;
                                    ui.close();
                                }
                                if ui.button(crate::i18n::say("Duplicate page")).clicked() {
                                    duplicate_active = true;
                                    ui.close();
                                }
                                ui.separator();
                                if ui
                                    .button(
                                        RichText::new(crate::i18n::say("Move to Trash"))
                                            .color(status_danger()),
                                    )
                                    .clicked()
                                {
                                    trash_active = true;
                                    ui.close();
                                }
                            });

                            if nsm::icon_button(
                                ui,
                                ("ntb_panel", note.id),
                                IconKind::List,
                                cur_drawer_mode == panes::PANEL_MODE,
                                ButtonSize::Sm,
                                crate::i18n::say("Page panel: outline, links, graph and tags"),
                            )
                            .clicked()
                            {
                                toggle_drawer = Some(if cur_drawer_mode == panes::PANEL_MODE {
                                    0
                                } else {
                                    panes::PANEL_MODE
                                });
                            }

                            if nsm::icon_button(
                                ui,
                                ("ntb_star", note.id),
                                if note.pinned {
                                    IconKind::StarFilled
                                } else {
                                    IconKind::Star
                                },
                                false,
                                ButtonSize::Sm,
                                if note.pinned {
                                    crate::i18n::say("Remove from Favorites")
                                } else {
                                    crate::i18n::say("Add to Favorites")
                                },
                            )
                            .clicked()
                            {
                                note.pinned = !note.pinned;
                                dirty = true;
                            }

                            if show_text_drawers {
                                if nsm::button(
                                    ui,
                                    "ntb_hist",
                                    None,
                                    &counted(crate::i18n::say("History"), note.history.len()),
                                    if cur_drawer_mode == 2 {
                                        ButtonVariant::Secondary
                                    } else {
                                        ButtonVariant::Ghost
                                    },
                                    26.0,
                                )
                                .clicked()
                                {
                                    toggle_drawer = Some(if cur_drawer_mode == 2 { 0 } else { 2 });
                                }
                                let open_comments =
                                    note.comments.iter().filter(|c| !c.resolved).count();
                                if nsm::button(
                                    ui,
                                    "ntb_cmts",
                                    None,
                                    &counted(crate::i18n::say("Comments"), open_comments),
                                    if cur_drawer_mode == 1 {
                                        ButtonVariant::Secondary
                                    } else {
                                        ButtonVariant::Ghost
                                    },
                                    26.0,
                                )
                                .clicked()
                                {
                                    toggle_drawer = Some(if cur_drawer_mode == 1 { 0 } else { 1 });
                                }
                                if note.verified_at.is_some() {
                                    page_verified(ui);
                                }
                                if note.locked {
                                    ui.label(
                                        RichText::new(crate::i18n::say("Locked"))
                                            .size(11.5)
                                            .color(text_muted()),
                                    );
                                }
                            }
                            if show_edited_ts {
                                ui.label(
                                    RichText::new(friendly_edited_ago(note.updated_at))
                                        .size(11.5)
                                        .color(text_muted()),
                                );
                            }
                        })
                    });
                }
            });
        });

    let div_y = ui.cursor().top();
    if !super::super::floating::on() {
        let line = Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6));
        ui.painter().hline(ui.max_rect().x_range(), div_y, line);
    }

    if study_page {
        ks.wants = Some(crate::engine::knowledge_standalone::Wants::Study);
    } else if video_page {
        ks.wants = Some(crate::engine::knowledge_standalone::Wants::Video);
    } else if let Some(id) = ks.active_note_id.filter(|_| as_database) {
        ks.active_base_id =
            Some(ks.database_of(crate::engine::knowledge_rows::PageSource::Under(id)));
        ks.active_section = KnowledgeSection::Bases;
    } else if clip_page {
        ks.wants = Some(crate::engine::knowledge_standalone::Wants::Clip);
    }
    if export_vault && let Some(dir) = rfd::FileDialog::new().pick_folder() {
        for n in &mut ks.notes {
            n.sync_body_from_blocks();
        }
        let files = crate::engine::knowledge_inline::vault_files(ks);
        let ctx = ui.ctx().clone();
        crate::engine::job_pool::JobPool::global().spawn_background(move || {
            let msg = match crate::engine::knowledge_inline::write_vault(&dir, &files) {
                Ok(at) => {
                    crate::i18n::fill("{} pages exported to {}", &[&files.len(), &at.display()])
                }
                Err(e) => crate::i18n::fill("Could not export the vault: {e}", &[&e]),
            };
            ctx.data_mut(|d| d.insert_temp(notice_id(), msg));
            ctx.request_repaint();
        });
    }
    if let Some(dm) = toggle_drawer {
        ks.page_drawer_mode = dm;
        ks.side_peek_note_id = None;
    }
    if let Some(pid) = jump_page {
        ks.active_note_id = Some(pid);
        ks.record_recent_note(pid);
    }
    if duplicate_active
        && let Some(aid) = ks.active_note_id
        && let Some(copy) = sidebar::duplicate_page(ks, aid)
    {
        ks.active_note_id = Some(copy);
    }
    if trash_active && let Some(aid) = ks.active_note_id {
        ks.trash_page(aid);
    }
    if dirty {
        ks.dirty = true;
    }
}

// =================================================================================================
// 4. NOTION HOME (Greeting + Recently Visited Cards + My Tasks + Databases + Optional Bento)
// =================================================================================================
