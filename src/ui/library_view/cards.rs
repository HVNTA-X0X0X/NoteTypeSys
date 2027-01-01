//! Library grid/list views, cards, thumbnails, and context menus.

use super::gpui_popover_ex;
use super::modals::TrashDeleteTarget;
use super::modals::request_trash_delete;
use super::ops::convert_notebook;
use super::ops::duplicate_notebook;
use super::ops::restore_notebook;
#[cfg(debug_assertions)]
use super::ops::stress_fixture_cached;
use crate::i18n::Said as _;
use crate::model::archive::notebook_archive_path;
use crate::model::document::CoverStyle;
use crate::model::document::DocumentKind;
use crate::model::library::Folder;
use crate::model::library::NotebookMeta;
use crate::ui::icons::IconKind;
use crate::ui::icons::paint_folder_art;
use crate::ui::icons::paint_icon;
use crate::ui::library_pick::{self as pick, Item};
use crate::ui::live_icons;
use crate::ui::motion;
use crate::ui::spoken::Tip as _;
use crate::ui::state::AppScreen;
use crate::ui::state::LibrarySection;
use crate::ui::state::LockMode;
use crate::ui::state::LockPrompt;
use crate::ui::state::NoteSysApp;
use crate::ui::theme::*;
use crate::ui::widgets;
use egui::Color32;
use egui::CornerRadius;
use egui::Pos2;
use egui::Rect;
use egui::RichText;
use egui::ScrollArea;
use egui::Sense;
use egui::Stroke;
use egui::Ui;
use egui::Vec2;

pub(super) fn clone_visible_folder(
    app: &NoteSysApp,
    idx: usize,
    use_stress: bool,
) -> Option<Folder> {
    #[cfg(debug_assertions)]
    if use_stress {
        return stress_fixture_cached().0.get(idx).cloned();
    }
    let _ = use_stress;
    app.library.folders.get(idx).cloned()
}

pub(super) fn clone_visible_notebook(
    app: &NoteSysApp,
    idx: usize,
    use_stress: bool,
) -> Option<NotebookMeta> {
    #[cfg(debug_assertions)]
    if use_stress {
        return stress_fixture_cached().1.get(idx).cloned();
    }
    let _ = use_stress;
    app.library.notebooks.get(idx).cloned()
}

pub(super) fn show_library_grid(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    folder_idxs: &[usize],
    nb_idxs: &[usize],
    use_stress: bool,
    max_height: Option<f32>,
) {
    let (base_card_w, base_gap) = match crate::appearance::home_grid() {
        crate::appearance::HomeGridDensity::Compact => (154.0_f32, 32.0_f32),
        crate::appearance::HomeGridDensity::Standard => (188.0_f32, 54.0_f32),
        crate::appearance::HomeGridDensity::Large => (228.0_f32, 56.0_f32),
    };
    let fixed_cols = crate::appearance::home_columns() as usize;
    let (card_w, gap, cols) = if fixed_cols >= 2 {
        let g = (base_gap * 0.75).max(20.0);
        let cw = ((ui.available_width() - g * (fixed_cols.saturating_sub(1) as f32))
            / fixed_cols as f32)
            .clamp(132.0, 280.0);
        (cw, g, fixed_cols)
    } else {
        let c = ((ui.available_width() + base_gap) / (base_card_w + base_gap))
            .floor()
            .max(1.0) as usize;
        (base_card_w, base_gap, c)
    };
    let row_h = if app.library_ui.section == LibrarySection::Trash {
        300.0
    } else {
        276.0
    };
    let total_items = nb_idxs.len() + folder_idxs.len();
    let folders = folder_idxs
        .iter()
        .filter_map(|i| app.library.folders.get(*i));
    let notes = nb_idxs.iter().filter_map(|i| app.library.notebooks.get(*i));
    let order = notes.map(|n| Item::Note(n.id));
    let order = order.chain(folders.map(|f| Item::Folder(f.id))).collect();
    pick::begin(app, ui.available_rect_before_wrap(), Some(order), cols);
    let total_rows = total_items.div_ceil(cols);
    let item_gap_y = ui.spacing().item_spacing.y;

    let sa = ScrollArea::vertical()
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
    let now_utc = chrono::Utc::now();
    let today = chrono::Local::now().date_naive();
    // Single O(N) pass to index folder previews & note counts (avoids O(Folders * Notebooks) scan per frame).
    let folder_peeks: rustc_hash::FxHashMap<
        uuid::Uuid,
        (
            [crate::ui::folder_3d_peek::PeekCardItem; crate::ui::folder_3d_peek::MAX_PEEK_CARDS],
            usize,
            usize,
        ),
    > = if folder_idxs.is_empty() {
        rustc_hash::FxHashMap::default()
    } else {
        let mut map =
            rustc_hash::FxHashMap::with_capacity_and_hasher(folder_idxs.len(), Default::default());
        for nb in &app.library.notebooks {
            if !nb.trashed
                && let Some(fid) = nb.folder_id
            {
                let entry = map.entry(fid).or_insert_with(|| {
                    (
                        [crate::ui::folder_3d_peek::PeekCardItem::default();
                            crate::ui::folder_3d_peek::MAX_PEEK_CARDS],
                        0usize,
                        0usize,
                    )
                });
                entry.2 += 1;
                if entry.1 < crate::ui::folder_3d_peek::MAX_PEEK_CARDS {
                    let (cover_bg, _) = nb.cover.colors();
                    entry.0[entry.1] = crate::ui::folder_3d_peek::PeekCardItem {
                        notebook_id: Some(nb.id),
                        accent: cover_bg.to_egui(),
                    };
                    entry.1 += 1;
                }
            }
        }
        map
    };
    let empty_peek = (
        [crate::ui::folder_3d_peek::PeekCardItem::default();
            crate::ui::folder_3d_peek::MAX_PEEK_CARDS],
        0usize,
        0usize,
    );
    // The first folder starts where the bars above start, not where its (wider) cell does.
    let start_x = if crate::ui::floating::on() {
        0.5 * (150.0 - card_w).min(0.0)
    } else {
        0.0
    };
    let scroll_out = crate::ui::floating::scroll_rows(
        ui,
        sa,
        max_height,
        (row_h, total_rows),
        |ui, row_range| {
            pick::background(ui, app);
            for row_idx in row_range {
                let start = row_idx * cols;
                let end = (start + cols).min(total_items);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), (row_h - item_gap_y).max(200.0)),
                    egui::Layout::left_to_right(egui::Align::TOP),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        ui.add_space(start_x);
                        for pos in start..end {
                            if pos < nb_idxs.len() {
                                if let Some(nb) =
                                    clone_visible_notebook(app, nb_idxs[pos], use_stress)
                                {
                                    draw_notebook_card(ui, app, &nb, card_w, now_utc, today);
                                }
                            } else if let Some(f) = clone_visible_folder(
                                app,
                                folder_idxs[pos - nb_idxs.len()],
                                use_stress,
                            ) {
                                let pd = folder_peeks.get(&f.id).unwrap_or(&empty_peek);
                                draw_folder_card(ui, app, &f, card_w, today, &pd.0[..pd.1], pd.2);
                            }
                        }
                    },
                );
            }
        },
    );
    let max_scroll_y = (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0_f32);
    if max_scroll_y > 4.0_f32 {
        let p = (scroll_out.state.clamped_offset().y / max_scroll_y).clamp(0.0_f32, 1.0_f32);
        let top_bar = Rect::from_min_size(
            scroll_out.inner_rect.min,
            Vec2::new(scroll_out.inner_rect.width(), 2.0_f32),
        );
        motion::paint_scroll_progress(
            ui.painter(),
            top_bar,
            p,
            accent_color().gamma_multiply(0.55_f32),
        );
    }
}

