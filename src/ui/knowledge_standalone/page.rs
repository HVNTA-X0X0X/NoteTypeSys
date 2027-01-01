//! A page: title, blocks and properties.

use super::*;
use crate::i18n::Said as _;
use crate::ui::carets;
use crate::ui::spoken::Tip as _;

pub(in crate::ui) fn show_notion_page_canvas(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    today: NaiveDate,
    dark: bool,
    width: f32,
    override_note_id: Option<Uuid>,
) {
    let is_side_peek = override_note_id.is_some();
    let shown = if ks.active_section == KnowledgeSection::Journal {
        ks.journal_page
    } else {
        ks.active_note_id
    };
    let Some(aid) = override_note_id.or(shown) else {
        ui.add_space(48.0);
        if super::super::empty::show(
            ui,
            IconKind::Page,
            crate::i18n::say("No page is open"),
            crate::i18n::say("Pick one on the left, or start with a blank one."),
            Some(crate::i18n::say("Create a page")),
        ) {
            let id = create_notion_page(ks, None);
            ks.active_note_id = Some(id);
        }
        return;
    };
    undo_keys(ui, ks, aid, is_side_peek);

    let meta_arc = {
        use std::hash::{Hash, Hasher};
        let mut h = rustc_hash::FxHasher::default();
        aid.hash(&mut h);
        ks.notes.len().hash(&mut h);
        for n in &ks.notes {
            n.id.hash(&mut h);
            n.trashed.hash(&mut h);
            n.title.hash(&mut h);
            n.icon.hash(&mut h);
            n.blocks.len().hash(&mut h);
            n.body.len().hash(&mut h);
            n.updated_at.hash(&mut h);
        }
        let sig = h.finish();
        NOTE_META_CACHE.with(|c| {
            let mut slots = c.borrow_mut();
            if let Some((_, arc)) = slots.iter().find(|(cs, _)| *cs == sig) {
                return std::sync::Arc::clone(arc);
            }
            let bl: Vec<(Uuid, String, String)> = ks
                .notes
                .iter()
                .find(|n| n.id == aid)
                .map(|n| n.title.to_ascii_lowercase())
                .map(|target_low| {
                    ks.notes
                        .iter()
                        .filter(|other| {
                            !other.trashed
                                && other.id != aid
                                && (other
                                    .wikilinks()
                                    .iter()
                                    .any(|w| w.to_ascii_lowercase() == target_low)
                                    || other.blocks.iter().any(|b| {
                                        b.kind == NotionBlockKind::PageLink
                                            && b.target_id == Some(aid)
                                    }))
                        })
                        .map(|o| (o.id, o.icon.clone(), o.title.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let pl: BTreeMap<Uuid, (String, String)> = ks
                .notes
                .iter()
                .filter(|n| !n.trashed)
                .map(|n| (n.id, (n.icon.clone(), n.title.clone())))
                .collect();
            let mut sc: BTreeMap<Uuid, usize> = BTreeMap::new();
            for n in ks.notes.iter().filter(|n| !n.trashed) {
                for b in &n.blocks {
                    if b.kind == NotionBlockKind::SyncedBlock
                        && let Some(gid) = b.target_id
                    {
                        *sc.entry(gid).or_insert(0) += 1;
                    }
                }
            }
            let arc = std::sync::Arc::new((bl, pl, sc));
            if slots.len() >= 4 {
                slots.remove(0);
            }
            slots.push((sig, std::sync::Arc::clone(&arc)));
            arc
        })
    };
    let (backlinks, page_lookup, synced_counts) = (meta_arc.0.as_slice(), &meta_arc.1, &meta_arc.2);
    let default_db_id = ks.bases.first().map(|b| b.id);
    let has_synced_clip = ks.synced_clipboard.is_some();

    let mut jump_to_page: Option<Uuid> = None;
    let mut create_subpage_here = false;
    let mut open_full_db: Option<Uuid> = None;
    let mut open_row_peek: Option<(Uuid, usize)> = None;
    let mut synced_edit: Option<(Uuid, String, String)> = None;
    let mut copy_sync_block: Option<(Uuid, String, String)> = None;
    let mut paste_sync_after: Option<usize> = None;
    let mut dirty = false;
    let mut nav = panes::InlineNav::default();
    let mut live_act = None;
    let link_pages: Vec<(String, String)> = page_lookup.values().cloned().collect();
    panes::link_menu_keys(ui.ctx());

    let Some(note_idx) = ks.notes.iter().position(|n| n.id == aid) else {
        return;
    };
    if ks.notes[note_idx].blocks.is_empty() {
        ks.notes[note_idx].ensure_blocks();
    }

    let toc_headings: Vec<(Uuid, u8, String)> = ks.notes[note_idx]
        .blocks
        .iter()
        .filter_map(|b| match b.kind {
            NotionBlockKind::Heading1 if !b.text.trim().is_empty() => {
                Some((b.id, 1, b.text.clone()))
            }
            NotionBlockKind::Heading2 if !b.text.trim().is_empty() => {
                Some((b.id, 2, b.text.clone()))
            }
            NotionBlockKind::Heading3 if !b.text.trim().is_empty() => {
                Some((b.id, 3, b.text.clone()))
            }
            _ => None,
        })
        .collect();

    let full_width = ks.notes[note_idx].full_width || is_side_peek;
    let col_w = if full_width {
        (width - GUTTER_W - if is_side_peek { 20.0 } else { GUTTER_W }).max(240.0)
    } else {
        (width - 2.0 * GUTTER_W).clamp(280.0, 720.0)
    };
    // The block handles sit in this margin, so text lines up with the title.
    let side_pad = ((width - col_w) * 0.5).max(GUTTER_W);

    let area = ScrollArea::vertical()
        .id_salt(("notion_page_scroll", aid, is_side_peek))
        .auto_shrink([false, false]);
    super::super::floating::scroll(ui, area, |ui| {
        // 1. FULL-BLEED MESH COVER BANNER + FLOATING OVERLAPPING GLASS ICON BADGE
        let has_cover = ks.notes[note_idx].cover != NotionCover::None;
        let mut cover_bottom_y = None;
        if has_cover {
            let cov_h = if is_side_peek { 108.0 } else { 164.0 };
            let (cov_rect, cov_resp) = ui.allocate_exact_size(vec2(width, cov_h), Sense::hover());
            cover_bottom_y = Some(cov_rect.bottom());
            paint_cover_banner(
                ui.painter(),
                cov_rect,
                ks.notes[note_idx].cover,
                CornerRadius::ZERO,
            );

            // Floating glass Icon Badge overlapping the lower-left edge of the cover (signature Notion!)
            let badge_sz = if is_side_peek { 44.0_f32 } else { 56.0_f32 };
            let badge_rect = Rect::from_min_size(
                pos2(
                    cov_rect.left() + side_pad,
                    cov_rect.bottom() - badge_sz * 0.56,
                ),
                vec2(badge_sz, badge_sz),
            );
            ui.painter().rect_filled(
                badge_rect.translate(vec2(0.0, 4.0)),
                CornerRadius::same(16),
                Color32::from_black_alpha(if dark { 115 } else { 36 }),
            );
            ui.painter().rect(
                badge_rect,
                CornerRadius::same(16),
                card_fill(),
                Stroke::new(1.5_f32, border_subtle()),
                StrokeKind::Inside,
            );
            let g = if ks.notes[note_idx].icon.is_empty() {
                "◇"
            } else {
                ks.notes[note_idx].icon.as_str()
            };
            ui.painter().text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                g,
                FontId::proportional(badge_sz * 0.48),
                accent_ink(),
            );

            let hovered = cov_resp.hovered()
                || ui
                    .ctx()
                    .pointer_hover_pos()
                    .is_some_and(|p| cov_rect.contains(p));
            if hovered && !ks.notes[note_idx].locked {
                let pill_r = Rect::from_min_max(
                    pos2(cov_rect.right() - 196.0, cov_rect.bottom() - 36.0),
                    pos2(cov_rect.right() - 16.0, cov_rect.bottom() - 8.0),
                );
                ui.painter().rect(
                    pill_r,
                    CornerRadius::same(8),
                    card_fill().gamma_multiply(0.88),
                    Stroke::new(1.0_f32, border_subtle()),
                    StrokeKind::Inside,
                );
                let mut bar_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(pill_r.shrink2(vec2(6.0, 0.0)))
                        .layout(Layout::right_to_left(Align::Center)),
                );
                if bar_ui.small_button(crate::i18n::say("Remove")).clicked() {
                    ks.notes[note_idx].cover = NotionCover::None;
                    dirty = true;
                }
                bar_ui.menu_button(crate::i18n::say("Change cover"), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.set_max_width(220.0);
                        for c in NotionCover::ALL {
                            if ui
                                .selectable_label(
                                    ks.notes[note_idx].cover == c,
                                    crate::i18n::say(c.label()),
                                )
                                .clicked()
                            {
                                ks.notes[note_idx].cover = c;
                                dirty = true;
                                ui.close();
                            }
                        }
                    });
                });
            }
        }

        let _ = cover_bottom_y;
        ui.add_space(if has_cover {
            if is_side_peek { 26.0 } else { 34.0 }
        } else if is_side_peek {
            16.0
        } else {
            32.0
        });

        // 2. CENTERED NOTION COLUMN
        ui.horizontal(|ui| {
                ui.add_space(side_pad);
                ui.allocate_ui_with_layout(vec2(col_w, ui.available_height().max(380.0)), Layout::top_down(Align::Min), |ui| {
                    ui.set_max_width(col_w);
                    let locked = ks.notes[note_idx].locked;
                    let page_font = ks.notes[note_idx].font;
                    let scale = if ks.notes[note_idx].small_text { 0.88_f32 } else { 1.0_f32 };

                    // Subtle Notion hover action strip (`Icon`, `+ Cover`, `+ Sub-page`, `Paste Synced`)
                    let journal_day = ks.notes[note_idx].journal_day();
                    if !locked && journal_day.is_none() {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.spacing_mut().button_padding = vec2(4.0, 2.0);
                            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                            ui.menu_button(
                                RichText::new(crate::i18n::fill("{}  Change icon", &[&(if ks.notes[note_idx].icon.is_empty() { "◇" } else { ks.notes[note_idx].icon.as_str() })]))
                                    .size(11.5)
                                    .color(text_muted()),
                                |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.set_max_width(184.0);
                                        for g in PAGE_ICONS {
                                            if ui.selectable_label(ks.notes[note_idx].icon == g, RichText::new(g).size(15.0)).clicked() {
                                                ks.notes[note_idx].icon = g.to_owned();
                                                dirty = true;
                                                ui.close();
                                            }
                                        }
                                    });
                                },
                            );
                            if ks.notes[note_idx].cover == NotionCover::None {
                                ui.menu_button(RichText::new(crate::i18n::say("+ Add cover")).size(11.5).color(text_muted()), |ui| {
                                    for c in NotionCover::ALL {
                                        if c != NotionCover::None && ui.selectable_label(false, crate::i18n::say(c.label())).clicked() {
                                            ks.notes[note_idx].cover = c;
                                            dirty = true;
                                            ui.close();
                                        }
                                    }
                                });
                            }
                            if !is_side_peek
                                && ui.add(egui::Button::new(RichText::new(crate::i18n::say("+ Sub-page")).size(11.5).color(text_muted())).frame(false)).clicked()
                            {
                                create_subpage_here = true;
                            }
                            if has_synced_clip
                                && ui.add(egui::Button::new(RichText::new(crate::i18n::say("↻ Paste Synced Block")).size(11.5).color(status_danger())).frame(false)).clicked()
                            {
                                paste_sync_after = Some(ks.notes[note_idx].blocks.len().saturating_sub(1));
                            }
                        });
                        ui.add_space(4.0);
                    }

                    // Huge Frameless 36 px Notion Title (shows inline icon only when no cover badge is drawn)
                    if let Some(day) = journal_day {
                        ui.label(
                            RichText::new(super::super::knowledge_journal::long_name(day, today))
                                .size(24.0)
                                .family(display_family())
                                .color(text_primary()),
                        );
                    } else {
                    ui.horizontal(|ui| {
                        let t_sz = if is_side_peek { 26.0 } else { 36.0 } * scale;
                        if !has_cover {
                            let g = if ks.notes[note_idx].icon.is_empty() { "◇" } else { ks.notes[note_idx].icon.as_str() };
                            ui.label(RichText::new(g).size(t_sz * 0.85).color(accent_ink()));
                            ui.add_space(6.0);
                        }
                        ui.add_enabled_ui(!locked, |ui| {
                            let title_id = Id::unique(("notion_pg_title", aid, is_side_peek));
                            let title_focused = ui.ctx().memory(|m| m.has_focus(title_id));
                            let title_enter = title_focused
                                && ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                            if title_enter && let Some(first_b) = ks.notes[note_idx].blocks.first() {
                                ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), first_b.id));
                            }
                            let title_before = ks.notes[note_idx].title.clone();
                            if ui
                                .add(
                                    egui::TextEdit::multiline(&mut ks.notes[note_idx].title)
                                        .id(title_id)
                                        .font(FontId::new(t_sz, page_font_family(page_font, true)))
                                        .frame(egui::Frame::NONE)
                                        .desired_rows(1).align(egui::Align2::LEFT_CENTER)
                                        .hint_text(crate::i18n::say("Untitled"))
                                        .desired_width((col_w - if has_cover { 8.0 } else { 44.0 }).max(160.0)),
                                )
                                .changed()
                            {
                                ks.notes[note_idx].title = ks.notes[note_idx].title.replace('\n', " ");
                                panes::title_edited(ui.ctx(), aid, &title_before, title_id);
                                ks.notes[note_idx].updated_at = Utc::now();
                                dirty = true;
                            }
                        });
                    });
                    }

                    ui.add_space(6.0);

                    if is_side_peek && !backlinks.is_empty() {
                        egui::CollapsingHeader::new(RichText::new(crate::i18n::fill("{} backlink(s)", &[&backlinks.len()])).size(11.5).color(text_muted()))
                            .id_salt(("notion_bl", aid, is_side_peek))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    for (bid, bicon, btitle) in backlinks {
                                        let g = if bicon.is_empty() { "◇" } else { bicon.as_str() };
                                        if super::super::widgets::tool_chip(ui, &format!("{g} {btitle}"), false).clicked() {
                                            jump_to_page = Some(*bid);
                                        }
                                    }
                                });
                            });
                        ui.add_space(4.0);
                    }

                    if journal_day.is_none() {
                    show_notion_page_properties(
                        ui,
                        &mut ks.notes[note_idx],
                        &mut ks.note_tag_draft,
                        &mut ks.note_prop_key_draft,
                        &mut ks.note_prop_val_draft,
                        locked,
                        &mut dirty,
                    );

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(12.0);
                    }

                    // =========================================================================
                    // 20-TYPE NOTION BLOCK STREAM
                    // =========================================================================
                    let mut insert_after: Option<(usize, NotionBlock)> = None;
                    let mut remove_idx: Option<usize> = None;
                    let mut move_step: Option<(usize, bool)> = None;
                    let mut indent_step: Option<(usize, bool)> = None;
                    let mut drop_rows: Vec<(usize, Rect)> = Vec::new();
                    let drop_left = ui.cursor().left();
                    let mut duplicate_idx: Option<usize> = None;
                    let mut spawn_subpage_for_block: Option<usize> = None;
                    let mut open_slash_for: Option<Uuid> = None;
                    let mut asked: Option<(usize, block_keys::Ask)> = None;

                    let _block_count = ks.notes[note_idx].blocks.len();
                    let mut numbers = [0usize; tree::MAX_INDENT as usize + 1];
                    let hidden = tree::hidden(&ks.notes[note_idx].blocks);
                    let pending_focus = ui.ctx().data(|d| d.get_temp::<Uuid>(focus_block_id()));
                    let mut consumed_focus = false;

                    for (bi, is_hidden) in hidden.into_iter().enumerate() {
                        let bkind = ks.notes[note_idx].blocks[bi].kind;
                        let level = ks.notes[note_idx].blocks[bi].indent.min(tree::MAX_INDENT);
                        let numbered_counter = next_number(&mut numbers, usize::from(level), bkind);
                        if is_hidden {
                            continue;
                        }
                        let bid = ks.notes[note_idx].blocks[bi].id;
                        if !locked && ui.memory(|m| m.has_focus(Id::unique(("nb_te", bid, is_side_peek)))) {
                            if ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::Tab)) {
                                indent_step = Some((bi, false));
                            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab)) {
                                indent_step = Some((bi, true));
                            }
                        }
                        let inset = f32::from(level) * blocks_ui::INDENT_W;

                        let block_row = ui.push_id((bid, is_side_peek), |ui| {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;

                                ui.add_space(inset);
                                // Hover handles (`+` and `⋮⋮`) in the page margin.
                                let g_rect = Rect::from_min_size(
                                    ui.cursor().min - vec2(GUTTER_W - 4.0, 2.0),
                                    vec2(GUTTER_W - 8.0, 26.0),
                                );
                                let row_band = Rect::from_min_size(g_rect.min, vec2(col_w + GUTTER_W, 34.0));
                                let held = blocks_ui::dragged(ui.ctx());
                                let show_gutter = !locked && held.map_or_else(
                                    || ui.ctx().pointer_hover_pos().is_some_and(|p| row_band.contains(p)),
                                    |d| d.block == bid && d.peek == is_side_peek,
                                );
                                if show_gutter {
                                    let mut g_ui = ui.new_child(
                                        egui::UiBuilder::new().max_rect(g_rect).layout(Layout::left_to_right(Align::Center)),
                                    );
                                    g_ui.spacing_mut().item_spacing.x = 2.0;
                                    g_ui.spacing_mut().button_padding = vec2(4.0, 2.0);
                                    g_ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                                    g_ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                                    if g_ui
                                        .add(egui::Button::new(RichText::new("+").size(13.0).color(text_muted())).frame(false))
                                        .tip("Add block below (/)")
                                        .clicked()
                                    {
                                        let new_b = NotionBlock::new(NotionBlockKind::Paragraph, "");
                                        open_slash_for = Some(new_b.id);
                                        insert_after = Some((bi, new_b));
                                    }
                                    let handle = g_ui.menu_button(RichText::new("⋮⋮").size(12.0).color(text_muted()), |ui| {
                                        ui.set_min_width(184.0);
                                        ui.menu_button(crate::i18n::say("Turn into"), |ui| {
                                            ScrollArea::vertical().id_salt(("turn_into", bid)).max_height(260.0).show(ui, |ui| {
                                                for k in NotionBlockKind::SLASH_ITEMS {
                                                    if ui.selectable_label(bkind == k, format!("{}  {}", k.badge(), crate::i18n::say(k.label()))).clicked() {
                                                        let blk = &mut ks.notes[note_idx].blocks[bi];
                                                        blk.kind = k;
                                                        if k == NotionBlockKind::SimpleTable && blk.table_rows.is_empty() {
                                                            blk.table_rows = NotionBlock::new(NotionBlockKind::SimpleTable, "").table_rows;
                                                        } else if k == NotionBlockKind::Callout && blk.tint.is_none() {
                                                            blk.tint = Some(CategoryTint::Sky);
                                                            blk.details = "✦".into();
                                                        } else if k == NotionBlockKind::Bookmark && blk.details.is_empty() {
                                                            blk.details = "https://".into();
                                                        } else if k == NotionBlockKind::SyncedBlock && blk.target_id.is_none() {
                                                            blk.target_id = Some(Uuid::new_v4());
                                                        } else if k == NotionBlockKind::InlineDatabase && blk.target_id.is_none() {
                                                            blk.target_id = default_db_id;
                                                        } else if k == NotionBlockKind::PageLink && blk.target_id.is_none() {
                                                            spawn_subpage_for_block = Some(bi);
                                                        }
                                                        dirty = true;
                                                        ui.close();
                                                    }
                                                }
                                            });
                                        });
                                        ui.menu_button(crate::i18n::say("Color"), |ui| {
                                            if ui.selectable_label(ks.notes[note_idx].blocks[bi].tint.is_none(), crate::i18n::say("Default")).clicked() {
                                                ks.notes[note_idx].blocks[bi].tint = None;
                                                dirty = true;
                                                ui.close();
                                            }
                                            for t in CategoryTint::ALL {
                                                if ui.selectable_label(ks.notes[note_idx].blocks[bi].tint == Some(t), crate::i18n::say(t.label())).clicked() {
                                                    ks.notes[note_idx].blocks[bi].tint = Some(t);
                                                    dirty = true;
                                                    ui.close();
                                                }
                                            }
                                        });
                                        if ui.button(crate::i18n::say("↻ Copy & Sync block")).clicked() {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            blk.kind = NotionBlockKind::SyncedBlock;
                                            let gid = *blk.target_id.get_or_insert_with(Uuid::new_v4);
                                            copy_sync_block = Some((gid, blk.text.clone(), blk.details.clone()));
                                            dirty = true;
                                            ui.close();
                                        }
                                        if ui.button(crate::i18n::say("Copy link to this paragraph")).clicked() {
                                            crate::ui::web_clip::copy_link(ui.ctx(), ks.notes[note_idx].id, Some(bid));
                                            ui.close();
                                        }
                                        if let Some(url) = ks.notes[note_idx].properties.get(crate::engine::knowledge_vault::SOURCE).filter(|u| u.starts_with("http"))
                                            && !ks.notes[note_idx].blocks[bi].text.trim().is_empty()
                                            && ui.button(crate::i18n::say("Show in the original")).tip("Opens the web page at these words").clicked()
                                        {
                                            let words: String = crate::engine::knowledge_inline::parse(&ks.notes[note_idx].blocks[bi].text).into_iter().map(|s| s.text).collect();
                                            crate::ui::cloud_page::open_url(&crate::engine::web_clipper::to_words(url, &words));
                                            ui.close();
                                        }
                                        ui.separator();
                                        for (label, down) in [(crate::i18n::say("Move up"), false), (crate::i18n::say("Move down"), true)] {
                                            if ui.button(label).clicked() {
                                                move_step = Some((bi, down));
                                                ui.close();
                                            }
                                        }
                                        for (label, deeper) in [(crate::i18n::say("Indent"), true), (crate::i18n::say("Outdent"), false)] {
                                            if ui.button(label).clicked() {
                                                indent_step = Some((bi, deeper));
                                                ui.close();
                                            }
                                        }
                                        if ui.button(crate::i18n::say("Duplicate")).clicked() {
                                            duplicate_idx = Some(bi);
                                            ui.close();
                                        }
                                        ui.separator();
                                        if ui.button(RichText::new(crate::i18n::say("Delete")).color(status_danger())).clicked() {
                                            remove_idx = Some(bi);
                                            ui.close();
                                        }
                                    });
                                    blocks_ui::drag_handle(&g_ui, &handle.response, bid, is_side_peek);
                                }

                                let content_w = (col_w - inset).max(120.0);
                                ui.allocate_ui_with_layout(vec2(content_w, 24.0), Layout::top_down(Align::Min), |ui| {
                                    ui.set_max_width(content_w);
                                    let want_focus = pending_focus == Some(bid);
                                    if want_focus {
                                        consumed_focus = true;
                                    }

                                    let mut block_ask: Option<block_keys::Ask> = None;

                                    match bkind {
                                        NotionBlockKind::Image => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            dirty |= blocks_ui::image_block(ui, blk, content_w, locked);
                                        }
                                        NotionBlockKind::File => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            dirty |= blocks_ui::file_block(ui, blk, content_w, locked);
                                        }
                                        NotionBlockKind::Embed => {
                                            let (c, a) = blocks_ui::embed_block(ui, ks, (note_idx, bi), content_w, locked, &mut nav);
                                            dirty |= c;
                                            live_act = live_act.take().or(a);
                                        }
                                        NotionBlockKind::Query => {
                                            let (c, a) = blocks_ui::query_block(ui, ks, (note_idx, bi), content_w, locked, want_focus);
                                            dirty |= c;
                                            live_act = live_act.take().or(a);
                                        }
                                        NotionBlockKind::Divider => {
                                            ui.add_space(10.0);
                                            ui.separator();
                                            ui.add_space(10.0);
                                        }
                                        NotionBlockKind::TableOfContents => {
                                            Frame::new()
                                                .fill(fill_soft())
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::symmetric(12, 8))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 24.0).max(140.0));
                                                    ui.label(RichText::new(crate::i18n::say("Table of contents")).size(11.0).family(semibold_family()).color(text_muted()));
                                                    ui.add_space(4.0);
                                                    if toc_headings.is_empty() {
                                                        ui.label(RichText::new(crate::i18n::say("Add Heading 1–3 blocks to populate Table of Contents.")).size(11.5).color(text_muted()));
                                                    } else {
                                                        for (hid, lvl, htxt) in &toc_headings {
                                                            ui.horizontal(|ui| {
                                                                ui.add_space(((lvl.saturating_sub(1)) as f32) * 14.0);
                                                                let link = egui::Label::new(RichText::new(htxt).size(13.0 * scale).color(text_secondary()))
                                                                    .selectable(false)
                                                                    .sense(Sense::click());
                                                                if ui.add(link).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                                                    panes::scroll_to_block(ui.ctx(), *hid);
                                                                }
                                                            });
                                                        }
                                                    }
                                                });
                                        }
                                        NotionBlockKind::Equation => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            Frame::new()
                                                .fill(fill_soft())
                                                .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::symmetric(16, 12))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 32.0).max(140.0));
                                                    ui.vertical_centered(|ui| {
                                                        ui.label(RichText::new(crate::i18n::say("∑  BLOCK EQUATION")).size(9.5).family(semibold_family()).color(text_muted()));
                                                        ui.add_space(4.0);
                                                        ui.add_enabled_ui(!locked, |ui| {
                                                            let resp = ui.add(
                                                                crate::ui::theme::line_edit(&mut blk.text)
                                                                    .font(FontId::new(16.0 * scale, mono_family()))
                                                                    .align(egui::Align2::CENTER_CENTER)
                                                                    .frame(egui::Frame::NONE)
                                                                    .hint_text("E = mc^2")
                                                                    .desired_width((content_w - 48.0).max(120.0)),
                                                            );
                                                            if want_focus {
                                                                resp.request_focus();
                                                            }
                                                            if resp.changed() {
                                                                dirty = true;
                                                            }
                                                        });
                                                    });
                                                });
                                        }
                                        NotionBlockKind::Bookmark => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            Frame::new()
                                                .fill(card_fill())
                                                .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::symmetric(12, 12))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 24.0).max(140.0));
                                                    let inner_bm_w = (content_w - 24.0).max(140.0);
                                                    let has_open = blk.details.starts_with("http");
                                                    let text_bm_w = (inner_bm_w - if has_open { 96.0 } else { 28.0 }).max(96.0);
                                                    ui.horizontal(|ui| {
                                                        ui.label(RichText::new("⌘").size(15.0).color(accent_ink()));
                                                        ui.vertical(|ui| {
                                                            ui.set_width(text_bm_w);
                                                            ui.add_enabled_ui(!locked, |ui| {
                                                                if ui.add(crate::ui::theme::line_edit(&mut blk.text).font(FontId::new(13.5 * scale, semibold_family())).frame(egui::Frame::NONE).hint_text(crate::i18n::say("Bookmark title…")).desired_width(text_bm_w)).changed() {
                                                                    dirty = true;
                                                                }
                                                                if ui.add(crate::ui::theme::line_edit(&mut blk.details).font(FontId::new(11.5, mono_family())).text_color(accent_color()).frame(egui::Frame::NONE).hint_text("https://…").desired_width(text_bm_w)).changed() {
                                                                    dirty = true;
                                                                }
                                                            });
                                                        });
                                                        if has_open {
                                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                                if nsm::button(ui, ("nbm_open", bid), None, crate::i18n::say("Open ↗"), ButtonVariant::Secondary, 24.0).clicked() {
                                                                    crate::ui::cloud_page::open_note_link(ui.ctx(), &blk.details);
                                                                }
                                                            });
                                                        }
                                                    });
                                                });
                                        }
                                        NotionBlockKind::Columns2 => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let col_half = ((content_w - 12.0) * 0.5).max(100.0);
                                            ui.horizontal_top(|ui| {
                                                ui.spacing_mut().item_spacing.x = 12.0;
                                                for side in 0..2 {
                                                    ui.allocate_ui_with_layout(vec2(col_half, 52.0), Layout::top_down(Align::Min), |ui| {
                                                        Frame::new()
                                                            .fill(fill_soft())
                                                            .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .inner_margin(Margin::same(8))
                                                            .show(ui, |ui| {
                                                                ui.set_width((col_half - 16.0).max(80.0));
                                                                let buf = if side == 0 { &mut blk.text } else { &mut blk.details };
                                                                ui.add_enabled_ui(!locked, |ui| {
                                                                    if ui.add(egui::TextEdit::multiline(buf).font(FontId::new(13.0 * scale, page_font_family(page_font, false))).frame(egui::Frame::NONE).desired_rows(2).desired_width(f32::INFINITY).hint_text(if side == 0 { crate::i18n::say("Column 1…") } else { crate::i18n::say("Column 2…") })).changed() {
                                                                        dirty = true;
                                                                    }
                                                                });
                                                            });
                                                    });
                                                }
                                            });
                                        }
                                        NotionBlockKind::SyncedBlock => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let gid = *blk.target_id.get_or_insert_with(Uuid::new_v4);
                                            let copies = synced_counts.get(&gid).copied().unwrap_or(1);
                                            Frame::new()
                                                .fill(status_danger().gamma_multiply(0.06))
                                                .stroke(Stroke::new(1.5_f32, status_danger().gamma_multiply(0.65)))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::symmetric(12, 8))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 24.0).max(140.0));
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(crate::i18n::fill("Kept the same in {copies} places", &[&copies]))
                                                                .size(10.5)
                                                                .family(semibold_family())
                                                                .color(status_danger()),
                                                        );
                                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                            if soft_button(ui, crate::i18n::say("Copy & sync")).clicked() {
                                                                copy_sync_block = Some((gid, blk.text.clone(), blk.details.clone()));
                                                            }
                                                        });
                                                    });
                                                    ui.add_space(4.0);
                                                    ui.add_enabled_ui(!locked, |ui| {
                                                        let resp = ui.add(
                                                            egui::TextEdit::multiline(&mut blk.text)
                                                                .font(FontId::new(13.5 * scale, page_font_family(page_font, false)))
                                                                .frame(egui::Frame::NONE)
                                                                .desired_rows(1).align(egui::Align2::LEFT_CENTER)
                                                                .desired_width(f32::INFINITY)
                                                                .hint_text(crate::i18n::say("Edit synced content — updates live on every page…")),
                                                        );
                                                        if want_focus {
                                                            resp.request_focus();
                                                        }
                                                        if resp.changed() {
                                                            synced_edit = Some((gid, blk.text.clone(), blk.details.clone()));
                                                            dirty = true;
                                                        }
                                                    });
                                                });
                                        }
                                        NotionBlockKind::PageLink => {
                                            let tid = ks.notes[note_idx].blocks[bi].target_id;
                                            let (picon, ptitle) = tid
                                                .and_then(|t| page_lookup.get(&t).cloned())
                                                .unwrap_or_else(|| ("◇".into(), ks.notes[note_idx].blocks[bi].text.clone()));
                                            let lbl = if ptitle.trim().is_empty() { crate::i18n::say("Untitled") } else { ptitle.as_str() };
                                            let (r, resp) = ui.allocate_exact_size(vec2(content_w, 32.0), Sense::click());
                                            if resp.hovered() {
                                                ui.painter().rect_filled(r, CornerRadius::same(8), fill_soft());
                                            }
                                            ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::CENTER_CENTER, &picon, FontId::proportional(14.0), accent_ink());
                                            let link_clip = Rect::from_min_max(pos2(r.left() + 26.0, r.top()), pos2((r.right() - 26.0).max(r.left() + 40.0), r.bottom()));
                                            ui.painter().with_clip_rect(link_clip).text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, lbl, FontId::new(14.0 * scale, page_font_family(page_font, true)), text_primary());
                                            ui.painter().text(pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, "↗", FontId::proportional(12.0), text_muted());
                                            if resp.clicked() {
                                                if let Some(t) = tid {
                                                    jump_to_page = Some(t);
                                                } else {
                                                    spawn_subpage_for_block = Some(bi);
                                                }
                                            }
                                        }
                                        NotionBlockKind::InlineDatabase => {
                                            let all_db_choices: Vec<(Uuid, String)> = ks.bases.iter().map(|b| (b.id, b.name.clone())).collect();
                                            let target_db = ks.notes[note_idx].blocks[bi].target_id.or(default_db_id);
                                            let mut linked_view = ks.notes[note_idx].blocks[bi].view_id;
let old_mode = ks.notes[note_idx].blocks[bi].view_override.take();
                                            let mut linked_filter = ks.notes[note_idx].blocks[bi].filter_override.clone();
                                            let mut switch_target_db: Option<Uuid> = None;

                                            if let Some(db_id) = target_db
                                                && let Some(db_at) = ks.bases.iter().position(|b| b.id == db_id)
&& let (before, rest) = ks.bases.split_at_mut(db_at)
&& let Some((db, after)) = rest.split_first_mut()
                                            {
                                                db.prepare();
                                                let saved_view = db.active_view;
                                                // Older blocks stored a layout; it becomes a saved view.
                                                if let Some(mode) = old_mode {
                                                    let id = db.views.iter().find(|v| v.mode == mode).map(|v| v.id);
                                                    let id = id.unwrap_or_else(|| {
                                                        db.views.push(DbView::new(crate::i18n::say(mode.label()), mode));
                                                        db.views[db.views.len() - 1].id
                                                    });
                                                    linked_view = Some(id);
                                                    dirty = true;
                                                }
                                                if let Some(v) = linked_view.filter(|v| db.views.iter().any(|x| x.id == *v)) {
                                                    db.active_view = v;
                                                }
                                                let shown_view = db.active_view;
                                                Frame::new()
                                                    .fill(card_fill())
                                                    .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
                                                    .corner_radius(CornerRadius::same(12))
                                                    .inner_margin(Margin::same(12))
                                                    .show(ui, |ui| {
                                                        ui.set_width((content_w - 24.0).max(180.0));
                                                        ui.horizontal_wrapped(|ui| {
                                                            ui.label(RichText::new("↗").size(13.0).color(accent_ink()));
                                                            egui::ComboBox::from_id_salt(("linked_db_pick", bid))
                                                                .selected_text(RichText::new(&db.name).size(13.5).family(semibold_family()).color(text_primary()))
                                                                .width(160.0)
                                                                .show_ui(ui, |ui| {
                                                                    for (cid, cname) in &all_db_choices {
                                                                        if ui.selectable_label(*cid == db_id, cname).clicked() {
                                                                            switch_target_db = Some(*cid);
                                                                        }
                                                                    }
                                                                });
                                                            let _ = nsm::input_group(ui, ("linked_db_flt", bid), IconKind::Search, &mut linked_filter, crate::i18n::say("View filter…"), 132.0);
                                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                                if soft_button(ui, crate::i18n::say("Open full page ↗")).clicked() {
                                                                    open_full_db = Some(db_id);
                                                                }
                                                            });
                                                        });
                                                        ui.add_space(6.0);
                                                        let (d_dirty, row_open) = show_notion_database_widget(
                                                            ui,
                                                            db,
                                                            &DbReader::new(before, after, today),
                                                            &mut linked_filter,
                                                            &ks.notes,
&ks.events,
super::super::calendar::weekday_first_of(ks.calendar_sunday_first),
today,
                                                            true,
                                                        );
                                                        if db.active_view != shown_view {
                                                            linked_view = Some(db.active_view);
                                                            dirty = true;
                                                        }
                                                        if db.views.iter().any(|v| v.id == saved_view) {
                                                            db.active_view = saved_view;
                                                        }
                                                        if d_dirty {
                                                            dirty = true;
                                                        }
                                                        if let Some(ridx) = row_open {
                                                            open_row_peek = Some((db_id, ridx));
                                                        }
                                                    });
                                            }
                                            if let Some(new_tid) = switch_target_db {
                                                ks.notes[note_idx].blocks[bi].target_id = Some(new_tid);
                                                dirty = true;
                                            }
                                            if ks.notes[note_idx].blocks[bi].view_id != linked_view {
                                                ks.notes[note_idx].blocks[bi].view_id = linked_view;
                                            }
                                            if ks.notes[note_idx].blocks[bi].filter_override != linked_filter {
                                                ks.notes[note_idx].blocks[bi].filter_override = linked_filter;
                                                dirty = true;
                                            }
                                        }
                                        NotionBlockKind::Button => {
                                            let mut run_action: Option<(String, Option<Uuid>)> = None;
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let action_kind = if blk.details.is_empty() { "add_row" } else { blk.details.as_str() }.to_string();
                                            let btn_lbl = if blk.text.trim().is_empty() {
                                                match action_kind.as_str() {
                                                    "new_subpage" => crate::i18n::say("New Sub-page"),
                                                    "checkin" => crate::i18n::say("Insert Daily Check-in"),
                                                    "stamp_date" => crate::i18n::say("Stamp Today's Date"),
                                                    _ => crate::i18n::say("Add Row to Database"),
                                                }
                                            } else {
                                                blk.text.as_str()
                                            }
                                            .to_string();
                                            Frame::new()
                                                .fill(card_fill())
                                                .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
                                                .corner_radius(CornerRadius::same(12))
                                                .inner_margin(Margin::symmetric(12, 8))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 24.0).max(160.0));
                                                    ui.horizontal_wrapped(|ui| {
                                                        if nsm::button(ui, ("nblk_btn_run", bid), Some(IconKind::Sparkles), &btn_lbl, ButtonVariant::Primary, 28.0).clicked() {
                                                            run_action = Some((action_kind.clone(), blk.target_id.or(default_db_id)));
                                                        }
                                                        if !locked {
                                                            ui.add_space(6.0);
                                                            if ui.add(crate::ui::theme::line_edit(&mut blk.text).frame(egui::Frame::NONE).hint_text(crate::i18n::say("Button label…")).desired_width(120.0)).changed() {
                                                                dirty = true;
                                                            }
                                                            egui::ComboBox::from_id_salt(("nblk_btn_act", bid))
                                                                .width(128.0)
                                                                .selected_text(match blk.details.as_str() {
                                                                    "new_subpage" => crate::i18n::say("Create Sub-page"),
                                                                    "checkin" => crate::i18n::say("Insert Check-in"),
                                                                    "stamp_date" => crate::i18n::say("Stamp Today"),
                                                                    _ => crate::i18n::say("Add DB Row"),
                                                                })
                                                                .show_ui(ui, |ui| {
                                                                    for (k, lbl) in [
                                                                        ("add_row", crate::i18n::say("Add DB Row")),
                                                                        ("new_subpage", crate::i18n::say("Create Sub-page")),
                                                                        ("checkin", crate::i18n::say("Insert Check-in")),
                                                                        ("stamp_date", crate::i18n::say("Stamp Today")),
                                                                    ] {
                                                                        if ui.selectable_label(blk.details == k, lbl).clicked() {
                                                                            blk.details = k.to_owned();
                                                                            dirty = true;
                                                                        }
                                                                    }
                                                                });
                                                        }
                                                    });
                                                });
                                            if let Some((act, target_db)) = run_action {
                                                match act.as_str() {
                                                    "new_subpage" => create_subpage_here = true,
                                                    "checkin" => {
                                                        let mut todo = NotionBlock::new(
                                                            NotionBlockKind::Todo,
                                                            format!("◷ {} — {}", today.said("%Y-%m-%d"), crate::i18n::say("Focus priority")),
                                                        );
                                                        todo.checked = false;
                                                        ks.notes[note_idx].blocks.insert(bi + 1, todo);
                                                        dirty = true;
                                                    }
                                                    "stamp_date" => {
                                                        let nb = NotionBlock::new(
                                                            NotionBlockKind::Paragraph,
                                                            format!("◷ {}", today.said("%A, %B %d, %Y")),
                                                        );
                                                        ks.notes[note_idx].blocks.insert(bi + 1, nb);
                                                        dirty = true;
                                                    }
                                                    _ => {
                                                        if let Some(did) = target_db
                                                            && let Some(db) = ks.bases.iter_mut().find(|b| b.id == did)
                                                        {
                                                            let mut row = BTreeMap::new();
                                                            row.insert("Name".into(), crate::i18n::fill("Quick item {}", &[&(db.rows.len() + 1)]));
                                                            row.insert("Status".into(), db.status_options.first().cloned().unwrap_or_else(|| crate::i18n::say("Planned").into()));
                                                            row.insert("Priority".into(), "Normal".into());
                                                            row.insert("Due".into(), today.format("%Y-%m-%d").to_string());
                                                            db.rows.push(row);
                                                            let ridx = db.rows.len() - 1;
                                                            db.run_automations_on_add(ridx, today);
                                                            dirty = true;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        NotionBlockKind::SimpleTable => {
                                            let tbl_rows = &mut ks.notes[note_idx].blocks[bi].table_rows;
                                            if tbl_rows.is_empty() {
                                                *tbl_rows = NotionBlock::new(NotionBlockKind::SimpleTable, "").table_rows;
                                            }
                                            let cols = tbl_rows[0].len().max(1);
                                            let cell_w = ((content_w - 24.0) / cols as f32).clamp(84.0, 220.0);
                                            Frame::new()
                                                .fill(card_fill())
                                                .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::same(8))
                                                .show(ui, |ui| {
                                                    ui.set_max_width((content_w - 16.0).max(160.0));
                                                    ScrollArea::horizontal().id_salt(("notion_stbl_h", bid)).show(ui, |ui| {
                                                        egui::Grid::new(("notion_stbl", bid)).striped(true).spacing([6.0, 4.0]).show(ui, |ui| {
                                                            for (ri, row) in tbl_rows.iter_mut().enumerate() {
                                                                if row.len() < cols {
                                                                    row.resize(cols, String::new());
                                                                }
                                                                for cell in row.iter_mut() {
                                                                    let font = FontId::new(12.5 * scale, if ri == 0 { semibold_family() } else { page_font_family(page_font, false) });
                                                                    ui.add_enabled_ui(!locked, |ui| {
                                                                        if ui.add_sized([cell_w, 24.0], crate::ui::theme::line_edit(cell).font(font).frame(egui::Frame::NONE)).changed() {
                                                                            dirty = true;
                                                                        }
                                                                    });
                                                                }
                                                                ui.end_row();
                                                            }
                                                        });
                                                    });
                                                    if !locked {
                                                        ui.add_space(4.0);
                                                        ui.horizontal(|ui| {
                                                            if soft_button(ui, crate::i18n::say("+ Row")).clicked() {
                                                                tbl_rows.push(vec![String::new(); cols]);
                                                                dirty = true;
                                                            }
                                                            if cols < 6 && soft_button(ui, crate::i18n::say("+ Column")).clicked() {
                                                                for (ri, row) in tbl_rows.iter_mut().enumerate() {
                                                                    row.push(if ri == 0 { crate::i18n::fill("Column {}", &[&(cols + 1)]) } else { String::new() });
                                                                }
                                                                dirty = true;
                                                            }
                                                        });
                                                    }
                                                });
                                        }
                                        NotionBlockKind::Code => {
                                            let query = crate::engine::dataview::is_query(&ks.notes[note_idx].blocks[bi].details);
                                            let mut text = true;
                                            if query {
                                                let (t, a) = crate::ui::dataview_block::show(ui, ks, (note_idx, bi), content_w);
                                                text = t;
                                                live_act = live_act.take().or(a);
                                            }
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            if text { Frame::new()
                                                .fill(card_fill())
                                                .stroke(Stroke::new(1.0_f32, cal_hairline(is_dark())))
                                                .corner_radius(CornerRadius::same(12))
                                                .inner_margin(Margin::same(12))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 24.0).max(160.0));
                                                    let is_mermaid = blk.details.trim().eq_ignore_ascii_case("mermaid");
                                                    let mmd_mode_id = Id::unique(("mmd_mode", bid));
                                                    let mut mmd_mode: u8 = if is_mermaid {
                                                        ui.ctx().data(|d| d.get_temp::<u8>(mmd_mode_id)).unwrap_or(1)
                                                    } else {
                                                        0
                                                    };
                                                    ui.horizontal(|ui| {
                                                        super::super::icons::paint_icon(
                                                            ui.painter(),
                                                            Rect::from_center_size(ui.cursor().min + vec2(8.0, 12.0), vec2(14.0, 14.0)),
                                                            IconKind::Terminal,
                                                            text_muted(),
                                                        );
                                                        ui.add_space(18.0);
                                                        ui.add_enabled_ui(!locked, |ui| {
                                                            if ui.add(crate::ui::theme::line_edit(&mut blk.details).font(FontId::new(11.5, mono_family())).text_color(text_secondary()).frame(egui::Frame::NONE).hint_text(crate::i18n::say("language (or mermaid)")).desired_width(116.0)).changed() {
                                                                dirty = true;
                                                            }
                                                        });
                                                        if is_mermaid {
                                                            let _ = nsm::button_group(ui, ("mmd_grp", bid), &mut mmd_mode, &[(0u8, "Code"), (1, crate::i18n::say("Split")), (2, crate::i18n::say("Preview"))]);
                                                            ui.ctx().data_mut(|d| d.insert_temp(mmd_mode_id, mmd_mode));
                                                        }
                                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                            let _ = nsm::copy_button(ui, Id::unique(("ncode_cp", bid)), &blk.text, crate::i18n::say("Copy"));
                                                        });
                                                    });
                                                    ui.add_space(6.0);
                                                    ui.separator();
                                                    ui.add_space(6.0);
                                                    if !is_mermaid || mmd_mode != 2 {
                                                        ui.add_enabled_ui(!locked, |ui| {
                                                            let te_id = Id::unique(("ncode_te", bid));
                                                            let resp = { carets::before(ui, te_id, &blk.text); let out = egui::TextEdit::multiline(&mut blk.text).id(te_id).font(FontId::new(12.5 * scale, mono_family())).frame(egui::Frame::NONE).desired_rows(3).desired_width(f32::INFINITY).hint_text(if is_mermaid { "graph TD\nA[Start] --> B{Check}\nB -->|Yes| C(Done)" } else { "// Write code…" }).show(ui); carets::finish(ui, te_id, &mut blk.text, out) };
                                                            if resp.changed() {
                                                                dirty = true;
                                                            }
                                                        });
                                                    }
                                                    if is_mermaid && mmd_mode != 0 {
                                                        if mmd_mode == 1 {
                                                            ui.add_space(8.0);
                                                        }
                                                        paint_mermaid_preview(ui, &blk.text, (content_w - 32.0).max(200.0));
                                                    }
                                                }); }
                                        }
                                        NotionBlockKind::Callout => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let (fill, bar, txt) = tint_colors(blk.tint.unwrap_or(CategoryTint::Sky), dark);
                                            let fr = Frame::new()
                                                .fill(fill)
                                                .stroke(Stroke::new(1.0_f32, bar.gamma_multiply(0.45)))
                                                .corner_radius(CornerRadius::same(12))
                                                .inner_margin(Margin::symmetric(16, 12))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 32.0).max(140.0));
                                                    ui.horizontal_top(|ui| {
                                                        let (ib_r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                                                        ui.painter().rect_filled(ib_r, CornerRadius::same(8), bar.gamma_multiply(0.18));
                                                        let g = if blk.details.is_empty() { "✦" } else { blk.details.as_str() };
                                                        ui.painter().text(ib_r.center(), Align2::CENTER_CENTER, g, FontId::proportional(14.0), bar);
                                                        ui.add_space(6.0);
                                                        ui.add_enabled_ui(!locked, |ui| {
                                                            let resp = ui.add(egui::TextEdit::multiline(&mut blk.text).font(FontId::new(13.5 * scale, page_font_family(page_font, false))).text_color(txt).frame(egui::Frame::NONE).desired_rows(1).align(egui::Align2::LEFT_CENTER).desired_width(f32::INFINITY).hint_text(crate::i18n::say("Type a callout…")));
                                                            if want_focus {
                                                                resp.request_focus();
                                                            }
                                                            if resp.changed() {
                                                                dirty = true;
                                                            }
                                                        });
                                                    });
                                                });
                                            let accent_bar = Rect::from_min_size(pos2(fr.response.rect.left() + 1.0, fr.response.rect.top() + 8.0), vec2(3.0, (fr.response.rect.height() - 16.0).max(8.0)));
                                            ui.painter().rect_filled(accent_bar, CornerRadius::same(2), bar);
                                        }
                                        NotionBlockKind::Toggle | NotionBlockKind::ToggleHeading => {
                                            let is_hdr = bkind == NotionBlockKind::ToggleHeading;
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            if is_hdr && bi > 0 {
                                                ui.add_space(6.0);
                                            }
                                            ui.horizontal(|ui| {
                                                if ui.add(egui::Button::new(RichText::new(if blk.checked { "▾" } else { "▸" }).size(if is_hdr { 16.0 } else { 13.0 }).color(text_secondary())).frame(false)).clicked() {
                                                    blk.checked = !blk.checked;
                                                    dirty = true;
                                                }
                                                ui.add_enabled_ui(!locked, |ui| {
                                                    let t_sz = if is_hdr { 20.5 * scale } else { 14.0 * scale };
                                                    let resp = ui.add(crate::ui::theme::line_edit(&mut blk.text).font(FontId::new(t_sz, page_font_family(page_font, true))).frame(egui::Frame::NONE).hint_text(if is_hdr { crate::i18n::say("Toggle Heading 2…") } else { crate::i18n::say("Toggle…") }).desired_width((content_w - 28.0).max(120.0)));
                                                    if want_focus {
                                                        resp.request_focus();
                                                    }
                                                    if resp.changed() {
                                                        dirty = true;
                                                    }
                                                });
                                            });
                                            if blk.checked {
                                                ui.horizontal(|ui| {
                                                    ui.add_space(22.0);
                                                    ui.add_enabled_ui(!locked, |ui| {
                                                        if ui.add(egui::TextEdit::multiline(&mut blk.details).font(FontId::new(13.5 * scale, page_font_family(page_font, false))).frame(egui::Frame::NONE).desired_rows(2).desired_width((content_w - 26.0).max(120.0)).hint_text(crate::i18n::say("Inside toggle…"))).changed() {
                                                            dirty = true;
                                                        }
                                                    });
                                                });
                                            }
                                        }
                                        NotionBlockKind::Quote => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let te_id = Id::unique(("nb_te", bid, is_side_peek));
                                            if !locked && ui.ctx().memory(|m| m.has_focus(te_id)) {
                                                let look = panes::InlineLook { size: 14.0 * scale, family: page_font_family(page_font, false), color: text_primary(), width: (content_w - 18.0).max(120.0) };
block_ask = block_keys::take(ui, te_id, &mut blk.text, &look);
                                            }
                                            let bar_col = blk.tint.map(|t| tint_colors(t, dark).1).unwrap_or_else(text_primary);
                                            ui.horizontal(|ui| {
// Rows as tall as their text, so the marker and the text share a centre.
ui.spacing_mut().interact_size.y = 20.0;
                                                let (bar_r, _) = ui.allocate_exact_size(vec2(3.0, 24.0), Sense::hover());
                                                ui.painter().rect_filled(bar_r, CornerRadius::same(2), bar_col);
                                                ui.add_space(8.0);
                                                ui.add_enabled_ui(!locked, |ui| {
                                                    let look = panes::InlineLook { size: 14.0 * scale, family: page_font_family(page_font, false), color: text_secondary(), width: (content_w - 18.0).max(120.0) };
let editing = want_focus || ui.ctx().memory(|m| m.has_focus(te_id));
if panes::inline_text(ui, &blk.text, editing, &look, &mut nav) {
if let Some(at) = nav.edit_at.take().filter(|_| !locked) {
panes::set_caret(ui.ctx(), te_id, at);
ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), bid));
ui.ctx().request_repaint();
}
return;
}
let mut styled = |ui: &Ui, t: &dyn egui::TextBuffer, _: f32| ui.fonts_mut(|f| f.layout_job(panes::edit_job(t.as_str(), &look)));
let resp = { carets::before(ui, te_id, &blk.text); let out = egui::TextEdit::multiline(&mut blk.text).id(te_id).layouter(&mut styled).lock_focus(true).font(FontId::new(14.0 * scale, page_font_family(page_font, false))).text_color(text_secondary()).frame(egui::Frame::NONE).desired_rows(1).align(egui::Align2::LEFT_CENTER).desired_width((content_w - 18.0).max(120.0)).hint_text(crate::i18n::say("Empty quote…")).show(ui); carets::finish(ui, te_id, &mut blk.text, out) };
                                                    if want_focus {
                                                        block_keys::arrive(ui, te_id, &blk.text, &look);
resp.request_focus();
                                                    }
                                                    if resp.changed() {
                                                        dirty = true;
                                                    }
                                                });
                                            });
                                        }
                                        NotionBlockKind::Todo => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let te_id = Id::unique(("nb_te", bid, is_side_peek));
                                            let is_focused = !locked && ui.ctx().memory(|m| m.has_focus(te_id));
                                            if is_focused {
                                                let look = panes::InlineLook { size: 14.5 * scale, family: page_font_family(page_font, false), color: text_primary(), width: (content_w - 28.0).max(120.0) };
block_ask = block_keys::take(ui, te_id, &mut blk.text, &look);
                                            }
                                            ui.horizontal_top(|ui| {
// Rows as tall as their text, so the marker and the text share a centre.
ui.spacing_mut().interact_size.y = 20.0;
                                                ui.add_enabled_ui(!locked, |ui| {
                                                    let font = FontId::new(14.5 * scale, page_font_family(page_font, false));
let line_h = ui.fonts_mut(|f| f.row_height(&font)).max(20.0);
ui.allocate_ui_with_layout(vec2(18.0, line_h), Layout::left_to_right(Align::Center), |ui| {
ui.set_min_height(line_h);
if super::super::nsm::motion::animated_check_button(ui, Id::unique(("nt_todo_chk", bid)), &mut blk.checked, accent_color()) {
                                                        dirty = true;
                                                    }
});
                                                    let look = panes::InlineLook { size: 14.5 * scale, family: page_font_family(page_font, false), color: if blk.checked { text_muted() } else { text_primary() }, width: (content_w - 28.0).max(120.0) };
let editing = want_focus || ui.ctx().memory(|m| m.has_focus(te_id));
if panes::inline_text(ui, &blk.text, editing, &look, &mut nav) {
if let Some(at) = nav.edit_at.take().filter(|_| !locked) {
panes::set_caret(ui.ctx(), te_id, at);
ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), bid));
ui.ctx().request_repaint();
}
return;
}
let mut styled = |ui: &Ui, t: &dyn egui::TextBuffer, _: f32| ui.fonts_mut(|f| f.layout_job(panes::edit_job(t.as_str(), &look)));
let resp = { carets::before(ui, te_id, &blk.text); let out = egui::TextEdit::multiline(&mut blk.text).id(te_id).layouter(&mut styled)
.lock_focus(true)
                                                            .font(FontId::new(14.5 * scale, page_font_family(page_font, false)))
                                                            .text_color(if blk.checked { text_muted() } else { text_primary() })
                                                            .frame(egui::Frame::NONE)
                                                            .desired_rows(1).align(egui::Align2::LEFT_CENTER)
                                                            .hint_text(crate::i18n::say("To-do"))
                                                            .desired_width((content_w - 28.0).max(120.0)).show(ui); carets::finish(ui, te_id, &mut blk.text, out) };
                                                    if want_focus {
                                                        block_keys::arrive(ui, te_id, &blk.text, &look);
 resp.request_focus();
                                                    }
                                                    let picked = resp.has_focus() && panes::link_menu(ui, te_id, &mut blk.text, &link_pages, resp.rect);
if resp.changed() || picked {
                                                        dirty = true;
                                                    }
                                                });
                                            });
                                        }
                                        NotionBlockKind::BulletList | NotionBlockKind::NumberedList => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let te_id = Id::unique(("nb_te", bid, is_side_peek));
                                            let is_focused = !locked && ui.ctx().memory(|m| m.has_focus(te_id));
                                            if is_focused {
                                                let look = panes::InlineLook { size: 14.5 * scale, family: page_font_family(page_font, false), color: text_primary(), width: (content_w - 24.0).max(120.0) };
block_ask = block_keys::take(ui, te_id, &mut blk.text, &look);
                                            }
                                            ui.horizontal_top(|ui| {
// Rows as tall as their text, so the marker and the text share a centre.
ui.spacing_mut().interact_size.y = 20.0;
let marker = if bkind == NotionBlockKind::BulletList { "•".to_owned() } else { format!("{numbered_counter}.") };
let marker = ui.painter().layout_no_wrap(marker, FontId::new(14.5 * scale, page_font_family(page_font, false)), text_secondary());
// Text starts at one edge whatever the number; long numbers push it out.
let (mark, _) = ui.allocate_exact_size(vec2(marker.size().x.max(18.0), 20.0), Sense::hover());
let body = ui.add_enabled_ui(!locked, |ui| {
                                                    let look = panes::InlineLook { size: 14.5 * scale, family: page_font_family(page_font, false), color: text_primary(), width: (content_w - 24.0).max(120.0) };
let editing = want_focus || ui.ctx().memory(|m| m.has_focus(te_id));
if panes::inline_text(ui, &blk.text, editing, &look, &mut nav) {
if let Some(at) = nav.edit_at.take().filter(|_| !locked) {
panes::set_caret(ui.ctx(), te_id, at);
ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), bid));
ui.ctx().request_repaint();
}
return;
}
let mut styled = |ui: &Ui, t: &dyn egui::TextBuffer, _: f32| ui.fonts_mut(|f| f.layout_job(panes::edit_job(t.as_str(), &look)));
let resp = { carets::before(ui, te_id, &blk.text); let out = egui::TextEdit::multiline(&mut blk.text).id(te_id).layouter(&mut styled)
.lock_focus(true)
                                                            .font(FontId::new(14.5 * scale, page_font_family(page_font, false)))
                                                            .frame(egui::Frame::NONE)
                                                            .desired_rows(1).align(egui::Align2::LEFT_CENTER)
                                                            .hint_text(crate::i18n::say("List"))
                                                            .desired_width((content_w - 24.0).max(120.0)).show(ui); carets::finish(ui, te_id, &mut blk.text, out) };
                                                    if want_focus {
                                                        block_keys::arrive(ui, te_id, &blk.text, &look);
 resp.request_focus();
                                                    }
                                                    let picked = resp.has_focus() && panes::link_menu(ui, te_id, &mut blk.text, &link_pages, resp.rect);
if resp.changed() || picked {
                                                        dirty = true;
                                                    }
                                                });