/// (hover lift 0..1, press 0..1) for a library card.
pub(super) fn card_motion(ui: &Ui, resp: &egui::Response) -> (f32, f32) {
    let ctx = ui.ctx();
    let hovered = resp.hovered() && !motion::touch(ctx);
    let lift = motion::tween_move(
        ctx,
        resp.id.with("lift"),
        hovered as u8 as f32,
        0.16,
        motion::EASE_OUT,
    );
    let press = motion::tween_move(
        ctx,
        resp.id.with("press"),
        resp.is_pointer_button_down_on() as u8 as f32,
        if resp.is_pointer_button_down_on() {
            0.08
        } else {
            0.16
        },
        motion::EASE_OUT,
    );
    (lift, press)
}

/// First-page preview texture for a notebook card (cached; decoded asynchronously off the UI thread).
pub(super) fn notebook_thumbnail(
    ctx: &egui::Context,
    app: &mut NoteSysApp,
    nb: &NotebookMeta,
) -> Option<egui::TextureHandle> {
    let stamp = nb.modified_at.timestamp();
    if let Some((s, tex)) = app.lib_thumbs.get(&nb.id)
        && *s == stamp
    {
        return tex.clone();
    }
    app.request_thumbnail(ctx, nb.id, stamp);
    None
}

/// Card title: SF semibold, max two lines, breaks inside over-long words, ellipsis when cut, and the
/// full text on hover (break-ui: never truncate without a way to read the rest).
pub(super) fn card_title(
    ui: &mut Ui,
    text: &str,
    width: f32,
    size: f32,
    shift: f32,
) -> (Rect, f32) {
    let font = egui::FontId::proportional(size);
    let build = |break_anywhere: bool| {
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = width - 6.0;
        job.wrap.max_rows = 2;
        job.wrap.break_anywhere = break_anywhere;
        job.wrap.overflow_character = Some('\u{2026}');
        job.halign = egui::Align::Center;
        job.append(
            text,
            0.0,
            egui::TextFormat {
                font_id: font.clone(),
                color: text_primary(),
                ..Default::default()
            },
        );
        ui.fonts_mut(|f| f.layout_job(job))
    };
    // Break at word boundaries; only split inside a word when a single word is wider than the card
    // (URLs, snake_case, long compound names).
    let mut galley = build(false);
    if galley.rows.iter().any(|r| r.rect().width() > width - 4.0) {
        galley = build(true);
    }
    let row_h = ui.fonts_mut(|f| f.row_height(&font));
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(width, galley.size().y.max(row_h) + 2.0),
        Sense::hover(),
    );
    ui.painter().galley(
        Pos2::new(rect.center().x + shift, rect.top()),
        galley.clone(),
        text_primary(),
    );
    let rect = rect.translate(Vec2::new(shift, 0.0));
    let row_w = galley.rows.first().map(|r| r.rect().width()).unwrap_or(0.0);
    if galley.elided {
        resp.tip(text);
    }
    (rect, row_w)
}

/// What a notebook card says under its name: the date it changed, or in the Recycling Bin how many
/// days are left before it is deleted for good.
pub(super) fn card_date(
    app: &NoteSysApp,
    nb: &NotebookMeta,
    now_utc: chrono::DateTime<chrono::Utc>,
    today: chrono::NaiveDate,
) -> String {
    if nb.trashed
        && let Some(l) = crate::cloud::trash::label(&app.library, nb.id, now_utc)
    {
        return l;
    }
    friendly_date_on(nb.modified_at, today)
}

/// "Today at 01:10", "Yesterday at 22:04", otherwise "21 Nov 2026".
pub(crate) fn friendly_date(t: chrono::DateTime<chrono::Utc>) -> String {
    friendly_date_on(t, chrono::Local::now().date_naive())
}

pub(crate) fn friendly_date_on(
    t: chrono::DateTime<chrono::Utc>,
    today: chrono::NaiveDate,
) -> String {
    let local = t.with_timezone(&chrono::Local);
    let days = (today - local.date_naive()).num_days();
    match days {
        0 => crate::i18n::fill("Today at {}", &[&(local.said("%H:%M"))]),
        1 => crate::i18n::fill("Yesterday at {}", &[&(local.said("%H:%M"))]),
        _ => local.said("%-d %b %Y"),
    }
}

pub(super) fn draw_notebook_card(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    nb: &NotebookMeta,
    card_w: f32,
    now_utc: chrono::DateTime<chrono::Utc>,
    today: chrono::NaiveDate,
) {
    ui.vertical(|ui| {
        hide_while_gathering(ui, crate::ui::state::Undo::Notebook(nb.id));
        ui.set_width(card_w);
        let cover_h = 172.0f32;
        let cover_w = 131.0f32;

        let (outer, resp) = ui.allocate_exact_size(Vec2::new(card_w, 176.0), pick::sense(ui));
        let face = outer
            .with_max_y(outer.max.y + 8.0)
            .with_min_y(outer.min.y - 10.0);
        let opens = pick::item(ui, app, &resp, Item::Note(nb.id), face);
        pick::paint(ui, app, Item::Note(nb.id), face);
        // Bottom-aligned in the 166px slot so notebooks and folders share the same baseline.
        let (lift, press) = card_motion(ui, &resp);
        let card_rect = Rect::from_min_size(
            Pos2::new(
                outer.center().x - (cover_w + 7.0) * 0.5,
                outer.bottom() - cover_h - 2.0,
            ),
            Vec2::new(cover_w, cover_h),
        )
        .translate(Vec2::new(0.0, -4.0 * lift))
        .shrink(2.5 * press);
        // The shadow spreads as the card lifts; it never gets darker.
        ui.painter().add(
            egui::Shadow {
                offset: [0, (2.0 + 6.0 * lift) as i8],
                blur: (10.0 + 14.0 * lift) as u8,
                spread: 0,
                color: crate::ui::surfaces::SHADOW,
            }
            .as_shape(card_rect, 8),
        );

        let (primary, edge) = nb.cover.colors();
        let tint = |c: u8, k: f32| (c as f32 * k + 255.0 * (1.0 - k)) as u8;
        // Clean GoodNotes white sheet card with subtle 1px hairline border
        let has_cover = nb.cover != CoverStyle::NoCover
            && nb.kind == DocumentKind::Notebook
            && !nb.is_pdf_document;
        let card_r = if has_cover {
            CornerRadius {
                nw: 6,
                sw: 6,
                ne: 4,
                se: 4,
            }
        } else {
            CornerRadius::same(8)
        };
        if has_cover {
            // The page block peeking out on the right (GPUI cover geometry).
            let pg = Rect::from_min_size(
                Pos2::new(card_rect.left() + cover_w - 3.0, card_rect.top() + 3.0),
                Vec2::new(10.0, cover_h - 6.0),
            );
            ui.painter().rect_filled(
                pg,
                CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: 3,
                    se: 3,
                },
                Color32::from_rgb(0xE4, 0xEA, 0xE4),
            );
        }
        let card_rect = if has_cover {
            Rect::from_min_size(card_rect.min, Vec2::new(cover_w, cover_h))
        } else {
            card_rect
        };
        let paper_placeholder = if is_dark() {
            card_fill()
        } else {
            Color32::WHITE
        };
        ui.painter().rect_filled(
            card_rect,
            card_r,
            if has_cover {
                primary.to_egui()
            } else {
                paper_placeholder
            },
        );
        let inner = card_rect.shrink(if has_cover { 0.0 } else { 2.0 });
        if has_cover {
            // Cloth cover: a darker spine band, a soft top sheen and a ribbon, like a bound notebook.
            let spine = Rect::from_min_size(
                Pos2::new(card_rect.right() - 19.0, card_rect.top()),
                Vec2::new(7.0, card_rect.height()),
            );
            ui.painter().rect_filled(spine, 0.0, edge.to_egui());
            // Live Cover Inscription & Symbol Badge when configured on the open notebook
            if let Some(insc) = app
                .open_docs
                .iter()
                .find(|d| d.notebook.id == nb.id)
                .and_then(|d| d.notebook.cover_inscription.as_ref())
            {
                let y_frac = match insc.position.as_str() {
                    "top" => 0.24,
                    "bottom" => 0.78,
                    _ => 0.50,
                };
                let font_sz = match insc.size.as_str() {
                    "small" => 10.0,
                    "large" => 14.5,
                    _ => 12.0,
                };
                let cy = card_rect.top() + card_rect.height() * y_frac;
                let cx = card_rect.left() + (card_rect.width() - 20.0) * 0.5;
                if insc.backdrop {
                    let pill = Rect::from_center_size(
                        Pos2::new(cx, cy),
                        Vec2::new((card_rect.width() - 32.0).max(40.0), font_sz * 2.4),
                    );
                    ui.painter().rect_filled(
                        pill,
                        CornerRadius::same(8),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 210),
                    );
                }
                if let Some(ref sym) = insc.symbol {
                    ui.painter().text(
                        Pos2::new(cx, cy - font_sz * 1.15),
                        egui::Align2::CENTER_CENTER,
                        sym,
                        egui::FontId::proportional(font_sz + 3.0),
                        insc.color.to_egui(),
                    );
                }
                if !insc.text.trim().is_empty() {
                    ui.painter().text(
                        Pos2::new(cx, cy),
                        egui::Align2::CENTER_CENTER,
                        &insc.text,
                        egui::FontId::new(font_sz, semibold_family()),
                        insc.color.to_egui(),
                    );
                }
            }
        } else {
            let thumb = notebook_thumbnail(ui.ctx(), app, nb);
            let morph_id = resp.id.with("thumb_morph");
            let mut morph_state = ui
                .ctx()
                .data(|d| d.get_temp::<crate::ui::kit_widgets::SkeletonMorphState>(morph_id))
                .unwrap_or_else(|| {
                    crate::ui::kit_widgets::SkeletonMorphState::new(thumb.is_some())
                });
            morph_state.loaded = thumb.is_some();
            if let Some(tex) = thumb {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                crate::ui::kit_widgets::skeleton_morph(
                    &mut child,
                    &mut morph_state,
                    inner.size(),
                    |ui, opacity| {
                        let sz = tex.resolution_vec2();
                        let scale = (inner.width() / sz.x).min(inner.height() / sz.y);
                        let img = Rect::from_center_size(inner.center(), sz * scale);
                        let tint_col = Color32::from_white_alpha((opacity * 255.0).round() as u8);
                        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                        let inner_r = CornerRadius::same(4);
                        ui.painter().add(
                            egui::epaint::RectShape::filled(img, inner_r, tint_col)
                                .with_texture(tex.id(), uv),
                        );
                    },
                );
            } else {
                let pending = !app.lib_thumbs.contains_key(&nb.id);
                let painter = ui.painter();
                painter.rect_filled(
                    inner,
                    CornerRadius::same(8),
                    Color32::from_rgb(
                        tint(primary.r, 0.22),
                        tint(primary.g, 0.22),
                        tint(primary.b, 0.22),
                    ),
                );
                if pending && !nb.locked {
                    crate::ui::kit_widgets::paint_skeleton_shimmer(
                        painter,
                        inner,
                        8.0,
                        ui.ctx().input(|i| i.time) as f32,
                    );
                    if !motion::reduced(ui.ctx()) {
                        crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
                    }
                }
                let initial = nb
                    .title
                    .chars()
                    .find(|c| c.is_alphanumeric())
                    .unwrap_or('N')
                    .to_uppercase()
                    .to_string();
                painter.text(
                    inner.center(),
                    egui::Align2::CENTER_CENTER,
                    initial,
                    egui::FontId::new(52.0, crate::ui::theme::display_family()),
                    {
                        let dark = |c: u8| (c as f32 * 0.55) as u8;
                        if primary.r as u32 + primary.g as u32 + primary.b as u32 > 600 {
                            text_muted()
                        } else {
                            Color32::from_rgb(dark(primary.r), dark(primary.g), dark(primary.b))
                        }
                    },
                );
            }
            ui.ctx().data_mut(|d| d.insert_temp(morph_id, morph_state));
        }
        let painter = ui.painter();
        if lift > 0.04_f32 && !nb.locked {
            motion::light_sweep_band(
                painter,
                card_rect,
                4.0_f32,
                lift * 0.85_f32,
                Color32::from_white_alpha(if is_dark() { 26 } else { 52 }),
            );
        }
        if nb.locked {
            // Content is never shown for a locked notebook: dim the cover and draw a padlock.
            painter.rect_filled(card_rect, card_r, locked_scrim());
            crate::ui::svg_icons::paint(
                painter,
                Rect::from_center_size(card_rect.center(), Vec2::splat(34.0)),
                "lock",
                locked_scrim_icon(),
            );
        }
        if nb.is_pdf_document {
            let badge = Rect::from_min_size(
                Pos2::new(card_rect.left() + 8.0, card_rect.bottom() - 24.0),
                Vec2::new(36.0, 17.0),
            );
            painter.rect_filled(badge, CornerRadius::same(4), ACCENT_DANGER);
            painter.text(
                badge.center(),
                egui::Align2::CENTER_CENTER,
                crate::i18n::say("PDF"),
                egui::FontId::proportional(10.0),
                Color32::WHITE,
            );
        }

        // Document type badge for Whiteboard / Text Document
        if nb.kind != DocumentKind::Notebook {
            let badge_txt = match nb.kind {
                DocumentKind::Whiteboard => "BOARD",
                DocumentKind::TextDocument => "TEXT",
                DocumentKind::Notebook => "",
            };
            let badge_x = if nb.is_pdf_document {
                card_rect.left() + 48.0
            } else {
                card_rect.left() + 8.0
            };
            let badge = Rect::from_min_size(
                Pos2::new(badge_x, card_rect.bottom() - 24.0),
                Vec2::new(46.0, 17.0),
            );
            painter.rect_filled(badge, CornerRadius::same(4), accent_color());
            painter.text(
                badge.center(),
                egui::Align2::CENTER_CENTER,
                badge_txt,
                egui::FontId::proportional(9.5),
                crate::ui::theme::on_accent(),
            );
        }

        crate::ui::zoom::place(ui.ctx(), crate::ui::zoom::notebook(nb.id), card_rect);

        // Star icon in top-right of cover (just like GoodNotes)
        let star_rect = Rect::from_min_size(
            Pos2::new(card_rect.right() - 25.0, card_rect.top() + 7.0),
            Vec2::splat(17.0),
        );
        let star_resp = ui.interact(
            star_rect,
            ui.scope_id().with(("star_nb", nb.id)),
            Sense::click(),
        );
        let (star, seen) = match nb.favorite {
            true => ("star-filled", 176),
            false => ("star", if star_resp.hovered() { 140 } else { 0 }),
        };
        let color = Color32::from_white_alpha(seen);
        live_icons::paint(ui, star_resp.id, star_rect, star, color);
        if star_resp.clicked() {
            if let Some(m) = app.library.notebooks.iter_mut().find(|x| x.id == nb.id) {
                m.favorite = !m.favorite;
                motion::pulse(ui.ctx(), star_rect, ACCENT_STAR);
            }
            app.persist_library();
        } else if opens && !nb.trashed {
            app.open_notebook_from(ui.ctx(), nb.id, card_rect);
        }

        let menu_open_id = egui::Id::unique(("nbmenu_open", nb.id));
        let menu_anchor_id = egui::Id::unique(("nbmenu_anchor", nb.id));
        if resp.secondary_clicked() {
            let ptr = ui
                .ctx()
                .pointer_interact_pos()
                .unwrap_or(card_rect.center());
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    menu_anchor_id,
                    Rect::from_center_size(ptr, Vec2::splat(4.0)),
                );
                d.insert_temp(menu_open_id, true);
            });
        }

        ui.add_space(13.0);
        ui.vertical_centered(|ui| {
            let (trect, tw) = card_title(ui, &nb.title, card_w, 19.0, -10.0);
            // The small chevron beside the name opens the same unified item menu as right-click.
            let chev = Rect::from_center_size(
                Pos2::new(trect.center().x + tw * 0.5 + 12.0, trect.top() + 13.0),
                Vec2::splat(14.0),
            );
            let chev_resp = ui.interact(
                chev.expand(6.0),
                ui.scope_id().with(("nbchev", nb.id)),
                Sense::click(),
            );
            crate::ui::svg_icons::paint(ui.painter(), chev, "chevron-down", accent_color());
            if chev_resp.clicked() {
                let o = ui
                    .ctx()
                    .data(|d| d.get_temp::<bool>(menu_open_id))
                    .unwrap_or(false);
                ui.ctx().data_mut(|d| {
                    d.insert_temp(menu_anchor_id, chev_resp.rect);
                    d.insert_temp(menu_open_id, !o);
                });
            }
            let anchor_rect = ui
                .ctx()
                .data(|d| d.get_temp::<Rect>(menu_anchor_id))
                .unwrap_or(chev_resp.rect);
            gpui_popover_ex(
                ui,
                menu_open_id,
                "nbmenu_area",
                (anchor_rect, true),
                |ui, close| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    gpui_item_menu(ui, app, nb, Some(card_rect));
                    let _ = close;
                },
            );
            ui.label(
                RichText::new(card_date(app, nb, now_utc, today))
                    .size(12.0)
                    .color(text_muted()),
            );
            if nb.trashed {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space((card_w - 150.0).max(0.0) * 0.5);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(crate::i18n::say("Restore"))
                                    .size(14.0)
                                    .color(accent_ink()),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        restore_notebook(app, nb.id);
                    }
                    ui.add_space(10.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(crate::i18n::say("Delete"))
                                    .size(14.0)
                                    .color(ACCENT_DANGER),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        request_trash_delete(
                            ui.ctx(),
                            TrashDeleteTarget::Notebook {
                                id: nb.id,
                                title: nb.title.clone(),
                                card_rect: Some(card_rect),
                            },
                        );
                    }
                });
            }
        });
    });
}