let line_h = marker.size().y;
let lines = (body.response.rect.height() / line_h).floor().max(1.0);
let top = body.response.rect.top() + (body.response.rect.height() - lines * line_h) / 2.0;
ui.painter().galley(pos2(mark.left(), top), marker, text_secondary());
                                            });
                                        }
                                        NotionBlockKind::Heading1
                                        | NotionBlockKind::Heading2
                                        | NotionBlockKind::Heading3
                                        | NotionBlockKind::Paragraph => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let te_id = Id::unique(("nb_te", bid, is_side_peek));
                                            let (sz, bold, hint) = match bkind {
                                                NotionBlockKind::Heading1 => (26.0 * scale, true, crate::i18n::say("Heading 1")),
                                                NotionBlockKind::Heading2 => (21.0 * scale, true, crate::i18n::say("Heading 2")),
                                                NotionBlockKind::Heading3 => (17.0 * scale, true, crate::i18n::say("Heading 3")),
                                                _ => (14.5 * scale, false, crate::i18n::say("Type '/' for commands…")),
                                            };
let own = crate::engine::knowledge_style::look(match bkind {
                                                NotionBlockKind::Heading1 => 1,
                                                NotionBlockKind::Heading2 => 2,
                                                NotionBlockKind::Heading3 => 3,
                                                _ => 0,
                                            });
                                            let sz = sz * own.size.unwrap_or(1.0);