pub(super) fn draw_folder_card(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    folder: &Folder,
    card_w: f32,
    today: chrono::NaiveDate,
    peek_items: &[crate::ui::folder_3d_peek::PeekCardItem],
    total_notes: usize,
) {
    ui.vertical(|ui| {
        hide_while_gathering(ui, crate::ui::state::Undo::Folder(folder.id));
        ui.set_width(card_w);
        let (outer, resp) = ui.allocate_exact_size(Vec2::new(card_w, 176.0), pick::sense(ui));
        let (lift, press) = card_motion(ui, &resp);
        let face = outer
            .with_max_y(outer.max.y + 8.0)
            .with_min_y(outer.min.y + 6.0);
        let opens = pick::item(ui, app, &resp, Item::Folder(folder.id), face);
        pick::paint(ui, app, Item::Folder(folder.id), face);
        let (folder_w, folder_h) = (150.0, 150.0);
        let folder_rect = Rect::from_min_size(
            Pos2::new(
                outer.center().x - folder_w * 0.5,
                outer.bottom() - folder_h - 2.0,
            ),
            Vec2::new(folder_w, folder_h),
        )
        .translate(Vec2::new(0.0, -4.0 * lift))
        .shrink(2.5 * press);
        let art_rect = Rect::from_center_size(
            folder_rect.center(),
            Vec2::new(folder_rect.width(), folder_rect.width() * 0.82),
        );
        for id in peek_items.iter().filter_map(|i| i.notebook_id) {
            crate::ui::zoom::place(ui.ctx(), crate::ui::zoom::notebook(id), art_rect);
        }
        let peek_out = crate::ui::folder_3d_peek::paint_interactive_folder(
            ui.ctx(),
            ui.painter(),
            resp.id.with("folder_3d_peek"),
            art_rect,
            folder.color,
            resp.hovered(),
            peek_items,
            total_notes,
        );

        let star_rect = Rect::from_min_size(
            Pos2::new(
                art_rect.right() - 28.0,
                art_rect.top() + art_rect.height() * 0.34 + 6.0 * peek_out.flap_open,
            ),
            Vec2::splat(17.0),
        );
        let star_resp = ui.interact(
            star_rect,
            ui.scope_id().with(("star_f", folder.id)),
            Sense::click(),
        );
        // The empty star is only there to be clicked.
        let (star, color) = if folder.favorite {
            ("star-filled", Color32::WHITE)
        } else {
            let seen = peek_out.flap_open.clamp(0.0, 1.0);
            ("star", Color32::from_white_alpha((200.0 * seen) as u8))
        };
        live_icons::paint(ui, star_resp.id, star_rect, star, color);

        if star_resp.clicked() {
            if let Some(f) = app.library.folders.iter_mut().find(|x| x.id == folder.id) {
                f.favorite = !f.favorite;
                motion::pulse(ui.ctx(), star_rect, ACCENT_STAR);
            }
            app.persist_library();
        } else if let Some(nb_id) = peek_out.clicked_notebook
            && !folder.trashed
        {
            app.open_notebook_from(ui.ctx(), nb_id, art_rect);
        } else if opens && !folder.trashed {
            app.library_ui.current_folder_id = Some(folder.id);
        }

        widgets::clean_context_menu(&resp, ("lib_folder_ctx", folder.id), |ui| {
            folder_menu(ui, app, folder);
        });

        ui.add_space(13.0);
        ui.vertical_centered(|ui| {
            let _ = card_title(ui, &folder.name, card_w, 19.0, 0.0);
            ui.label(
                RichText::new(friendly_date_on(folder.modified_at, today))
                    .size(12.0)
                    .color(text_muted()),
            );
        });
    });
}