let slash_active = ui.ctx().data(|d| d.get_temp::<SlashState>(slash_state_id())).is_some_and(|st| st.block_id == bid);
                                            let is_focused = !locked && ui.ctx().memory(|m| m.has_focus(te_id));
                                            if is_focused && !slash_active {
                                                let look = panes::InlineLook { size: sz, family: page_font_family(page_font, bold), color: text_primary(), width: content_w };
block_ask = block_keys::take(ui, te_id, &mut blk.text, &look);
                                            }

                                            if matches!(bkind, NotionBlockKind::Heading1 | NotionBlockKind::Heading2) && bi > 0 {
                                                ui.add_space(6.0);
                                            }
                                            let own_col = own.color.map(|[r, g, b]| egui::Color32::from_rgb(r, g, b));
                                            let txt_col = blk.tint.map(|t| tint_colors(t, dark).2).or(own_col).unwrap_or_else(text_primary);
                                            ui.add_enabled_ui(!locked, |ui| {
                                                let look = panes::InlineLook { size: sz, family: page_font_family(page_font, bold), color: txt_col, width: content_w };
// One line is as high with markup as without.
ui.spacing_mut().interact_size.y = 20.0;
let editing = want_focus || ui.ctx().memory(|m| m.has_focus(te_id));
if panes::inline_text(ui, &blk.text, editing, &look, &mut nav) {
if let Some(at) = nav.edit_at.take().filter(|_| !locked) {
panes::set_caret(ui.ctx(), te_id, at);
ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), bid));
ui.ctx().request_repaint();
}
return;
}
let mut styled = |ui: &Ui, t: &dyn egui::TextBuffer, _: f32| ui.fonts_mut(|f| f.layout_job(panes::edit_job(t.as_str(), &look)));
let resp = { carets::before(ui, te_id, &blk.text); let out = egui::TextEdit::multiline(&mut blk.text).id(te_id).layouter(&mut styled)
.lock_focus(true)
                                                        .font(FontId::new(sz, page_font_family(page_font, bold)))
                                                        .text_color(txt_col)
                                                        .frame(egui::Frame::NONE)
                                                        .desired_rows(1).align(egui::Align2::LEFT_CENTER)
                                                        .hint_text(hint)
                                                        .desired_width(content_w).show(ui); carets::finish(ui, te_id, &mut blk.text, out) };
                                                if want_focus {
                                                    block_keys::arrive(ui, te_id, &blk.text, &look);
 resp.request_focus();
                                                }
                                                let picked = resp.has_focus() && panes::link_menu(ui, te_id, &mut blk.text, &link_pages, resp.rect);
if resp.changed() || picked {
                                                    let _ = expand_inline_shorthands(&mut blk.text, today);
                                                    dirty = true;
                                                    if bkind == NotionBlockKind::Paragraph {
                                                        if let Some(rest) = blk.text.strip_prefix(">> ") {
                                                            blk.kind = NotionBlockKind::ToggleHeading;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("# ") {
                                                            blk.kind = NotionBlockKind::Heading1;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("## ") {
                                                            blk.kind = NotionBlockKind::Heading2;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("### ") {
                                                            blk.kind = NotionBlockKind::Heading3;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("- ").or_else(|| blk.text.strip_prefix("* ")) {
                                                            blk.kind = NotionBlockKind::BulletList;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("1. ") {
                                                            blk.kind = NotionBlockKind::NumberedList;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("[] ").or_else(|| blk.text.strip_prefix("[ ] ")) {
                                                            blk.kind = NotionBlockKind::Todo;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("> ") {
                                                            blk.kind = NotionBlockKind::Quote;
                                                            blk.text = rest.to_owned();
                                                        } else if blk.text == "---" {
                                                            blk.kind = NotionBlockKind::Divider;
                                                            blk.text.clear();
                                                        } else if blk.text == "$$" {
                                                            blk.kind = NotionBlockKind::Equation;
                                                            blk.text.clear();
                                                        } else if blk.text.starts_with('/') {
                                                            open_slash_for = Some(bid);
                                                        }
                                                    }
                                                }
                                            });
                                        }
                                    }

                                    if let Some(ask) = block_ask {
                                        asked = Some((bi, ask));
                                    }

                                    // Anchored `/` Slash Command Palette (all 20 block types)
                                    if !locked {
                                        let mut slash_opt = ui.ctx().data(|d| d.get_temp::<SlashState>(slash_state_id()));
                                        if open_slash_for == Some(bid) {
                                            let q_init = ks.notes[note_idx].blocks[bi].text.strip_prefix('/').unwrap_or("").to_owned();
                                            slash_opt = Some(SlashState { block_id: bid, query: q_init, selected: 0 });
                                        }
                                        if let Some(mut sl) = slash_opt
                                            && sl.block_id == bid
                                        {
                                            if let Some(after_slash) = ks.notes[note_idx].blocks[bi].text.strip_prefix('/') {
                                                sl.query = after_slash.to_owned();
                                            }
                                            let q_low = sl.query.trim().to_ascii_lowercase();
                                            let filtered: Vec<Slash> = Slash::all()
                                                .filter(|k| {
                                                    q_low.is_empty()
                                                        || nsm::contains_ascii_ci(crate::i18n::say(k.label()), &q_low)
                                                        || nsm::contains_ascii_ci(crate::i18n::say(k.description()), &q_low)
                                                        || nsm::contains_ascii_ci(k.badge(), &q_low)
                                                })
                                                .collect();
                                            let mut close_slash = false;
                                            let mut chosen: Option<Slash> = None;

                                            if ui.input(|i| i.key_pressed(Key::Escape)) {
                                                close_slash = true;
                                            } else if !filtered.is_empty() {
                                                if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                                                    sl.selected = (sl.selected + 1) % filtered.len();
                                                } else if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                                                    sl.selected = (sl.selected + filtered.len() - 1) % filtered.len();
                                                } else if ui.input(|i| i.key_pressed(Key::Enter)) {
                                                    chosen = Some(filtered[sl.selected.min(filtered.len() - 1)]);
                                                }
                                            }

                                            let moved = ui.input(|i| i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp));
                                            ui.add_space(4.0);
                                            let menu_top = ui.cursor().min;
                                            surfaces::frame(ui, 12, Elevation::Popover, Margin::same(8), |ui| {
                                                ui.set_max_width(320.0);
                                                ScrollArea::vertical().id_salt(("slash_pop", bid)).max_height(264.0).min_scrolled_height(264.0).show(ui, |ui| {
                                                    let mut last_cat = "";
                                                    for (idx, k) in filtered.iter().enumerate() {
                                                        if k.category() != last_cat {
                                                            if !last_cat.is_empty() {
                                                                ui.add_space(6.0);
                                                            }
                                                            nsm::divider(ui, Some(k.category()));
                                                            ui.add_space(2.0);
                                                            last_cat = k.category();
                                                        }
                                                        let is_sel = idx == sl.selected.min(filtered.len().saturating_sub(1));
                                                        let (r, resp) = ui.allocate_exact_size(vec2(296.0, 38.0), Sense::click());
                                                        if resp.hovered() {
                                                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                                        }
                                                        if is_sel && moved {
                                                            resp.scroll_to_me(None);
                                                        }
                                                        if is_sel || resp.hovered() {
                                                            ui.painter().rect(
                                                                r,
                                                                CornerRadius::same(8),
                                                                sidebar_active(),
                                                                Stroke::new(1.0_f32, accent_color().gamma_multiply(0.32)),
                                                                StrokeKind::Inside,
                                                            );
                                                        }
                                                        let badge_r = Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(26.0, 26.0));
                                                        ui.painter().rect(badge_r, CornerRadius::same(8), bg_library_main(), Stroke::new(1.0_f32, border_subtle()), StrokeKind::Inside);
                                                        ui.painter().text(badge_r.center(), Align2::CENTER_CENTER, k.badge(), FontId::new(11.0, semibold_family()), accent_ink());
                                                        ui.painter().text(pos2(r.left() + 42.0, r.top() + 12.0), Align2::LEFT_CENTER, crate::i18n::say(k.label()), FontId::new(12.5, semibold_family()), text_primary());
                                                        ui.painter().text(pos2(r.left() + 42.0, r.bottom() - 10.0), Align2::LEFT_CENTER, crate::i18n::say(k.description()), FontId::proportional(10.5), text_muted());
                                                        if resp.clicked() {
                                                            chosen = Some(*k);
                                                        }
                                                    }
                                                });
                                                nsm::command_palette_footer(ui, filtered.len());
                                            });
                                            // At the end of a page the menu would open below the window.
                                            let shown = (bid, filtered.len());
                                            let seen = Id::unique("slash_shown");
                                            if ui.data(|d| d.get_temp(seen)) != Some(shown) {
                                                let menu = Rect::from_min_max(menu_top, pos2(menu_top.x + 320.0, ui.min_rect().bottom()));
                                                ui.scroll_to_rect(menu, None);
                                                ui.data_mut(|d| d.insert_temp(seen, shown));
                                            }

                                            if let Some(item) = chosen {
                                                let blk = &mut ks.notes[note_idx].blocks[bi];
                                                let k = match item {
                                                    Slash::Kind(k) => k,
                                                    _ => blk.kind,
                                                };
                                                blk.kind = k;
                                                blk.text = item.text();
                                                if item == Slash::Drawing {
                                                    crate::ui::drawing::open(ui.ctx(), blk.id, "");
                                                }
                                                if !matches!(item, Slash::Kind(_)) {
                                                    // Only the text changes.
                                                } else if k == NotionBlockKind::Callout {
                                                    blk.tint = Some(CategoryTint::Sky);
                                                    blk.details = "✦".into();
                                                } else if k == NotionBlockKind::Code {
                                                    blk.details = "rust".into();
                                                } else if k == NotionBlockKind::Bookmark {
                                                    blk.details = "https://".into();
                                                } else if k == NotionBlockKind::Columns2 {
                                                    blk.details = crate::i18n::say("Right column…").into();
                                                } else if k == NotionBlockKind::SyncedBlock {
                                                    blk.target_id = Some(Uuid::new_v4());
                                                } else if k == NotionBlockKind::SimpleTable {
                                                    blk.table_rows = NotionBlock::new(NotionBlockKind::SimpleTable, "").table_rows;
                                                } else if k == NotionBlockKind::InlineDatabase {
                                                    blk.target_id = default_db_id;
                                                } else if k == NotionBlockKind::Button {
                                                    blk.details = "add_row".into();
                                                    blk.target_id = default_db_id;
                                                } else if k == NotionBlockKind::PageLink {
                                                    spawn_subpage_for_block = Some(bi);
                                                }
                                                dirty = true;
                                                close_slash = true;
                                                ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), bid));
                                            }
                                            if close_slash {
                                                ui.ctx().data_mut(|d| d.remove::<SlashState>(slash_state_id()));
                                            } else {
                                                ui.ctx().data_mut(|d| d.insert_temp(slash_state_id(), sl));
                                            }
                                        }
                                    }
                                });
                            });
                        });
                        drop_rows.push((bi, block_row.response.rect));
                        if !is_side_peek && panes::take_scroll(ui.ctx(), bid) {
                            block_row.response.scroll_to_me(Some(Align::TOP));
                        }
                        let flash = panes::flash(ui.ctx(), bid);
                        if flash > 0.0 {
                            let tint = accent_color().gamma_multiply(0.18 * flash);
                            ui.painter().rect_filled(block_row.response.rect.expand2(vec2(4.0, 2.0)), 6.0, tint);
                        }
                        ui.add_space(3.0);
                    }

                    if consumed_focus {
                        ui.ctx().data_mut(|d| d.remove::<Uuid>(focus_block_id()));
                    }

                    if let Some((bi, ask)) = asked {
                        let enter = matches!(ask, block_keys::Ask::Enter(_));
                        let blocks = &mut ks.notes[note_idx].blocks;
                        let (line, changed) = block_keys::act(ui.ctx(), blocks, bi, ask, is_side_peek);
                        if let Some(line) = line {
                            ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), line));
                            ui.ctx().request_repaint();
                            if enter && ks.journal_times && ks.notes[note_idx].journal_day().is_some() {
                                stamp_line(ui.ctx(), &mut ks.notes[note_idx].blocks, line, is_side_peek);
                            }
                        }
                        dirty |= changed;
                    }
                    if let Some((bi, new_b)) = insert_after {
                        if let Some(sl_id) = open_slash_for {
                            ui.ctx().data_mut(|d| d.insert_temp(slash_state_id(), SlashState { block_id: sl_id, query: String::new(), selected: 0 }));
                        }
                        tree::insert_below(&mut ks.notes[note_idx].blocks, bi, new_b);
                        dirty = true;
                    }
                    if let Some(bi) = paste_sync_after
                        && let Some((gid, txt, det)) = ks.synced_clipboard.clone()
                    {
                        let mut sb = NotionBlock::new(NotionBlockKind::SyncedBlock, txt);
                        sb.details = det;
                        sb.target_id = Some(gid);
                        tree::insert_below(&mut ks.notes[note_idx].blocks, bi, sb);
                        dirty = true;
                    }
                    if let Some((bi, down)) = move_step {
                        dirty |= tree::step(&mut ks.notes[note_idx].blocks, bi, down);
                    }
                    if let Some((bi, deeper)) = indent_step {
                        dirty |= tree::shift(&mut ks.notes[note_idx].blocks, bi, deeper);
                    }
                    if let Some(di) = duplicate_idx {
                        tree::duplicate(&mut ks.notes[note_idx].blocks, di);
                        dirty = true;
                    }
                    if let Some(ri) = remove_idx && ks.notes[note_idx].blocks.len() > 1 {
                        ks.notes[note_idx].blocks.remove(ri);
                        tree::settle(&mut ks.notes[note_idx].blocks);
                        dirty = true;
                    }
                    // Last, so that the rows still match the blocks when nothing else changed.
                    if !dirty {
                        dirty |= blocks_ui::drop_blocks(
                            ui,
                            &mut ks.notes[note_idx].blocks,
                            &drop_rows,
                            drop_left,
                            col_w,
                            is_side_peek,
                        );
                    }
                    if let Some(bi) = spawn_subpage_for_block {
                        let sub_id = create_notion_page(ks, Some(aid));
                        if let Some(parent) = ks.notes.iter_mut().find(|n| n.id == aid)
                            && let Some(blk) = parent.blocks.get_mut(bi)
                        {
                            blk.kind = NotionBlockKind::PageLink;
                            blk.target_id = Some(sub_id);
                            blk.text = crate::i18n::say("Untitled").into();
                        }
                        jump_to_page = Some(sub_id);
                        dirty = true;
                    }

                    if !locked {
                        let (_, tail_resp) = ui.allocate_exact_size(vec2(col_w, 140.0), Sense::click());
                        if tail_resp.clicked() {
                            let need_new = ks.notes[note_idx]
                                .blocks
                                .last()
                                .is_none_or(|b| b.kind != NotionBlockKind::Paragraph || !b.text.is_empty());
                            if need_new {
                                let nb = NotionBlock::new(NotionBlockKind::Paragraph, "");
                                let nbid = nb.id;
                                ks.notes[note_idx].blocks.push(nb);
                                ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), nbid));
                                dirty = true;
                            } else if let Some(last) = ks.notes[note_idx].blocks.last() {
                                ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), last.id));
                            }
                        }
                    }
                });
            });
    });

    if let Some((gid, txt, det)) = copy_sync_block {
        ks.synced_clipboard = Some((gid, txt, det));
    }
    if let Some((gid, txt, det)) = synced_edit {
        ks.propagate_synced_block(gid, &txt, &det);
    }
    if dirty {
        if let Some(n) = ks.notes.iter_mut().find(|n| n.id == aid) {
            n.sync_body_from_blocks();
            n.updated_at = Utc::now();
        }
        ks.dirty = true;
    }
    if let Some(n) = ks.notes.iter().find(|n| n.id == aid) {
        block_keys::remember(ui.ctx(), aid, &n.blocks);
    }
    if create_subpage_here {
        let sub_id = create_notion_page(ks, Some(aid));
        ks.active_note_id = Some(sub_id);
    }
    panes::finish_inline(ui, ks, nav);
    match live_act {
        Some(blocks_ui::LiveAct::Open(page, block)) => {
            ks.next_in_new_tab = ui.input(|i| i.modifiers.command);
            panes::open_page(ks, page);
            if let Some(b) = block {
                panes::scroll_to_block(ui.ctx(), b);
            }
        }
        Some(blocks_ui::LiveAct::Toggle(page, block)) => {
            if let Some(n) = ks.notes.iter_mut().find(|n| n.id == page)
                && let Some(b) = n.blocks.iter_mut().find(|b| b.id == block)
            {
                b.checked = !b.checked;
                n.sync_body_from_blocks();
                n.updated_at = Utc::now();
                ks.dirty = true;
            }
        }
        None => {}
    }
    if let Some(pid) = jump_to_page {
        ks.active_note_id = Some(pid);
        ks.active_section = KnowledgeSection::Notes;
        ks.side_peek_note_id = None;
        ks.record_recent_note(pid);
    }
    if let Some(db_id) = open_full_db {
        ks.active_base_id = Some(db_id);
        ks.active_section = KnowledgeSection::Bases;
    }
    if let Some((db_id, ridx)) = open_row_peek
        && let Some(row_pid) = ks.open_or_create_row_page(db_id, ridx)
    {
        ks.side_peek_note_id = Some(row_pid);
    }
}