pub(super) fn show_library_list(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    folder_idxs: &[usize],
    nb_idxs: &[usize],
    use_stress: bool,
    max_height: Option<f32>,
) {
    let total_rows = folder_idxs.len() + nb_idxs.len();
    let folders = folder_idxs
        .iter()
        .filter_map(|i| app.library.folders.get(*i));
    let notes = nb_idxs.iter().filter_map(|i| app.library.notebooks.get(*i));
    let order = folders.map(|f| Item::Folder(f.id));
    let order = order.chain(notes.map(|n| Item::Note(n.id))).collect();
    pick::begin(app, ui.available_rect_before_wrap(), Some(order), 1);
    let row_h = 56.0 + ui.spacing().item_spacing.y;
    let sa = ScrollArea::vertical()
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
    let today = chrono::Local::now().date_naive();
    // One 56 px row per item: mini cover or folder, title over a grey date, then menu and star.
    crate::ui::floating::scroll_rows(ui, sa, max_height, (row_h, total_rows), |ui, row_range| {
        pick::background(ui, app);
        for pos in row_range {
            if pos < folder_idxs.len() {
                let Some(f) = clone_visible_folder(app, folder_idxs[pos], use_stress) else {
                    continue;
                };
                draw_library_folder_row(ui, app, &f, today);
            } else {
                let Some(nb) =
                    clone_visible_notebook(app, nb_idxs[pos - folder_idxs.len()], use_stress)
                else {
                    continue;
                };
                draw_library_notebook_row(ui, app, &nb, today);
            }
        }
    });
}

pub(super) fn draw_library_folder_row(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    f: &Folder,
    today: chrono::NaiveDate,
) {
    let h = 56.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), pick::sense(ui));
    let opens = pick::item(ui, app, &resp, Item::Folder(f.id), rect);
    let row = crate::ui::dir::row(rect);
    let hov = motion::hover_fade(ui.ctx(), resp.id.with("row_hov"), resp.hovered());
    if hov > 0.01 {
        ui.painter()
            .rect_filled(rect, 8.0, toolbar_hover().gamma_multiply(hov));
    }
    pick::paint(ui, app, Item::Folder(f.id), rect);
    let art = Rect::from_center_size(
        Pos2::new(rect.left() + 28.0, rect.center().y),
        Vec2::new(34.0, 30.0),
    );
    let art = row.rect(art);
    paint_folder_art(ui.painter(), art, f.color);
    let words = Rect::from_min_max(rect.min, Pos2::new(rect.right() - 68.0, rect.bottom()));
    row.text(
        &ui.painter().with_clip_rect(row.rect(words)),
        Pos2::new(rect.left() + 60.0, rect.center().y - 8.0),
        egui::Align2::LEFT_CENTER,
        &f.name,
        egui::FontId::new(13.5, crate::ui::theme::semibold_family()),
        text_primary(),
    );
    row.text(
        ui.painter(),
        Pos2::new(rect.left() + 60.0, rect.center().y + 9.0),
        egui::Align2::LEFT_CENTER,
        friendly_date_on(f.modified_at, today),
        egui::FontId::proportional(11.0),
        text_muted(),
    );
    let chev = Rect::from_center_size(
        Pos2::new(rect.right() - 51.0, rect.center().y),
        Vec2::splat(14.0),
    );
    paint_icon(
        ui.painter(),
        row.rect(chev),
        crate::ui::dir::onward_icon(),
        text_muted(),
    );
    let star = Rect::from_center_size(
        Pos2::new(rect.right() - 17.0, rect.center().y),
        Vec2::splat(18.0),
    );
    let star = row.rect(star);
    let sr = ui.interact(
        star,
        ui.scope_id().with(("lst_star_f", f.id)),
        Sense::click(),
    );
    live_icons::paint(
        ui,
        sr.id,
        star,
        if f.favorite { "star-filled" } else { "star" },
        if f.favorite {
            ACCENT_STAR
        } else {
            text_muted()
        },
    );
    if sr.clicked() {
        if let Some(x) = app.library.folders.iter_mut().find(|x| x.id == f.id) {
            x.favorite = !x.favorite;
            motion::pulse(ui.ctx(), star, ACCENT_STAR);
        }
        app.persist_library();
    } else if opens && !f.trashed {
        app.library_ui.current_folder_id = Some(f.id);
    }
    widgets::clean_context_menu(&resp, ("lib_folder_row_ctx", f.id), |ui| {
        folder_menu(ui, app, f);
    });
    ui.painter().hline(
        row.rect(rect.with_min_x(rect.left() + 60.0)).x_range(),
        rect.bottom(),
        Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6)),
    );
}

pub(super) fn draw_library_notebook_row(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    nb: &NotebookMeta,
    today: chrono::NaiveDate,
) {
    let h = 56.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), pick::sense(ui));
    let row = crate::ui::dir::row(rect);
    let hov = motion::hover_fade(ui.ctx(), resp.id.with("row_hov"), resp.hovered());
    if hov > 0.01 {
        ui.painter()
            .rect_filled(rect, 8.0, toolbar_hover().gamma_multiply(hov));
    }
    let opens = pick::item(ui, app, &resp, Item::Note(nb.id), rect);
    pick::paint(ui, app, Item::Note(nb.id), rect);
    let art = Rect::from_center_size(
        Pos2::new(rect.left() + 28.0, rect.center().y),
        Vec2::new(28.0, 38.0),
    );
    let art = row.rect(art);
    let has_cover =
        nb.cover != CoverStyle::NoCover && nb.kind == DocumentKind::Notebook && !nb.is_pdf_document;
    let (primary, edge) = nb.cover.colors();
    let row_paper = if is_dark() {
        card_fill()
    } else {
        Color32::WHITE
    };
    ui.painter().rect_filled(
        art,
        3.0,
        if has_cover {
            primary.to_egui()
        } else {
            row_paper
        },
    );
    if has_cover {
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(art.right() - 8.0, art.top()),
                Vec2::new(4.0, art.height()),
            ),
            0.0,
            edge.to_egui(),
        );
    } else {
        ui.painter().rect_stroke(
            art,
            3.0,
            Stroke::new(1.0_f32, border_subtle()),
            egui::StrokeKind::Inside,
        );
    }
    let kind = if nb.is_pdf_document {
        "PDF"
    } else {
        crate::i18n::say(nb.kind.label())
    };
    let words = Rect::from_min_max(rect.min, Pos2::new(rect.right() - 68.0, rect.bottom()));
    row.text(
        &ui.painter().with_clip_rect(row.rect(words)),
        Pos2::new(rect.left() + 60.0, rect.center().y - 8.0),
        egui::Align2::LEFT_CENTER,
        &nb.title,
        egui::FontId::new(13.5, crate::ui::theme::semibold_family()),
        text_primary(),
    );
    row.text(
        ui.painter(),
        Pos2::new(rect.left() + 60.0, rect.center().y + 9.0),
        egui::Align2::LEFT_CENTER,
        format!(
            "{} \u{b7} {}",
            friendly_date_on(nb.modified_at, today),
            kind
        ),
        egui::FontId::proportional(11.0),
        text_muted(),
    );
    let star = Rect::from_center_size(
        Pos2::new(rect.right() - 17.0, rect.center().y),
        Vec2::splat(18.0),
    );
    let star = row.rect(star);
    let sr = ui.interact(
        star,
        ui.scope_id().with(("lst_star", nb.id)),
        Sense::click(),
    );
    live_icons::paint(
        ui,
        sr.id,
        star,
        if nb.favorite { "star-filled" } else { "star" },
        if nb.favorite {
            ACCENT_STAR
        } else {
            text_muted()
        },
    );
    let chev = Rect::from_center_size(
        Pos2::new(rect.right() - 51.0, rect.center().y),
        Vec2::splat(18.0),
    );
    let chev = row.rect(chev);
    let cr = ui.interact(
        chev,
        ui.scope_id().with(("lst_menu", nb.id)),
        Sense::click(),
    );
    paint_icon(ui.painter(), chev, IconKind::ChevronDown, text_muted());
    let menu_open_id = egui::Id::unique(("nbmenu_open_list", nb.id));
    let menu_anchor_id = egui::Id::unique(("nbmenu_anchor_list", nb.id));
    if cr.clicked() {
        let o = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(menu_open_id))
            .unwrap_or(false);
        ui.ctx().data_mut(|d| {
            d.insert_temp(menu_anchor_id, cr.rect);
            d.insert_temp(menu_open_id, !o);
        });
    }
    if resp.secondary_clicked() {
        let ptr = ui.ctx().pointer_interact_pos().unwrap_or(rect.center());
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                menu_anchor_id,
                Rect::from_center_size(ptr, Vec2::splat(4.0)),
            );
            d.insert_temp(menu_open_id, true);
        });
    }
    let anchor_rect = ui
        .ctx()
        .data(|d| d.get_temp::<Rect>(menu_anchor_id))
        .unwrap_or(cr.rect);
    gpui_popover_ex(
        ui,
        menu_open_id,
        "nbmenu_area",
        (anchor_rect, true),
        |ui, close| {
            ui.spacing_mut().item_spacing.y = 0.0;
            gpui_item_menu(ui, app, nb, None);
            let _ = close;
        },
    );
    crate::ui::zoom::place(ui.ctx(), crate::ui::zoom::notebook(nb.id), rect);
    if sr.clicked() {
        if let Some(x) = app.library.notebooks.iter_mut().find(|x| x.id == nb.id) {
            x.favorite = !x.favorite;
            motion::pulse(ui.ctx(), star, ACCENT_STAR);
        }
        app.persist_library();
    } else if opens && !cr.clicked() && !nb.trashed {
        app.open_notebook_from(ui.ctx(), nb.id, rect);
    }
    ui.painter().hline(
        row.rect(rect.with_min_x(rect.left() + 60.0)).x_range(),
        rect.bottom(),
        Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6)),
    );
}