/// Ctrl+Z in the page, unless another field such as its title has the caret.
pub(super) fn undo_keys(ui: &Ui, ks: &mut KnowledgeSpace, page: Uuid, side: bool) {
    let Some(n) = ks.notes.iter_mut().find(|n| n.id == page && !n.locked) else {
        return;
    };
    let mine = match ui.memory(|m| m.focused()) {
        Some(f) => n
            .blocks
            .iter()
            .any(|b| f == Id::unique(("nb_te", b.id, side))),
        None => !side,
    };
    if !mine {
        return;
    }
    if let Some(line) = block_keys::undo_keys(ui, page, &mut n.blocks, side) {
        n.sync_body_from_blocks();
        n.updated_at = Utc::now();
        ks.dirty = true;
        focus_line(ui.ctx(), line);
    }
}

/// Give the caret to a line when it is drawn next.
pub(in crate::ui) fn focus_line(ctx: &egui::Context, line: Uuid) {
    ctx.data_mut(|d| d.insert_temp(focus_block_id(), line));
}

/// Put the time in front of a new line of the journal, once a minute.
pub(in crate::ui) fn stamp_line(
    ctx: &egui::Context,
    blocks: &mut [NotionBlock],
    line: Uuid,
    side: bool,
) {
    let now = format!("{} ", Local::now().said("%H:%M"));
    if blocks.iter().any(|b| b.text.starts_with(&now)) {
        return;
    }
    if let Some(b) = blocks
        .iter_mut()
        .find(|b| b.id == line && b.kind == NotionBlockKind::Paragraph && b.text.is_empty())
    {
        panes::set_caret(ctx, Id::unique(("nb_te", line, side)), now.chars().count());
        b.text = now;
    }
}