/// While its dust comes back together, the thing itself is not there yet.
fn hide_while_gathering(ui: &mut Ui, undo: crate::ui::state::Undo) {
    if crate::ui::dust::is_gathering(undo.key()) {
        ui.set_clip_rect(Rect::NOTHING);
    }
}

/// The menu of a folder, or of everything that is selected with it.
use crate::ui::gestures::Do;

pub(crate) fn folder_menu(ui: &mut Ui, app: &mut NoteSysApp, folder: &Folder) {
    use crate::ui::library_finder as finder;
    let item = Item::Folder(folder.id);
    if pick::menu(ui, app, item) {
        return;
    }
    let row = |ui: &mut Ui, icon: &'static str, label: &str| {
        let danger = icon == "trash";
        // The keys that do it in Documents.
        let key = match icon {
            "folder" => Some(Do::Open),
            "eye" => Some(Do::Look),
            "text-box" => Some(Do::Rename),
            "trash" if !folder.trashed => Some(Do::Trash),
            _ => None,
        };
        let hit = match key {
            Some(what) => widgets::cmd_row_do(ui, icon, what, label),
            None => widgets::cmd_row_svg(ui, icon, label, danger),
        }
        .clicked();
        if hit {
            ui.close();
        }
        hit
    };
    widgets::menu_title(ui, &folder.name);
    if folder.trashed {
        if row(ui, "undo", crate::i18n::say("Restore")) {
            if let Some(f) = app.library.folders.iter_mut().find(|f| f.id == folder.id) {
                f.trashed = false;
            }
            app.persist_library();
        }
        if row(ui, "trash", crate::i18n::say("Delete Permanently")) {
            let (id, title) = (folder.id, folder.name.clone());
            request_trash_delete(ui.ctx(), TrashDeleteTarget::Folder { id, title });
        }
        return;
    }
    if row(ui, "folder", crate::i18n::say("Open")) {
        app.library_ui.current_folder_id = Some(folder.id);
    }
    let any_note = |n: &NotebookMeta| !n.trashed && n.folder_id == Some(folder.id);
    if app.library.notebooks.iter().any(any_note) && row(ui, "eye", crate::i18n::say("Quick Look"))
    {
        pick::look(ui.ctx(), app, &[item]);
    }
    if row(ui, "text-box", crate::i18n::say("Name & Color\u{2026}")) {
        finder::open_edit_folder_modal(ui.ctx(), folder);
    }
    if row(ui, "move", crate::i18n::say("Move to\u{2026}")) {
        finder::open_move_folder_modal(ui.ctx(), folder);
    }
    if folder.parent_id.is_some() && row(ui, "export", crate::i18n::say("Move Out of Folder")) {
        pick::move_out(app, item);
    }
    let star = if folder.favorite {
        "Unfavorite"
    } else {
        "Favorite"
    };
    if row(ui, "star", star) {
        if let Some(f) = app.library.folders.iter_mut().find(|f| f.id == folder.id) {
            f.favorite = !f.favorite;
        }
        app.persist_library();
    }
    widgets::menu_divider(ui);
    if row(
        ui,
        "share",
        crate::i18n::say("Export as Notes (ZIP)\u{2026}"),
    ) {
        finder::export_folder_to_zip(ui.ctx(), app, folder.id, false);
    }
    if row(
        ui,
        "print",
        crate::i18n::say("Export as PDFs (ZIP)\u{2026}"),
    ) {
        finder::export_folder_to_zip(ui.ctx(), app, folder.id, true);
    }
    widgets::menu_divider(ui);
    if row(ui, "trash", crate::i18n::say("Move to Trash")) {
        pick::trash(ui.ctx(), app, &[item]);
    }
}

/// Unified item menu opened from either the card chevron or right-click context menu.
pub(crate) fn gpui_item_menu(
    ui: &mut Ui,
    app: &mut NoteSysApp,
    nb: &NotebookMeta,
    card_rect: Option<Rect>,
) {
    if pick::menu(ui, app, Item::Note(nb.id)) {
        return;
    }
    crate::ui::widgets::menu_title(ui, &nb.title);
    if nb.trashed {
        if crate::ui::widgets::cmd_row_svg(ui, "undo", "Restore", false).clicked() {
            restore_notebook(app, nb.id);
            ui.close();
        }
        if crate::ui::widgets::cmd_row_svg(ui, "trash", "Delete Permanently", true).clicked() {
            request_trash_delete(
                ui.ctx(),
                TrashDeleteTarget::Notebook {
                    id: nb.id,
                    title: nb.title.clone(),
                    card_rect,
                },
            );
            ui.close();
        }
        return;
    }
    if crate::ui::widgets::cmd_row_do(ui, "notebook", Do::Open, "Open").clicked() {
        app.open_notebook_by_id(nb.id, None);
        ui.close();
    }
    if crate::ui::widgets::cmd_row_do(ui, "eye", Do::Look, "Quick Look").clicked() {
        pick::look(ui.ctx(), app, &[Item::Note(nb.id)]);
        ui.close();
    }
    if crate::ui::widgets::cmd_row_do(ui, "text-box", Do::Rename, "Rename").clicked() {
        app.library_ui.rename_target = Some((nb.id, false, nb.title.clone()));
        ui.close();
    }
    if crate::ui::widgets::cmd_row_do(ui, "copy", Do::Duplicate, "Duplicate").clicked() {
        duplicate_notebook(app, nb);
        ui.close();
    }
    if crate::ui::widgets::cmd_row_svg(ui, "move", "Move to Folder…", false).clicked() {
        app.library_ui.move_target = Some((nb.id, nb.folder_id));
        ui.close();
    }
    if nb.folder_id.is_some()
        && crate::ui::widgets::cmd_row_svg(ui, "folder", "Move Out of Folder", false).clicked()
    {
        pick::move_out(app, Item::Note(nb.id));
        ui.close();
    }
    if crate::ui::widgets::cmd_row_svg(
        ui,
        "star",
        if nb.favorite {
            "Unfavorite"
        } else {
            "Favorite"
        },
        false,
    )
    .clicked()
    {
        if let Some(x) = app.library.notebooks.iter_mut().find(|x| x.id == nb.id) {
            x.favorite = !x.favorite;
        }
        app.persist_library();
        ui.close();
    }
    if nb.kind == DocumentKind::Notebook
        && !nb.is_pdf_document
        && crate::ui::widgets::cmd_row_svg(ui, "template", "Change Color", false).clicked()
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::unique("cover_edit_target"), (nb.id, nb.cover)));
        ui.close();
    }
    if nb.kind != DocumentKind::TextDocument && !nb.is_pdf_document {
        let target = if nb.kind == DocumentKind::Whiteboard {
            DocumentKind::Notebook
        } else {
            DocumentKind::Whiteboard
        };
        let label = if target == DocumentKind::Whiteboard {
            crate::i18n::say("Convert to Whiteboard")
        } else {
            crate::i18n::say("Convert to Notebook")
        };
        if crate::ui::widgets::cmd_row_svg(ui, "whiteboard", label, false).clicked() {
            convert_notebook(app, nb.id, target);
            ui.close();
        }
    }
    if crate::ui::widgets::cmd_row_svg(ui, "export", "Export…", false).clicked() {
        app.open_notebook_by_id(nb.id, None);
        if app.active_doc().is_some_and(|doc| doc.notebook.id == nb.id) {
            app.overlays_ui.export_sheet = Some(Default::default());
            app.screen = AppScreen::Library;
        } else if app.import_ui.notebook_opener.pending_notebook_id() == Some(nb.id) {
            // Large notebooks open in the background: show the sheet when it has loaded.
            app.overlays_ui.export_after_open = Some(nb.id);
        }
        ui.close();
    }
    cloud_menu_rows(ui, app, nb);
    if !nb.locked {
        if crate::ui::widgets::cmd_row_svg(ui, "lock", "Add Lock", false).clicked() {
            app.overlays_ui.lock_prompt = Some(LockPrompt::new(nb.id, LockMode::Set));
            ui.close();
        }
    } else {
        if crate::ui::widgets::cmd_row_svg(ui, "lock", "Change Password…", false).clicked() {
            app.overlays_ui.lock_prompt = Some(LockPrompt::new(nb.id, LockMode::Change));
            ui.close();
        }
        if crate::ui::widgets::cmd_row_svg(ui, "lock-open", "Remove Lock", false).clicked() {
            app.overlays_ui.lock_prompt = Some(LockPrompt::new(nb.id, LockMode::Remove));
            ui.close();
        }
        if crate::ui::widgets::cmd_row_svg(ui, "lock", "Lock Now", false).clicked() {
            let path = notebook_archive_path(nb.id);
            // If it cannot be saved, it stays open and says so.
            if app.saved_before_lock(&path) {
                app.open_docs.retain(|d| d.notebook.id != nb.id);
                app.active_tab = app.active_tab.min(app.open_docs.len().saturating_sub(1));
                app.auto_lock.lock(&path);
            }
            ui.close();
        }
    }
    if crate::ui::widgets::cmd_row_do(ui, "trash", Do::Trash, "Move to Trash").clicked() {
        if let Some(rect) = card_rect {
            crate::ui::dust::scatter(
                ui.ctx(),
                crate::ui::state::Undo::Notebook(nb.id).key(),
                rect,
            );
        }
        if let Some(x) = app.library.notebooks.iter_mut().find(|x| x.id == nb.id) {
            x.trashed = true;
        }
        app.persist_library();
        app.notify_undoable(
            crate::i18n::fill("“{}” moved to Trash", &[&nb.title]),
            crate::ui::state::Undo::Notebook(nb.id),
        );
        ui.close();
    }
}

/// Pin, sync and share rows of a notebook's menu.
pub(super) fn cloud_menu_rows(ui: &mut Ui, app: &mut NoteSysApp, nb: &NotebookMeta) {
    use crate::cloud::manager::{Item, Kind};
    let pinned = app.cloud.local.is_pinned(nb.id);
    if crate::ui::widgets::cmd_row_svg(
        ui,
        "star",
        if pinned {
            crate::i18n::say("Unpin")
        } else {
            crate::i18n::say("Pin")
        },
        false,
    )
    .clicked()
    {
        app.cloud.local.toggle_pin(nb.id);
        app.cloud.save_local();
    }
    let kinds: Vec<Kind> = Kind::ALL
        .into_iter()
        .filter(|k| app.cloud.is_connected(*k))
        .collect();
    if kinds.is_empty() {
        return;
    }
    let item = Item {
        id: nb.id,
        title: nb.title.clone(),
        path: notebook_archive_path(nb.id),
    };
    if crate::ui::widgets::cmd_row_svg(ui, "cloud", "Sync Now", false).clicked() {
        crate::ui::cloud_page::start_sync(app, &kinds, vec![item.clone()]);
        app.notify("Syncing\u{2026}");
    }
    if let Some(k) = kinds.iter().copied().find(|k| *k != Kind::ICloud)
        && crate::ui::widgets::cmd_row_svg(ui, "share", "Copy Share Link", false).clicked()
    {
        crate::ui::cloud_page::start_sync(app, &[], vec![item.clone()]);
        app.cloud.share_link(k, &item);
        app.notify("Making a link\u{2026}");
    }
}