/// One property line: a muted name in a fixed column, then the value, on one baseline.
pub(super) fn property_row(ui: &mut Ui, name: &str, value: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), 30.0);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (cell, _) = ui.allocate_exact_size(vec2(PROP_NAME_W, 30.0), Sense::hover());
        ui.painter().with_clip_rect(cell).text(
            cell.left_center(),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(13.0),
            text_muted(),
        );
        value(ui);
    });
}

pub(super) fn show_notion_page_properties(
    ui: &mut Ui,
    note: &mut KnowledgeNote,
    tag_draft: &mut String,
    prop_k: &mut String,
    prop_v: &mut String,
    locked: bool,
    dirty: &mut bool,
) {
    let value_w = (ui.available_width() - PROP_NAME_W - 44.0).clamp(96.0, 360.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    property_row(ui, crate::i18n::say("Tags"), |ui| {
        ui.add_enabled_ui(!locked, |ui| {
            ui.set_max_width(value_w + 28.0);
            if nsm::token_input(
                ui,
                ("notion_pg_tags", note.id),
                &mut note.tags,
                tag_draft,
                crate::i18n::say("Add a tag…"),
                false,
            ) {
                *dirty = true;
            }
        });
    });

    let mut rm_prop: Option<String> = None;
    for (k, v) in &mut note.properties {
        property_row(ui, k, |ui| {
            if locked {
                ui.label(RichText::new(v.as_str()).size(13.0).color(text_primary()));
                return;
            }
            let field = crate::ui::theme::line_edit(v)
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(13.0))
                .hint_text(crate::i18n::say("Empty"))
                .desired_width(value_w);
            if ui.add(field).changed() {
                *dirty = true;
            }
            if let Some(url) =
                crate::engine::web_clipper::web_address(v).filter(|_| v.starts_with("http"))
            {
                let open = egui::Button::new(RichText::new("↗").size(13.0).color(accent_ink()))
                    .frame(false);
                if ui.add(open).tip("Open in the browser").clicked() {
                    crate::ui::cloud_page::open_url(&url);
                }
            }
            let remove =
                egui::Button::new(RichText::new("×").size(13.0).color(text_muted())).frame(false);
            if ui.add(remove).tip("Remove property").clicked() {
                rm_prop = Some(k.clone());
            }
        });
    }
    if let Some(rk) = rm_prop {
        note.properties.remove(&rk);
        *dirty = true;
    }
    if locked {
        return;
    }
    let size = vec2(ui.available_width(), 30.0);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add(
            crate::ui::theme::line_edit(prop_k)
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(13.0))
                .hint_text(crate::i18n::say("+ Add property"))
                .desired_width(PROP_NAME_W),
        );
        if prop_k.trim().is_empty() {
            return;
        }
        let te_v = ui.add(
            crate::ui::theme::line_edit(prop_v)
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(13.0))
                .hint_text(crate::i18n::say("Value…"))
                .desired_width(150.0),
        );
        if (te_v.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
            || soft_button(ui, crate::i18n::say("Add")).clicked()
        {
            let k = std::mem::take(prop_k).trim().to_owned();
            let v = std::mem::take(prop_v).trim().to_owned();
            note.properties.insert(k, v);
            *dirty = true;
        }
    });
}

// =================================================================================================
// 6. NOTION SIDE PEEK DRAWER + PAGE COMMENTS & VERSION HISTORY DRAWER
// =================================================================================================
